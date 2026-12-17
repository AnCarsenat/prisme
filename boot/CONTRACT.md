# Boot contract (v0 — DRAFT, not frozen)

The stable interface between the Prisme platform and any payload (ADR-0002, ADR-0006). Freezing
this is a Phase 0 deliverable; until frozen it may change freely, after which changes need a version
bump + migration note and human review (`CODEOWNERS`).

## Image format
A Prisme-bootable firmware is a **FIT image** (`.itb`) providing:
- `images/`: a `kernel` (or bare-metal) node — `load` + `entry` addresses declared; optional `fdt`
  (DTB) node; each with a `hash` node.
- `configurations/`: a default config selecting kernel (+fdt). Optional `signature` nodes.

## Machine state guaranteed at handoff
- CPU clocks configured; DRAM initialized and mapped (map: TBD on hardware).
- Display panel initialized to 320×240 16-bit; framebuffer base: TBD.
- Keyboard matrix and touch controller powered and reachable at documented addresses: TBD.
- Interrupts masked; MMU/cache state: TBD.
- Boot source and selected-slot info passed via: TBD (bootargs / shared struct).

## Payload obligations
- Do not assume anything not listed here.
- Do not write HP OS, bootloader, or recovery NAND regions.
- Honor the "off" contract (suspend-to-RAM) if claiming calculator behavior.

> Every "TBD" is an open question resolved during Phase 1 bring-up and hardware confirmation.
