# Runtime Policy and Install Listing Implementation Plan

**Goal:** Implement opt-in compatible runtime selection and read-only install status display.
**Architecture:** Preserve fixed runtime intent; capture bounded candidate identities in plans,
try isolated generations sequentially, and publish only a verified winning receipt.
**Tech Stack:** Existing Rust/serde/clap/anyhow APIs; no dependency additions.
**Spec:** `docs/superpowers/specs/2026-12-28-runtime-policy-design.md`

## Constraints

Keep old serialized runtime paths/digests and no-runtime defaults unchanged. No real-HOME
changes, publication, new subcommands, downloads or relaxed build permissions. Preserve
earlier uncommitted AGENTS/CHANGELOG edits. Execute inline; independent final review.

## Review focus

- Fixed runtime failures must never trigger automatic fallback.
- Network/access/integrity/build failures must not be mistaken for runtime incompatibility.
- New package or candidate identity must invalidate stale upgrade decisions.
- Listing and previews must not acquire mutation locks or persist any state.
- Failed attempts must not alter current pointers, exports, index or rollback receipts.

## Tasks

- [x] Add failing policy/config and listing tests; run and inspect failures.
- [x] Implement strict backward-compatible runtime string/policy parsing, `register --runtime-policy`,
  and `install --list` with table/JSON output. Run focused tests.
- [x] Add bounded runtime discovery/freezing tests (numeric ordering, duplicates, explicit inventory,
  changed identities and missing defaults); implement the shared runtime module.
- [x] Add UV/pnpm candidate installation and upgrade/recovery regressions; implement typed
  installer-only compatibility signals, shared deadline and winning-receipt preparation.
- [x] Verify automatic previews and same-version reuse against the existing worker/coordinator tests.
- [x] Exercise real temporary uv and pnpm installations without altering user tools. Update bilingual
  usage/README, AGENTS and changelog. Run four project gates and documentation checks.
- [x] Review the whole change independently, resolve material findings, record actual evidence.

No commit or publication was part of the original development request. After
accepting completion, the owner separately approved pushing all changes and
replacing the earlier `v0.2.0` Release/tag, retaining Git history and user data,
with an updated archive and Homebrew `revision 1`.

## Execution ledger

- Policy/listing tests failed for missing mapping/flags before implementation and
  passed after the smallest compatible change. Original six fixed-runtime tests
  remain passing. Default listing is an aligned table with explicit yes/no status;
  JSON and ordinary `list` remain separate stable contracts.
- Automatic tests cover both backends, old-install preservation, frozen metadata
  once per plan, identity replacement, selected receipt inputs, candidate bounds,
  update reuse and rollback. Fixture defects were corrected at their source
  (canonical paths and valid shell no-op branches), not by weakening expectations.
- Final full suite passed 181 tests after the review fixes. Formatting, Clippy
  and locked release build passed again;
  one Clippy nested-if finding was fixed without changing behavior.
- Real temporary installations verified Ruff/Python 3.15, Prettier/Node 26 and
  Graphify/Python 3.13. Actual version/help checks, listing, update-all reuse and
  health verification passed. Real user installations/configuration were untouched.
- Final documentation pass checked 22 Markdown files, 79 local links/anchors and
  69 shell examples. README and usage shell examples match in both languages;
  only translated comments differ.
- One independent read-only review identified modern pnpm diagnostics, stdout
  classification and eager lower-runtime manager startup defects. All three
  were reproduced with failing regressions and fixed separately. Tests preserve
  fatal manager/startup/build errors and frozen identities. A real offline pnpm
  12 local-dependency check exposed its wrapped inline engine diagnostic; that
  exact form also failed before the parser fix and passed afterward. pnpm 10
  stdout evidence is source/fixture based, not a live pnpm 10 installation.
- The final rebuilt release binary passed temporary-root listing, update-all
  reuse and health verification. All tasks are verified; no material review
  finding remains unresolved. No commit, publication or user configuration
  change was performed.
