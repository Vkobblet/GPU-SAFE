pub const TARGET_RUB: f64 = 1000.0;

#[derive(Debug, PartialEq)]
pub struct Estimate {
    pub monthly_rub: f64,
    pub target_mhs: Option<f64>,
    pub simulated_rub: f64,
}

/// All inputs describe the same user-selected algorithm and a 30-day month.
pub fn estimate(
    mhs: f64,
    rub_per_mhs_day: f64,
    uptime_percent: f64,
    simulated_days: u8,
) -> Option<Estimate> {
    if !mhs.is_finite()
        || !(0.0..=1e9).contains(&mhs)
        || !rub_per_mhs_day.is_finite()
        || !(0.0..=1e9).contains(&rub_per_mhs_day)
        || !uptime_percent.is_finite()
        || !(0.0..=100.0).contains(&uptime_percent)
        || simulated_days > 30
    {
        return None;
    }
    let daily_per_mhs = rub_per_mhs_day * uptime_percent / 100.0;
    let monthly_per_mhs = daily_per_mhs * 30.0;
    Some(Estimate {
        monthly_rub: mhs * monthly_per_mhs,
        target_mhs: (monthly_per_mhs > 0.0)
            .then(|| TARGET_RUB / monthly_per_mhs)
            .filter(|target| target.is_finite()),
        simulated_rub: mhs * daily_per_mhs * f64::from(simulated_days),
    })
}
