# Project rules for Claude / coding agents

Read [`AGENTS.md`](AGENTS.md) — it is the binding workflow. This file is the short operational
summary agents must follow in this repo.

## Before you act
- This project boots below the OS and can **brick** a real HP Prime G2. Reversible work is fast;
  irreversible work is gated. Know which you're doing.
- Read [`docs/DECISIONS.md`](docs/DECISIONS.md) before proposing architecture changes — most big
  choices are already argued there. Cite the ADR you're changing.

## Always
- Work on a short-lived branch; one concern per PR; **Conventional Commits**; squash-merge.
- Make CI green: `cargo fmt`, `clippy -D warnings`, build host + `armv7-unknown-linux-gnueabihf`,
  tests, `cargo deny`, secret scan, emulator smoke test, size budget.
- Keep `main` green and emulator-bootable. If you red it, **revert first**, fix in a new PR.
- Add a test or an emulator assertion for behavior you change, or state why not.
- Everything is **emulator-first**. Do not assume hardware.

## Never (needs a human — stop and hand off)
- **Never flash a real device, enter SDP, or run on-hardware steps.** Not your action.
- Never write outside payload slots, or touch the HP OS / bootloader / recovery regions.
- Never auto-merge a PR touching a **critical path** (`boot/`, NAND layout, `tools/` flashing &
  recovery, `platform/` power/NAND, signing/release, `.github/workflows/`, `LICENSE`,
  `SECURITY.md`) — request human review (`CODEOWNERS`).
- Never commit secrets/keys. Never change the **boot contract** without a version bump + migration
  note. Never relax a CI gate without human sign-off.

## Auto-merge is allowed when
CI is fully green, the PR touches **no critical path**, the diff is scoped, and it's not a major
dependency bump. Then squash-merge and delete the branch — no human needed.

## Attribution
End commit messages with:
`Co-Authored-By: Claude Opus 4.8 <noreply@anthropic.com>`
