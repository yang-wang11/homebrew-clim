# Install clim with Homebrew

[中文](homebrew.md) | [English](homebrew.en.md)

`Formula/clim.rb` installs **clim itself**, not a brew tool backend. It requires macOS; Homebrew supplies Rust for the build, and Cargo uses the lockfile.

**The public `yang-wang11/homebrew-clim` repository contains both source and `Formula/clim.rb`; its tap name is `yang-wang11/clim`.** Stable 0.2.0 builds the version-pinned `v0.2.0` source archive with its actual SHA-256. The owner explicitly approved replacing the original 0.2.0; Homebrew `revision 1` distinguishes the replacement for upgrades. Optional HEAD installation builds `main`; neither supplies prebuilt bottles.

## Install

For a fresh installation, run the commands below without checking out source, creating a local tap or copying the Formula. If you previously ran `tap-new --no-git`, complete the migration below first.

```sh
brew tap yang-wang11/clim
brew install yang-wang11/clim/clim
```

No new `~/cli/bin/clim` link is needed after installation. Existing entries are not removed automatically; check `command -v clim` for the active version. Bare `clim setup` prepares uv/pnpm at the default `~/.local/bin`, then installs or updates all registered tools; tool entries remain in `~/cli/bin`.

```sh
command -v clim
clim --version
brew test yang-wang11/clim/clim
clim status
clim setup --dry-run
```

The Formula test checks version output, temporary-root initialization, listing and a Bash preview. It installs neither tools nor uv/pnpm and does not edit shell profiles. Explicitly running bare `clim setup` prepares managers and processes all registered tools, potentially executing authorized Bash installers. Use `clim setup binary` to initialize without installation.

## Replace an earlier local tap

A directory created by `tap-new --no-git` is not a Git clone and cannot fetch remote Formula changes through `brew update`. The following steps apply only to that old directory: back it up completely, then use normal untap and tap to clone the public repository. For an existing Git clone, inspect its status and remote first; do not overwrite local changes.

```sh
tap_dir=$(brew --repository yang-wang11/clim) || exit 1
if [ -d "$tap_dir/.git" ] || [ -f "$tap_dir/.git" ]; then
  git -C "$tap_dir" status --short
  git -C "$tap_dir" remote -v
else
  backup=$(mktemp -d "${TMPDIR:-/tmp}/clim-local-tap.XXXXXX") || exit 1
  if cp -R "$tap_dir/." "$backup/"; then
    printf 'Local tap backup: %s\n' "$backup"
    brew untap yang-wang11/clim && brew tap yang-wang11/clim
  fi
fi
```

If `brew untap` refuses because tools from this tap are installed, stop and retain the backup. Do not use `--force` or delete the tap directly; inspect the existing installation before deciding how to migrate. A normal tap's remote should be `https://github.com/yang-wang11/homebrew-clim`, with the Formula at `Formula/clim.rb`.

## Update clim

A normal Git tap receives remote Formula changes through `brew update`. Stable upgrades need no manual Formula copy:

```sh
brew update
brew upgrade yang-wang11/clim/clim
clim --version
```

For development, use `brew install --HEAD yang-wang11/clim/clim` and `brew upgrade --fetch-HEAD yang-wang11/clim/clim`. To switch an existing HEAD installation to stable, explicitly run `brew uninstall yang-wang11/clim/clim`, then `brew install yang-wang11/clim/clim`; `~/cli` is retained. Inspect your installed version before switching. See [release publishing](releasing.en.md) for maintainer steps.

## Uninstall

```sh
brew uninstall clim
```

Homebrew uninstall removes clim, not `~/cli`, tool data or managers under `~/.local/bin`.

## Verification boundary

The 0.2.0 source tag and GitHub Release were published, and the actual archive digest pins the stable Formula on `main` in a follow-up packaging commit. See [verification evidence](verification.md) for source tests and live temporary Graphify checks. These are not a complete clean-environment Homebrew install/test; that check remains unperformed. No actual user tap, installed clim or shell settings were changed. Earlier temporary-HOME Formula test attempts lacked `minitest` / `mutex_m` and are not passing evidence.
