use crate::{
    benchmark::{self, Report, Sample, Update},
    cuda::Cuda,
    monitor::{self, Adapter},
};
use std::collections::{HashSet, VecDeque};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::time::{Duration, Instant};

pub enum Command {
    Select(usize),
    Run { uuid: String, seconds: u64 },
    Refresh,
}

#[derive(Clone, Default)]
pub struct Status {
    pub adapters: Vec<Adapter>,
    pub selected: usize,
    pub sample: Option<Sample>,
    pub trace: VecDeque<(Sample, f64)>,
    pub error: Option<String>,
    pub seconds: f64,
    pub rate: f64,
    pub memory_required: bool,
}

pub struct Worker {
    pub status: Arc<Mutex<Status>>,
    pub cancel: Arc<AtomicBool>,
    pub commands: mpsc::SyncSender<Command>,
    pub reports: mpsc::Receiver<Report>,
}

impl Worker {
    pub fn spawn() -> Self {
        let status = Arc::new(Mutex::new(Status::default()));
        let cancel = Arc::new(AtomicBool::new(false));
        let (commands, inbox) = mpsc::sync_channel(4);
        let (reports, outbox) = mpsc::channel();

        let shared = Arc::clone(&status);
        let stopping = Arc::clone(&cancel);
        std::thread::spawn(move || {
            let mut observed_memory = HashSet::new();
            loop {
                match monitor::open().and_then(|nvml| {
                    let adapters = monitor::adapters(&nvml).map_err(|e| e.to_string())?;
                    if adapters.is_empty() {
                        return Err("NVML: no NVIDIA GPUs".to_owned());
                    }
                    Ok((nvml, adapters))
                }) {
                    Ok((nvml, adapters)) => {
                        *shared.lock().unwrap() = Status {
                            adapters: adapters.clone(),
                            ..Status::default()
                        };
                        if monitor_loop(
                            &nvml,
                            &adapters,
                            &shared,
                            &stopping,
                            &inbox,
                            &reports,
                            &mut observed_memory,
                        ) {
                            continue;
                        }
                        return;
                    }
                    Err(error) => {
                        *shared.lock().unwrap() = Status {
                            error: Some(error),
                            ..Status::default()
                        };
                    }
                }
                loop {
                    match inbox.recv() {
                        Ok(Command::Refresh) => break,
                        Err(_) => return,
                        _ => {}
                    }
                }
            }
        });
        Self {
            status,
            cancel,
            commands,
            reports: outbox,
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

fn monitor_loop(
    nvml: &nvml_wrapper::Nvml,
    adapters: &[Adapter],
    shared: &Mutex<Status>,
    cancel: &AtomicBool,
    commands: &mpsc::Receiver<Command>,
    reports: &mpsc::Sender<Report>,
    observed_memory: &mut HashSet<String>,
) -> bool {
    let mut selected = 0;
    loop {
        let adapter = &adapters[selected];
        let device = nvml.device_by_uuid(adapter.uuid.as_str());
        let read = || monitor::sample(device.as_ref().map_err(|e| e.to_string())?);
        match read() {
            Ok(sample) => {
                if sample.memory_c.is_some() && !observed_memory.contains(&adapter.uuid) {
                    observed_memory.insert(adapter.uuid.clone());
                }
                let mut status = shared.lock().unwrap();
                status.memory_required = observed_memory.contains(&adapter.uuid);
                status.error = None;
                record(&mut status, &sample);
            }
            Err(error) => {
                let mut status = shared.lock().unwrap();
                status.sample = None;
                status.error = Some(error);
            }
        }
        match commands.recv_timeout(benchmark::POLL_INTERVAL) {
            Ok(Command::Select(index)) if index < adapters.len() => {
                selected = index;
                let mut status = shared.lock().unwrap();
                status.selected = selected;
                status.trace.clear();
                status.sample = None;
                status.rate = 0.0;
                status.seconds = 0.0;
            }
            Ok(Command::Run { uuid, seconds }) => {
                {
                    let mut status = shared.lock().unwrap();
                    status.seconds = 0.0;
                    status.rate = 0.0;
                }
                let report = benchmark::run(
                    adapter.name.clone(),
                    Duration::from_secs(
                        seconds.clamp(benchmark::MIN_SECONDS, benchmark::MAX_SECONDS),
                    ),
                    cancel,
                    observed_memory.contains(&adapter.uuid),
                    read,
                    || {
                        if uuid != adapter.uuid {
                            return Err("Selected GPU changed".to_owned());
                        }
                        Ok(Box::new(Cuda::new(&adapter.pci, &adapter.uuid)?))
                    },
                    |event| {
                        let mut status = shared.lock().unwrap();
                        match event {
                            Update::Telemetry(sample) => {
                                if sample.memory_c.is_some()
                                    && !observed_memory.contains(&adapter.uuid)
                                {
                                    observed_memory.insert(adapter.uuid.clone());
                                }
                                status.memory_required = observed_memory.contains(&adapter.uuid);
                                record(&mut status, sample);
                            }
                            Update::Performance { seconds, rate } => {
                                status.seconds = seconds;
                                status.rate = rate;
                                if let Some(last) = status.trace.back_mut() {
                                    last.1 = rate;
                                }
                            }
                        }
                    },
                );
                shared.lock().unwrap().rate = 0.0;
                if reports.send(report).is_err() {
                    return false;
                }
            }
            Ok(Command::Refresh) => return true,
            Err(mpsc::RecvTimeoutError::Disconnected) => return false,
            _ => {}
        }
    }
}

fn record(status: &mut Status, sample: &Sample) {
    status.sample = Some(sample.clone());
    if status.trace.len() == 150 {
        status.trace.pop_front();
    }
    status.trace.push_back((sample.clone(), status.rate));
}

pub fn available(status: &Status) -> bool {
    status.error.is_none()
        && status.sample.as_ref().is_some_and(|sample| {
            benchmark::check_sample(sample, status.memory_required, Instant::now()).is_ok()
        })
}
