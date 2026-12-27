# Concurrent Setup Implementation Plan

> Execute inline using executing-plans and test-driven-development. No commits or real-HOME installations are authorized.

**Goal:** Overlap uv/pnpm preparation during bare setup without racing shared publication state.

**Architecture:** At most two scoped workers resolve, download, verify and unpack independent manager generations. The coordinator joins every worker, reloads current environment state and publishes each prepared manager serially through the existing journal. Results remain in uv/pnpm order; failures remain independent.

**Tech Stack:** Existing Rust 1.94, blocking transport and strict YAML; no new dependencies.

**Spec:** User-approved concurrent preparation / serial publication proposal; current `../specs/2026-12-27-clim-v1-design.md`.

## Global Constraints

- Preserve ownership, digest, extraction, runtime and crash-recovery checks.
- Worker preparation never writes shared environments, public links or the publication journal.
- Retain generations before journal creation. Failed preparation drops temporary files.
- Merge only the selected backend into freshly loaded state; reject selected-state changes since preparation.
- Previews never install or persist; explicit setup and tool installation behavior remain unchanged.
- No progress UI, same-version skipping, proxy changes, new commands or bulk-tool concurrency.

## Review Focus

- Both manager downloads must overlap rather than wait sequentially.
- Second publication must preserve the first backend and unrelated runtime selections.
- Download/digest failure or worker panic must not prevent another backend succeeding.
- Concurrent user changes to selected state or links must never be overwritten.
- Pending recovery and preview paths must retain existing safety contracts.

## Task 1: Concurrent preparation and serial publication

**Files:** `src/dependencies.rs`, `tests/dependencies.rs`.
**Interfaces:** `setup_latest` requires a shared `&(dyn Transport + Sync)` only at this entry point. Private preparation owns its temporary generation; private publication consumes it and uses `transaction::commit` unchanged.

- [x] Add a bounded two-download rendezvous test and observe sequential setup fail.
- [x] Split preparation/publication, run at most two workers, join failures explicitly, merge selected state before serial commit.
- [x] Verify overlap, stable results, both recorded managers, failed downloads, selected-state conflicts, previews and existing recovery tests.

## Task 2: Delivery

**Files:** both READMEs, `AGENTS.md`, both usage guides, current design and `docs/verification.md`.

- [x] Document overlapping preparation, serial publication and network-dependent timing.
- [x] Run fmt, locked tests, Clippy and release build; request one focused read-only review.
- [x] Validate bilingual links/examples and temporary-HOME release previews; inspect the earlier personal clim entry and report its absence rather than creating it.

## Progress

Initial source/contracts reviewed. Scope is approved; execution stays in the existing uncommitted workspace, preserving all earlier work. No unrelated workflow artifacts or publication steps are needed.

Task 1: complete — initial rendezvous RED→GREEN; four concurrency regressions plus the existing dependency suite cover preparation, publication and failure paths.

Final review: fixed early publication — `setup_waits_for_all_preparations_before_publishing` RED→GREEN. All workers are now joined before the first publication. No re-review or unrelated changes.

Task 2: complete — 133 tests, fmt, Clippy and locked release build passed; 37 shell blocks, bilingual links/examples and direct temporary-HOME release checks passed. The prior personal entry is absent; no real-HOME link or state was created. Live network speedup is unmeasured. One intermediate unchanged-script lock error did not recur in individual, script-suite or full-suite reruns; its cause is unconfirmed.

Deferred test gaps: thread-start failure and panic cleanup after temporary generation creation lack direct regression cases. Existing temporary-generation and recovery tests remain unchanged.
