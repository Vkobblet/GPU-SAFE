use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const POLL_INTERVAL: Duration = Duration::from_millis(200);
pub const GPU_LIMIT_C: u32 = 75;
pub const MEMORY_LIMIT_C: u32 = 85;
pub const POWER_LIMIT_MW: u32 = 210_000;
pub const MIN_SECONDS: u64 = 5;
pub const MAX_SECONDS: u64 = 30;
const MAX_SAMPLE_AGE: Duration = Duration::from_millis(500);
const MAX_BATCH_TIME: Duration = Duration::from_millis(250);
const BATCH_PAUSE: Duration = Duration::from_millis(3);

#[derive(Clone, Debug)]
pub struct Sample {
    // Stamp the start of the driver calls. A blocked query must not look fresh.
    pub started: Instant,
    pub gpu_c: u32,
    pub memory_c: Option<u32>,
    pub power_mw: u32,
    pub utilization: u32,
    pub fan_percent: Option<u32>,
    pub energy_mj: Option<u64>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum Reason {
    Completed,
    Cancelled,
    GpuHot,
    MemoryHot,
    PowerHigh,
    TelemetryLost,
    DriverError,
    BatchTimeout,
}

pub trait Workload {
    fn launch(&mut self, seed: u32) -> Result<(), String>;
    /// Returns the number of verified results when this batch completes.
    fn collect(&mut self, seed: u32) -> Result<Option<u32>, String>;
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Report {
    pub unix_seconds: u64,
    pub gpu: String,
    pub seconds: f64,
    pub results: u64,
    pub joules: Option<f64>,
    pub reason: Reason,
    pub detail: Option<String>,
}

impl Report {
    pub fn rate(&self) -> f64 {
        if self.seconds > 0.0 {
            self.results as f64 / self.seconds
        } else {
            0.0
        }
    }

    pub fn efficiency(&self) -> Option<f64> {
        self.joules
            .filter(|&j| j > 0.0)
            .map(|j| self.results as f64 / j)
    }
}

pub enum Update<'a> {
    Telemetry(&'a Sample),
    Performance { seconds: f64, rate: f64 },
}

pub fn check_sample(sample: &Sample, memory_required: bool, now: Instant) -> Result<(), Reason> {
    if now.saturating_duration_since(sample.started) >= MAX_SAMPLE_AGE
        || sample.gpu_c == 0
        || sample.power_mw == 0
        || sample.memory_c == Some(0)
        || (memory_required && sample.memory_c.is_none())
    {
        return Err(Reason::TelemetryLost);
    }
    if sample.gpu_c >= GPU_LIMIT_C {
        return Err(Reason::GpuHot);
    }
    if sample.memory_c.is_some_and(|c| c >= MEMORY_LIMIT_C) {
        return Err(Reason::MemoryHot);
    }
    if sample.power_mw >= POWER_LIMIT_MW {
        return Err(Reason::PowerHigh);
    }
    Ok(())
}

pub fn run(
    gpu: String,
    duration: Duration,
    cancelled: &AtomicBool,
    memory_required: bool,
    mut read_sample: impl FnMut() -> Result<Sample, String>,
    initialize: impl FnOnce() -> Result<Box<dyn Workload>, String>,
    mut publish: impl FnMut(Update<'_>),
) -> Report {
    let mut report = Report {
        unix_seconds: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs(),
        gpu,
        seconds: 0.0,
        results: 0,
        joules: None,
        reason: Reason::Completed,
        detail: None,
    };
    let mut read = || {
        let sample = read_sample().map_err(|detail| (Reason::TelemetryLost, Some(detail)))?;
        check_sample(&sample, memory_required, Instant::now()).map_err(|why| (why, None))?;
        Ok(sample)
    };
    let result = run_checked(
        duration,
        cancelled,
        &mut read,
        initialize,
        &mut report,
        &mut publish,
    );
    if let Err((reason, detail)) = result {
        report.reason = reason;
        report.detail = detail;
    }
    publish(Update::Performance {
        seconds: report.seconds,
        rate: report.rate(),
    });
    report
}

type Stop = (Reason, Option<String>);

fn run_checked(
    duration: Duration,
    cancelled: &AtomicBool,
    read: &mut impl FnMut() -> Result<Sample, Stop>,
    initialize: impl FnOnce() -> Result<Box<dyn Workload>, String>,
    report: &mut Report,
    publish: &mut impl FnMut(Update<'_>),
) -> Result<(), Stop> {
    let check_cancel = || {
        if cancelled.load(Ordering::Acquire) {
            Err((Reason::Cancelled, None))
        } else {
            Ok(())
        }
    };
    check_cancel()?;
    let preflight = read()?;
    publish(Update::Telemetry(&preflight));
    check_cancel()?;
    let driver_error = |detail| (Reason::DriverError, Some(detail));
    let mut workload = initialize().map_err(driver_error)?;
    check_cancel()?;
    let mut sample = read()?;
    let mut require_memory = preflight.memory_c.is_some() || sample.memory_c.is_some();
    publish(Update::Telemetry(&sample));
    check_sample(&sample, require_memory, Instant::now()).map_err(|why| (why, None))?;
    let first_energy = sample.energy_mj;
    let started = Instant::now();
    let deadline = started + duration.min(Duration::from_secs(MAX_SECONDS));
    let mut pending = None;
    let mut seed = 0u32;
    let mut next_batch = started;
    loop {
        let now = Instant::now();
        report.seconds = now.duration_since(started).as_secs_f64();
        check_cancel()?;
        if now >= deadline && pending.is_none() {
            break;
        }
        if pending.is_some_and(|sent| now.duration_since(sent) >= MAX_BATCH_TIME) {
            return Err((Reason::BatchTimeout, None));
        }
        if now.duration_since(sample.started) >= POLL_INTERVAL {
            check_sample(&sample, require_memory, now).map_err(|why| (why, None))?;
            sample = read()?;
            check_sample(&sample, require_memory, Instant::now()).map_err(|why| (why, None))?;
            require_memory |= sample.memory_c.is_some();
            publish(Update::Telemetry(&sample));
            publish(Update::Performance {
                seconds: report.seconds,
                rate: report.rate(),
            });
        }
        check_cancel()?;
        if let Some(sent) = pending {
            let collected = workload.collect(seed).map_err(driver_error)?;
            if sent.elapsed() >= MAX_BATCH_TIME {
                return Err((Reason::BatchTimeout, None));
            }
            if let Some(results) = collected {
                report.results += u64::from(results);
                pending = None;
                seed = seed.wrapping_add(1);
                next_batch = Instant::now() + BATCH_PAUSE;
            }
        } else {
            let now = Instant::now();
            if now >= next_batch && now < deadline {
                check_sample(&sample, require_memory, now).map_err(|why| (why, None))?;
                check_cancel()?;
                workload.launch(seed).map_err(driver_error)?;
                pending = Some(now);
            }
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    check_cancel()?;
    let end = read()?;
    publish(Update::Telemetry(&end));
    check_sample(&end, require_memory, Instant::now()).map_err(|why| (why, None))?;
    report.seconds = end.started.duration_since(started).as_secs_f64();
    report.joules = first_energy
        .zip(end.energy_mj)
        .and_then(|(first, last)| last.checked_sub(first))
        .filter(|&delta| delta > 0)
        .map(|delta| delta as f64 / 1000.0);
    Ok(())
}

/// Reference for one output of the synthetic integer workload.
pub fn reference(seed: u32, index: u32) -> u32 {
    let mut value = seed.wrapping_mul(0x9e37_79b9).wrapping_add(index);
    for _ in 0..64 {
        value = (value ^ (value >> 16)).wrapping_mul(0x7feb_352d);
        value = (value ^ (value >> 15)).wrapping_mul(0x846c_a68b);
        value ^= value >> 16;
    }
    value
}
