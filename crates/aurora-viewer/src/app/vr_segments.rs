//! The recorder owns only numbered segments with a matching Lantern header.
//! Trim whole, inactive sessions on rotation, never a current performance.
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::PathBuf,
    sync::atomic::{AtomicU32, Ordering::Relaxed},
};
static PART: AtomicU32 = AtomicU32::new(16);
static STORAGE: AtomicU32 = AtomicU32::new(512);
static DAYS: AtomicU32 = AtomicU32::new(30);
pub(in crate::app::vr_chat) fn limits(part: u32, storage: u32, days: u32) {
    PART.store(part.clamp(1, 64), Relaxed);
    STORAGE.store(storage.clamp(256, 8192), Relaxed);
    DAYS.store(days.clamp(1, 365), Relaxed);
}
pub(super) struct Recorder {
    dir: PathBuf,
    session: u64,
    file: Option<File>,
    index: u32,
    lines: u64,
    size: u64,
    used: u64,
    part: u64,
    limit: u64,
    days: u32,
}
impl Recorder {
    pub(super) fn new(dir: PathBuf, session: u64) -> Self {
        Self {
            dir,
            session,
            file: None,
            index: 0,
            lines: 0,
            size: 0,
            used: 0,
            part: u64::from(PART.load(Relaxed)) << 20,
            limit: u64::from(STORAGE.load(Relaxed)) << 20,
            days: DAYS.load(Relaxed),
        }
    }
    fn prune(&mut self) -> io::Result<()> {
        let mut groups = std::collections::BTreeMap::<u64, Vec<(PathBuf, u64)>>::new();
        self.used = 0;
        for item in fs::read_dir(&self.dir)? {
            let item = item?;
            let name = item.file_name();
            let Some((s, i)) = name
                .to_str()
                .and_then(|v| v.strip_prefix("xr-rehearsal-")?.strip_suffix(".log")?.split_once('-'))
            else {
                continue;
            };
            let (Ok(id), Ok(index)) = (s.parse::<u64>(), i.parse::<u32>()) else {
                continue;
            };
            if !item.file_type()?.is_file() || name != std::ffi::OsStr::new(&format!("xr-rehearsal-{id}-{index:05}.log")) {
                continue;
            }
            let header = format!("# LanternXR/107 session={id} segment={index} ");
            let mut bytes = vec![0; header.len()];
            if File::open(item.path()).and_then(|mut f| f.read_exact(&mut bytes)).is_err() || bytes != header.as_bytes() {
                continue;
            }
            let size = item.metadata()?.len();
            self.used += size;
            groups.entry(id).or_default().push((item.path(), size));
        }
        for (id, files) in groups {
            let age = self.session.saturating_sub(id);
            if age < 86_400_000 || (age <= u64::from(self.days) * 86_400_000 && self.used + self.part <= self.limit) {
                continue;
            }
            for (path, size) in files {
                fs::remove_file(path)?;
                self.used -= size;
            }
        }
        Ok(())
    }
    pub(super) fn append(&mut self, line: &str) -> io::Result<()> {
        let bytes = line.len() as u64 + 1;
        if self.file.is_none() || self.size + bytes > self.part {
            if let Some(mut f) = self.file.take() {
                f.flush()?;
                f.sync_data()?;
            }
            self.prune()?;
            self.index += 1;
            let header = format!(
                "# LanternXR/107 session={} segment={} first_record={}\n",
                self.session,
                self.index,
                self.lines + 1
            );
            self.size = header.len() as u64;
            if self.used + self.size + bytes > self.limit {
                return Err(io::Error::other("retention limit"));
            }
            let mut f = File::create_new(self.dir.join(format!("xr-rehearsal-{}-{:05}.log", self.session, self.index)))?;
            f.write_all(header.as_bytes())?;
            self.used += self.size;
            self.file = Some(f);
        }
        if self.used + bytes > self.limit {
            return Err(io::Error::other("retention limit"));
        }
        writeln!(self.file.as_mut().unwrap(), "{line}")?;
        self.size += bytes;
        self.used += bytes;
        self.lines += 1;
        Ok(())
    }
}
#[test]
fn vr107_rotates_without_losing_or_erasing_foreign_data() {
    let root = std::env::temp_dir().join(format!("lantern-segment-{}-{}", std::process::id(), super::stamp()));
    fs::create_dir(&root).unwrap();
    let foreign = root.join("xr-rehearsal-5-00001.log");
    fs::write(&foreign, "unrelated").unwrap();
    let mut r = Recorder::new(root.clone(), 123);
    r.part = 200;
    for n in 0..128 {
        r.append(&format!("time={n}")).unwrap();
    }
    assert!(r.index > 2);
    let mut all = Vec::new();
    for i in 1..=r.index {
        let text = fs::read_to_string(root.join(format!("xr-rehearsal-123-{i:05}.log"))).unwrap();
        assert!(text.len() <= 200);
        all.extend(text.lines().skip(1).map(str::to_owned));
    }
    assert_eq!(all, (0..128).map(|n| format!("time={n}")).collect::<Vec<_>>());
    drop(r);
    let mut second = Recorder::new(root.clone(), 4_000_000_000);
    second.append("ok").unwrap();
    assert_eq!(fs::read_to_string(foreign).unwrap(), "unrelated");
    assert!(!root.join("xr-rehearsal-123-00001.log").exists());
    drop(second);
    fs::remove_dir_all(root).unwrap();
}
