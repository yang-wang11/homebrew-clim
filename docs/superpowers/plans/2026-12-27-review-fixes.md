# Review Fixes Implementation Plan

**Goal:** Fix the four confirmed review defects and add Homebrew installation support for clim itself, without adding a brew backend.
**Architecture:** Keep the existing modules. Use a durable manager-publication journal to reconcile the public link and environment state after interruption; preserve unexpected user replacements. Do not merely reverse the two writes.
**Tech stack:** Existing Rust 1.94 dependencies; macOS system executability check.
**Spec:** `docs/superpowers/specs/2026-12-27-clim-v1-design.md` and the four reproduced review findings.

## Constraints and review focus

- No new dependencies, publication, real-HOME installation or shell edits.
- Preserve user files, unknown links, old generations and strict state validation.
- Recovery must handle both old/new link states and remain repeatable after a second interruption.
- Preview must never repair state. Corrupt journals or changed inputs must fail closed.
- Keep legitimate root aliases and executable installations working.

## Tasks

- [x] Root: add `tests/storage.rs` rejecting `/` through aliases and accepting ordinary aliases; observe failure, then check the canonical root in `src/storage.rs`.
- [x] Rollback: test unrelated files/directories/links are ignored and a corrupt selected receipt still fails; observe failure, then filter candidates in `src/lifecycle.rs`.
- [x] Permissions: test an owner cannot execute mode `0641` despite another execute bit, including up-to-date/rollback paths; observe failure, then fix `src/backend.rs::executable_within`.
- [x] Managers: test interrupted publication, retries, unchanged preview, user replacements, corrupt state and integrity failures; observe failure, then implement validated recovery in `src/dependencies.rs` and wire real CLI mutations to it.
- [x] Homebrew: add `Formula/clim.rb` and bilingual local-tap instructions; verify Formula loading and equivalent isolated CLI checks. Actual Homebrew test/install remains unavailable and is not claimed.
- [x] Run focused tests after each fix; run `cargo fmt --check`, `cargo test --locked`, `cargo clippy --locked --all-targets -- -D warnings`, and `cargo build --release --locked`.
- [x] Request independent final review; resolve confirmed findings, update bilingual references and `docs/verification.md`, and report evidence and limitations.

Final review added regressions for a dangling selected receipt and alias-expanded oversized manager state. Both fixes passed re-review. Directory synchronization was checked statically and exercised by fixtures, not a hardware power-loss experiment. Final suite: 116 tests.

Execution is inline under the user's existing authorization. No commit or push is planned.
