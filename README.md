# clim

[English](README.md) | [中文](README.zh.md)

A personal CLI manager: install tools through **bash, pnpm, uv, or binary**, with commands in `~/cli/bin`. Homebrew installs clim itself only.

## 1. Install with Homebrew

Supports macOS arm64/x86_64; Homebrew supplies Rust when building from source.
**The public repository is `yang-wang11/homebrew-clim`, containing both source and `Formula/clim.rb`.** Its Homebrew tap name remains `yang-wang11/clim`. Stable **0.3.0** (MIT licensed) uses the verified `v0.3.0` source archive (with optional macOS bottles built by GitHub Actions once published for that release). If you previously used `tap-new --no-git`, first follow the [local-tap migration](docs/homebrew.en.md#replace-an-earlier-local-tap). For a fresh installation:

```sh
brew tap yang-wang11/clim
brew install yang-wang11/clim/clim
brew list --versions yang-wang11/clim/clim
command -v clim
clim --version
```

Success means Homebrew lists clim, `clim --version` prints `clim 0.3.0`, and `command -v clim` resolves to the Homebrew entry. If it resolves to an old `~/cli/bin/clim`, inspect PATH and that link instead of overwriting it. Development installation remains available with `brew install --HEAD yang-wang11/clim/clim`; switching an existing HEAD installation to stable is explicit. See [installation and verification limits](docs/homebrew.en.md).

## 2. Initialize

```sh
clim setup --dry-run
clim setup
clim status
export PATH="$HOME/cli/bin:$HOME/.local/bin:$PATH"
```

`setup` creates missing directories with mode `0755`, preserving existing permissions; uv/pnpm default to `~/.local/bin`, and registered tool entries use `~/cli/bin`. Verified same-version managers and unchanged tools are skipped. It does not edit shell profiles or install Python/Node.
Success means exit code 0, uv/pnpm marked `ready` in `status`, and `config_file` pointing to `~/cli/tools.yaml`. Missing Python/Node does not block directory creation or standalone manager installation, but registered tools needing them fail and make bare `setup` return nonzero; see [runtime selection](docs/usage.en.md#environment-preparation). Use `clim setup binary` for initialization only. The PATH setting applies only to the current terminal.

## 3. Install tools

Workflow: **register → preview → install → check version**. `register` does not install; register each ID only once. `setup` installs all registrations; `install <id>` installs one. uv/pnpm package and command names default to ID; use `--package` / `--command` only for overrides.

See [registration details](docs/usage.en.md#registration-id-package-and-exported-commands) for scoped packages (`@tobilu/qmd`), different package/command names (`graphifyy` / `graphify`) and Bash command targets (`agy`). `--allow-script` grants trust, not a command entry; arbitrary Bash installers also need `--command`.
uv/pnpm tools can select an existing Python/Node independently with `register --runtime /absolute/path`, or update an existing ID in place with `register <id> --update` (`--runtime`, `--runtime-policy`, `--clear-runtime`, `--version`, etc.). Fixed paths never fall back, and runtimes are never downloaded automatically. See [Graphify and safe diagnostics](docs/usage.en.md#per-tool-runtime-and-safe-installation-diagnostics).
**0.3.0 features:** `register <id> --update` / `--clear-runtime` edit existing registrations in place, `binary` supports bounded `.zip` archives alongside `raw`/`tar`/`tar-gz`, `list`/`status`/`install`/`update` render human-readable tables and stderr progress by default (`--json` stays compact JSON), failed candidate generations are cleaned up, and activation retains the active generation plus two earlier rollback generations. Opt into `register --runtime-policy latest-compatible` to re-evaluate existing Python/Node candidates (including large `PATH` directories and Homebrew keg-only `opt` paths) on tool updates; `clim install --list [id]` displays registration, installation status and version without installing. See [runtime policy](docs/usage.en.md#automatic-compatible-runtime-policy).
`install --all`, `update --all` and setup's tool phase prepare up to **10 tools concurrently across uv, pnpm, Bash and binary**, not ten per backend; activation and shared-state publication remain serial. See [batch concurrency](docs/usage.en.md#batch-installation-and-concurrency).

### bash: Herdr

Review the installer and its subsequent downloads first:

```sh
clim inspect-script https://herdr.dev/install.sh --json
```

Authorize only after review. Registration downloads, calculates and pins SHA-256 automatically; no manual digest is needed. A digest does not prove publisher identity. **Private HOME is not a sandbox; scripts retain your user permissions.**

```sh
clim register herdr --backend bash \
  --url https://herdr.dev/install.sh --allow-script
clim setup --dry-run
clim setup
"$HOME/cli/bin/herdr" --version
```

### pnpm: Prettier

Requires a working Node.js:

```sh
clim register prettier --backend pnpm
clim install prettier --dry-run
clim install prettier
"$HOME/cli/bin/prettier" --version
```

### uv: Ruff

Requires a working Python:

```sh
clim register ruff --backend uv
clim install ruff --dry-run
clim install ruff
"$HOME/cli/bin/ruff" --version
```

## Updates and further reading

Local code changes do not automatically update a Homebrew installation. During development, build and run `./target/release/clim` directly. After pushing to `main`, an existing HEAD installation can update with `brew upgrade --fetch-HEAD yang-wang11/clim/clim`.

Stable release flow: **change code and pass checks → bump the version, commit and push to `homebrew-clim` → publish a version tag and GitHub Release → update and push this repository's Formula (version, tag archive URL and actual SHA-256) → optionally run the bottle workflow → users run `brew update` and `brew upgrade yang-wang11/clim/clim`**. Source and tap share one repository; no second repository or Formula copy is needed. GitHub Actions runs macOS CI on push/PR (`.github/workflows/ci.yml`) and provides a manual bottle workflow (`.github/workflows/release-bottles.yml`). See the [release guide](docs/releasing.en.md).

Licensed under the [MIT License](LICENSE).

Use `clim list` for an overview, `clim list ruff` for details, and `clim status --verify` for integrity diagnostics. `init`, `check`, `info`, and `doctor` were removed: initialize with `setup` (`setup binary` without manager downloads), and preview installation with `install --dry-run`.

`clim update --all` processes every registration, installs missing tools, and respects fixed versions. Matching digests and configuration with verified installations report `up-to-date`, including Bash without rerunning scripts. Explicitly reinstall with `clim install <id>`.

- [Homebrew installation and upgrades](docs/homebrew.en.md): local taps, entry checks, updating and uninstalling clim.
- [Release publishing](docs/releasing.en.md): publish versions and a tap so users can update clim with `brew upgrade`.
- [Usage and configuration](docs/usage.en.md): binary, Hermes, YAML, runtimes, commands and troubleshooting.
- [Verification evidence](docs/verification.md) · `clim --help`
