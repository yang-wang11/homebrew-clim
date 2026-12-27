# Setup and Status Implementation Plan

**Goal:** Install latest uv/pnpm by default and report all CLI dependencies.
**Architecture:** Reuse resolution/extraction/identity verification; add a focused
dependency setup/status module and a backward-compatible standalone manager map.
**Spec:** `docs/superpowers/specs/2026-12-27-setup-status-design.md`.

## Constraints and review focus

No dependencies, real-HOME installation, commits or publication. Preserve explicit
setup paths/bootstrap, runtime alias refresh, user files and old generations.
Check unknown/dangling links, bad digest/version, absent runtimes, partial manager
failure, malformed state and no-init/read-only status/preview.

## Tasks

- [x] Add failing tests in `tests/dependencies.rs` and `tests/cli.rs` for optional
  backend, standalone managers, ownership-safe upgrades, failures and status.
- [x] Implement `dependencies::setup_latest(layout, backend, runtime, bin,
  transport, dry_run)` and `dependencies::status(layout, bin)`. Extend
  `Environments` with a defaulted managers map; resolve runtime on demand when
  only a standalone manager is configured.
- [x] Wire CLI setup defaults, initialization, argument validation and read-only
  status; keep explicit manager/bootstrap branches. Adapt old discovery tests to
  explicitly select their fixture managers.
- [x] Update bilingual usage/quick starts, project facts and verification evidence.
- [x] Run focused regressions, `cargo fmt --check`, `cargo test --locked`,
  `cargo clippy --locked --all-targets -- -D warnings`, and release build. Review
  source and final diff; verify actual manager archives only in temporary roots.

## Implementation rulings and focused evidence

- Missing explicitly selected runtime paths remain recorded, so on-demand setup
  never silently substitutes another runtime. Complete environments take priority
  over older runtime selections. The standalone manager map retains local-bin
  ownership independently of later explicit external-manager selection.
- Status verifies managed runtime hashes before supplying them to manager probes;
  it never executes a changed managed runtime. External probes remain unsandboxed.
- Manager publication/state gaps fail closed. State-write errors restore the old
  link; retained generations protect any published link if restoration itself fails.
- 13 dependency tests passed, including three observed RED→GREEN regressions for
  explicit-manager ownership, changed managed-runtime execution, and missing
  selected-runtime diagnostics. State-write restoration and linked-bin rejection
  also passed. CLI/environment/bootstrap focused tests passed before those fixes.
- Real official pnpm 12.31.0 tar contains six hard links. The initial live
  temporary-HOME setup and the user's real setup both reproduced rejection.
  A new positive regression failed before manager-only hard-link materialization,
  then all 15 dependency tests and 8 artifact tests passed. Malicious hard links,
  symlinks, and ordinary extraction remain rejected. Clippy/release build passed.
- Retrying the same partial-failure temporary root then installed uv 0.14.0 and
  pnpm 12.31.0 successfully. Both local-bin links ran, old uv remained intact, and
  status reported readiness without changing environment state. No real HOME
  installation was executed by the assistant.
- Independent read-only review found three Important runtime issues and one Minor
  invalid-option initialization issue, with no hard-link findings. Each was
  reproduced RED then fixed GREEN: preserve failed managed-runtime identity across
  manager updates; supply discovered Node to no-init pnpm probes; validate kinds
  before setup/status/planning execution; reject non-language setup arguments
  before initialization. No second review was run; regressions verify the fixes.
- Final full gates: 81 tests passed, `cargo fmt --check`, Clippy with warnings
  denied and release build passed. Changes remain uncommitted/unpushed.
