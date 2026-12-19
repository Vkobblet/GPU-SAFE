# Development state

## Baseline

The selected workspace contained no SafeGPU Desk checkout. GitHub returned 404 for the requested repo and both GitHub GraphQL and REST denied repository creation for the authorized integration. Development started in a new local Git repository with the requested GitHub origin configured. No commits or tags have been sent to GitHub. There is no published release.

## Implemented

- Rust core, native egui interface, Russian and English, dark and light themes.
- Read-only NVIDIA NVML telemetry and short CUDA tests with one in-flight batch, driver/identity checks, temperature and board-power limits, stale telemetry guards and manual stop.
- Local benchmark reports with optional board energy, atomic history writes, CSV export and a separate manually parameterized gross revenue simulation.
- Pinned GitHub Actions for Linux x86-64 and Windows x64, security audit, build artifacts and draft release workflow.
- Public upstream review with file and license boundaries in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Verification

- Rust 1.100.1 on Linux. Formatting and Clippy passed with warnings denied. Ten automated tests passed, including seven controller tests covering overheat, unavailable and stale telemetry, power limit, user cancellation, CUDA failures, timeout, and late driver responses.
- Valgrind 3.24.0 covered controller and storage/simulation integration tests. No invalid accesses or definite/indirect leaks were reported. It marked 64 bytes per test executable as possibly lost, attributed to the Rust test harness's thread-local channel context. This run did not cover the native GUI or NVIDIA driver.
- On Linux/X11 with Mesa software rendering, both themes and languages rendered, the Start button stayed disabled without NVML, and the simulator returned 3,000 RUB gross per month and 500 RUB for five simulated days at 50 MH/s, 2 RUB per MH/s per day and 100% uptime.

- No physical GPU was available in the cloud. The NVIDIA offline assembler compiled the bundled PTX for `sm_89` using CUDA toolchain 12.8.93. No CUDA kernel or cryptocurrency mining was run in the cloud.
- RustSec cargo-audit 0.23.0 scanned the locked 312-package graph with the advisory database at revision `5b2b7853b`. No findings were reported when treating warnings as errors.
- Linux x86-64 and Windows x64 optimized previews are available as local archives with dependency notices and SHA-256 checksums. The Linux build requires glibc symbols up to 2.35. Windows was cross-compiled with GNU MinGW-w64 and its PE32+ GUI headers and system DLL imports inspected. It was not executed under Windows.
- The standalone CPU comparison on the cloud computer with the package builds idle reported 5.39 million results/s with one worker and 10.11 million results/s with two workers (median of five). Both produced the same checksum. This comparison does not measure a GPU or the target i7-14700KF.
- The release workflow was checked locally with actionlint. GitHub Actions have not run for this project.
- Physical RTX 4070, native Windows 11 25H2, Windows 10 and Linux Wayland sessions still require validation. Driver hangs and in-flight work depend on OS recovery and hardware scheduling.

## Release status

0.1.0 is a development preview. GitHub publication requires the repository to exist and allow this integration to write to it. Hardware qualification requires results from the owner's actual RTX 4070 and OS configuration. The tag workflow creates a draft after builds, audit and checksums pass.
