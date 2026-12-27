# Install clim with Homebrew

[中文](homebrew.md) | [English](homebrew.en.md)

`Formula/clim.rb` installs **clim itself**, not a brew tool backend. It requires macOS; Homebrew supplies Rust for the build, and Cargo uses the lockfile.

**This is a HEAD Formula fetching GitHub's `main`. The corresponding source must first be published for installation to work; no source, public tap or binary release was published in this change.** No stable-version URL or archive digest is invented.

## Local tap

Run from the repository root. Create the local tap first; skip the first line if it already exists. This does not create a remote repository.

```sh
brew tap-new --no-git yang-wang11/clim
tap_dir=$(brew --repository yang-wang11/clim)
if [ -e "$tap_dir/Formula/clim.rb" ] || [ -L "$tap_dir/Formula/clim.rb" ]; then
  printf '%s\n' 'Existing formula: review it before replacing.' >&2
else
  cp Formula/clim.rb "$tap_dir/Formula/clim.rb"
  brew install --HEAD yang-wang11/clim/clim
fi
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

## Update clim

The current HEAD installation checks upstream commits for updates. A local tap does not automatically receive the maintainer's Formula changes; synchronize a reviewed copy yourself:

```sh
brew update
brew upgrade --fetch-HEAD yang-wang11/clim/clim
clim --version
```

After a stable release and public tap are published, users can run `brew tap yang-wang11/clim` and `brew install yang-wang11/clim/clim`, then update with `brew update` and `brew upgrade yang-wang11/clim/clim`. See [release publishing](releasing.en.md) for maintainer steps. To switch from HEAD to stable, uninstall clim first, then install stable; `~/cli` is retained.

## Uninstall

```sh
brew uninstall clim
```

Homebrew uninstall removes clim, not `~/cli`, tool data or managers under `~/.local/bin`.

## Verification boundary

The installed Homebrew loaded the Formula; corresponding CLI checks passed against the local release build in a temporary HOME. Missing Homebrew test dependencies (`minitest` / `mutex_m`) prevented completion of its test block; a full remote-HEAD installation was not run. No public tap was created or published. A future stable release should provide its fixed version, archive URL and actual SHA-256.
