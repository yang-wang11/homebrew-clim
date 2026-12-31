# Verification evidence

The first section records the latest behavior and documentation checks. Earlier implementation
and historical sections retain their original test counts, command names and observed entry paths;
they are not assertions about today's CLI or filesystem. Use the
[current usage guide](usage.en.md) for commands and the
[core design](superpowers/specs/2026-12-27-clim-v1-design.md) and
[runtime policy design](superpowers/specs/2026-12-28-runtime-policy-design.md) for contracts.

## 0.3.0 source checks (2026-12-31)

- Fresh source verification passed all four required gates: `cargo fmt --check`,
  `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked`
  (**199 passed, 0 failed across 21 test targets**), and
  `cargo build --release --locked`.
- New behavior verified test-first:
  - Bounded `.zip` extraction (`Format::Zip`, `zip` v9.10.1 with `deflate-flate2`)
    enforcing entry count, expanded size, UTF-8 names, duplicate entry rejection,
    symlink/encrypted/non-regular mode rejection, and normalized executable bits,
    plus `.zip` auto-detection in GitHub Release and metadata resolution.
  - Human-readable default stdout tables/reports for `list`, `status`, `install`,
    and `update`, coordinator-only stderr progress lines during batch runs, and
    unchanged `--json` stdout without stderr progress.
  - `src/cli.rs` split into focused submodules (`register`, `status`, `batch`,
    `render`, `setup_tests`) while keeping the 10-subcommand contract.
  - Large `PATH` directory runtime discovery past 512 entries, sibling Homebrew
    keg-only `opt/{node@,python@3}*/bin` discovery, failed partial generation
    cleanup, active + 2 rollback generation pruning preserving user files, and
    in-place `clim register <id> --update` / `--clear-runtime`.
  - Repository `LICENSE` (MIT), `.DS_Store` ignore rule in `.gitignore`, and
    GitHub Actions workflows (`.github/workflows/ci.yml` and
    `.github/workflows/release-bottles.yml`, YAML syntax validated).
- An independent read-only review caught `list <id>` source kind rendering,
  duplicate ZIP entry checks, strict UTF-8 ZIP filename decoding, upfront ZIP
  entry size checks, and `release-bottles.yml` concurrency and publish ordering;
  all findings were fixed with regression tests before tagging.
- A dedicated credential scanner (`gitleaks`/`trufflehog`) is not installed on
  this workstation; targeted pattern checks on the diff found no credentials or
  private user paths.
- Source commit `1f78e6ceaa523c128c8283ddbd5833ef159413f5` was pushed to `main`.
  Immutable annotated tag `v0.3.0` (`52f3137d76e7af8ca3cf5da6a95e1bd94ec1b899`)
  and GitHub Release ID `504837260` (`clim 0.3.0`) were published.
- The canonical tag archive `https://github.com/yang-wang11/homebrew-clim/archive/refs/tags/v0.3.0.tar.gz`
  has SHA-256 `434c14d9d2882a97de0dd0777972b0f8746b0d16754eb016160ac9ffb6cd0dd1`.
  Its extracted tree matches `git archive v0.3.0` with zero differences. The
  downloaded archive built with `cargo build --release --locked --offline`; its
  binary reported `clim 0.3.0` and read-only `install --list --json` returned
  `{"tools":[]}` without creating the root.
- The follow-up packaging commit updates `Formula/clim.rb` to `version "0.3.0"`,
  `license "MIT"`, and the verified archive digest (removing `revision 1`) while
  leaving `v0.3.0` untouched. Homebrew's vendored Ruby syntax check and read-only
  `FromPathLoader` verified `PkgVersion 0.3.0 > 0.2.0_1`. No user tap, installed
  package, shell profile, or `~/cli/` configuration was modified.

## Approved 0.2.0 replacement

The owner approved pushing all current changes and replacing only the earlier
`v0.2.0` Release/tag. A verified Git bundle retains the old tag and complete
history; the original Release metadata is saved separately. No Git commits or
user tool data are deleted. This is an explicit one-time exception to published
tag immutability, not the normal future release workflow.

Fresh source checks passed all 181 tests, formatting, Clippy and the locked
release build. The 22 Markdown files, 79 local links/anchors, 69 shell examples
and four bilingual command pairs passed checks.

- Source commit `bef30b65ab2b9182cf5af10af6eda0a9d422950f` was pushed to
  `main`. Only the old Release/tag was removed after backup. The new annotated
  `v0.2.0` points to that source, and the replacement GitHub Release has ID
  `500540554`. Remote source/tag and the sole published Release were confirmed.
- The replacement archive from the Formula's canonical URL has SHA-256
  `6fc89b05ea62bd55b4d8784cc0efdced301b2714751cedb130b7bb9a7ded4ceb`.
  Its complete extracted tree matches a local `git archive` of the source tag.
  The actual downloaded source passed `cargo build --release --locked --offline`;
  its binary reports `clim 0.2.0` and supports read-only `install --list --json`.
- The follow-up packaging change pins that digest and adds `revision 1`, while
  leaving the source tag unchanged. The installed Homebrew's vendored Ruby
  accepted the Formula syntax; a read-only path-loader check confirmed the
  version, revision, canonical URL and digest. Homebrew reports package version
  `0.2.0_1`, strictly newer than the original `0.2.0`.
- No tap, installed user package, shell setting or user tool configuration was
  changed. Full clean-environment Homebrew installation and the Formula test
  block remain unperformed; archive build, listing smoke and metadata loading
  are not substitutes. No prebuilt bottles are supplied.

## 0.2.0 runtime policy and install listing checks (2026-12-28)

- New runtime and listing tests first failed against the prior implementation.
  `cargo test --locked` passed **181 tests** after the review fixes: coverage includes strict policy
  parsing, legacy runtime strings, read-only listing, numeric candidate ordering,
  canonical alias deduplication, frozen identities and package versions, uv/pnpm
  compatibility retries, non-retryable network/unknown/build/export failures,
  lower-runtime update reuse, newly compatible runtime upgrades, rollback and
  failed updates retaining pointers, exports, receipts and the installed index.
  Existing ten-worker/coordinator and fixed-runtime regressions remain passing.
- `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings` and
  `cargo build --release --locked` passed. No dependency or lockfile was changed.
- Real isolated temporary-root installations used existing uv 0.14.0 and pnpm
  12.31.0. Ruff 0.17.8 selected Python 3.15.3; Prettier 3.10.3 selected Node
  26.15.1; Graphify (`graphifyy==0.9.136`) selected compatible Python 3.13.18.
  Ruff and Prettier version checks and Graphify `--help` succeeded. Graphify
  warned about an older independently installed agent skill; that skill was not
  modified. No runtime was downloaded and no build restriction was relaxed.
- Actual `install --list` displayed the three installed versions and recorded
  runtimes in an aligned table. Subsequent `update --all --json` reported all
  three as up-to-date, including Graphify's verified lower-runtime installation.
  Registrations retained `policy: latest-compatible`, not rewritten paths.
  With only the temporary bin prepended to PATH, `status --verify --json`
  reported `healthy: true` and no issues. User tools, shared defaults and shell
  configuration were not modified.
- The release-build preview listed frozen Python/Node candidates with
  `runtime_compatibility: untested`, rather than asserting package compatibility.
  Documentation checks passed for 22 Markdown files, 79 local links/anchors and
  69 shell examples. Both README and usage-guide pairs have matching shell
  examples after excluding translated comments; `git diff --check HEAD` passed.
- Independent review found three compatibility defects: modern pnpm engine
  diagnostics were not recognized, stdout-only diagnostics were ignored, and
  eagerly probing a manager under unselected lower runtimes could block a viable
  preferred runtime. Each was reproduced by a failing regression before its fix.
  Tests now cover pnpm 10/12 diagnostic forms on both streams, non-retryable
  errors taking precedence, deferred lower-runtime manager execution and frozen
  manager integrity. Manager startup/build failures remain fatal, not retryable.
- An actual offline pnpm 12.31.0 installation of a local dependency requiring
  Node `<1` produced the expected unsupported-engine failure under Node 26.15.1.
  Its wrapped, inline `wanted`/`current` diagnostic is now a regression fixture.
  This check used only a private temporary HOME/store; no runtime was downloaded.
  pnpm 10 stdout behavior is covered by source verification and fixtures, not a
  live pnpm 10 installation.
- After those fixes, all four project gates passed again. The rebuilt release
  binary displayed the three tools, returned all up-to-date on update-all and
  reported healthy status with no issues in the same isolated temporary root.
- Candidate discovery is bounded, not an exhaustive search of all installed
  version managers. The five-minute budget covers installer execution across
  attempts, not metadata lookup or runtime discovery. Installation/export checks
  do not prove all third-party command behavior. Dedicated secret scanners were
  unavailable; targeted credential/path-pattern checks are not a comprehensive
  automated audit. These are development checks, not a new release, Homebrew
  upgrade or clean-environment Formula installation/test.

## Earlier 0.2.0 publication, superseded by the approved replacement

The owner explicitly approved replacing this earlier Release/tag with the current
verified source while retaining Git history. The following archive digest and
commits describe the earlier publication, not the replacement's source archive.

- Source commit `edc66ec` was pushed to `main`, tagged immutably as `v0.2.0`,
  and published as the [clim 0.2.0 GitHub Release](https://github.com/yang-wang11/homebrew-clim/releases/tag/v0.2.0).
  Follow-up packaging commit `1962266` was pushed to `main`; the source tag was
  not moved to include its own archive digest.
- The actual tag archive downloaded from the Formula's canonical URL has SHA-256
  `1262b04ed6678f7020a61145f04ba1dea3c36c3b0fa8e7ee969cc4b100028eab`.
  Extracted release source built successfully with `cargo build --release --locked
  --offline`; the resulting binary reports `clim 0.2.0`.
- `ruby -c Formula/clim.rb` passed. A read-only load using the installed Homebrew
  explicitly checked stable version `0.2.0`, the canonical tag archive URL and its
  actual digest. No tap, package installation or shell setting was modified.
- Updated packaging documentation checks covered 20 Markdown files, 74 local
  links/anchors and 67 shell examples, including indented fences. Diff checks and
  manual review passed. Dedicated secret scanners were unavailable; targeted
  credential-pattern checks are not a comprehensive automated secret audit.
- This is a source release without bottles. Complete clean-environment Homebrew
  installation and the Formula test block remain unperformed; archive build and
  read-only Formula loading do not substitute for those integration checks.

## clim 0.2.0 release checks (2026-12-28)

- `cargo fmt --check`, `cargo test --locked` (**159 passing tests**),
  `cargo clippy --locked --all-targets -- -D warnings` and
  `cargo build --release --locked` passed on macOS arm64. The built CLI reports
  `clim 0.2.0`; the dependency lockfile was retained without dependency changes.
- Six runtime regressions cover uv/pnpm tool overrides, unchanged shared defaults,
  legacy serialized configuration, invalid paths/backends, missing default runtimes
  and failed installation preserving the old receipt, pointer, exports and index.
  Four diagnostic regressions cover fixed error categories, typed failures,
  synthetic credential non-disclosure, unknown errors and successful subprocesses.
- Real temporary-root installation used the existing uv 0.14.0 with default
  Python 3.15.3 and a Graphify-only Python 3.13.18 override. Actual clim setup,
  registration, preview and installation of `graphifyy==0.9.134` succeeded;
  the receipt records Python 3.13.18 and `graphify --help` exits successfully.
  Reattempting with Python 3.15.3 failed with a safe compatible-wheels diagnostic
  and preserved the installed index, current generation and public command.
  After restoring the registration and temporarily putting the test bin in PATH,
  `status --verify --json` reports `healthy: true` and no issues. No real user
  installation, runtime selection or shell configuration was changed.
- Independent read-only review of the complete tracked/untracked change found no
  Critical, High or Medium issue and passed 17 focused regressions. Full-suite
  and live installation evidence above were checked separately by the implementer.
- Documentation validation checked 20 Markdown files, 68 local links/anchors and
  63 shell examples. `git diff --check HEAD` passed. Manual review and a targeted
  credential-pattern check covered all 28 changed/new files; no dedicated secret
  scanner was available, so this is not a comprehensive automated secret audit.
- The source release and subsequent stable Formula publication are separate steps.
  A complete Homebrew install/test in a clean macOS environment and prebuilt
  bottles were not performed or produced by these checks.

## Concurrent tool installation and registration guidance

- `install --all`, `update --all` and the tool phase of bare `setup` now share at most **10 scoped workers** across uv, pnpm, Bash and binary for resolution, downloads, backend installation and verification; this is not a separate limit for each backend. Worker count and the prepared-receipt queue are bounded. One coordinator recovers and publishes the shared journal, current pointers, command links and installed index serially; results retain tool-ID order rather than completion order. The two-manager setup phase completes before tool workers begin.
- Six regressions passed: 23 binary tools reach exactly ten overlapping downloads and produce a complete verified index; failed and panicking downloads preserve an old working installation while other tools finish; mixed binary/Bash tools share the limit and execute their verified temporary-root commands; a publication conflict preserves an unmanaged user entry while other tools publish; previews write no installation state and verified updates skip downloads; an empty batch starts no installation work. The first overlap and panic tests failed against the serial implementation before the fix.
- A seventh regression uses 15 mixed uv/pnpm/Bash registrations with temporary fixture managers and installers. Ten installer processes must enter a shared rendezvous before any can finish, and that first wave includes all three backends. All 15 installations produce verified receipts, public commands and a complete index, with no pending journal. This tests overlapping installation processes, not only overlapping metadata requests.
- Fresh `cargo test --locked` passed **149 tests**, and `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings` and `cargo build --release --locked` passed. Existing uv/pnpm backend tests cover per-generation manager/runtime isolation and installation checks; a live concurrent upstream installation across all four backends was not performed. Worker-start failure and panic cleanup after generation creation remain direct-test gaps.
- Both usage guides now explain registration ID versus package versus exported commands, defaults and aliases, multiple exports, exact build permissions, and the difference between script trust and command declaration. Examples cover `graphifyy`/`graphify`, `@tobilu/qmd`/`qmd` and Antigravity's `agy` with a private-HOME target. Both READMEs, `AGENTS.md` and current specifications describe the same ten-worker/serial-publication contract.
- Read-only registry checks identified npm `graphify@1.0.0` as a random-graph library without a `bin` entry. The verified PyPI `graphifyy` wheel exports `graphify` and `graphify-mcp`. Both usage guides explain that these are different packages and that an existing correct uv registration needs installation, not repeated registration. No actual Graphify installation or removal of the unrelated npm dependency was performed.
- All **18 Markdown files**, **66 local links/anchors** and **65 shell blocks** passed checks, with four bilingual command pairs matching. Tests use isolated temporary roots and fixture installers; no real-HOME installation, shell modification, Homebrew installation, commit, push or stable Release was performed for this change. Package examples are guidance, not a guarantee of live upstream compatibility.

## Official Homebrew tap after repository rename

- Read-only GitHub queries confirmed that `yang-wang11/homebrew-clim` is the renamed public source repository, with `main` at the original initial commit; the old URL redirects to the same repository. Source and `Formula/clim.rb` share this repository. The official short tap name remains `yang-wang11/clim`; no second repository or Formula copy is required. No tags, stable Releases or release workflows were present.
- Local `origin`, Cargo repository metadata and the Formula homepage/HEAD now use `https://github.com/yang-wang11/homebrew-clim`. The Formula remains HEAD-only. Both READMEs, installation/reference guides and release guides describe normal Git tapping, safe backup of an earlier `tap-new --no-git` directory, HEAD upgrades and immutable source tags followed by a stable-Formula packaging commit. English remains the default README.
- Fresh checks passed: **142 tests**, formatting, Clippy, locked release build and Ruby Formula syntax. A read-only load using the installed Homebrew's Formula loader verified the canonical homepage, HEAD Git URL, `main` branch, Rust build dependency and absence of stable metadata; this was not an installation or execution of the Formula test block.
- All **18 Markdown files**, **58 local links/anchors** and **55 shell blocks** passed checks, with four bilingual command pairs matching. Existing uncommitted documentation work was preserved. At that pre-delivery stage, no actual tap migration, Homebrew installation, tag/Release creation, commit or push was performed; remote users receive these Formula changes only after an authorized commit and push.
- The subsequent read-only review found one stale authorization rule in the current V1 design. It now requires explicit authorization for commits, pushes, publication and real-environment installation, matching `AGENTS.md`; the original stage restriction is not a permanent prohibition. The user then authorized correction and normal push to `main`. This authorization does not include actual tap migration, Homebrew installation or a stable tag/Release.
- After that authorization, delivery checks again passed **142 tests**, formatting, Clippy, the locked release build, Formula Ruby syntax and read-only Homebrew Formula loading. All **18 Markdown files**, **58 local links/anchors**, **55 shell blocks** and four bilingual command pairs passed; the stale rule is absent and runtime source/tests/lockfile remain unchanged. No dedicated secret scanner was installed; a limited local credential/privacy-pattern scan and diff review found no issues. This is not full Homebrew installation evidence.

## Default setup, directories and tool registration

- Bare `setup` prepares uv/pnpm at the default `~/.local/bin`, then applies all registered tools using update-all semantics; tool entries remain `<root>/bin`, normally `~/cli/bin`. Fixed versions, independent results and overall failure status are preserved. Selected-backend, explicit-path, bootstrap and offline `setup binary` behavior remains separate. Python/Node are discovered, not downloaded.
- Setup creates missing management directories, including `data`, and the manager bin before manager downloads. New directories receive mode 0755 even under umask 077; existing permissions are not changed. Directory conflicts/access errors are reported without privilege escalation. Manager-bin errors still allow independent tools to run, but unsafe pending journals stop mutation. Previews create no directories or installation state.
- The exact Bash URL `https://herdr.dev/install.sh` supplies the default command target `payload/bin/herdr` and environment `HERDR_INSTALL_DIR={prefix}/bin`. Explicit overrides win. Lookalike URLs do not receive defaults; pinned digest and explicit Bash authorization remain required. No arbitrary installer paths are guessed.
- Repeated bare setup resolves latest manager metadata but skips artifact downloads and retains generation identities for verified same-version managers with unchanged runtime inputs. Existing tool generations are verified before reporting up-to-date; damaged manager/tool entries are rejected. Explicit `setup uv`/`setup pnpm` still retain their previous reinstall behavior.
- Test-first regressions cover directory permissions/preservation, exact Herdr defaults/overrides, manager/tool independence, fixed-tool installation, unchanged skips and zero-write previews. One independent read-only review found manager-bin errors suppressing tools and language previews requiring managers not yet installed; both were reproduced RED→GREEN. Its language-skip coverage concern was reproduced with a real local mock-uv installation and fixed by retaining verified manager generations, not weakening identity digests. All fixes were made in one pass, with no re-review.
- Final `cargo test --locked` passes **142 tests**, including six setup unit tests, 30 CLI tests and 31 dependency tests. `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings` and `cargo build --release --locked` passed. The release executable passed direct isolated temporary-HOME checks for offline setup, umask 077, existing-mode preservation, read-only previews/status, Herdr defaults/overrides/authorization and short uv/pnpm registration.
- Both 86-line READMEs, `AGENTS.md`, both usage guides, current design and the [implementation plan](superpowers/plans/2026-12-27-default-setup-tools.md) were synchronized. At that delivery, eight documents passed local links/anchors, fences, whitespace and bilingual command checks; **37 shell blocks** passed Bash syntax.
- A subsequent documentation-only review corrected both release/Homebrew guides, README runtime wording, the setup/status specification and historical evidence boundaries. All **17 Markdown files** passed local links/anchors, fences and whitespace checks; **53 shell blocks**, including indented release examples missed by the earlier 49-block count, passed Bash syntax. Four bilingual guide pairs matched, and release CLI help checks passed. No Rust tests, network installations, commits or pushes were repeated for these documentation changes.
- Before the repository rename, after the initial source push, `README.md` became the default English guide, `README.zh.md` retained Chinese and `README.en.md` retained compatibility links. Both guides explain local development, remote HEAD upgrades and stable tag/Release/tap publishing. At that stage, read-only GitHub checks found published source `main`, no tags or Releases, and HTTP 404 for `yang-wang11/homebrew-clim`, explaining the reported tap error; the rename check above supersedes that old repository result. All **18 Markdown files**, **56 local links/anchors** and **53 shell blocks** passed checks; four bilingual command pairs matched. Those earlier changes were documentation-only; no Rust/Formula edits, Homebrew installation, remote tap creation, commits or pushes were performed for them.
- These fixtures and offline release checks do not prove live Herdr/registry compatibility. Actual pnpm tool-generation reuse remains a direct integration-test gap; preview paths and both manager identities are covered. Earlier live setup measurements timed out at 330 seconds twice, with archive downloads still pending after metadata completed in about five seconds. This change reduces verified repeat work but does not fix first-download network latency or the whole-download timeout/progress gaps. No live downloads were repeated, and no real-HOME installations, permission changes, shell edits, commits, pushes or publication were performed.

## Historical stage records

These are earlier stage-local observations, not a chronological list or current
verification results. In particular, old `init`, `check`, `info` and `doctor`
examples predate command consolidation; use `setup binary`, `install --dry-run`,
`list` and `status --verify` instead. Old observations that `~/cli/bin/clim` existed
do not override the later record of its absence. Preserve historical test totals
rather than replacing them with the latest result above.

### Concurrent default setup (earlier)

- Bare `setup` prepares uv/pnpm with at most two scoped workers. The coordinator joins every preparation result before serial publication, reloads current state and merges only that backend through the existing bounded journal. Single-backend, explicit-path, bootstrap and tool installation behavior is unchanged; no dependencies or concurrency flags were added.
- The download-rendezvous regression failed against sequential setup before implementation. Tests cover overlapping downloads, retained runtime selections, stable result order, network/digest/panic failure isolation, unchanged working managers, selected-state/user-entry changes, previews and recovery. A read-only review identified publication beginning before all workers were joined; the asymmetric pnpm-metadata regression reproduced it, then passed after collecting every joined result before publication. There was no second review pass.
- Final `cargo test --locked` passes **133 tests**, including 30 dependency tests. `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings` and `cargo build --release --locked` passed. One intermediate full run reported `another clim mutation is running` in the unchanged `unchanged_script_updates_verify_and_skip_without_downloading_or_execution` test; its individual run, script suite and final full suite passed unchanged. The intermittent lock error was not reproduced or attributed to a confirmed cause; lock policy was not weakened.
- Both 88-line READMEs, `AGENTS.md`, both usage guides, current design and implementation plan were synchronized. Eight documents passed local links/anchors, fences and whitespace checks; **37 shell blocks** passed Bash syntax and bilingual command tokens matched.
- The rebuilt `target/release/clim` passed direct temporary-HOME checks for offline initialization, short uv/pnpm registration, list details, Bash preview and read-only verification without manager/tool installation. The earlier personal `~/cli/bin/clim` entry is now absent; it was not recreated or overwritten. Actual concurrent upstream installation and network speedup were not measured. No real-HOME state/shell changes, commits, pushes or publication were performed.
- Scoped-thread APIs were checked against official Rust documentation after Context7 returned unrelated excerpts. Worker-start failure and panic cleanup after generation creation remain direct-test gaps; transport-boundary worker panics and existing temporary-generation/recovery paths are covered.

### Compact command surface (earlier)

- Reduced fourteen functional subcommands to ten: `init` becomes `setup` (`setup binary` initializes without manager downloads), `check` becomes `install <id>/--all --dry-run`, `info <id>` becomes `list <id>`, and `doctor` becomes `status --verify`. Removed entries have no aliases; existing YAML and receipts need no migration. Rollback, installer inspection, and separate uninstall/unregister operations remain.
- Three test-first CLI regressions failed before consolidation. The first full run exposed four environment tests still calling `init`; their shared fixture now uses offline initialization without changing runtime expectations. Final `cargo test --locked` passes **129 tests**. Formatting, Clippy with warnings denied, and the locked release build passed.
- A separate read-only source review identified pending recovery being ignored by install previews. A regression reproduced it before the fix; single/all previews now fail without repairing journals or creating state. Added healthy/tampered-receipt verification, both install/update all-target previews, and journal/environment/link comparisons after status. The reviewer did not repeat the fix pass; evidence is the regressions and full green gates.
- The rebuilt release executable passed temporary-HOME checks for the ten commands, rejection of removed entries, offline Formula-equivalent initialization/list/Bash preview, redacted list details, healthy status, pending-transaction diagnostics, and unchanged trees during single/all previews and verification. The existing `~/cli/bin/clim` resolves to this executable. No manager, managed tool or remote installer was installed by these checks.
- Both 88-line READMEs, `AGENTS.md`, both usage references, the current design, and the Formula test were synchronized. Seven documents passed links/anchors, fences and whitespace checks; all **37 shell blocks** passed Bash syntax and bilingual guide tokens matched. Ruby Formula syntax passed. Actual Homebrew installation/test execution remains unverified; no commit, push, publication or personal-state/shell change was performed.

### Simplified registration (earlier)

- uv/pnpm registration now defaults package and command to ID; explicit aliases and scoped-package overrides remain supported. URL registration calculates and pins omitted SHA-256 after complete configuration validation, with bounded downloads and script UTF-8/NUL checks. Supplied digests remain supported and skip registration downloads. Stored YAML and install-time digest/authorization checks remain strict.
- Test-first regressions reproduced the missing-command and missing-digest failures before implementation. The full `cargo test --locked` suite now passes **124 tests**, including six registration unit tests and two new CLI tests. `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, and `cargo build --release --locked` all passed.
- A separate read-only review found no blocking correctness or security issues and reran the eight focused registration tests offline. Tests cover defaults/overrides, validation and command conflicts, supplied-digest offline behavior, download failures, invalid/oversized scripts, preserved authorization and rejection of changed downloaded content. Exact transport-limit argument assertions remain a nonblocking test gap.
- The rebuilt release executable passed temporary-HOME CLI checks with live `https://herdr.dev/install.sh` downloads: Bash and binary automatic hashes matched `inspect-script`, the saved YAML contained the digest, JSON reported the digest and publisher-identity warning, successful/failed registration previews wrote no persistent state, failed real downloads preserved configuration, and install preview did not execute an installer. The existing `~/cli/bin/clim` resolves to this rebuilt executable and exposes the new help text. No remote script, manager or managed-tool installation was executed.
- Both READMEs are now 86 lines and use the shorter registration commands. `AGENTS.md`, both usage references and the current design were synchronized. All **36 shell blocks** in the README/usage pairs passed Bash syntax checks; bilingual shell tokens (excluding translated comments), local links/anchors, fences and whitespace passed. No commits, pushes, publication or personal configuration/shell changes were performed.

### README quick start and release instructions (earlier)

- Both READMEs were simplified to 87 lines: Homebrew installation and success checks, `clim setup` and initialization checks, then Bash/Herdr, pnpm/Prettier and uv/Ruff examples. Full configuration remains in the usage references; stable-release publication and tap updates are documented separately in `releasing.md` / `releasing.en.md`.
- The current Formula remains HEAD-only. Documentation distinguishes local taps from the proposed public tap, stable `brew upgrade` from HEAD `--fetch-HEAD`, and updating clim from updating managers or registered tools. No tag, digest, stable release or published tap is claimed to exist. Homebrew commands were checked against official documentation after Context7's connection failed.
- All 28 shell blocks in the changed bilingual guide pairs passed Bash syntax checks; Ruby metadata snippets, bilingual command parity, local links/anchors, fences and whitespace passed. Temporary-HOME checks using the existing release executable passed version/status/init, Bash setup preview and the three exact README registration examples, without installing managers or tools. The Bash registration used a fixture digest only; it did not download or authorize execution of an actual installer.
- This was documentation-only work. No full Rust suite rerun, Homebrew installation, release/tap publication, commit, push or personal-state change was performed.

Work is local to the requested checkout and temporary test roots. No commits, pushes, installs to the user's real `~/cli`, or shell-profile changes.

### Automated contracts

- Strict YAML, duplicate/unknown keys, quoted versions, ignored personal state, registration without installation.
- SHA-256 mismatch, safe regular-file extraction, rejected traversal/links, fixed metadata targets and ambiguous release assets.
- Environment identities, runtime versions without release whitelists, refreshed external source paths and managed/receipt snapshot integrity; subprocess configuration isolation and timeout.
- uv wheel-only/no-download policy, pnpm exact root pin, engineStrict and disabled scripts; selected Node wrapper and argument preservation.
- Private verified bootstrap and zero-write preview.
- Multi-command activation, local rollback, failed download retaining old version, stale-plan rejection, protected user command replacements.
- Recovery before/after current-pointer switch and rebuilding a corrupt index.
- Batch partial failure/nonzero status, update-all processing missing and fixed-version registrations, retained single-tool skips, metadata-only checks and zero-write previews.
- Bash script review/hash, real local Bash fixture execution, independent literal arguments/private HOME, persistent data and command exports, authorization/digest failures, old-generation retention and refusal of external command targets.
- Same-version input changes, owned temporary-pointer recovery, selection before historical verification, retained declared target hashes/boundaries, background-child deadlines, total decompressed bytes/extension metadata and script-free pnpm verification before authorized rebuild.

### Evidence boundaries

Artifact and lifecycle tests use real files, digests, tar extraction and links. Registry/manager boundaries use fixtures and executable substitutes. These are **not** proof of a real uv/pnpm package installation or upstream engine-validation behavior.

Official uv/pnpm manager releases were installed and executed in temporary HOME directories (see the setup/status evidence below). At this earlier stage, no live managed-tool release installation, wheel/package installation, real remote installer execution, private registry, network-outage integration test, Intel macOS run, cross-platform test or coverage threshold was run. This stage-local limit does not supersede the later historical Herdr 0.9.5 installation documented in the [usage guide](usage.en.md#herdr-complete-installation-example); the new Herdr defaults were verified offline, not by repeating that installation. The Hermes script was read only to check documented installer parameters; its end-to-end install was not tested. Manager adapter ranges are explicit; removing runtime whitelists is not a claim that every future runtime/package/manager combination will work.

### Local verification

- `cargo test --locked`: 60 tests passed, none failed (8 artifact, 9 backend, 2 bootstrap, 13 CLI, 7 environment, 10 lifecycle, 4 pnpm 12, 7 Bash).
- `cargo fmt --check`: passed.
- `cargo clippy --locked --all-targets -- -D warnings`: passed, without lint suppressions.
- `cargo build --release --locked`: passed; executable at `target/release/clim`.
- Release executable smoke test in a fresh temporary root: version, init, binary registration, zero-install preview, Bash setup and list passed. No generation, exported command or installation index was created by the preview.
- `git check-ignore`: personal YAML and generation receipts are ignored; example YAML and Cargo.lock remain trackable.

### Independent review and one fix pass

A separate read-only reviewer ran the original 37-test suite and identified seven important findings. All seven were reproduced with regression tests before fixes. The author fixed them in one pass and reran the full 49-test suite, fmt, Clippy and release build. There was no second independent sign-off; the fix evidence is the regression tests and complete green gates.

| Finding | Regression evidence (RED → GREEN) |
| --- | --- |
| Same-version configuration changes incorrectly skipped | `same_version_with_changed_command_target_is_not_up_to_date`; input identity includes the full tool configuration and selected environment |
| Abandoned temporary current link blocks reactivation | `recovery_removes_only_owned_pointer_scratch_and_allows_reactivation`, `recovery_preserves_user_replaced_pointer_scratch` |
| Unselected older generation blocks usable rollback | `rollback_does_not_verify_unselected_older_generations` |
| Wrapper receipt omits actual declared target | `receipt_and_rollback_reject_missing_or_changed_script_targets` (missing, changed and external targets) |
| Background children escape execution limits | `subprocess_waits_for_background_descendants_after_parent_exits`, `subprocess_deadline_covers_background_descendants` |
| Parser consumes unbounded directory/extension data | `archive_directory_payloads_are_not_exempt_from_validation`, `extension_metadata_is_bounded_before_tar_preprocessing`, `gzip_expansion_limit_includes_non_file_data` |
| Authorized pnpm scripts run before integrity check | `pnpm_build_authorization_cannot_execute_before_integrity_verification`, `pnpm_authorized_build_runs_only_after_script_free_install_is_verified` |

Deferred minor: uninstall/rollback previews report plans without full ownership/history feasibility checks. Actual mutation remains checked. This is documented in the [usage reference](usage.en.md); do not treat those previews as confirmation of success.

Review limits remain explicit: no real ecosystem/Hermes/Intel integration or dependency-vulnerability audit. Same-permission malicious mutation, trusted Bash external side effects and complete dynamic-dependency immutability are not promised. No real user installation or publication was performed.

### Runtime setup regression

- Reproduced both reported failures using the existing release entry: Python 3.15.3 and Node 26.15.1 were rejected by clim's old runtime ceilings. The local manager is pnpm 12.30.1, which also needed a separate configuration adapter rather than only relaxing a version guard.
- PATH-discovery setup tests for Python 3.15.3/uv 0.14.0 and Node 26.15.1/pnpm 12.30.1 failed before the first fix and passed after it, including persisted environment identity verification. The subsequent policy correction below removes runtime release/prerelease guards entirely; manager adapter validation remains separate.
- pnpm 12 YAML/private configuration and verified authorized rebuild tests failed before the adapter and passed after it. Integrity mismatch still blocks the rebuild; the existing pnpm 10 tests remain green.
- The installed uv 0.14.0 found Python 3.15.3 with configuration and downloads disabled. In an isolated temporary project, the installed pnpm 12.30.1 read `engineStrict: true` from private YAML configuration and rejected an incompatible Node engine during an offline, script-disabled install. This is a configuration/engine check, not a live package installation.
- Rebuilt `target/release/clim`, which is already the target of the user's `~/cli/bin/clim` link. Both real-environment `setup uv --dry-run --json` and `setup pnpm --dry-run --json` now succeed. No user environment state, tool installation or shell configuration was changed by these previews.
- Full suite: 55/55; fmt, Clippy and release build passed. Both README languages document the revised ranges and version-specific pnpm configuration. No new independent-review sign-off was requested for this maintenance fix.

### Runtime upgrade policy correction

- Five regression tests failed before the change: future/older runtime versions rejected by the whitelist, Python native prerelease parsing, upgraded source aliases, in-place external replacements, and a future Node version not reaching pnpm configuration. All pass after the change; fixture runtime versions do not claim real package compatibility.
- Setup retains the selected external source path, including PATH-discovered symlinks. Planning recaptures that runtime and the selected manager against it after upgrades; checks do not rewrite persistent environment state. Existing configurations without source paths should run setup once to retain aliases.
- pnpm still receives the exact selected Node version with engineStrict enabled. uv still receives the selected interpreter path and the existing no-build/no-download policy. Manager APIs are not silently switched, guessed downloads are not introduced, and real incompatibility still fails.
- Managed runtime copies and old receipt snapshots retain digest verification. Tests prove that replacing a managed copy or losing the old interpreter cannot be silently accepted as the old generation.
- Final correction gates: 60/60 tests, fmt, Clippy and release build passed. Both actual-runtime setup previews succeeded, recording the external source aliases for Python 3.15.3/uv 0.14.0 and Node 26.15.1/pnpm 12.30.1 without persisting environment changes.
- Added concise project `AGENTS.md` with essential Rust/lifecycle/security/verification guidance. Every change checks it for accuracy, but edits are required only for important project facts or rules. Both README languages or the project changelog must document changes. Its references exist, it is not ignored, and both README languages link to it.

### Beginner quick-start documentation

- Both README languages now introduce the purpose, prerequisites, and a first-run build/init/setup/register/preview/install/run workflow near the top.
- The quick-start commands match across languages after removing comments and blank lines. All 20 README shell blocks and the AGENTS verification block passed Bash syntax checks; the installation commands were not executed.
- The release CLI successfully initialized, registered the example Ruff configuration, and read it back in a temporary root. No package or command was installed by this check.
- Documentation links and whitespace checks passed. The obsolete rule requiring an AGENTS edit for every change was removed; AGENTS remains a short, current set of important project instructions, not a change log.

### Default setup and dependency status

- Bare setup installs latest stable official uv/pnpm into verified complete manager generations and exposes them in `$HOME/.local/bin`; selected language backends do the same for one manager. Explicit-manager and bootstrap behavior remains supported. Setup initializes missing roots; previews do not create them or download artifacts.
- Status is read-only/offline before or after initialization, reporting uv/pnpm/Python/Node/Bash versions, paths, managed/configured flags, missing/changed/unsupported conditions and backend readiness. Missing runtimes do not block standalone manager installation; explicit missing runtime paths are retained, not silently substituted.
- Initial new CLI and dependency tests failed before implementation. Subsequent RED→GREEN regressions covered independent link ownership after explicit-manager selection, missing runtime path diagnostics, and preventing changed managed runtimes from executing during status. Tests also verify safe repeats, partial failures, digest errors, prior-link restoration after state-write failure and linked-bin rejection.
- Live temporary-HOME setup reproduced the user's pnpm failure: official pnpm 12.31.0 contains six hard links. Manager-only extraction now materializes direct same-archive regular-file targets as independent bounded copies. Ordinary tool/bootstrap extraction remains unchanged. A positive hard-link regression failed before the fix; escaping/absolute/missing/self-link targets and symbolic links are rejected.
- Real retry in the same partial-failure temporary root installed uv 0.14.0 and pnpm 12.31.0. Both `.local/bin` links executed `--version`; the prior uv generation remained present, and status did not modify `environments.yaml`. Metadata-only preview also created no management root or `.local` directory. Evidence files in that temporary test root: `setup-preview.json`, `setup.json`, `setup-fixed.json` and `status.json` (temporary artifacts, not durable documentation).
- Both README languages describe defaults, status, PATH, runtime requirements, existing-entry protection, hard-link handling and temporary-HOME isolation. All 20 README shell blocks passed Bash syntax checks; local links, whitespace and block-count parity passed. The existing `~/cli/bin/clim` symlink points to the rebuilt release executable.
- Independent read-only review found no hard-link findings, three Important runtime issues and one Minor invalid-option side effect. All four received observed RED→GREEN regressions: failed managed-runtime identity survives manager updates without later execution; discovered pnpm receives discovered Node; environment kinds are checked before execution/publication; binary/bash setup options are rejected before initialization. The reviewer did not re-review the fix pass; evidence is the regression checks and full suite.
- Final full gates after the review fixes: **81 tests passed** (18 dependency, 16 CLI, plus 47 existing artifact/backend/bootstrap/environment/lifecycle/pnpm/script tests), `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, and `cargo build --release --locked` passed. No commit/push or assistant-run real-HOME installation occurred.
- The final release build again installed official pnpm 12.31.0 in the temporary HOME; both manager links executed successfully and status stayed read-only. Additional temporary evidence: `setup-final.json` and `status-final.json` beside the earlier live-run files.

### Concise README and status configuration path

- Both READMEs were reduced from 525 to 108 lines, keeping setup, uv/pnpm/Bash examples and common commands. Full usage, configuration, Hermes examples and safety boundaries remain in `docs/usage.md` and `docs/usage.en.md`.
- Status now includes `config_file`, the absolute path to the selected root's `tools.yaml`, even before initialization. A CLI regression failed before the change and passed afterward for default and relative roots, initialized/missing configuration, and normal/compact JSON output; status creates no persistent state and preserves existing configuration bytes.
- Full verification: **82 tests passed**, formatting, Clippy with warnings denied, and the locked release build passed. All 34 shell blocks across both README/reference pairs passed Bash syntax checks; bilingual command parity, links/anchors, fences and whitespace checks passed.
- The rebuilt existing `~/cli/bin/clim` entry returned the absolute path to `$HOME/cli/tools.yaml` as `config_file`. Both `tools.yaml` and `environments.yaml` remained unchanged. No additional real installation, shell-profile edit, commit or push was performed for this change.

### Update all registered tools

- `update --all` no longer returns early for missing or fixed-version registrations. Every registration follows planning and, unless already matching a verified non-Bash installation, the existing prepare/activate path. Fixed versions remain configured targets; Bash trust/digest checks and rerun behavior are unchanged. Single-tool update semantics are preserved.
- Observed RED→GREEN CLI regressions cover missing latest/fixed registrations producing zero-write plans, installed fixed versions reporting `up-to-date` only after verification, changed fixed-version payloads failing, and batch errors reporting every tool with nonzero exit status.
- Final gates: **84 tests passed**, `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, and `cargo build --release --locked` passed. Both README/reference language pairs are aligned; 34 guide shell blocks plus the AGENTS verification block passed syntax, links/anchors, fences and whitespace checks. Changes received an author source/test/documentation review, not a new independent review.
- Read-only verification through the rebuilt existing `~/cli/bin/clim` entry with `update --all --dry-run --json` planned Herdr and attempted Ruff rather than skipping it. Ruff failed with `HTTPS response exceeds size limit`; this remains an unresolved live-resolution limitation, not an installation success or skipped registration. Configuration and installed state bytes were unchanged. No actual batch installation, shell edit, commit or push was performed.

### Registry metadata size regression

- Confirmed the Ruff failure: `https://pypi.org/pypi/ruff/json` returned 6,277,725 bytes with 435 historical releases, exceeding the former 2 MiB metadata budget. PyPI's documented project endpoint includes release history; its fixed-release endpoint omits that history.
- Only latest PyPI project metadata now receives a bounded 16 MiB budget. Fixed Python versions, GitHub/custom metadata and pnpm retain 2 MiB. Both transport and resolver enforce the selected bound; metadata-download errors include the budget without exposing request URLs. Artifact/HTTPS/digest protections are unchanged.
- pnpm uses the registry's documented single-version endpoint (`latest` or the exact configured version) instead of downloading all historical manifests, retaining scoped-package encoding, exact-version validation and `dist.integrity`.
- Seven focused tests cover oversized but allowed PyPI history, excessive history, fixed-version size/mismatch/malformed responses, unchanged non-PyPI limits, pnpm latest/fixed/scoped manifests, bad manifests and oversized responses. The Ruff and pnpm endpoint regressions failed before the fix and passed afterward; the complete suite now passes **91 tests**. Formatting, Clippy with warnings denied and the locked release build passed.
- The existing `~/cli/bin/clim` link resolves to the rebuilt release binary. Its real-root `update --all --dry-run --json` now succeeds, planning Ruff **0.17.8** and Herdr; configuration/environment/installed-index bytes remain unchanged. A temporary-root Prettier preview resolved **3.10.3** through the live pnpm registry. These are metadata previews, not wheel/package installation evidence; no real batch installation or shell change was performed.

### Overall review and unchanged installer updates

- An independent read-only review covered lifecycle, storage, extraction, backend execution, scripts, subprocess handling and configuration, with essential callers. Four Important findings and one Minor finding were reproduced and fixed: unrelated `tools/` entries no longer poison activation/recovery; retained runtime links must match recorded interpreters; conventional `./` tar roots are accepted; Python name separator runs normalize correctly; nested receipt/journal sources reject unknown fields. No Critical finding was identified. Each defect received an observed failing regression before its fix; corrupt managed pointers, escaping archives and altered runtime links still fail closed.
- Author review additionally reproduced and fixed two public-entry issues: unchanged updates could report success despite a missing command link, and `doctor` could accept a user-replaced link. Both now check recorded public entries without modifying missing or user-owned files. A suspected receipt URL-query leak was ruled out: persisted sources already redact queries, so no unrelated production change was made.
- The user's Herdr output exposed unnecessary execution through the unconditional Bash-update path; the installer's internal exit-1 cause was not reexecuted or diagnosed. Bash now shares the verified unchanged-input decision: matching source SHA-256, version and installation configuration return `up-to-date` without downloading or executing the installer. Changed targets still fail verification; revoked script authorization is not skipped. Local script fixtures cover both single and all-tool updates while the installer URL is unreachable, and preserve the generation and persistent data. This pins the installer, not its child application's version; explicit `install <id>` reruns an authorized installer when desired.
- Final verification: **102 tests passed**, `cargo fmt --check`, Clippy with warnings denied and the locked release build passed. All 35 documentation shell blocks passed Bash syntax checks; bilingual commands, local links/anchors, fences and whitespace passed. The independent reviewer did not repeat the fix pass; the evidence is the regression tests and full suite.
- No actual batch installation, remote installer rerun, shell-profile change, commit or push was performed in this review. No dependency-vulnerability audit or additional live package installation was performed. Previously documented full dependency-tree, trusted-script external-side-effect and shallow removal-preview limitations remain.

### Four review fixes and Homebrew packaging

- Fixed the four authorized review defects with observed RED→GREEN regressions: canonical root aliases cannot resolve to `/`; unrelated historical entries do not block rollback; current-user executability is required for verification/update/rollback; manager publication uses a recoverable journal instead of leaving a new link paired with old environment state after interruption.
- Manager tests cover old/new public links, repeat recovery, already-written state, an unpublished first install, external manager selection, user file/link replacements, missing links, changed inputs, bad integrity, strict fields and oversized journals. Previews leave pending state unchanged and `doctor` reports it. Managed files and directory entries are synchronized before durable publication; files/journals are bounded and user replacements remain untouched.
- Independent final review reproduced two additional blockers: rollback skipped a selected dangling receipt, and YAML aliases could expand a small journal into recovered state exceeding 2 MiB. Added failing regressions and fixed both; the reviewer reran them and reported no remaining blocker within the reviewed scope. Directory durability received static review and fixture execution, not a hardware power-loss experiment.
- Fresh final gates passed: **116 tests**, `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, and `cargo build --release --locked`. The existing `~/cli/bin/clim` entry still resolves to the rebuilt release executable.
- Added `Formula/clim.rb` for installing clim itself from GitHub HEAD, with locked Cargo build and a temporary-root test. Installed Homebrew successfully loaded the Formula; equivalent version/init/list/Bash-preview CLI checks passed against the release binary in an isolated HOME. Missing Homebrew test dependencies prevented executing the actual Formula test block; neither a full Homebrew build/install nor remote HEAD installation was verified. No stable archive/digest, public tap or published source is claimed.
- Both README languages, usage references and Homebrew guides describe the behavior and limits. All **41 shell blocks**, bilingual command parity, local links/anchors, fences and whitespace passed validation. Work remains local: no real-HOME manager/tool installation, tap creation, shell edit, dependency addition, commit, push or publication was performed.
- Both concise READMEs and full references document the budgets and failure guidance. AGENTS remains accurate without new rules. Changes received an author source/test/security review; no additional independent review, dependency change, commit or push was performed.
