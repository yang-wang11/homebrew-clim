# Publish releases and update through Homebrew

[Back to README](../README.md) · [中文](releasing.md) | [English](releasing.en.md)

Release flow: **source version → Git tag / GitHub Release → tap Formula → user upgrade**. Publishing a tag alone does not make Homebrew discover a new version.

The public repository is **`yang-wang11/homebrew-clim`**, containing both source and `Formula/clim.rb`; its Homebrew tap name remains **`yang-wang11/clim`**. GitHub Actions runs macOS CI on push and pull request (`.github/workflows/ci.yml`), and provides a manual bottle workflow (`.github/workflows/release-bottles.yml`) to build macOS bottles, upload them to the GitHub Release, and merge the `bottle do` block into `Formula/clim.rb`. Each release must use its own immutable version tag and actual archive SHA-256.

### Explicit 0.2.0 replacement

The owner approved replacing the earlier `v0.2.0` Release/tag with the unified
runtime-policy and install-listing source. The old tag and Release metadata are
backed up; Git commits and user data are retained. This is a one-time exception
to the immutable-tag rule below. The replacement Formula uses its actual archive
digest and `revision 1` so Homebrew distinguishes it from the original `0.2.0`.
Future source changes require a new version; do not reuse this exception.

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

3. Review, commit and push the source to `yang-wang11/homebrew-clim`. Exclude personal configuration and sensitive data.
4. Create and push a version tag for that commit, such as `v0.2.0`, then create its GitHub Release. Never move a published tag; use a new version for fixes.

## 2. Pin the archive and digest

Download the actual tag's source archive and calculate SHA-256. Stop on download failure; never use a placeholder digest:

```sh
VERSION=0.2.0
archive=$(mktemp "${TMPDIR:-/tmp}/clim-release.XXXXXX")
if curl --fail --location --proto '=https' --proto-redir '=https' \
  "https://github.com/yang-wang11/homebrew-clim/archive/refs/tags/v${VERSION}.tar.gz" \
  --output "$archive"; then
  shasum -a 256 "$archive"
else
  exit 1
fi
```

Add stable-release metadata after `homepage` in `Formula/clim.rb`, replacing the version and digest:

```ruby
url "https://github.com/yang-wang11/homebrew-clim/archive/refs/tags/v0.2.0.tar.gz"
version "0.2.0"
sha256 "6fc89b05ea62bd55b4d8784cc0efdced301b2714751cedb130b7bb9a7ded4ceb"
revision 1
```

The `revision 1` shown above applies to this approved replacement only. Keep the existing `head`, dependencies, `fetch`, `install` and test block. Stable installation needs no `--HEAD`; the current Formula builds from source rather than supplying prebuilt bottles.

The archive digest is calculated after the source tag exists. Publish the stable Formula on `main` as a **follow-up packaging commit**; never move the source tag to include its own archive digest. The tag fixes source, and the Formula on `main` references that tag.

## 3. Publish and verify the tap

1. Update `Formula/clim.rb` in **this repository**, without creating a second repository or maintaining a Formula copy. Check the archive, version and digest, and validate the Formula in a separate local test tap without overwriting a user's existing tap.
2. Commit the updated Formula as a follow-up packaging change and push it to `yang-wang11/homebrew-clim`'s `main`. `brew update` obtains this repository's Formula.
3. Verify the user installation flow in a clean macOS environment:

   ```sh
   brew tap yang-wang11/clim
   brew install yang-wang11/clim/clim
   brew test yang-wang11/clim/clim
   brew list --versions yang-wang11/clim/clim
   command -v clim
   clim --version
   ```

4. Synchronize both README languages with the verified source release and Formula metadata: remove `--HEAD` from stable-install commands while retaining explicit HEAD development instructions. Record whether a complete clean-environment Homebrew install/test actually ran; publishing metadata is not that check.

Each new source release must update its tag, archive URL, version and SHA-256, then push this repository's Formula. Use Formula `revision` only for packaging changes without a new source version. Pushing source or creating a Release alone does not modify the stable Formula.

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

References: [Homebrew Taps](https://docs.brew.sh/Taps) · [Formula Cookbook](https://docs.brew.sh/Formula-Cookbook) · [Manpage](https://docs.brew.sh/Manpage). The 0.2.0 source release was published and its actual archive was checked; full clean-environment Homebrew installation testing remains unperformed. See [verification evidence](verification.md). Committing packaging is not proof of a successful user installation.
