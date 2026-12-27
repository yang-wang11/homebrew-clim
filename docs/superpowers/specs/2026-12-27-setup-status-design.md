# Default setup and dependency status

This specification reflects the current setup contract. Earlier implementation
plans are historical; see the [current design](2026-12-27-clim-v1-design.md) and
[latest verification evidence](../../verification.md#concurrent-tool-installation-and-registration-guidance).

## Intent and scope

Bare `clim setup` prepares the latest stable official uv and pnpm distributions
at the default `$HOME/.local/bin`, then installs or updates all registered tools.
Tool entries use `<root>/bin`, normally `$HOME/cli/bin`; actual files stay in
separate generations for update and rollback. Verified unchanged installations
are skipped. No shell edits, npm/Homebrew installation, or runtime downloads.
`clim status` reports uv, pnpm, Python, Node and Bash without network requests or
persistent writes, including before initialization.

## Approach

Use the existing GitHub release resolver, bounded transport and verified archive
extraction. Keep complete immutable generations (pnpm includes adjacent files),
and publish ownership-checked symlinks. Using upstream scripts to install managers would
weaken integrity and user-file protection; copying only binaries loses pnpm's
adjacent files. Retain old generations for receipts that reference them.

## Contracts

- Setup's backend becomes optional. No backend selects uv and pnpm; a selected
  language backend without `--manager` installs its latest manager. Explicit
  manager paths and reviewed bootstrap manifests retain their existing behavior.
- Bare setup then processes every registered tool using update-all semantics,
  including missing installations and configured fixed versions. It reports tools
  separately, continues independent failures and returns nonzero on any failure.
  Selected-backend setup does not process all tools; `setup binary` only initializes.
- The tool phase shares the install/update batch pool, with at most ten workers
  resolving, installing and verifying separate generations. A single coordinator
  activates them through the existing journal and rebuilds shared state. Results
  retain ID order, even when preparation and activation finish out of order.
  Manager preparation/publication finishes before this phase starts.
- At most two workers prepare managers concurrently. The coordinator joins all
  preparation results before serial ownership-checked journal publication, reloads
  state and merges only the selected backend. No fixed network speedup is promised.
- Repeated bare setup resolves latest metadata but reuses verified same-version
  managers with unchanged runtime inputs, retaining their generation identities.
  Explicit `setup uv`/`setup pnpm` still reinstall. Tool skips require matching
  inputs and verified generations and public entries; damaged entries fail closed.
- Setup initializes a missing root except in previews. Backend-specific options
  require a backend; reject invalid combinations before any mutation.
- Before manager downloads, real setup creates missing management directories
  (`bin`, `tools`, `state`, `cache`, `managers`, `runtimes`, `data`) and the manager
  entry directory. New directories receive mode 0755 even under restrictive umask;
  existing permissions remain unchanged. No privilege escalation or mode 0777.
  Manager-bin conflicts remain per-manager failures and do not suppress independent
  tools; an unsafe pending recovery journal stops mutation globally.
- Record standalone managers in `environments.yaml` independently of runtimes.
  Existing YAML remains valid. Missing/invalid Python or Node is reported, not a
  manager-install failure; tool installation still requires a usable runtime.
- The exact official Bash URL `https://herdr.dev/install.sh` defaults its exported
  target to `payload/bin/herdr` under the registration ID and supplies
  `HERDR_INSTALL_DIR={prefix}/bin`. Explicit overrides win. Other installer URLs
  still require targets; pinned digest and explicit authorization remain mandatory.
- Freeze official platform asset/version/SHA-256 before download. Retain explicit
  adapter compatibility checks; refuse unsupported manager releases clearly.
- Official manager archive hard links may reference only ordinary files in that
  same archive; materialize independent copies within extraction bounds. Reject
  escapes, missing targets, link chains and symlinks. Ordinary tool/bootstrap
  extraction continues rejecting every link.
- Never replace an unknown file, directory, or symlink in `.local/bin`. Replace
  only a link matching this root's recorded, verified manager. Recheck immediately
  before publication. The journal supports recovery across link/state interruption
  without taking over an unrecorded or user-replaced link.
- Dry-run resolves metadata and checks conflicts but does not download artifacts,
  execute installers, create directories/links/generations, or persist state.
  Language-tool previews validate real Python/Node without requiring a manager
  already installed or fabricating its identity; version probes may run.
- Status shows paths, reported versions, managed/configured flags, missing,
  changed and unsupported dependencies, and backend readiness. Runtime aliases
  may refresh for new plans; managed identities never silently refresh.
- Per-manager failures do not hide another manager's result and return nonzero.

## Verification

Use fake transports and executable fixtures under temporary roots/HOME. Exercise
latest asset names, digest failures, verified repeat skips, unknown/dangling links,
directory creation under restrictive umask and existing-mode preservation,
Herdr defaults/overrides/authorization, fixed tool installations, missing runtimes,
independent failures, first language previews, status before init, malformed state,
explicit paths, bootstrap and read-only previews. Update both READMEs and project facts;
run formatting, locked tests, Clippy and release build. Do not install to real HOME.
