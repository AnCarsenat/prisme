# tools/ — host-side tooling

Emulator harness (CI smoke boots, ADR-0007), FIT image builder, and flashing/recovery helpers
(SDP, known-good restore). Flashing/recovery are **critical path** and are **never run by
automation** — human-only (AGENTS.md, SECURITY.md).

## Builds kept in `~/.cache/prisme`

Third-party code is downloaded from a pinned version, checked (SHA-256 or git commit) and built
in `~/.cache/prisme`; nothing is installed on the system.

- `giac/build-host.sh`, `giac/build-arm.sh`: Giac, the CAS (with GMP and MPFR for ARM; the ARM
  script also fetches the Bootlin ARMv7 musl toolchain). `giac/arm-env.sh` runs cargo with it.
- `micropython/build.sh [--arm]`: MicroPython v1.29.0 (MIT), the calculator's Python (ADR-0015),
  from github.com/micropython/micropython. The unix port for this computer
  (`micropython/ports/unix/build-standard/micropython`), or with `--arm` static for the calculator
  (`build-arm/micropython`, needs the toolchain from `giac/build-arm.sh`). Takes under a minute.
  `LOGS=dir` puts the build logs elsewhere.
- `micropython/test.sh [--arm] [cargo test args]`: the Python tests (`prisme-python`, the Python and
  Program apps, the launcher) on MicroPython instead of `python3`; `--arm` runs the calculator's
  build under `qemu-arm`. The gauntlet does not run it (yet): it tests with `python3`.
