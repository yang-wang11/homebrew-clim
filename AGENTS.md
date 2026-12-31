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
  defaults. Fixed paths never fall back. Opt-in `runtime: {policy: latest-compatible}`
  / `register --runtime-policy latest-compatible` freezes up to eight existing
  candidates (scanning PATH directories including large directories and sibling
  Homebrew `opt/{node@,python@3}*/bin` keg-only paths when `candidates` is omitted);
  only initial installer runtime incompatibility permits another try.
  Keep a shared five-minute installer budget, fresh generations and actual winning
  receipt inputs; updates may reuse a verified matching lower candidate after newer
  ones fail. Failed candidate/preparation generations are cleaned up, and activation
  retains the active generation plus up to two earlier managed rollback generations
  without touching non-generation user files. Never download runtimes or alter
  shared defaults/configuration intent.
  Child failures expose only fixed diagnostic categories, not child output.
- `register <id> --update` updates an existing registration in place without
  changing its backend or dropping omitted fields (including `allow_builds`);
  `--clear-runtime` removes a tool's runtime override/policy. Changing a Bash
  script's URL or digest resets trust unless `--allow-script` is passed again.
- `install --list [id]` is read-only before initialization, without locks, recovery,
  registry requests or runtime probes. Show recorded installation/version/runtime;
  default output is a table and `--json` is structured. Reject `--all` in this mode.
- Default stdout for `list`, `status`, `install`, and `update` is human-readable
  tables/reports, and batch `install`/`update` emit coordinator-only progress lines
  on stderr; `--json` always emits compact structured JSON with no stderr progress.
- `binary` supports `raw`, `tar`, `tar-gz`, and bounded `zip` archives (rejecting
  symlinks, special modes, encrypted entries, traversal, and oversized expansion).
- Repository is MIT-licensed (`LICENSE`), ignores `.DS_Store`, and includes macOS
  CI (`.github/workflows/ci.yml`) plus manual Homebrew bottle publishing
  (`.github/workflows/release-bottles.yml`).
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

## Release contract

For an authorized source release, follow the [English release guide](docs/releasing.en.md)
or [Chinese release guide](docs/releasing.md). A release includes source, tag,
GitHub Release and this repository's stable Formula, not just a local version bump.

- Before publication, pass the Verification checks above, review the changes and
  exclude personal configuration and sensitive data. Keep `Cargo.toml`, clim's own
  `Cargo.lock` entry and `CHANGELOG.md` aligned with version `X.Y.Z`.
- Commit and push the reviewed source to the canonical remote, then create and
  push `vX.Y.Z` for that exact commit and publish its GitHub Release.
- Download that tag's actual source archive and calculate SHA-256. Update
  `Formula/clim.rb` with the matching archive URL, version and real digest;
  validate the archive and Formula. Never guess or use placeholder digests.
- Commit and push the Formula to `main` as a follow-up packaging change in the
  same release. Do not move a published source tag to include its own archive
  digest; use a new source version for source fixes.
- Synchronize both README languages and relevant release/installation guidance.
  Record verification evidence, whether clean-environment Homebrew install/test
  actually ran, and whether bottles were published; do not claim unrun checks.
  Distinguish stable-user upgrades from HEAD-to-stable migration; publishing a
  stable Formula does not establish that existing HEAD installs switch channels.
- Confirm the remote source/tag commit, published non-draft Release and remote
  Formula metadata agree before reporting publication complete. On any failure,
  stop and report the completed parts and blocker; a partial release is not complete.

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
