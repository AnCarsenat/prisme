# Security, safety, and recovery

Prisme runs below the OS, writes NAND, and can brick a device. "Security" here means both the usual
software sense and **physical device safety**. Read this before touching `boot/`, `platform/`, or
`tools/`.

## Threat / risk model

What we protect against, in priority order:

1. **Bricking** — an unbootable calculator. The worst outcome. Mitigations:
   - HP OS region is never written in normal operations (ADR-0001). HP OS must boot after any
     Prisme update.
   - A **recovery / known-good slot** that normal updates never overwrite (ADR-0006).
   - **SDP** (serial download) is the ultimate backstop; recovery tooling in `tools/` can re-flash a
     known-good image. Documented and tested before any risky write (Roadmap Phase 4).
2. **Data loss** — losing the user's HP OS data. HP OS and its data region are read-only to Prisme.
3. **Corrupt/invalid payloads** — FIT hashes (and optional signatures) let the bootloader refuse a
   bad image instead of jumping into garbage.
4. **Supply-chain** — malicious dependency or build input. See below.

## The power chip (PMIC): what may be written

The G2's PMIC (NXP PF1550) sets the board's voltages; a wrong write can damage the calculator.
Pr1sme never writes it, with these exceptions only, each approved by the device owner and
pinned by `tools/g2/check` (`check_uboot_pmic` for U-Boot, `check_charger_patch` for Linux: the
exact registers, masks and values, one write helper, the chip's ID checked first, the conditions;
tests refuse mutated copies):

| Field | Value | Where | Approved |
|---|---|---|---|
| `LDO1_VOLT` (0x4c) bits 4..0, `LDO1_CTRL` (0x4d) bit 0 | 0x1f (3.3 V), enabled: the panel's supply | U-Boot board code, every start | 2026-12-31 |
| `VBUS_INLIM_CNFG` (0x94) bits 7..3 | 14: at most 500 mA drawn from USB (OTP: 1500 mA) | U-Boot board code, every start, behind the charge-voltage guard | 2027-01-01 |
| `CHG_CURR_CNFG` (0x8e) bits 4..0 | 8: 500 mA fast charge, 0.25 C for the 2000 mAh cell (OTP: 100 mA) | same | 2027-01-01 |
| `CHG_OPER` (0x89) bits 1..0 | 2, charger on (battery charged on USB), after the two above; only while `BATT_REG` (0x8f) charge voltage reads at most 4.20 V | same | 2027-01-01 |
| `VBUS_INLIM_CNFG` (0x94) bits 7..3 | 20 (1500 mA) on a wall charger or charging port (the USB PHY's BC1.2 detection), 14 (500 mA) otherwise and at suspend | Linux, `pr1sme-pf1550-charger`, only with the charger on and the charge voltage at most 4.20 V | 2027-01-01 ("fast charging") |
| `VBUS_LIN_DPM` (0x95) bits 2..0 | 7: input voltage regulation at 4.6 V (above the USB side's VBUS-valid comparator) | same | same |
| `CHG_CURR_CNFG` (0x8e) bits 4..0 | 18 (1000 mA, the chip's highest, 0.5 C) only once the battery thermistor reads between 15 and 45 °C, else 8 (500 mA) | same | same |
| `THM_REG_CNFG` (0x92) bits 1..0 | 2: JEITA temperature control, written before the 1000 mA | same | same |
| `CHG_TMR` (0x8a) bits 2..0 | 5: 10 h fast-charge safety timer, written before the 1000 mA | same | same |
| `BATT_REG` (0x8f) bits 5..0 (CHGCV) | 0x26 (4.10 V, "Charge to 90%") or 0x2b (4.20 V, HP's), never higher; only if it read one of these two at probe | same | 2027-01-01 ("Charge to 90%") |

Each is read-modify-write (other bits kept), written only if it reads otherwise, and read back.
Still forbidden: every other PMIC register and field (the other rails, a charge voltage above
4.20 V or other than 4.10/4.20 V, the end of charge, the JEITA thresholds, the die regulation, the interrupt registers, the OTP and
test registers), the fuses, any PMIC driver that writes at probe otherwise (mainline's PF1550
MFD, regulator and charger drivers), and userspace I2C.

## Non-goals (explicit)

- **No defeat of HP's signed firmware.** We boot alongside HP OS; we never patch or forge it.
- **No exam-lockdown evasion, no stealth "look like HP OS" mode.** (ADR-0009.) The running OS is
  always honestly identifiable.
- **No redistribution of HP firmware bytes.** Any HP-derived data stays on the user's own device.

## Keys and signing

- No secrets, keys, tokens, or credentials in the repo — ever. Enforced in CI (secret scan).
- Release FIT signing keys live outside the repo (hardware token or a secrets store), used only in
  the human-run release step. Public verification material may be committed.
- We do **not** burn the SoC root-of-trust or impose a closed boot on users; FIT signatures are
  opt-in integrity, not lockdown.

## Supply chain

- Pin dependencies (Cargo.lock committed; pinned kernel/U-Boot/Giac revisions).
- `cargo deny` in CI: license policy + known-advisory (RUSTSEC) gate.
- No network access during builds beyond fetching pinned, hashed sources.
- Reproducible builds are a goal; release artifacts ship with an SBOM.

## Safe-by-construction workflow

The single most dangerous action — **flashing real hardware** — is never performed by automation or
by an agent. It is a manual, logged, human-run step with a proven recovery path (ADR-0007,
Roadmap Phase 4). Everything else (build, emulate, test, merge) is reversible and hardware-free, so
it can move fast without endangering a device. See [`AGENTS.md`](../AGENTS.md).

## Reporting

Pre-public project. Security or bricking concerns: raise privately with the maintainer; do not file
a bricking repro against real hardware without a tested recovery path.
