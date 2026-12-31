//! Numeric capture telemetry only. The writer never receives application
//! names, pixel buffers, user input, HWNDs or viewer log records.
use super::win;
use aurora_render::{VrPanelMailbox, VrWindowId};
use std::{
    sync::{OnceLock, atomic::Ordering::Relaxed},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

use aurora_render::xr_metrics as xr;
use std::sync::atomic::{AtomicBool, AtomicU32};
static ERROR: AtomicU32 = AtomicU32::new(0);
#[path = "vr_segments.rs"]
mod segments;
pub(super) use segments::limits;
pub(super) fn report_status() -> &'static str {
    match ERROR.load(Relaxed) {
        1 => aurora_i18n::tr!("lx-report-fail"),
        2 => aurora_i18n::tr!("lx-report-gap"),
        _ => "xr-rehearsal-*-*.log",
    }
}
fn log_line(line: String) {
    static CHANNEL: OnceLock<std::sync::mpsc::SyncSender<String>> = OnceLock::new();
    let tx = CHANNEL.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::sync_channel::<String>(128);
        let dir = crate::settings::Settings::path().parent().unwrap().to_owned();
        let _ = std::thread::Builder::new().name("xr-capture-metrics".into()).spawn(move || {
            let mut log = segments::Recorder::new(dir, stamp() as u64);
            for line in rx {
                if log.append(&line).is_err() {
                    ERROR.store(1, Relaxed);
                    log::warn!("XR rehearsal recording stopped (disk or storage limit)");
                    break;
                }
            }
        });
        tx
    });
    if let Err(e) = tx.try_send(line) {
        if matches!(e, std::sync::mpsc::TrySendError::Disconnected(_)) {
            ERROR.store(1, Relaxed);
        } else {
            let _ = ERROR.compare_exchange(0, 2, Relaxed, Relaxed);
        }
    }
}
#[derive(Default)]
pub(super) struct Timing {
    cpu: Cpu,
    pub summary: String,
    last_query: Option<Instant>,
    prev: Option<Instant>,
    at: Option<Instant>,
    frames: Vec<f64>,
    pub line: String,

    pub rejected: u64,
}
impl Timing {
    pub fn tick(&mut self, on: bool, record: bool, paused: bool, slots: &std::collections::BTreeMap<VrWindowId, super::Slot>) -> bool {
        xr::ENABLED.store(on, Relaxed);
        if !on {
            self.prev = None;
            self.frames.clear();
            self.at = None;
            return false;
        }
        let now = Instant::now();
        if let Some(prev) = self.prev.replace(now) {
            self.frames.push(now.duration_since(prev).as_secs_f64() * 1000.)
        }
        if self.at.is_none() {
            self.cpu = Cpu::read(slots);
            self.rejected = xr::REJECTED.load(Relaxed);
            counters();
        }
        let elapsed = now.duration_since(*self.at.get_or_insert(now)).as_secs_f64();
        if elapsed < 1. || self.frames.is_empty() {
            return false;
        }
        self.frames.sort_by(f64::total_cmp);
        let n = self.frames.len();
        let flags = aurora_render::XR_PACING.load(Relaxed);
        self.line = format!(
            "{} viewer_hz={:.1} mean/p95/p99/max_ms={:.2}/{:.2}/{:.2}/{:.2} over25={} session={} sync={} active_mask={} viewer_fg={} covered={} cap={} portals={} mask_triangles={} mask_encode_us={}",
            stamp(),
            n as f64 / elapsed,
            self.frames.iter().sum::<f64>() / n as f64,
            self.frames[n * 95 / 100],
            self.frames[n * 99 / 100],
            self.frames[n - 1],
            self.frames.iter().filter(|&&v| v > 25.).count(),
            aurora_render::XR_SESSION.load(Relaxed),
            aurora_render::XR_SYNC.load(Relaxed),
            aurora_render::XR_ACTIVE.load(Relaxed),
            flags & 1,
            flags >> 1 & 1,
            flags >> 2,
            aurora_render::vr_portal::COUNT.load(Relaxed),
            aurora_render::vr_portal::TRIANGLES.load(Relaxed),
            aurora_render::vr_portal::ENCODE_US.load(Relaxed)
        );
        let cpu = Cpu::read(slots);
        let usage = cpu.usage(&self.cpu, elapsed);
        if record {
            cpu.append_workers(&self.cpu, elapsed, slots, &mut self.line);
            if let Some(memory) = crate::sys_probe::process_memory() {
                self.line += &format!(" resident_mib={} private_mib={}", memory.working_set >> 20, memory.private >> 20);
            }
        }
        self.cpu = cpu;
        if self.last_query.is_none_or(|v| v.elapsed().as_secs() >= 3) {
            self.last_query = Some(now);
            query_gpu();
        }
        let gpu = GPU
            .get()
            .and_then(|g| g.try_lock().ok())
            .and_then(|g| g.clone())
            .filter(|(t, _)| t.elapsed().as_secs() < 9)
            .map_or_else(|| "GPU/VRAM n/a".into(), |v| v.1);
        let (frames, work, gtime, count, gaps) = counters();
        let rejected = xr::REJECTED.load(Relaxed);
        let failed = rejected.saturating_sub(self.rejected);
        self.rejected = rejected;
        let gpu_ms = if count == 0 {
            "n/a".into()
        } else {
            format!("{:.1}ms", gtime as f64 / 1000. / count as f64)
        };
        let period = xr::PREDICTED_US.load(Relaxed);
        let hz = if period > 0 { 1e6 / period as f64 } else { 0. };
        self.summary = format!(
            "XR {:.1}/{hz:.0} Hz   CPU {:.1}ms   GPU {gpu_ms}   rejected {failed}\n{usage}\n{gpu}   >25ms {}   max {:.0}ms",
            frames.saturating_sub(failed) as f64 / elapsed,
            work as f64 / 1000. / frames.max(1) as f64,
            self.frames.iter().filter(|&&v| v > 25.).count(),
            self.frames[n - 1]
        );
        let req = xr::REQUESTS.load(Relaxed);
        let submitted = xr::SUBMITTED.load(Relaxed);
        self.line += &format!(
            " {} xr_gap_ms={gaps:?} panels={submitted}/{req} suspended={} budget={} rejected={} tracked={} eye={} black={} paused={paused}",
            self.summary.replace('\n', " "),
            req.saturating_sub(submitted),
            xr::LIMIT.load(Relaxed),
            xr::REJECTED.load(Relaxed),
            xr::TRACKED.load(Relaxed),
            xr::EYE.load(Relaxed),
            xr::CLEAR.load(Relaxed)
        );
        let render = 1000. * frames.max(1) as f64;
        let main = 1000. * xr::SAMPLES.swap(0, Relaxed).max(1) as f64;
        let ms = |value: &std::sync::atomic::AtomicU64, divisor: f64| value.swap(0, Relaxed) as f64 / divisor;
        self.line += &format!(
            " wait_frame_ms={:.3} eye_acquire_ms={:.3} quad_cpu_ms={:.3} end_frame_ms={:.3} main_prepare_ms={:.3} pose_ms={:.3} ui_ms={:.3}",
            ms(&xr::WAIT_FRAME_US, render),
            ms(&xr::WAIT_EYE_US, render),
            ms(&xr::PANELS_US, render),
            ms(&xr::END_FRAME_US, render),
            ms(&xr::MAIN_US, main),
            ms(&xr::POSES_US, main),
            ms(&xr::UI_US, main)
        );
        let eyes = xr::SHADE_FRAMES.swap(0, Relaxed) * 2;
        let shaded = xr::SHADE_EYES.swap(0, Relaxed);
        let wait = ms(&xr::RENDER_WAIT_US, main);
        let palettes = xr::PALETTE_BYTES.swap(0, Relaxed);
        let records = xr::RECORD_BYTES.swap(0, Relaxed);
        if record {
            use std::fmt::Write;
            let tier = ["custom", "saved", "potato", "low", "medium", "high", "deluxe"]
                .get(xr::QUALITY.load(Relaxed) as usize)
                .unwrap_or(&"unknown");
            let config = xr::EFFECTS.load(Relaxed);
            let _ = write!(
                self.line,
                " quality={tier} shade_eyes={shaded}/{eyes} wait_render_ms={wait:.3} palette_bytes={palettes} record_bytes={records} auto_scale={} dlss_config={} fsr_quality={}",
                config & 1,
                config >> 1 & 1,
                config >> 2
            );
            for (name, value) in [
                ("prep_ms", ms(&xr::PREP_US, main)),
                ("owner_ms", ms(&xr::OWNER_US, main)),
                ("support_ms", ms(&xr::SUPPORT_US, main)),
                ("eval_ms", ms(&xr::EVAL_US, main)),
                ("bind_ms", ms(&xr::BIND_US, main)),
                ("sync_ms", ms(&xr::SCENE_PHASE_US, main)),
                ("list_ms", ms(&xr::LIST_US, main)),
                ("stream_ms", ms(&xr::STREAM_US, main)),
                ("light_ms", ms(&xr::LIGHT_US, main)),
                ("panels_prep_ms", ms(&xr::PANELS_PREP_US, main)),
                ("mirror_ms", ms(&xr::MIRROR_US, render)),
                ("stereo_ms", ms(&xr::STEREO_US, render)),
            ] {
                let _ = write!(self.line, " {name}={value:.3}");
            }
            for (name, value) in [
                ("visible", &xr::VISIBLE),
                ("hidden", &xr::HIDDEN),
                ("posed", &xr::POSED),
                ("rebuilt", &xr::REBUILT),
                ("anchored", &xr::ANCHORED),
                ("objects", &xr::OBJECTS),
                ("movers", &xr::MOVERS),
                ("updated", &xr::UPDATED),
                ("flex", &xr::FLEX),
                ("cull_us", &xr::CULL_US),
                ("sync_us", &xr::SYNC_US),
                ("backlog", &xr::BACKLOG),
                ("draw", &xr::DRAW),
                ("shadow", &xr::SHADOW),
                ("preset", &xr::PRESET),
                ("aa_config", &xr::CONFIG_AA),
                ("scale_config", &xr::SCALE),
                ("eye_width", &xr::EYE_WIDTH),
                ("eye_height", &xr::EYE_HEIGHT),
                ("eye_samples", &xr::EYE_SAMPLES),
                ("mirror", &xr::MIRRORED),
                ("width", &xr::WIDTH),
                ("height", &xr::HEIGHT),
                ("casters", &xr::CASTERS),
                ("particles", &xr::PARTICLES),
            ] {
                let _ = write!(self.line, " {name}={}", value.load(Relaxed));
            }
            log_line(self.line.clone());
        } else {
            for counter in [
                &xr::PREP_US,
                &xr::OWNER_US,
                &xr::SUPPORT_US,
                &xr::EVAL_US,
                &xr::BIND_US,
                &xr::SCENE_PHASE_US,
                &xr::LIST_US,
                &xr::STREAM_US,
                &xr::LIGHT_US,
                &xr::PANELS_PREP_US,
                &xr::MIRROR_US,
                &xr::STEREO_US,
            ] {
                counter.store(0, Relaxed);
            }
        }
        self.frames.clear();
        self.at = Some(now);
        true
    }
}
fn counters() -> (u64, u64, u64, u64, [u64; 5]) {
    (
        xr::FRAMES.swap(0, Relaxed),
        xr::WORK_US.swap(0, Relaxed),
        xr::GPU_US.swap(0, Relaxed),
        xr::GPU_N.swap(0, Relaxed),
        xr::RENDER_GAPS.read(),
    )
}
type Reading = std::sync::Mutex<Option<(Instant, String)>>;
static GPU: OnceLock<Reading> = OnceLock::new();
fn query_gpu() {
    use std::os::windows::process::CommandExt;
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Relaxed) {
        return;
    }
    if std::thread::Builder::new()
        .name("xr-gpu-counter".into())
        .spawn(|| {
            let value = (|| {
                let path = std::path::PathBuf::from(std::env::var_os("SystemRoot")?).join("System32/nvidia-smi.exe");
                let sample = aurora_child::output(
                    std::process::Command::new(path)
                        .stdin(std::process::Stdio::null())
                        .stdout(std::process::Stdio::piped())
                        .stderr(std::process::Stdio::piped())
                        .creation_flags(0x08000000)
                        .args([
                            "--query-gpu=utilization.gpu,memory.used,memory.total",
                            "--format=csv,noheader,nounits",
                        ]),
                )
                .ok()?;
                let line = std::str::from_utf8(&sample.stdout).ok()?.lines().next()?;
                let mut fields = line.split(',').map(|v| v.trim().parse::<u32>().ok());
                Some((
                    Instant::now(),
                    format!("GPU {}%  VRAM {}/{} MiB", fields.next()??, fields.next()??, fields.next()??),
                ))
            })();
            if let Ok(mut g) = GPU.get_or_init(Default::default).lock() {
                *g = value;
            }
            BUSY.store(false, Relaxed);
        })
        .is_err()
    {
        BUSY.store(false, Relaxed);
    }
}
// Register existing Rayon workers asynchronously, once per process. No new
// pool, no barrier on the main thread and no persistent thread identifiers.
fn frame_workers() -> &'static [AtomicU32] {
    static WORKERS: OnceLock<Vec<AtomicU32>> = OnceLock::new();
    static START: std::sync::Once = std::sync::Once::new();
    let ids = WORKERS.get_or_init(|| (0..rayon::current_num_threads()).map(|_| AtomicU32::new(0)).collect());
    START.call_once(|| {
        rayon::spawn_broadcast(move |context| {
            if let Some(slot) = ids.get(context.index()) {
                // SAFETY: the pseudo handle is not retained.
                slot.store(unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() }, Relaxed);
            }
        })
    });
    ids
}

#[derive(Default)]
struct Cpu {
    idle: u64,
    total: u64,
    process: u64,
    threads: std::collections::BTreeMap<u32, u64>,
    helpers: std::collections::BTreeMap<u32, u64>,
}
impl Cpu {
    fn read(slots: &std::collections::BTreeMap<VrWindowId, super::Slot>) -> Self {
        use windows_sys::Win32::{
            Foundation::{CloseHandle, FILETIME},
            System::Threading::*,
        };
        let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
        let (mut i, mut k, mut u, mut e) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
        let mut out = Self::default();
        // SAFETY: all time outputs are live, distinct stack slots. Only handles
        // obtained by OpenThread are owned and closed here.
        unsafe {
            if GetSystemTimes(&mut i, &mut k, &mut u) != 0 {
                out.total = ticks(k) + ticks(u);
                out.idle = ticks(i);
            }
            if GetProcessTimes(GetCurrentProcess(), &mut i, &mut e, &mut k, &mut u) != 0 {
                out.process = ticks(k) + ticks(u);
            }
            let capture = slots.values().filter_map(|s| Some(s.worker.as_ref()?.tid.load(Relaxed)));
            let helpers = frame_workers().iter().map(|v| (v.load(Relaxed), true));
            for (id, helper) in std::iter::once(xr::THREAD.load(Relaxed))
                .chain(capture)
                .map(|id| (id, false))
                .chain(helpers)
            {
                if id == 0 {
                    continue;
                }
                let h = OpenThread(THREAD_QUERY_LIMITED_INFORMATION, 0, id);
                if !h.is_null() {
                    if GetThreadTimes(h, &mut i, &mut e, &mut k, &mut u) != 0 {
                        let target = if helper { &mut out.helpers } else { &mut out.threads };
                        target.insert(id, ticks(k) + ticks(u));
                    }
                    CloseHandle(h);
                }
            }
        }
        out
    }
    fn append_workers(&self, last: &Self, dt: f64, slots: &std::collections::BTreeMap<VrWindowId, super::Slot>, line: &mut String) {
        use std::fmt::Write;
        let percent = |now: Option<&u64>, before: Option<&u64>| match (now, before) {
            (Some(a), Some(b)) => a.saturating_sub(*b) as f64 / (dt * 1e5),
            _ => -1.,
        };
        line.push_str(" rayon_core_pct=");
        for (index, thread) in frame_workers().iter().enumerate() {
            let key = thread.load(Relaxed);
            let value = percent(self.helpers.get(&key), last.helpers.get(&key));
            let _ = write!(line, "{}{value:.1}", if index == 0 { "" } else { "," });
        }
        for (panel, slot) in slots {
            if let Some(worker) = &slot.worker {
                let key = worker.tid.load(Relaxed);
                let value = percent(self.threads.get(&key), last.threads.get(&key));
                let _ = write!(line, " cap_{}_core_pct={value:.1}", panel.0);
            }
        }
    }
    fn usage(&self, last: &Self, dt: f64) -> String {
        let total = self.total.saturating_sub(last.total).max(1) as f64;
        let mut render = 0.;
        let mut capture = 0.;
        for (id, t) in &self.threads {
            let delta = t.saturating_sub(*last.threads.get(id).unwrap_or(t)) as f64;
            if *id == xr::THREAD.load(Relaxed) {
                render = delta / 1e5 / dt;
            } else {
                capture += delta * 100. / total;
            }
        }
        format!(
            "Render {render:.0}% core   System {:.0}%   XR {:.1}%   Capture {capture:.2}%",
            100. - self.idle.saturating_sub(last.idle) as f64 * 100. / total,
            self.process.saturating_sub(last.process) as f64 * 100. / total
        )
    }
}
pub(super) fn layers(data: String) {
    log_line(format!("{} {data}", stamp()));
}
fn stamp() -> u128 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis()
}
#[derive(Default)]
pub(super) struct Meter {
    pub summary: String,
    waits: xr::Histogram,
    pub line: String,
    pub first: Option<Instant>,
    pub last: Option<Instant>,
    at: Option<Instant>,
    init_ms: f64,
    last_ms: u128,
    rx: u64,
    before: u64,
    shown: u64,
    skips: u64,
    overwrites: u64,
    gaps: f64,
    age: Vec<f64>,
    work: f64,
    sync: f64,
    transfer: f64,
    samples: u64,
}
impl Meter {
    pub fn record(&mut self, f: &win::Frame, now: Instant) {
        if let Some(prev) = self.last {
            self.gaps = self.gaps.max(f.produced.saturating_duration_since(prev).as_secs_f64() * 1000.);
        } else if let Some(first) = self.first {
            self.init_ms = now.saturating_duration_since(first).as_secs_f64() * 1000.
        }
        self.last = Some(f.produced);
        self.last_ms = stamp().saturating_sub(f.produced.elapsed().as_millis());
        self.rx = f.received;
        self.skips = f.skipped;
        self.overwrites = f.overwritten;
        self.work += f.processed.duration_since(f.acquired).as_secs_f64() * 1000.;
        self.sync += f.sync_ms;
        self.waits.record((f.sync_ms * 1000.) as u64);
        self.transfer += f.transfer_ms;
        self.samples += 1;
        if self.age.len() < 1024 {
            self.age.push(now.duration_since(f.produced).as_secs_f64() * 1000.)
        }
    }
}
impl super::Slot {
    pub(super) fn report(&mut self, id: VrWindowId, box_: &VrPanelMailbox, owner: bool, record: bool) {
        let m = &mut self.meter;
        let now = Instant::now();
        if m.at.is_none() {
            m.before = m.rx;
            m.shown = box_.capture_stats.displayed.load(Relaxed);
            m.waits.read();
            box_.capture_stats.gaps.read();
            box_.capture_stats.age.read();
            if let Some(w) = &self.worker {
                w.arrival.read();
            }
            m.samples = 0;
            m.sync = 0.;
            m.work = 0.;
            m.transfer = 0.;
            m.age.clear();
        }
        let elapsed = now.duration_since(*m.at.get_or_insert(now)).as_secs_f64();
        if elapsed < 1. {
            return;
        }
        let p = aurora_render::XR_PACING.load(Relaxed);
        let n = m.samples.max(1) as f64;
        let display = box_.capture_stats.displayed.load(Relaxed);
        m.age.sort_by(f64::total_cmp);
        let percentile = |q: usize| m.age.get(m.age.len() * q / 100).copied().unwrap_or(0.);
        let age = m.last.or(m.first).map_or(0., |v| v.elapsed().as_secs_f64() * 1000.);
        let paused = if m.last.is_none() {
            "starting"
        } else if age < 1200. {
            "recent"
        } else if self.settings.motion {
            "expected-motion-stale"
        } else {
            "idle-or-static"
        };
        let backend = if self.settings.duplication { "DXGI" } else { "WGC" };
        let mode = if self.staged {
            "CPU-staged"
        } else if self.gpu_size.is_some() {
            "Vulkan"
        } else if self.texture.is_some() {
            "CPU"
        } else {
            "pending"
        };
        let size = self
            .gpu_size
            .or_else(|| self.texture.as_ref().map(|t| t.size()))
            .unwrap_or_default();
        let depth = self.worker.as_ref().map_or(0, |w| w.depth());
        m.line = format!(
            "{} panel={} {backend}/{mode} {}x{} {}Hz rx={:.1} submitted={:.1} age_ms={age:.1} {paused} last={} init_ms={:.1} work_ms={:.2} sync_copy_ms={:.2} transfer_ms={:.2} panel_submit_ms={:.2} age_p95/99/max_ms={:.1}/{:.1}/{:.1} max_gap_ms={:.1} drop={} overwrite={} superseded={} depth={depth}/1 owner={owner} foreground={} integrity_ok={:?} session={} sync={} active_mask={} viewer_fg={} covered={} cap={} portals={} mask_triangles={} mask_encode_us={}",
            stamp(),
            id.0,
            size[0],
            size[1],
            self.settings.hz,
            m.rx.saturating_sub(m.before) as f64 / elapsed,
            display.saturating_sub(m.shown) as f64 / elapsed,
            m.last_ms,
            m.init_ms,
            m.work / n,
            m.sync / n,
            m.transfer / n,
            box_.capture_stats.submit_us.load(Relaxed) as f64 / 1000.,
            percentile(95),
            percentile(99),
            m.age.last().copied().unwrap_or(0.),
            m.gaps,
            m.skips,
            m.overwrites,
            box_.capture_stats.replaced.load(Relaxed),
            self.recipient.hwnd != 0 && self.recipient.foreground(),
            self.recipient.compatible(),
            aurora_render::XR_SESSION.load(Relaxed),
            aurora_render::XR_SYNC.load(Relaxed),
            aurora_render::XR_ACTIVE.load(Relaxed),
            p & 1,
            p >> 1 & 1,
            p >> 2,
            aurora_render::vr_portal::COUNT.load(Relaxed),
            aurora_render::vr_portal::TRIANGLES.load(Relaxed),
            aurora_render::vr_portal::ENCODE_US.load(Relaxed)
        );
        let stats = &box_.capture_stats;
        if self.staged {
            m.line += &format!(" upload_gpu_us={:?}", stats.upload_gpu.read());
        }
        let repeated = stats.repeat.load(Relaxed);
        let kind = if self.target.monitor.is_none() {
            "app"
        } else if self.settings.crop == [0; 4] {
            "monitor"
        } else {
            "region"
        };
        let arrival = self.worker.as_ref().map_or([0; 5], |w| w.arrival.read());
        let drops = m.skips + m.overwrites + stats.replaced.load(Relaxed);
        m.summary = format!(
            "{mode} {:.1} FPS · {age:.0}ms · drop {drops} · repeat {repeated}",
            display.saturating_sub(m.shown) as f64 / elapsed
        );
        m.line += &format!(
            " kind={kind} panel_px={} repeat={repeated} fallback={} worker_ms={arrival:?} sync_ms={:?} present_ms={:?} present_age_ms={:?}",
            self.settings.width,
            self.fallback,
            m.waits.read(),
            stats.gaps.read(),
            stats.age.read()
        );
        if record {
            log_line(m.line.clone());
        }
        m.at = Some(now);
        m.before = m.rx;
        m.shown = display;
        m.age.clear();
        m.work = 0.;
        m.sync = 0.;
        m.transfer = 0.;
        m.samples = 0;
    }
}
