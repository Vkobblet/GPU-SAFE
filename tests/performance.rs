use safegpu_desk::benchmark::reference;
use std::{hint::black_box, time::Instant};

#[test]
#[ignore = "manual CPU-only synthetic throughput comparison"]
fn compare_reference_throughput() {
    const ITEMS: u32 = 1 << 19;
    let available = std::thread::available_parallelism().unwrap().get().min(4);
    let measure = |workers: usize| {
        let started = Instant::now();
        let stride = ITEMS / workers as u32;
        let checksum = std::thread::scope(|scope| {
            let jobs: Vec<_> = (0..workers as u32)
                .map(|id| {
                    scope.spawn(move || {
                        let end = if id + 1 == workers as u32 {
                            ITEMS
                        } else {
                            (id + 1) * stride
                        };
                        (id * stride..end)
                            .map(|index| u64::from(reference(black_box(123), index)))
                            .sum::<u64>()
                    })
                })
                .collect();
            jobs.into_iter().map(|job| job.join().unwrap()).sum::<u64>()
        });
        (checksum, f64::from(ITEMS) / started.elapsed().as_secs_f64())
    };
    let (scalar, _) = measure(1);
    let verify_and_measure = |workers| {
        let mut rates = [0.0; 5];
        for rate in &mut rates {
            let (checksum, throughput) = measure(workers);
            assert_eq!(scalar, checksum);
            *rate = throughput;
        }
        rates.sort_by(f64::total_cmp);
        eprintln!(
            "{workers} CPU worker(s): {:.2} M results/s (median of 5)",
            rates[2] / 1e6
        );
    };
    verify_and_measure(1);
    verify_and_measure(available);
}
