# Project instructions

## Core contract

- Rust CLI targeting macOS, with `binary`, `uv`, `pnpm`, and explicitly trusted
  `bash` backends. Default command directory: `~/cli/bin`, separate from source.
  Respect `Cargo.toml`'s toolchain requirements and retain `Cargo.lock`.
- Bare `setup` installs latest stable official uv/pnpm, linking managed copies into
  `~/.local/bin`; at most two workers prepare generations concurrently. Only the
  coordinator publishes links/state through the existing journal, merging each
  backend into fresh state without overwriting selected-state changes. No runtime
  downloads or shell edits. `status` is read-only and works before initialization.
  Preserve explicit-path/bootstrap setup and zero-write previews.
  Bare setup then applies every registration using update-all semantics, preserving
  pins, verified unchanged tools and independent failures. Tool entries use `<root>/bin`.
  Reuse verified same-version managed managers when runtime inputs are unchanged;
  never weaken identities to hide changed paths. Setup previews validate runtimes
  without inventing identities for managers that are only planned.
  Create missing setup directories with mode 0755 before downloads, preserving
  existing permissions; reject conflicts/access errors without privilege escalation.
- Tool batches share at most ten workers across uv, pnpm, Bash and binary for
  resolution, installation and verification, not ten per backend or serial backend
  groups. Only the coordinator recovers/publishes the installation journal,
  active pointers, public entries and index. Preserve sorted results, independent
  failures, pins and zero-write previews; the manager and tool phases do not overlap.
- Keep ten subcommands: setup, register, unregister, list, install, update,
  rollback, uninstall, status, inspect-script. Do not restore init/check/info/doctor.
  `setup binary` initializes without manager downloads; `install --dry-run` previews
  targets, `list [id]` shows overview/details, and `status --verify` adds read-only
  PATH, recovery-journal, receipt and public-entry checks without repairing state.
- No npm/Homebrew management, general source builds, automatic takeover, or
  background updates without a scope change. Trusted Bash is a build exception.
  `Formula/clim.rb` installs clim itself from a digest-pinned stable source archive
  or HEAD; it is not a brew tool backend.
- Do not whitelist Python/Node releases or reject their prereleases. Delegate
  actual compatibility to uv/pnpm; keep manager API adaptations explicit.
  Refresh external source aliases for new plans without weakening managed-copy
  or existing-generation integrity checks.
- Optional per-tool `runtime` / `register --runtime` selects an existing absolute
  Python/Node path for uv/pnpm only; omission preserves old serialized intent and
  defaults. Never silently fall back, download runtimes or alter shared defaults.
  Child failures expose only fixed diagnostic categories, not child output.
- Configuration/state use strict YAML. Personal state is ignored; examples are
  trackable. `tools.yaml` is intent, `receipt.yaml`/`current` are installed facts,
    and `installed.yaml` is a rebuildable index. Preserve unknown user files/data.
- uv/pnpm registration defaults package and command to ID, retaining explicit
  overrides. URL registration calculates and pins omitted SHA-256 after validation;
  supplied digests remain supported. Binary/Bash require targets except the exact
  `https://herdr.dev/install.sh` Bash preset: default command is `payload/bin/herdr`
  and `HERDR_INSTALL_DIR={prefix}/bin`; explicit overrides and trust checks remain.
- `update --all` processes every registration, including missing and fixed-version
  tools; respect configured pins and verify matching installations before reporting up-to-date.
  All backends, including Bash, skip unchanged verified inputs; `install` explicitly reinstalls.

## Installation invariants

- Validate HTTPS sources, redirects, digests, paths, and extraction bounds.
  Freeze resolution before execution; verify new generations before activation,
  preserve the old one on failure, and recheck ownership during removal/recovery.
- Isolate manager configuration and bound child-process time, output, and groups.
  uv is wheel-only; pnpm verifies a script-free install before exact build grants.
- Bash requires a pinned digest and explicit trust after installer review;
  a calculated hash does not establish publisher identity. Execute a verified file
  with literal arguments. Private HOME is not a sandbox or reversible guarantee.
- Previews do not install or persist state. Batch failures return nonzero.
  URL registration previews may download to calculate the digest, without execution.
  Manager publication uses a bounded journal; real mutations recover it before
  loading environment state. Previews report pending recovery without repairing it.
  Use temporary test roots; real installs, user shell/state changes, commits,
  pushes, and publication require authorization.

## Verification

Add regression tests for behavior changes. Before delivering code changes, run:

```sh
cargo fmt --check
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo build --release --locked
```

Documentation-only changes need relevant link/example/syntax checks. Report
unavailable checks; fixtures do not prove live ecosystem compatibility.

## Documentation maintenance

- Canonical repository: `https://github.com/yang-wang11/homebrew-clim`.
  Source and the tap's `Formula/clim.rb` share this repository; Homebrew's tap
  name is `yang-wang11/clim`. Keep source URLs distinct from that tap name.
- English is the default in `README.md`; Chinese is in `README.zh.md`.
  `README.en.md` only retains a compatibility link. Update both README languages
  or the project changelog for every change.
- Check this file for accuracy on every change; edit it only when essential
  project facts, rules, or workflows change. Keep it concise, not a change log.
- Keep both READMEs concise and aligned; full usage and configuration belong in
  `docs/usage.md` and `docs/usage.en.md`. Use the current design in
  `docs/superpowers/specs/` and evidence in `docs/verification.md`;
  historical plans must not override newer requirements.
