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

- No physical GPU was available in the cloud. The NVIDIA offline assembler compiled the bundled PTX for `sm_89` using CUDA toolchain 12.8.93. No CUDA kernel or cryptocurrency mining was run in the cloud.
- RustSec cargo-audit 0.23.0 scanned the locked 312-package graph with the advisory database at revision `5b2b7853b`. No findings were reported when treating warnings as errors.
- The release workflow was checked locally with actionlint. GitHub Actions have not run for this project.
- Physical RTX 4070, native Windows 11 25H2, Windows 10 and Linux Wayland sessions still require validation. Driver hangs and in-flight work depend on OS recovery and hardware scheduling.

## Release status

0.1.0 is a development preview. GitHub publication requires the repository to exist and allow this integration to write to it. Hardware qualification requires results from the owner's actual RTX 4070 and OS configuration. The tag workflow creates a draft after builds, audit and checksums pass.
