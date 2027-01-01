# Agent & contributor workflow

How work gets done in Prisme. The goal: **move fast with minimal human intervention, while
guaranteeing stability and safety.** The resolution of that tension is structural, not a matter of
being careful — the one irreversible action (flashing hardware) is kept out of automation, so
everything else is allowed to move quickly because it is reversible (ADR-0007, `docs/SECURITY.md`).

This file is binding for human and AI contributors alike.

## Core principles

1. **Reversible work is fast; irreversible work is gated.** Build/emulate/test/merge are reversible
   and automatable. Flashing hardware, rotating keys, cutting a release, and changing the boot
   contract are not — those need a human.
2. **`main` is always green and always emulator-bootable.** A change that reddens `main` is reverted
   first and fixed second.
3. **Small, single-purpose changes.** One concern per branch/PR. Large changes land behind a feature
   flag or in a `wip/` module, dark until ready.
4. **Every change proves itself.** A test, an emulator assertion, or a written "why no test" note.
5. **The dangerous things are few and named.** See *Critical paths*. If a change touches one, a human
   reviews it. If it doesn't, automation may merge it.

## Branches & commits

- Trunk-based. Branch from `main`, short-lived: `feat/…`, `fix/…`, `docs/…`, `chore/…`, `wip/…`.
- **Conventional Commits** (`feat:`, `fix:`, `docs:`, `refactor:`, `test:`, `build:`, `ci:`,
  `chore:`). Scope encouraged: `feat(launcher): …`, `fix(boot): …`.
- Imperative subject ≤ 72 chars; body explains *why*. Reference decisions (`ADR-0006`) when relevant.
- One logical change per commit; rebase to tidy before merge; **squash-merge** PRs to `main`.
- Sign commits where possible. End agent commits with the configured co-author trailer.

## The gauntlet (required for every PR)

`tools/gauntlet.sh` is the gate. CI runs exactly this script (strict mode: a missing tool fails),
so **run it before pushing** — green locally means green in CI.

| Stage | Checks |
|---|---|
| `fmt` | `cargo fmt --check` |
| `clippy` | `clippy --all-targets -D warnings` |
| `test` | unit, integration and golden-image tests on the host |
| `arm` | the same tests built for the device (`armv7-unknown-linux-musleabihf`) and run under `qemu-arm` |
| `wasm` | the browser simulator (`tools/websim`) linted for `wasm32-unknown-unknown` |
| `deny` | `cargo deny`: RUSTSEC vulnerabilities, **unmaintained** and yanked crates, licence policy (GPL-3.0-compatible only), sources |
| `secrets` | private keys and common tokens |

### Major changes: `--emu`

`tools/gauntlet.sh --emu` adds the `emu` stage: the bare-metal probe boots on QEMU `mcimx6ul-evk`
(i.MX6UL, the G2's chip family) and must print its banner. It is **required for major changes**:

- anything under `boot/`, `platform/`, `payloads/baremetal/`, `tools/emu/`, or the toolchain
  (`rust-toolchain.toml`, `.cargo/`) — CI detects these and adds `--emu` itself;
- any PR labelled **`major`** — put the label on changes with wide reach (new crates, changes to
  the HAL or the boot contract, large refactors); CI re-runs when the label is added;
- every push to `main`.

Run `tools/gauntlet.sh --emu` locally before pushing such a change.

Planned: image size budget. `tools/gauntlet.sh fmt test` runs only some stages while iterating.

A stage may never be skipped, weakened or silenced (`#[allow]`, `ignore = [...]` in `deny.toml`)
to get a PR through without human review. Golden images change only with
`UPDATE_GOLDEN=1 cargo test`, and the new image is reviewed in the PR.

## Who merges — the automation rule

- **Auto-merge allowed** when: CI fully green, the PR touches **no critical path**, the diff is
  reasonably scoped, and it is not a dependency major-bump. The agent squash-merges and deletes the
  branch. No human needed.
- **Human review required** when the PR touches any **critical path** (below), bumps a major
  dependency, changes the public payload SDK/boot contract, or relaxes a CI gate.
- **Never auto-merge** anything that could render a device unbootable or that writes outside payload
  slots.

Branch protection enforces: green CI always; `CODEOWNERS` review on critical paths.

### Critical paths (human-reviewed, enforced by `CODEOWNERS`)
- `boot/` — U-Boot, SPL/falcon, **boot contract**, FIT definitions.
- `platform/dram/`, `platform/nand/`, `platform/power/` — brick and battery-drain risk. Anything
  that can write the HP OS, bootloader or recovery NAND regions.
- `tools/flash/`, `tools/recovery/` — SDP, known-good restore.
- The gauntlet (`tools/gauntlet.sh`), `deny.toml`, `.github/` — weakening a check is a
  security event.
- `LICENSE`, `NOTICE`, `docs/SECURITY.md`, `AGENTS.md`, `CLAUDE.md`, `CODEOWNERS`.

Everything else — launcher, apps, CAS glue above the FFI boundary, docs, emulator harness, most of
`payloads/linux-calc/` userspace — is fair game for autonomous build-test-merge.

## Stability rules

- **Revert-first**: a red `main` is reverted immediately; the fix comes as a fresh PR.
- WIP is **dark**: feature-flagged or isolated, never breaking a shipped path.
- No change to the **boot contract** without a version bump and a migration note; it breaks every
  payload, so it is the most conservative part of the tree.
- Recovery/known-good slots are sacred: no normal change may make them unreachable.

## Reusing third-party code

Check the license **before** importing anything (U-Boot forks, zephray's Linux work, Lefony, Giac
patches). It must be GPL-3.0-compatible. Record the source, revision and license in the importing
PR and in a `NOTICE` entry. Lefony's core is CC BY-NC-SA 4.0: **never** copy it (ADR-0001).

## Security rules

- No secrets in the repo, enforced in CI. Keys live in a token/secret store, used only in the
  human-run release step.
- Dependencies pinned (`Cargo.lock`, pinned kernel/U-Boot/Giac revisions); `cargo deny` gates
  advisories and licenses; builds don't fetch unpinned/unhashed sources.
- GPL-3.0 compliance (ADR-0008); no proprietary blobs; no HP firmware bytes committed.

## Pace

- Prefer many small PRs over few large ones; they review and merge faster and revert cleanly.
- Independent modules progress in parallel; integrate at least daily.
- Batch trivial mechanical changes (fmt, dep patch bumps that pass `cargo deny`) and let them
  auto-merge.
- Don't block a green, non-critical PR waiting for unrelated work.

## The only human-intervention points

By design, a human is needed **only** for:

1. Reviewing/merging a **critical-path** PR.
2. **Flashing real hardware** and running on-device validation.
3. **Signing/cutting a release** (keys).
4. Approving a **boot-contract version bump** or an SDK-breaking change.
5. Unwedging a red `main` that auto-revert couldn't resolve.

If a task needs none of these, it should flow from branch to merged `main` without waiting on a
person.
