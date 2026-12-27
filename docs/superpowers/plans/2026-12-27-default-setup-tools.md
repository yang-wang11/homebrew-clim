# Default setup and tool registration

> Implementation: inline execution with test-first verification and one final review.

**Goal:** Stop repeating paths and Herdr-specific arguments; bare setup prepares managers and all registered tools.

**Approved scope:** User selected managers plus registered tools, then corrected paths: uv/pnpm default to `~/.local/bin`; tool entries remain `<root>/bin` (normally `~/cli/bin`). Python/Node are discovered, not downloaded.

**Architecture:** Reuse concurrent manager preparation and serial publication. Bare setup then uses the existing update-all lifecycle with injected transport, respecting fixed versions, verifying unchanged installations, and reporting independent failures. Preserve backend-specific/explicit/bootstrap setup. Exact official Herdr installer URL supplies defaults before strict configuration validation; explicit overrides win.

## Constraints and review focus

- No new dependencies, subcommands, runtime downloads, shell changes, commits or publication.
- Preserve strict YAML, pinned digests, explicit Bash authorization, ownership checks and recovery journals.
- `setup binary` remains offline initialization, not automatic installation.
- Managers stay in `~/.local/bin`; custom roots only change tool entries.
- Setup creates missing managed directories and the manager bin with mode 0755, even with a restrictive umask. Preserve permissions on existing directories; fail on conflicts or access errors without privilege escalation. Dry runs create nothing.
- Manager failures must not silently skip all tools or hide overall failure.
- Unchanged verified tools skip; changed configuration, damaged entries and unauthorized scripts must not be accepted.
- Dry runs may fetch metadata but never execute installers, fetch artifacts or persist state.
- Herdr defaults apply only to its exact HTTPS installer URL, not lookalike hosts; overrides remain literal.

## Task 1: Defaults and setup orchestration

- [x] Add failing CLI tests for omitted Herdr options and preservation of explicit overrides.
- [x] Verify new directory permissions, existing-directory preservation and zero-write previews; initialize data together with the management root.
- [x] Add failing dependency tests for combined setup: managers then missing/pinned tools, unchanged tool skip, independent failure, preview without writes.
- [x] Implement official Herdr defaults in Register; leave arbitrary Bash/binary targets explicit.
- [x] Factor batch lifecycle execution to accept existing Transport and reuse it after manager setup.
- [x] Route only bare setup through combined setup; preserve selected-backend and bootstrap behavior.
- [x] Run focused CLI/dependency/script checks, preserving all prior assertions.

## Task 2: Documentation and delivery

- [x] Update both READMEs, usage guides, essential AGENTS facts, current design and verification evidence.
- [x] Review code and verify full project gates: fmt, locked tests, Clippy, locked release build.
- [x] Check documentation syntax/links/bilingual examples and release CLI in temporary HOME.
- [x] Report live-network limitations honestly; do not repeat known 330-second upstream downloads or change actual HOME.

## Progress

The user correction supersedes the earlier proposal to move managers into `<root>/bin`. No manager-location migration will be implemented.

Task 1: complete — three setup unit tests, 30 CLI tests, 31 dependency tests and 10 script tests passed. Herdr defaults, missing directories under restrictive umask, manager-directory creation despite offline downloads and combined tool results were observed RED→GREEN. Fixture corrections retained the existing Bash/latest and raw-artifact path contracts.

Final review: fixed manager-directory errors suppressing independent tools and language previews requiring uninstalled managers; both review regressions passed RED→GREEN. Unsafe pending journals still stop mutation. A mock-uv installation reproduced repeated manager-generation churn; verified same-version manager reuse fixed it without weakening tool/environment identities. Six setup unit tests now pass. There was no second review pass.

Task 2: complete — 142 tests, fmt, Clippy and locked release build passed. Eight documents and 37 shell blocks passed link/syntax/bilingual checks; direct release CLI checks in temporary HOME verified defaults, permissions and zero-write previews. No live downloads or actual-HOME changes were performed. First-download latency and whole-download timeout/progress remain outside this change; actual pnpm tool-generation reuse remains a direct integration-test gap.
