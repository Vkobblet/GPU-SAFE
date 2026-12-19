use safegpu_desk::benchmark::{self, Reason, Sample, Workload};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

fn nominal() -> Sample {
    Sample {
        started: Instant::now(),
        gpu_c: 45,
        memory_c: Some(50),
        power_mw: 50_000,
        utilization: 20,
        fan_percent: None,
        energy_mj: Some(10_000),
    }
}

struct Fake {
    launches: Rc<Cell<usize>>,
    cancel_on_launch: Option<Arc<AtomicBool>>,
    fault: bool,
    hang: bool,
}

impl Workload for Fake {
    fn launch(&mut self, _: u32) -> Result<(), String> {
        self.launches.set(self.launches.get() + 1);
        if let Some(cancel) = &self.cancel_on_launch {
            cancel.store(true, Ordering::Release);
        }
        Ok(())
    }

    fn collect(&mut self, _: u32) -> Result<Option<u32>, String> {
        if self.fault {
            return Err("CUDA_ERROR_LAUNCH_FAILED".to_owned());
        }
        Ok((!self.hang).then_some(64))
    }
}

fn fake(launches: &Rc<Cell<usize>>) -> Fake {
    Fake {
        launches: Rc::clone(launches),
        cancel_on_launch: None,
        fault: false,
        hang: false,
    }
}

#[test]
fn rejects_hot_stale_unpowered_and_missing_preflight_telemetry() {
    let now = Instant::now();
    for (sample, reason) in [
        (
            Sample {
                gpu_c: 75,
                ..nominal()
            },
            Reason::GpuHot,
        ),
        (
            Sample {
                memory_c: Some(85),
                ..nominal()
            },
            Reason::MemoryHot,
        ),
        (
            Sample {
                power_mw: 210_000,
                ..nominal()
            },
            Reason::PowerHigh,
        ),
        (
            Sample {
                power_mw: 0,
                ..nominal()
            },
            Reason::TelemetryLost,
        ),
        (
            Sample {
                memory_c: None,
                ..nominal()
            },
            Reason::TelemetryLost,
        ),
        (
            Sample {
                started: now - Duration::from_secs(2),
                ..nominal()
            },
            Reason::TelemetryLost,
        ),
    ] {
        let report = benchmark::run(
            "mock".into(),
            Duration::from_secs(1),
            &AtomicBool::new(false),
            true,
            || Ok(sample.clone()),
            || panic!("unsafe preflight initialized CUDA"),
            |_| {},
        );
        assert_eq!(report.reason, reason);
        assert_eq!(report.results, 0);
    }
}

#[test]
fn blocks_a_launch_when_sensor_disappears_during_initialization() {
    let reads = Cell::new(0);
    let launches = Rc::new(Cell::new(0));
    let report = benchmark::run(
        "mock".into(),
        Duration::from_secs(1),
        &AtomicBool::new(false),
        false,
        || {
            reads.set(reads.get() + 1);
            Ok(Sample {
                memory_c: (reads.get() == 1).then_some(50),
                ..nominal()
            })
        },
        || Ok(Box::new(fake(&launches))),
        |_| {},
    );
    assert_eq!(report.reason, Reason::TelemetryLost);
    assert_eq!(launches.get(), 0);
}

#[test]
fn stops_submission_after_active_fault_or_thermal_threshold() {
    type Fault = fn() -> Result<Sample, String>;
    for (fault, why) in [
        (
            (|| Err("NVML_ERROR_GPU_IS_LOST".to_owned())) as Fault,
            Reason::TelemetryLost,
        ),
        (
            (|| {
                Ok(Sample {
                    gpu_c: 75,
                    ..nominal()
                })
            }) as Fault,
            Reason::GpuHot,
        ),
        (
            (|| {
                Ok(Sample {
                    memory_c: None,
                    ..nominal()
                })
            }) as Fault,
            Reason::TelemetryLost,
        ),
    ] {
        let launches = Rc::new(Cell::new(0));
        let reads = Cell::new(0);
        let at_fault = Cell::new(0);
        let report = benchmark::run(
            "mock".into(),
            Duration::from_secs(1),
            &AtomicBool::new(false),
            false,
            || {
                reads.set(reads.get() + 1);
                if reads.get() <= 2 {
                    return Ok(nominal());
                }
                at_fault.set(launches.get());
                fault()
            },
            || Ok(Box::new(fake(&launches))),
            |_| {},
        );
        assert_eq!(report.reason, why);
        assert!(at_fault.get() > 0);
        assert_eq!(launches.get(), at_fault.get());
        assert_eq!(report.efficiency(), None);
    }
}

#[test]
fn cancel_driver_error_and_timeout_keep_only_one_batch_in_flight() {
    for reason in [Reason::Cancelled, Reason::DriverError, Reason::BatchTimeout] {
        let cancelled = Arc::new(AtomicBool::new(false));
        let launches = Rc::new(Cell::new(0));
        let report = benchmark::run(
            "mock".into(),
            Duration::from_secs(1),
            &cancelled,
            false,
            || Ok(nominal()),
            || {
                let mut fake = fake(&launches);
                fake.cancel_on_launch =
                    (reason == Reason::Cancelled).then(|| Arc::clone(&cancelled));
                fake.fault = reason == Reason::DriverError;
                fake.hang = reason == Reason::BatchTimeout;
                Ok(Box::new(fake))
            },
            |_| {},
        );
        assert_eq!(report.reason, reason);
        assert_eq!(report.results, 0);
        assert_eq!(launches.get(), 1);
    }
}

#[test]
fn completes_at_deadline_and_derives_efficiency_from_board_energy() {
    let launches = Rc::new(Cell::new(0));
    let reads = Cell::new(0);
    let report = benchmark::run(
        "mock".into(),
        Duration::from_millis(80),
        &AtomicBool::new(false),
        false,
        || {
            reads.set(reads.get() + 1);
            Ok(Sample {
                energy_mj: Some(reads.get() * 4_000),
                ..nominal()
            })
        },
        || Ok(Box::new(fake(&launches))),
        |_| {},
    );
    assert_eq!(report.reason, Reason::Completed);
    assert!(report.seconds >= 0.08 && report.seconds < 0.5);
    assert!(report.results > 0);
    assert_eq!(report.results, launches.get() as u64 * 64);
    assert_eq!(report.joules, Some(4.0));
    assert_eq!(report.efficiency(), Some(report.results as f64 / 4.0));
}

#[test]
fn only_an_explicitly_missing_optional_sensor_can_be_omitted() {
    let sample = Sample {
        memory_c: None,
        ..nominal()
    };
    assert!(benchmark::check_sample(&sample, false, Instant::now()).is_ok());
    assert_eq!(
        benchmark::check_sample(&sample, true, Instant::now()),
        Err(Reason::TelemetryLost)
    );
}

#[test]
fn stops_if_a_driver_call_returns_a_batch_after_timeout() {
    struct LateBatch;
    impl Workload for LateBatch {
        fn launch(&mut self, seed: u32) -> Result<(), String> {
            assert_eq!(seed, 0, "a second batch must not be sent");
            Ok(())
        }
        fn collect(&mut self, _: u32) -> Result<Option<u32>, String> {
            std::thread::sleep(Duration::from_millis(260));
            Ok(Some(64))
        }
    }

    let report = benchmark::run(
        "mock".into(),
        Duration::from_secs(1),
        &AtomicBool::new(false),
        false,
        || Ok(nominal()),
        || Ok(Box::new(LateBatch)),
        |_| {},
    );
    assert_eq!(report.reason, Reason::BatchTimeout);
    assert_eq!(report.results, 0);
}
