# payloads/baremetal/ — optional instant-on payload (later)

Reserved for a `no_std` Rust Cortex-A7 build with a bare-metal Giac port (ADR-0003 option B). Not an
initial target; exists so the platform's multiboot design stays honest.

## hello/ — boot probe

The smallest bare-metal image: stack, UART1, one line, exit. `tools/emu/boot-smoke.sh` boots it
on QEMU's `mcimx6ul-evk` (i.MX6UL, Cortex-A7) to prove the bare-metal toolchain and boot path
in CI. Emulator-only: the UART and semihosting exit are not how the G2 will report.
