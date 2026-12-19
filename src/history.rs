use crate::benchmark::Report;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

const MAX_DISPLAY: usize = 200;
const MAX_RECORD_BYTES: u64 = 65_536;

pub fn folder() -> Option<PathBuf> {
    Some(dirs::data_local_dir()?.join("SafeGPU Desk").join("history"))
}

pub fn save(path: &Path, report: &Report) -> io::Result<()> {
    std::fs::create_dir_all(path)?;
    let mut file = tempfile::Builder::new()
        .prefix("run-")
        .suffix(".json")
        .tempfile_in(path)?;
    serde_json::to_writer(&mut file, report)?;
    file.as_file().sync_all()?;
    // Generate the temp file separately so the history never sees a partial JSON record.
    let destination = path.join(format!(
        "{:020}-{}",
        report.unix_seconds,
        file.path()
            .file_name()
            .ok_or_else(|| io::Error::other("Missing file name"))?
            .to_string_lossy()
    ));
    file.persist_noclobber(destination)
        .map_err(|error| error.error)?;
    Ok(())
}

pub fn load(path: &Path) -> io::Result<(Vec<Report>, usize)> {
    let entries = match std::fs::read_dir(path) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok((Vec::new(), 0)),
        Err(error) => return Err(error),
    };
    let mut paths = Vec::new();
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "json")
            && entry.file_type()?.is_file()
            && entry.file_name().to_string_lossy().as_bytes().get(20..25) == Some(b"-run-")
        {
            paths.push(entry.path());
        }
    }
    paths.sort_unstable_by(|a, b| b.cmp(a));
    let mut reports = Vec::new();
    let mut invalid = 0;
    for path in paths {
        let data = std::fs::metadata(&path)
            .ok()
            .filter(|info| info.len() <= MAX_RECORD_BYTES)
            .and_then(|_| std::fs::read(&path).ok());
        if let Some(report) = data.and_then(|data| serde_json::from_slice::<Report>(&data).ok()) {
            reports.push(report);
            if reports.len() == MAX_DISPLAY {
                break;
            }
        } else {
            invalid += 1;
        }
    }
    Ok((reports, invalid))
}

pub fn export_csv(path: &Path, reports: &[Report]) -> io::Result<()> {
    let directory = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(directory)?;
    writeln!(
        file,
        "unix_seconds,gpu,seconds,results,results_per_second,joules,results_per_joule,status"
    )?;
    for report in reports {
        // Guard text against spreadsheet formula interpretation and escape quotes.
        let gpu = report.gpu.replace('"', "\"\"");
        let gpu = if gpu.trim_start().starts_with(['=', '+', '-', '@']) {
            format!("'{gpu}")
        } else {
            gpu
        };
        let energy = report
            .joules
            .map(|value| format!("{value:.3}"))
            .unwrap_or_default();
        let efficiency = report
            .efficiency()
            .map(|value| format!("{value:.2}"))
            .unwrap_or_default();
        writeln!(
            file,
            "{},\"{}\",{:.3},{},{:.2},{},{},{:?}",
            report.unix_seconds,
            gpu,
            report.seconds,
            report.results,
            report.rate(),
            energy,
            efficiency,
            report.reason
        )?;
    }
    file.as_file().sync_all()?;
    file.persist_noclobber(path).map_err(|error| error.error)?;
    Ok(())
}
