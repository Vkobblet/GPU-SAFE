# Next steps

1. Connect the public `Vkobblet/SafeGPU-Desk` repository with write access. Verify the remote's default branch before pushing the local commits. Preserve any history that already exists.
2. Run GitHub Actions on Linux and Windows. Confirm the Windows MSVC build runs under Windows 11 25H2 and the intended Windows 10 release. Run the Linux build on X11 and Wayland with NVIDIA's driver.
3. On an explicitly authorized local RTX 4070, compare NVML core temperature, power and fan values to NVIDIA tools. Confirm which VRAM and energy fields the card reports. Run a five-second test, then validate cancel and matching device selection. Exercise protection thresholds through mock telemetry. Record the observed stop latency with OS and driver versions.
4. Measure sustained idle CPU/RAM, native GUI allocations, and CUDA context cleanup across repeated authorized short tests. Compare batch sizes against thermal headroom and measure reported board energy.
5. Tag the verified commit `v0.1.0`, review the generated draft, verify hashes and publish the release when the remaining device checks are documented.
