use safegpu_desk::{
    benchmark::{Reason, Report},
    history, simulation,
};

#[test]
fn saves_history_recovers_bad_files_and_exports_without_overwriting() {
    let dir = tempfile::tempdir().unwrap();
    let report = Report {
        unix_seconds: 100,
        gpu: "=GPU \"4070\"".to_owned(),
        seconds: 5.0,
        results: 1000,
        joules: Some(40.0),
        reason: Reason::Completed,
        detail: None,
    };
    history::save(dir.path(), &report).unwrap();
    history::save(dir.path(), &report).unwrap();
    std::fs::write(
        dir.path().join("00000000000000000101-run-corrupt.json"),
        "bad",
    )
    .unwrap();
    let (reports, invalid) = history::load(dir.path()).unwrap();
    assert_eq!(invalid, 1);
    assert_eq!(reports.len(), 2);
    assert_eq!(reports[0].efficiency(), Some(25.0));
    let csv = dir.path().join("report.csv");
    history::export_csv(&csv, &reports).unwrap();
    let contents = std::fs::read_to_string(&csv).unwrap();
    assert!(contents.contains("\"'=GPU \"\"4070\"\"\""));
    assert_eq!(
        history::export_csv(&csv, &[]).unwrap_err().kind(),
        std::io::ErrorKind::AlreadyExists
    );
    assert_eq!(std::fs::read_to_string(&csv).unwrap(), contents);
}

#[test]
fn estimate_is_gross_local_and_validates_inputs() {
    let estimate = simulation::estimate(50.0, 2.0, 50.0, 5).unwrap();
    assert_eq!(estimate.monthly_rub, 1500.0);
    assert_eq!(estimate.target_mhs, Some(1000.0 / 30.0));
    assert_eq!(estimate.simulated_rub, 250.0);
    assert_eq!(
        simulation::estimate(50.0, 2.0, 0.0, 0).unwrap().target_mhs,
        None
    );
    assert!(simulation::estimate(f64::NAN, 2.0, 50.0, 5).is_none());
    assert!(simulation::estimate(50.0, -2.0, 50.0, 5).is_none());
    assert!(simulation::estimate(50.0, 2.0, 101.0, 5).is_none());
    assert!(simulation::estimate(50.0, 2.0, 50.0, 31).is_none());
}
