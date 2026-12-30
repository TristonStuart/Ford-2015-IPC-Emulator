//! Host wall time is used only to delay a fast host. No guest event is skipped.
use std::time::{Duration, Instant};
#[derive(Clone)]
pub enum Pacing {
    Free,
    Paced {
        start: Instant,
        base: u64,
        rate: f64,
    },
}
impl Pacing {
    pub fn paced(rate: f64, base: u64) -> Result<Self, &'static str> {
        if !rate.is_finite() || rate <= 0.0 {
            return Err("speed must be positive and finite");
        }
        Ok(Self::Paced {
            start: Instant::now(),
            base,
            rate,
        })
    }
    pub(crate) fn wait(&self, cycles: u64) {
        if let Self::Paced { start, base, rate } = self {
            let elapsed = start.elapsed();
            let seconds = (cycles.saturating_sub(*base)) as f64
                / (ipc_core::CYCLES_PER_MS as f64 * 1000.)
                / rate;
            if let Ok(target) = Duration::try_from_secs_f64(seconds)
                && target > elapsed
            {
                std::thread::sleep(target - elapsed)
            }
        }
    }
}
