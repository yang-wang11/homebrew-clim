# Publish releases and update through Homebrew

[Back to README](../README.en.md) · [中文](releasing.md) | [English](releasing.en.md)

Release flow: **source version → Git tag / GitHub Release → tap Formula → user upgrade**. Publishing a tag alone does not make Homebrew discover a new version.

The repository's `Formula/clim.rb` is currently HEAD-only. These are maintainer instructions, **not a claim that a release or public tap exists**. `0.1.1` is an example; replace it with the actual release version.

## 1. Publish the source version

1. Update the version in `Cargo.toml` and clim's own entry in `Cargo.lock`; record the changes.
2. Run the project checks on macOS:

   ```sh
   cargo fmt --check
   cargo test --locked
   cargo clippy --locked --all-targets -- -D warnings
   cargo build --release --locked
   ./target/release/clim --version
   ```

3. Review, commit and push the source to `yang-wang11/clim`. Exclude personal configuration and sensitive data.
4. Create and push a version tag for that commit, such as `v0.1.1`, then create its GitHub Release. Never move a published tag; use a new version for fixes.

## 2. Pin the archive and digest

Download the actual tag's source archive and calculate SHA-256. Stop on download failure; never use a placeholder digest:

```sh
VERSION=0.1.1
archive=$(mktemp "${TMPDIR:-/tmp}/clim-release.XXXXXX")
if curl --fail --location --proto '=https' --proto-redir '=https' \
  "https://github.com/yang-wang11/clim/archive/refs/tags/v${VERSION}.tar.gz" \
  --output "$archive"; then
  shasum -a 256 "$archive"
else
  exit 1
fi
```

Add stable-release metadata after `homepage` in `Formula/clim.rb`, replacing the version and digest:

```ruby
url "https://github.com/yang-wang11/clim/archive/refs/tags/v0.1.1.tar.gz"
version "0.1.1"
sha256 "REPLACE_WITH_THE_ACTUAL_ARCHIVE_SHA256"
```

Keep the existing `head`, dependencies, `fetch`, `install` and test block. Stable installation needs no `--HEAD`; the current Formula builds from source rather than supplying prebuilt bottles.

## 3. Publish and verify the tap

1. Create the public GitHub repository **`yang-wang11/homebrew-clim`**, with the updated Formula at **`Formula/clim.rb`**. Its Homebrew tap name is **`yang-wang11/clim`**.
2. Keep the project's Formula and tap copy aligned. Test stable installation and `brew test` in a local tap; once the version, archive and digest agree, commit and push the Formula to the public tap.
3. Verify the user installation flow in a clean macOS environment:

   ```sh
   brew tap yang-wang11/clim
   brew install yang-wang11/clim/clim
   brew test yang-wang11/clim/clim
   brew list --versions yang-wang11/clim/clim
   command -v clim
   clim --version
   ```

4. Once output matches the release version, remove `--HEAD` and the unpublished warning from README's installation instructions.

Each new source release must update its tag, archive URL, version, SHA-256 and published tap Formula. Changing only this project's Formula is insufficient: users read the tap. Use Formula `revision` only for packaging changes without a new source version.

## 4. User upgrades

Stable users run:

```sh
brew update
brew upgrade yang-wang11/clim/clim
brew list --versions yang-wang11/clim/clim
clim --version
```

HEAD users run `brew upgrade --fetch-HEAD yang-wang11/clim/clim` to check upstream commits without waiting for stable tags. To switch to stable, uninstall the HEAD installation first, then install stable; see the [installation guide](homebrew.en.md).

`brew upgrade` updates **clim itself**. Bare `clim setup` prepares uv/pnpm, then installs or updates all registered tools; `clim update --all` handles registered tools without preparing managers. Both tool-processing commands may execute authorized Bash installers; unchanged, verified installations are skipped. Upgrading clim requires neither deleting `~/cli` nor registering tools again.

References: [Homebrew Taps](https://docs.brew.sh/Taps) · [Formula Cookbook](https://docs.brew.sh/Formula-Cookbook) · [Manpage](https://docs.brew.sh/Manpage). These instructions were checked against official documentation; no release or tap was published, and full Homebrew installation testing was not performed.
