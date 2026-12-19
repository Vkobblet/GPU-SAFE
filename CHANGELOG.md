# Changelog

## 0.1.1 — desktop interface preview

- Separate monitor, CUDA test, history and simulator screens.
- Global stop control and live progress while an authorized test is running.
- Labeled 30-second graphs, explicit missing telemetry, and expandable driver errors.
- Filter run history by GPU or completion, with explicit CSV destination and feedback.
- Persist language and theme locally. New installations start in Russian with the dark theme.

## 0.1.0 — unpublished

- Added bilingual egui monitoring, theme switching and real-time NVML charts.
- Added a time-bounded synthetic CUDA workload with device identity validation, bounded submission and a CPU reference check.
- Added stop conditions for telemetry loss, power, core and memory temperatures, driver errors, timeout and user cancellation.
- Added local history, board-energy efficiency, CSV export and a separate revenue simulator.
- Added hardware-free integration tests and Windows/Linux CI and release packaging.
