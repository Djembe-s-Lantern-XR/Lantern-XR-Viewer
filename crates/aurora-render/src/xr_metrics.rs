//! Process-local telemetry. The render thread only updates counters.
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
pub static ENABLED: AtomicBool = AtomicBool::new(false);
pub static FRAMES: AtomicU64 = AtomicU64::new(0);
pub static WORK_US: AtomicU64 = AtomicU64::new(0);
pub static GPU_US: AtomicU64 = AtomicU64::new(0);
pub static GPU_N: AtomicU64 = AtomicU64::new(0);
pub static THREAD: AtomicU32 = AtomicU32::new(0);
pub static EYE: AtomicU64 = AtomicU64::new(0);
pub static CLEAR: AtomicU64 = AtomicU64::new(0);
pub static LIMIT: AtomicU32 = AtomicU32::new(0);
pub static REQUESTS: AtomicU32 = AtomicU32::new(0);
pub static SUBMITTED: AtomicU32 = AtomicU32::new(0);
pub static REJECTED: AtomicU64 = AtomicU64::new(0);
pub static TRACKED: AtomicBool = AtomicBool::new(false);
pub static SESSION_EPOCH: AtomicU64 = AtomicU64::new(0);
pub static PREDICTED_US: AtomicU64 = AtomicU64::new(0);
pub static RENDER_GAPS: Histogram = Histogram::new();

pub fn now_us() -> u64 {
    static ZERO: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    ZERO.get_or_init(std::time::Instant::now).elapsed().as_micros() as u64 + 1
}

#[derive(Debug)]
pub struct Histogram {
    bins: [AtomicU32; 256],
    max: AtomicU64,
    previous: AtomicU64,
}
impl Default for Histogram {
    fn default() -> Self {
        Self::new()
    }
}
impl Histogram {
    const fn new() -> Self {
        Self {
            bins: [const { AtomicU32::new(0) }; 256],
            max: AtomicU64::new(0),
            previous: AtomicU64::new(0),
        }
    }
    pub fn record(&self, us: u64) {
        self.bins[(us / 1000).min(255) as usize].fetch_add(1, Relaxed);
        self.max.fetch_max(us, Relaxed);
    }
    pub fn mark(&self, now: u64) {
        let last = self.previous.swap(now, Relaxed);
        if last > 0 {
            self.record(now.saturating_sub(last));
        }
    }
    /// Rolling p50/p95/p99 whole millisecond bins, maximum in ms and count.
    pub fn read(&self) -> [u64; 5] {
        let counts = self.bins.each_ref().map(|n| u64::from(n.swap(0, Relaxed)));
        let n = counts.iter().sum::<u64>();
        let q = |percent| {
            let mut s = 0;
            counts
                .iter()
                .position(|c| {
                    s += c;
                    s * 100 >= n * percent
                })
                .unwrap_or(255) as u64
        };
        [q(50), q(95), q(99), self.max.swap(0, Relaxed) / 1000, n]
    }
}
// Monotonic counters sampled by the rehearsal reporter. Distinguish runtime
// pacing, swapchain access and composition from actual GPU eye timestamps.
pub static WAIT_FRAME_US: AtomicU64 = AtomicU64::new(0);
pub static WAIT_EYE_US: AtomicU64 = AtomicU64::new(0);
pub static PANELS_US: AtomicU64 = AtomicU64::new(0);
pub static END_FRAME_US: AtomicU64 = AtomicU64::new(0);
pub static MAIN_US: AtomicU64 = AtomicU64::new(0);
pub static POSES_US: AtomicU64 = AtomicU64::new(0);
pub static UI_US: AtomicU64 = AtomicU64::new(0);
pub static PREP_US: AtomicU64 = AtomicU64::new(0);
pub static OWNER_US: AtomicU64 = AtomicU64::new(0);
pub static SUPPORT_US: AtomicU64 = AtomicU64::new(0);
pub static EVAL_US: AtomicU64 = AtomicU64::new(0);
pub static BIND_US: AtomicU64 = AtomicU64::new(0);
pub static SCENE_PHASE_US: AtomicU64 = AtomicU64::new(0);
pub static LIST_US: AtomicU64 = AtomicU64::new(0);
pub static STREAM_US: AtomicU64 = AtomicU64::new(0);
pub static LIGHT_US: AtomicU64 = AtomicU64::new(0);
pub static PANELS_PREP_US: AtomicU64 = AtomicU64::new(0);
pub static MIRROR_US: AtomicU64 = AtomicU64::new(0);
pub static STEREO_US: AtomicU64 = AtomicU64::new(0);
pub static VISIBLE: AtomicU64 = AtomicU64::new(0);
pub static HIDDEN: AtomicU64 = AtomicU64::new(0);
pub static POSED: AtomicU64 = AtomicU64::new(0);
pub static REBUILT: AtomicU64 = AtomicU64::new(0);
pub static ANCHORED: AtomicU64 = AtomicU64::new(0);
pub static OBJECTS: AtomicU64 = AtomicU64::new(0);
pub static MOVERS: AtomicU64 = AtomicU64::new(0);
pub static UPDATED: AtomicU64 = AtomicU64::new(0);
pub static FLEX: AtomicU64 = AtomicU64::new(0);
pub static CULL_US: AtomicU64 = AtomicU64::new(0);
pub static SYNC_US: AtomicU64 = AtomicU64::new(0);
pub static BACKLOG: AtomicU64 = AtomicU64::new(0);
pub static DRAW: AtomicU64 = AtomicU64::new(0);
pub static SHADOW: AtomicU64 = AtomicU64::new(0);
pub static PRESET: AtomicU64 = AtomicU64::new(0);
pub static QUALITY: AtomicU64 = AtomicU64::new(0);
pub static CONFIG_AA: AtomicU64 = AtomicU64::new(0);
pub static SCALE: AtomicU64 = AtomicU64::new(0);
pub static EFFECTS: AtomicU64 = AtomicU64::new(0);
pub static EYE_WIDTH: AtomicU64 = AtomicU64::new(0);
pub static EYE_HEIGHT: AtomicU64 = AtomicU64::new(0);
pub static EYE_SAMPLES: AtomicU64 = AtomicU64::new(0);
pub static SHADE_EYES: AtomicU64 = AtomicU64::new(0);
pub static SHADE_FRAMES: AtomicU64 = AtomicU64::new(0);
pub static MIRRORED: AtomicU64 = AtomicU64::new(0);
pub static RENDER_WAIT_US: AtomicU64 = AtomicU64::new(0);
pub static PALETTE_BYTES: AtomicU64 = AtomicU64::new(0);
pub static RECORD_BYTES: AtomicU64 = AtomicU64::new(0);
pub static WIDTH: AtomicU64 = AtomicU64::new(0);
pub static HEIGHT: AtomicU64 = AtomicU64::new(0);
pub static CASTERS: AtomicU64 = AtomicU64::new(0);
pub static PARTICLES: AtomicU64 = AtomicU64::new(0);
pub fn mark() -> Option<std::time::Instant> {
    ENABLED.load(std::sync::atomic::Ordering::Relaxed).then(std::time::Instant::now)
}
pub fn lap(counter: &AtomicU64, start: Option<std::time::Instant>) {
    if let Some(t) = start {
        elapsed(counter, t);
    }
}
pub static SAMPLES: AtomicU64 = AtomicU64::new(0);

pub fn elapsed(counter: &AtomicU64, start: std::time::Instant) {
    if ENABLED.load(std::sync::atomic::Ordering::Relaxed) {
        counter.fetch_add(start.elapsed().as_micros() as u64, std::sync::atomic::Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn vr_bounded_gap_distribution_includes_long_stalls() {
        let h = super::Histogram::default();
        for _ in 0..99 {
            h.record(13900)
        }
        h.record(900100);
        assert_eq!(h.read(), [13, 13, 13, 900, 100]);
        assert_eq!(h.read(), [0; 5]);
    }
}
