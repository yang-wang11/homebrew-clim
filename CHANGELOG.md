# Changelog

## [Unreleased]

## [0.3.0] — 2026-12-31

- Improve `latest-compatible` runtime discovery to handle large `PATH` directories (such as `/opt/homebrew/bin` past 512 entries), deduplicate paths before the 32-probe cap, and inspect sibling Homebrew keg-only `opt/{node@,python@3}*/bin` directories when `candidates` is omitted.
- Clean up failed partial generation directories after failed installation attempts (with symlink-safe path re-verification) and prune old managed generations on activation (retaining the active generation plus two earlier managed generations for rollback while preserving unknown user files).
- Add `clim register <id> --update` (and `--clear-runtime`) for safe in-place registration edits without changing backends or dropping omitted fields (including `allow_builds` and matching `source` subfields), reject unused `--format`/`--asset-template` flags, and reset Bash script trust on URL/digest changes unless `--allow-script` is explicitly passed again.
- Render human-readable tables and summaries by default for `list`, `status`, `install`, and `update`, with coordinator-only stderr progress lines during batch runs; preserve compact `--json` output with no stderr progress for automation.
- Add bounded `.zip` archive support (`--format zip` and automatic `.zip` detection for GitHub Releases / metadata feeds), rejecting symlinks, encrypted entries, special Unix modes, traversal paths, and excessive expansion.
- Add MIT `LICENSE`, ignore `.DS_Store` in `.gitignore`, split `src/cli.rs` into focused submodules, and add GitHub Actions workflows for macOS CI (`.github/workflows/ci.yml`) and Homebrew bottle building/publishing (`.github/workflows/release-bottles.yml`).

## [0.2.0] — 2026-12-28

- Add opt-in `latest-compatible` runtime selection shared by uv/Python and pnpm/Node, with bounded existing candidates, isolated compatibility-only retries and actual runtime receipts. Re-evaluate candidates on tool updates while preserving fixed paths, configuration intent, build restrictions and old installations on failure.
- Add read-only `clim install --list [id]` with installation/version/runtime columns and `--json`, without initialization, runtime probes, recovery or registry requests.
- Make the repository's release contract explicit: verified source push, immutable version tag and GitHub Release, followed by a validated stable Formula update and remote confirmation. Distinguish stable upgrades from HEAD-to-stable migration.

- Explicitly replace the earlier `v0.2.0` Release/tag at the owner's request, preserving Git history. Publish a new verified archive and Homebrew `revision 1`; this is a one-time exception, not permission to move future published tags.
- Share a maximum of ten installation workers across binary, uv, pnpm and trusted Bash tools for install-all, update-all and bare setup, with serial state publication and independent failures.
- Support optional per-tool existing Python/Node selection through `register --runtime` or YAML `runtime`, without changing shared defaults or downloading runtimes.
- Report safe installation-failure categories and the selected Python while keeping child output and credentials hidden. Preserve wheel-only installation and exact native-build grants.
- Expand bilingual package, alias and command registration guidance, including Graphify and Antigravity.
- Publish the first stable source release; Homebrew packaging follows the immutable source tag. No prebuilt bottles are supplied.
