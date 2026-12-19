# SafeGPU Desk

- Read DEVELOPMENT_STATE.md and NEXT_STEPS.md before changing release status.
- Run `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked` and `cargo audit`.
- Use mock telemetry and CUDA interfaces in automated tests. Run hardware tests only on an owner's explicitly authorized local GPU. Keep continuous monitoring and a stop path independent of UI rendering.
- Keep the GPU workload local, bounded and manually started. Keep revenue calculations offline and simulated. Changes to clocks, voltages, fan settings, power limits or OS protections are outside the application scope.
- Keep sources and binary evidence separate. Report the exact target and test conditions and distinguish cross-compilation, GUI smoke tests and physical GPU results.
- Preserve bilingual UI and documentation. Record release blockers and update the two handoff files before ending a session.
