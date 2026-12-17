# tools/ — host-side tooling

Emulator harness (CI smoke boots, ADR-0007), FIT image builder, and flashing/recovery helpers
(SDP, known-good restore). Flashing/recovery are **critical path** and are **never run by
automation** — human-only (AGENTS.md, SECURITY.md).
