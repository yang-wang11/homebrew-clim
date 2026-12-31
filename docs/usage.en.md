# Usage and configuration reference

[Back to README](../README.md) · [中文](usage.md) | [English](usage.en.md)

Full command, configuration, and safety details are kept here. See the [README](../README.md) for a quick start and [AGENTS.md](../AGENTS.md) for development rules.

## Basic operations

### 1. Build, initialize, and configure PATH

Requires Rust 1.94 or newer. V1 targets macOS arm64/x86_64.

See [Homebrew installation](homebrew.en.md) to install clim itself, not a brew tool backend. The public `yang-wang11/homebrew-clim` repository contains both source and Formula; its tap name is `yang-wang11/clim`. The current HEAD Formula builds `main`. Migrate any earlier `tap-new --no-git` directory using the installation guide first.

```sh
cargo build --release --locked
./target/release/clim --help
./target/release/clim setup binary

# Run from the repository root. Preserve existing files, directories, and links.
if [ ! -e "$HOME/cli/bin/clim" ] && [ ! -L "$HOME/cli/bin/clim" ]; then
  ln -s "$PWD/target/release/clim" "$HOME/cli/bin/clim"
fi
export PATH="$HOME/cli/bin:$HOME/.local/bin:$PATH"
clim --version
```

`setup binary` only creates `~/cli` and its initial configuration, without downloading managers. It does not modify shell profiles, initialize a Git repository, or install clim itself. After checking the PATH setting, you can manually add the `export` line to your shell configuration. The symlink points to this repository's build artifact; recreate it if you move the repository.

Put `~/cli/bin` first to prefer clim-managed commands. An existing tool with the same name in `~/.local/bin` is preserved, not automatically adopted. Without changing PATH, use `"$HOME/cli/bin/<command>"` directly.

If you do not want to create a command entry, replace `clim` in the examples below with `./target/release/clim`.

### 2. Prepare backends by distribution format

| CLI distribution | Backend | Preparation |
| --- | --- | --- |
| Executable file, tar, tar.gz, or zip for the current platform | `binary` | No language toolchain required; use this for Go/Rust tools with suitable release artifacts too |
| Python CLI package | `uv` | Run `setup uv` to install the manager; Python is also required |
| Node.js CLI package | `pnpm` | Run `setup pnpm` to install the manager; Node is also required |
| HTTPS Bash installer | `bash` | `/bin/bash`, installer review and explicit execution permission; registration pins the digest automatically |

Install latest stable managers from official GitHub Releases by default, or explicitly select existing managers by absolute path without downloading:

```sh
clim setup --dry-run             # Preview managers and registered tools without installs or directories.
clim setup                       # uv/pnpm default to ~/.local/bin; tools to ~/cli/bin.
clim status                      # Read-only uv, pnpm, Python, Node, Bash report.
clim setup uv                    # Install only latest uv.
clim setup pnpm                  # Install only latest pnpm.

# Do not install managers; replace these placeholders with actual program paths.
clim setup uv --manager /absolute/path/to/uv --runtime /absolute/path/to/python3
clim setup pnpm --manager /absolute/path/to/pnpm --runtime /absolute/path/to/node
```

Do not install every backend in advance. Initialize before first use: `setup binary` installs no managers, while `setup bash` initializes and checks system Bash. Missing Python/Node does not prevent default manager installation, but installing tools with those backends still needs a runtime. Select one with `--runtime`, or privately install it using the `bootstrap.yaml` configuration below.

Complete release distributions remain under the management root's `managers/`; `~/.local/bin/uv` and `pnpm` link to managed copies. After resolving latest stable releases, bare `setup` reports `up-to-date` for managed same-version managers whose entries and runtime inputs verify unchanged, without downloading or changing generations. Otherwise it installs a new generation, replaces only this root's recorded and verified entries, and retains older generations. Single-backend `setup uv/pnpm` retains its reinstall behavior. Existing user files and unknown links are never overwritten. On conflict, use `--manager` to select an existing program or resolve the conflict yourself. Shell profiles are not modified.

Default `setup` uses at most two workers to resolve, download, verify and unpack uv/pnpm concurrently, then publishes entries and environment records serially. Each publication reloads state and merges only its backend, preserving the other backend and rejecting selected-state changes made during preparation. One failure does not stop the other installation; results remain in uv/pnpm order and overall failure returns nonzero. Network waits overlap, but slow downloads still affect total time; no fixed speedup is guaranteed. `--dry-run` reads metadata concurrently without artifact downloads or state writes. Single-backend, explicit-path and bootstrap usage is unchanged.

Bare `setup` then processes every registered tool, respecting fixed versions and verifying unchanged installations before skipping them. Tool results appear in `tools.results`; a manager failure does not stop independent tool attempts, and any failure makes overall setup nonzero. Tool commands default to `~/cli/bin`, or `<root>/bin` with `--root`; actual files remain in separate generations for updates and rollback. uv/pnpm entries still default to `~/.local/bin`, without additional path arguments. `setup binary` still only initializes; explicit backend preparation does not install every tool.

Initial `setup --dry-run` can preview language tools before managers are installed, but still validates existing or selected Python/Node. It neither downloads managers, executes installers, invents manager identities nor writes environment state. Manager-directory conflicts do not block independent tool attempts; damaged or unsafe-to-recover publication journals still stop real setup.

Real `setup` creates a missing management root and its `bin`, `tools`, `state`, `cache`, `managers`, `runtimes` and `data` directories. Manager installation also creates missing `~/.local/bin` before network requests. New directories receive mode `0755` even under a restrictive umask; existing permissions remain unchanged. Unknown entries, symbolic links and unwritable directories produce errors, without privilege escalation or mode `777`. `--dry-run` creates no directories and changes no permissions.

Manager publication synchronizes managed files and directories before writing bounded `state/manager-transaction.yaml`. After interruption, a real mutation completes or cancels publication according to the actual entry. Journal, environment state and entry must match; user replacements and unknown links are not overwritten. Both journal and recovered state are limited to 2 MiB. `--dry-run` does not repair pending transactions, and `status --verify` reports them; retain journals for recovery rather than deleting them manually.

Hard links in official manager archives may reference only regular files from that same archive. Extraction materializes independent copies and counts them against the size limit. Escaping targets, link chains, and symbolic links remain rejected. Ordinary tool and bootstrap archives still reject all links.

`status` works before initialization, makes no network requests, and neither installs nor changes persistent state. It reports paths, versions, managed/configured flags, and backend readiness. `missing` / `unavailable` mean absent or not runnable; `changed` means a managed file changed; `unsupported` means the current manager adapter does not support that version. Version probes run with a temporary HOME, not a sandbox for external programs. A ready manager does not imply a ready Python/Node runtime or compatibility with every package.

`status --verify` also checks PATH, pending transactions, configuration, receipts, command targets and public entries, returning `issues` / `healthy` without repairs. Missing or invalid configuration retains the dependency report and adds issues. `healthy` covers these integrity checks, not the readiness reported in `backends`. Diagnostic issues alone do not change the exit status; inspect `healthy`.

The `config_file` field is the absolute path to `tools.yaml` in the selected management directory: `$HOME/cli/tools.yaml` by default, or inside `--root` when supplied. Both normal and `--json` output include it, even before the file exists; `initialized` indicates whether the configuration file exists.

Manager updates never downgrade a failed-verification managed runtime into an external program. Environment kind mismatches are rejected before execution. Before initialization, pnpm probes use the selected or PATH-discovered Node. `setup binary` / `setup bash` reject language program paths and bootstrap options without creating state.

### 3. Install CLI tools by backend

Run these examples separately; you do not need every backend. `register` writes only `tools.yaml`, without installing a package. Do not register an ID twice: use `install` or `update` for existing tools, and edit configuration to change a registration. Repeat `--command` for multiple exports, using `PUBLIC_NAME` or `PUBLIC_NAME=ORIGINAL_COMMAND/RELATIVE_PATH` as appropriate for the backend.

uv/pnpm default both package and command to ID. Use `--package` / `--command` only for different package names, scoped packages or export aliases. binary/bash still require explicit command targets, except the exact official Herdr script URL supplies installation variables and command paths. Arbitrary archive and installer paths are not guessed. With `--url`, omitting `--sha256` downloads and hashes the content, then stores the digest in strict YAML. Later installations verify it and never automatically accept changed content. Existing digest arguments remain supported; supplying one keeps registration offline. `register --dry-run` shows defaults and the digest without saving configuration; automatic hashing requires network access. The calculated digest pins the first download, not publisher identity. `--metadata` / `--repo` resolution is unchanged.

#### Registration: ID, package and exported commands

Choose these three names independently:

| Field | Meaning | Example |
| --- | --- | --- |
| Positional `<id>` | Key in `tools.yaml`; use it with `install`, `update` and `list` | `graphify` |
| `--package` | Registry distribution to install; defaults to ID for uv/pnpm | `graphifyy` or `@tobilu/qmd` |
| `--command NAME=TARGET` | Public command in `<root>/bin` and the package command or installed file it launches | `graphify=graphify` or `agy=home/.local/bin/agy` |

- uv/pnpm: `TARGET` is the package's actual executable name, not a filesystem path. If no `--command` is supplied, clim exports `ID=ID`; `--package` alone does not discover or change that command name. Check the package's documented commands, Python console entry points or npm `bin` metadata.
- Bash: `TARGET` is a file path relative to the installation generation. It must stay inside that generation. Do not use an absolute path, `~/cli/bin`, or a shell command string.
- Supplying any `--command` replaces the default export set. Repeat it for every command you want, including the original command if you also need it. Export names must be unique across registrations; `clim` is reserved. `--command NAME` is shorthand for `NAME=NAME`, not executable discovery.
- `register` requires initialized configuration, but does not require the package to be installed. Use `clim setup binary` for initialization without manager downloads, or prepare the selected backend as below. Registration does not check that the declared executable exists; installation does. It does not add `<root>/bin` to PATH; a same-named command elsewhere on PATH is not proof that clim installed it.
- Register a new ID once. For an existing ID, inspect `clim list <id>`, update it in place with `clim register <id> --update ...` (or edit that entry in `tools.yaml` while preserving other entries), then preview and install/update. Do not unregister an installed tool just to change its package, version, runtime, or exports.
- `--version` defaults to `latest`; uv/pnpm also accept an exact package version. Do not pass an `npm install` or `pip install` command string, or their global-install flags, to clim.

#### uv: register Python CLI packages

Have a working Python first. `setup uv` installs the uv manager, not Python. To select an interpreter, use `clim setup uv --runtime /absolute/path/to/python3`.

```sh
clim setup uv --dry-run
clim setup uv
clim status
clim register ruff --backend uv
clim install ruff --dry-run
clim install ruff
"$HOME/cli/bin/ruff" --version
```

For `graphifyy`, the distribution name differs from the command. Export `graphify` by using it as the ID:

Do not substitute `pnpm install graphify`: npm's `graphify@1.0.0` is a random-graph library with no `bin` command entry, not the Python CLI distributed as `graphifyy`. A successful dependency installation therefore provides no `graphify` executable; changing PATH or adding a global flag does not fix the package mismatch. Do not automatically remove that dependency from an unknown project.

```sh
clim setup uv
clim register graphify --backend uv --package graphifyy
clim list graphify
clim install graphify --dry-run
clim install graphify
"$HOME/cli/bin/graphify" --help
```

If `clim list graphify --json` already shows backend `uv`, package `graphifyy` and `installation: null`, registration is correct but installation has not happened. Skip the setup/register lines above and continue with the installation preview and actual install. Registering the same ID again is an error; inspect any existing installation before changing its registration.

#### Per-tool runtime and safe installation diagnostics

From clim 0.2.0, `register --runtime /absolute/path` selects an **existing** Python for an uv tool or Node for a pnpm tool. It does not change other tools' defaults, install runtimes or silently retry with a different interpreter. Without this option, existing setup/default selection is unchanged. Binary and Bash registrations reject it. Upgrade older clim before adding the optional YAML `runtime` field.

For example, Graphify's `graphifyy==0.9.134` failed under Python 3.15 because its dependencies had no compatible wheels; the same wheel-only installation succeeded with an existing Python 3.13. Check that the path below exists on your machine, then use this alternative registration for a **new** ID:

```sh
clim register graphify --backend uv --package graphifyy \
  --runtime /opt/homebrew/bin/python3.13
```

For an already registered ID, update it in place with `clim register graphify --update --runtime /opt/homebrew/bin/python3.13` (or `--runtime-policy latest-compatible`, or `--clear-runtime` to return to the backend default), or edit its existing entry in `~/cli/tools.yaml` instead of registering it again or changing the uv backend's default for every tool:

```yaml
graphify:
  backend: uv
  version: latest
  package: graphifyy
  runtime: /opt/homebrew/bin/python3.13
  commands:
    graphify: graphify
```

Keep this entry under the existing `tools:` mapping and preserve other settings. Run `clim install graphify --dry-run`, then `clim install graphify` and `"$HOME/cli/bin/graphify" --help`. A preview validates the runtime but does not run the package resolver's dependency installation. Installation failures report the selected Python and a fixed safe category (wheels, Python requirement, dependency resolution, download or access); unclassified errors still hide child stdout/stderr. Do not disable wheel-only builds or expose credentials to get more detail.

The same option applies to pnpm: `clim register qmd --backend pnpm --package @tobilu/qmd --runtime /absolute/path/to/node`. It cannot make an incompatible package compatible; native build grants remain exact and explicit.

If you need both provided commands, replace the registration line above with this alternative; do not register `graphify` twice:

```sh
clim register graphify --backend uv --package graphifyy \
  --command graphify --command graphify-mcp
```

To use a different public name, another alternative is `--command my-graphify=graphify`: `install graphify` still selects the registration, while `my-graphify` launches the tool. Only that alias is exported unless you also supply `--command graphify`. Python/package requirements still apply; uv's wheel-only installation may fail for a dependency requiring a source build. Registration success is not proof of package compatibility.

#### Automatic compatible runtime policy

The updated 0.2.0 release includes this opt-in feature; upgrade the earlier 0.2.0 installation using Homebrew `revision 1`. Fixed `runtime` strings never switch automatically; omission retains existing defaults. For a **new** uv or pnpm registration, choose one alternative:

```sh
clim register ruff --backend uv --runtime-policy latest-compatible
clim register prettier --backend pnpm --runtime-policy latest-compatible
```

`--runtime-policy` and `--runtime` are mutually exclusive. For existing IDs, update them in place with `clim register <id> --update` (preserving omitted fields such as `allow_builds`; changing a Bash URL/digest resets `--allow-script` trust) or edit their `runtime` field in `tools.yaml`:

```sh
clim register graphify --update --runtime-policy latest-compatible
clim register graphify --update --clear-runtime
```

```yaml
runtime:
  policy: latest-compatible
  # Optional: restrict selection to these existing absolute paths.
  candidates:
    - /opt/homebrew/bin/python3.15
    - /opt/homebrew/bin/python3.13
```

For pnpm, supply Node paths instead. Omit `candidates` to discover the current/configured runtime, versioned Python/Node entries in bounded `PATH` directories (including large directories such as `/opt/homebrew/bin`), and sibling Homebrew keg-only `opt/{node@,python@3}*/bin` directories. Discovery deduplicates paths before probing up to 32 paths and retains at most eight distinct candidates, newest numeric release first; final releases precede prereleases of the same release. It is not an exhaustive scan of all runtime installations. Explicit inventories must contain 1–32 paths; unavailable candidates are skipped, not downloaded.

Installation resolves the target package version once, freezes runtime identities, and tries fresh isolated generations with a shared five-minute installer budget. Failed candidate or installation generations are cleaned up automatically, and activation retains the active generation plus up to two earlier managed rollback generations while preserving any non-generation user files. Only an initial uv Python/wheel or pnpm Node-engine incompatibility permits another candidate. Network, access, unknown, integrity, export and authorized-build failures stop that tool immediately. Build permissions stay unchanged. The ten shared tool workers and serial activation remain in force.

`install`, `update --all` and setup's tool phase use this policy. `update <id>` still skips missing or pinned tools. Every applicable update reassesses newer candidates, even for the same package version; verified matching installations can be reused after newer candidates fail compatibility. New package versions are rechecked. Only successful installation/export verification activates the new receipt; failure preserves the old installation. Rollback uses its retained runtime identity, not today's preferred version. Installation checks do not prove all third-party command behavior.

**`tools.yaml` keeps the policy and is not rewritten with runtime paths.** Receipts record actual paths, versions and identities. Upgrading clim itself does not upgrade installed tools. Previews report candidate runtimes with `runtime_compatibility: untested` and do not install dependencies. Older clim cannot read the new policy mapping; revert it to a fixed path or omit the field before downgrading.

#### pnpm: register npm CLI packages

Have a working Node first; `setup pnpm` does not install Node. To select a runtime, use `clim setup pnpm --runtime /absolute/path/to/node`.

```sh
clim setup pnpm --dry-run
clim setup pnpm
clim status
clim register prettier --backend pnpm
clim install prettier --dry-run
clim install prettier
"$HOME/cli/bin/prettier" --version
```

Convert `npm install -g @tobilu/qmd` into a pnpm-backed clim registration, using the package's actual `qmd` executable:

```sh
clim setup pnpm
clim register qmd --backend pnpm --package @tobilu/qmd
clim list qmd
clim install qmd --dry-run
clim install qmd
"$HOME/cli/bin/qmd" --help
```

For an alias, replace the registration line with `clim register qmd --backend pnpm --package @tobilu/qmd --command notes=qmd`. You still manage ID `qmd`, but invoke `notes`; add `--command qmd` too if both public commands are needed. Scoped npm package names belong in `--package`, not the ID. clim installs isolated tool generations, not an npm/pnpm global installation, and does not import an existing global installation.

The uv backend accepts only distributions that need no source build; pnpm disables package installation scripts by default. Review any required builds before granting exact `allow_builds` permissions. Do not widen permissions merely to bypass failures; clim never falls back to npm. These steps describe installation, not compatibility with every package or runtime combination.

For qmd and other packages, check the selected release's Node requirement and native dependencies. A successful `register` or `--dry-run` does not prove those dependencies will install. Required build permissions are edited under that tool's YAML `allow_builds`, with exact dependency names and versions; there is no `register --allow-builds` option. See [pnpm build permissions](#pnpm-build-permissions).

#### bash: declare the installed file and authorize the script

`clim setup bash` checks system `/bin/bash`; it does not install another package manager. Review the script and its child downloads with `inspect-script`, then explicitly authorize with `--allow-script`. Registration calculates the digest automatically; no copying is needed. Do not execute `curl … | sh` directly. The “Bash / curl installers” section below contains a complete Herdr example and Hermes configuration.

`--allow-script` authorizes execution; it does **not** declare or discover an executable. Except for the exact Herdr preset, you must supply `--command NAME=RELATIVE_PATH`. `declare at least one command` means that this export declaration is missing, not that an installed package was searched and found empty. See [Antigravity](#antigravity-id-and-command-name-differ) for an installer whose command name differs from its registration ID.

#### binary: install an existing release artifact

Binary registration examples: `example.org` and `acme/demo` are placeholders that must be replaced before use. Direct URLs calculate and pin the digest automatically; use `--sha256` to supply a trusted publisher digest when available.

```sh
# A raw file is unpacked with the fixed name artifact.
clim register demo-url --backend binary \
  --url https://downloads.example.org/demo \
  --command demo-url=artifact

# Archive paths are relative to the unpacked payload, not ~/cli/bin.
clim register demo-tar --backend binary \
  --url https://downloads.example.org/demo.tar.gz \
  --format tar-gz --command demo-tar=bin/demo

# Version metadata supplies the current platform's URL, format, and digest.
clim register demo-meta --backend binary \
  --metadata https://updates.example.org/demo.json --command demo-meta=bin/demo

# Exactly one release asset must match. Supply --sha256 if the asset lacks a digest.
clim register demo-release --backend binary --repo acme/demo \
  --asset-template 'demo-{tag}-{os}-{arch}.tar.gz' --command demo-release=bin/demo
```

### 4. Daily management

`update --all` processes every registration in `tools.yaml`: it installs missing tools, updates existing ones to match configuration, and processes fixed versions without overriding them to `latest`. Every backend reports `up-to-date` without reinstalling or rerunning scripts when the source digest, target version and installation configuration match, and receipt, command-target and public-entry verification passes. Any failure returns nonzero while processing continues for other tools. Preview with `clim update --all --dry-run`, which neither installs nor writes state. A Ruff executable installed elsewhere on PATH does not count as a clim-managed installation; managed installation does not automatically take over unknown entries.

Single-tool commands retain their original semantics: `register ruff ...` → `install ruff` → `update ruff`. `update <id>` reports `not-installed` for missing installations and `pinned` for fixed versions; use `install <id>` to install once or apply fixed configuration.

Use these commands as needed, not as one sequential script. Rollback requires an earlier retained generation.

```sh
clim install --all --dry-run --json
clim install --list
clim install --list ruff --json
clim update --all
clim list
clim list ruff
clim status
clim status --verify
clim rollback ruff
clim uninstall ruff
clim unregister ruff
```

| Command | Behavior and limits |
| --- | --- |
| `setup [backend]` | Create directories, prepare default uv/pnpm and install every registration; explicit backends only prepare that backend, `setup binary` only initializes; optional program paths or bootstrap manifest |
| `status` | Read-only dependency versions, paths, configuration and backend readiness; no initialization required |
| `register <id> ...` | Register without installing; add `--update` to edit an existing registration in place (`--clear-runtime` removes a runtime override/policy); uv/pnpm default package and command to ID, binary/bash need command targets |
| `install <id> / --all` | Prepare a new generation and activate after verification; also supports reinstallation |
| `install <id> / --all --dry-run` | Resolve and report installed/target versions without installing or persistent writes |
| `install --list [id]` | Read-only table of registrations, installation status/version and recorded runtime; `--json` for structured rows |
| `update --all` | Process every registration, installing missing tools and applying configuration including fixed versions; verified unchanged installations are not reinstalled |
| `update <id>` | Update an installed single tool configured with `latest`; otherwise report `not-installed` / `pinned` |
| `list [id]` | Without ID show an overview; with ID show registration, source and the full receipt |
| `status --verify` | Check PATH, pending transactions, installed commands, and receipts; inspect `issues` / `healthy` |
| `rollback <id>` | Select and verify the nearest earlier retained generation, without downloading |
| `uninstall <id>` | Remove managed entries and the active pointer; retain registration, generations, and data |
| `unregister <id>` | Remove registration; uninstall first if currently installed |
| `inspect-script <url>` | Download and show a script and digest for review, without execution |

Installation/update actions require either one ID or `--all`, never both. The separate `install --list [id]` mode accepts an optional filter, rejects `--all`, and works before initialization. It reports recorded facts without acquiring a mutation lock, recovering journals, probing runtimes or contacting registries; use `status --verify` for integrity checks. Batch failures do not stop other tools from being reported; any failure makes the overall exit status nonzero. A `planned` installation preview is not proof of installation success or runtime compatibility.

#### Batch installation and concurrency

- `clim install --all` prepares tools **concurrently, with at most 10 workers shared by uv, pnpm, Bash and binary**. Backends are not processed in serial groups, and the limit is ten overall, not ten per backend. Resolution, downloading, backend installation and generation verification can overlap. It explicitly installs/reinstalls tools; use `update --all` to skip verified unchanged installations.
- `clim update --all` and the tool-installation phase of bare `clim setup` use the same bounded worker pool. A per-tool failure is recorded and other tools continue; the overall command returns nonzero. Global initialization/lock/recovery failures can stop the command before workers start.
- One coordinator activates completed generations serially, preserving the shared journal, public links and installation index. Completion and activation order may differ from ID order; the returned results remain sorted by ID. A single tool uses one worker; an empty batch uses none.
- Bare `setup` first prepares the fixed uv/pnpm manager pair with at most two workers and publishes their state serially, then starts the tool pool. These phases do not overlap. The tool limit is fixed at 10, with no `--jobs` / `--parallel` flag; package-manager internal workers are not counted by this limit. Do not start multiple clim mutations against the same root: the mutation lock still rejects overlapping commands.

Installation previews report pending manager-publication or installation transactions without repairing or rewriting state. Inspect with `status --verify`; the next real mutation attempts recovery.

The old `init`, `check`, `info`, and `doctor` entries were removed; use `setup binary`, `install --dry-run`, `list <id>`, and `status --verify`, respectively. Configuration and receipts need no migration; scripts calling old commands must be updated.

To pin a version, run `clim register <id> --update --version <exact-version>` (or edit the tool's `version` in `tools.yaml` to a quoted exact version), then run `install <id> --dry-run` and `install <id>`, or use `update --all` to apply configuration in bulk. Only single-tool `update <id>` skips pinned tools. Set it back to `"latest"` to resume latest-version selection. There are no separate `pin` / `unpin` commands.

### 5. Global options and separate management roots

| Option | Meaning |
| --- | --- |
| `--root <path>` | Management directory; defaults to `$HOME/cli`, not the current working directory |
| `--dry-run` | Preview without persistent writes or executing installation artifacts; may read network metadata |
| `--json` | Compact JSON for automation (no stderr progress lines); normal output uses human-readable tables/reports for `list`, `status`, `install`, and `update` (with stderr progress on batches) and indented JSON for other commands |

```sh
# Keep testing separate from ~/cli; pass the same --root to subsequent commands.
ROOT="$HOME/cli-test"
clim --root "$ROOT" setup binary
clim --root "$ROOT" list --json
export PATH="$ROOT/bin:$PATH"
```

`--root` changes configuration and managed-copy storage, not default manager entries in `$HOME/.local/bin`. A separate root alone does not isolate a real `setup` test; use a temporary HOME too. `setup --dry-run` creates no root or entries, but reads official release metadata.

## Environment preparation

Python and Node have **no clim version whitelist or upper limit**, including prereleases. clim uses the selected runtime; uv's interpreter/package checks and pnpm's `engineStrict` checks determine real compatibility. A new runtime release alone is not a reason to reject setup or installation. There is no one-to-one runtime/manager version pairing.

The implemented manager adapters are uv **0.14.x** and pnpm **>=10.19 <11 or >=12.23 <13**. Default installation selects the official latest stable release. An unsupported upstream version or missing asset SHA-256 fails explicitly, without falling back to an older release. Select a compatible manager with `--manager`, or use a bootstrap manifest with explicit digests. clim does not bypass actual package incompatibility.

pnpm 12 uses `pnpm-workspace.yaml`, a private `PNPM_CONFIG_HOME`, and `allowBuilds`; pnpm 10 retains its existing configuration and `onlyBuiltDependencies`. Both install with scripts disabled, verify integrity, and only then run exactly authorized builds, without inheriting user-global configuration.

- `setup` installs managers by default and finds Python/Node from an existing selection or PATH; absolute paths can be specified. Selecting an external manager with `--manager` retains its pre-symlink source path. New installation plans recapture external sources, recognizing in-place upgrades and changed runtime aliases without rewriting `environments.yaml` during checks.
- After upgrading clim, older external-manager configurations can run `setup uv/pnpm --manager /actual/path` once to retain source paths. Explicit runtime paths remain explicit; a missing selected path requires reselection. Managed managers, bootstrap copies, and existing generation receipts retain strict snapshot integrity checks; an unavailable old interpreter can still prevent rollback.
- For missing programs, use `clim setup pnpm --bootstrap /path/bootstrap.yaml`. This explicitly authorizes private installation without changing the global environment; see [examples/bootstrap.yaml](../examples/bootstrap.yaml).
- Bootstrap uses user-selected HTTPS artifacts and SHA-256. Downloads are verified before version inspection. Remote installer scripts are not executed and sources are not guessed.
- Artifacts are limited to raw, tar, and tar.gz. Archives containing symlinks or hard links are rejected, so not every upstream runtime archive is directly usable. Supply compliant artifacts for the current platform.
- Public registries are fixed to PyPI / npm registry. V1 does not support private registries, proxies, or inherited user authentication configuration.

## Configuration

### File responsibilities

| File | Edit manually? | Purpose |
| --- | --- | --- |
| `~/cli/tools.yaml` | Yes | Registrations, requested versions, sources, command mappings, and build permissions |
| A separately saved `bootstrap.yaml` | Yes | Trusted environment artifacts for `setup --bootstrap`; not loaded automatically |
| `~/cli/environments.yaml` | No | Absolute paths, versions, digests, and ownership recorded by `setup` |
| `~/cli/installed.yaml` | No | Rebuilt installation index, not the authority for installed state |
| Generation `receipt.yaml` / `state/transaction.yaml` | No | Installation facts and recovery state; do not edit them to switch versions |

With `--root`, replace `~/cli` in these paths with that directory. Never store tokens or passwords in YAML, URLs, or script environment entries.

### `tools.yaml`

A complete configuration structure follows. Edit it after `setup`. Unknown fields, duplicate keys, duplicate command exports across tools, and escaping paths are rejected.

```yaml
schema_version: 1
trusted_hosts: []
tools:
  ruff:
    backend: uv
    package: ruff
    version: "latest"
    commands:
      ruff: ruff
  qmd:
    backend: pnpm
    package: "@tobilu/qmd"
    version: "latest"
    commands:
      qmd: qmd
    allow_builds: []
```

| Field | Rules |
| --- | --- |
| `schema_version` | Required; currently integer `1` |
| `trusted_hosts` | Optional, defaults to an empty list; extra download/redirect hostnames, not URLs, wildcard patterns, or script authorization |
| `tools.<id>` | Starts with an ASCII letter or digit; remaining characters are letters, digits, `.`, `_`, or `-`; maximum 128 characters |
| `backend` | Required: `binary`, `uv`, `pnpm`, or `bash` |
| `version` | Defaults to `"latest"`, or an exact version string; quote numeric-looking values; ranges are unsupported |
| `package` | Required only for uv/pnpm; package name without a version, URL, Git path, or local path |
| `source` | Required only for binary/bash; see source formats below; cannot be combined with `package` |
| `commands` | Required nonempty mapping from public names to original names/artifact paths; `clim` is reserved |
| `allow_builds` | pnpm only, defaults to empty; each entry specifies `package` and an exact string `version`, never `latest` |

Command mappings depend on the backend:

- uv/pnpm: `commands: {my-ruff: ruff}` exports the package's `ruff` as `my-ruff`; arbitrary scripts or paths are not accepted.
- binary: paths are relative to the unpacked `payload`; use `artifact` for raw files or, for example, `bin/demo` for an archive.
- bash: paths are relative to the entire new generation, such as `home/.local/bin/hermes`; the final target must remain inside that generation.

Editing configuration does not install or switch versions immediately. Run `install <id> --dry-run` before installing. A tool has exactly one backend; failure does not trigger a silent source switch.

#### pnpm build permissions

Example pnpm build permission: `allow_builds: [{package: "example-plugin", version: "1.2.3"}]`. Authorize only reviewed packages and exact versions, not merely to silence installation failures. Even with permission, installation first disables all scripts and verifies planned integrity, then performs authorized builds against the fixed dependency graph, checking the lockfile before and after.

### Binary source configuration

These snippets replace a binary tool's `source` field. URLs and all-zero digests are placeholders, **not ready for real installation**. YAML formats are `raw`, `tar`, `tar-gz`, and `zip`.

**Direct URL:** requires a previously verified 64-character hexadecimal SHA-256.

```yaml
source:
  kind: url
  url: https://downloads.example.org/demo.tar.gz
  sha256: "0000000000000000000000000000000000000000000000000000000000000000"
  format: tar-gz
```

Without version metadata, `"latest"` identifies fixed content as `content-<digest-prefix>`; it does not discover the latest remote version. Explicitly edit the URL/digest to change content, or use either source below for version discovery.

**Version metadata URL:**

```yaml
source:
  kind: metadata
  url: https://updates.example.org/demo.json
```

The URL returns JSON, for example:

```json
{
  "version": "1.2.3",
  "artifacts": {
    "darwin-arm64": {
      "url": "https://downloads.example.org/demo.tar.gz",
      "sha256": "0000000000000000000000000000000000000000000000000000000000000000",
      "format": "tar-gz"
    }
  }
}
```

Intel uses `darwin-amd64`; an entry for the current platform is required. A pinned version must match the JSON `version`. This example uses a different artifact host from the metadata host: add `downloads.example.org` to `trusted_hosts` in `tools.yaml`.

**GitHub Release:**

```yaml
source:
  kind: github-release
  repo: acme/demo
  asset_template: "demo-{tag}-{os}-{arch}.tar.gz"
  # Add a reviewed sha256 field if the asset has no upstream SHA-256.
```

- `repo` is `owner/name`; V1 uses github.com, not enterprise instances.
- Template variables: `{tag}` preserves the original tag; `{version}` removes leading `v`; `{os}` is `darwin`; `{arch}` is `arm64` or `amd64`. This is not a glob: exactly one asset name must match.
- `"latest"` follows upstream stable-release selection, not necessarily the highest semantic version. Pin the complete tag, such as `"v1.2.3"`.
- The asset filename determines `raw`/`tar`/`tar-gz`/`zip` (bounded extraction rejects symlinks, encrypted entries, special Unix modes, traversal paths, and oversized expansion). Source compilation and automatic cross-architecture execution are unsupported.
- Supply `sha256` when upstream lacks SHA-256. If both exist, they must agree. Explicit digests do not automatically change with new versions.

### `bootstrap.yaml`

Save the manifest at a path of your choice and pass it to `setup`. This complete pnpm/Node example requires replacement with trusted, current-platform artifacts within the supported version ranges and their actual digests:

```yaml
schema_version: 1
programs:
  node:
    source:
      kind: url
      url: https://downloads.example.org/node-darwin-arm64
      sha256: "0000000000000000000000000000000000000000000000000000000000000000"
      format: raw
    command: artifact
  pnpm:
    source:
      kind: url
      url: https://downloads.example.org/pnpm-darwin-arm64
      sha256: "0000000000000000000000000000000000000000000000000000000000000000"
      format: raw
    command: artifact
```

```sh
clim setup pnpm --bootstrap /absolute/path/to/bootstrap.yaml --dry-run
clim setup pnpm --bootstrap /absolute/path/to/bootstrap.yaml
```

`programs` accepts only `uv`, `python`, `pnpm`, and `node`. uv uses uv/python; pnpm uses pnpm/node. Listed relevant programs are privately installed; omitted relevant programs are discovered on PATH. `source` uses the binary source structures above; `command` is relative to the unpacked artifact. Bootstrap cannot be combined with `--manager` / `--runtime`, and Bash bootstrap is unsupported.

### Directory layout and `.gitignore`

```text
~/cli/
  tools.yaml                 # Registrations and requested versions
  environments.yaml          # Manager and runtime identities
  installed.yaml             # Rebuilt index, not installation authority
  .gitignore                 # Default personal configuration/state ignores
  bin/<command>              # Public link to a tool's current/exports
  tools/<id>/
    current                  # Points to generations/<generation>
    generations/<generation>/
      receipt.yaml           # Actual version, source digest, environment, exports
      exports/               # Command entries
      payload/               # Binary files; language backends use private directories
  managers/                  # Managed package managers
  runtimes/                  # Bootstrapped runtimes
  data/<id>/                 # Persistent data explicitly used by Bash installers
  state/transaction.yaml     # Interrupted-transaction recovery
```

Source `Cargo.lock` and `examples/` remain tracked. Personal YAML, the tools directory containing receipts, bin, state, caches, environments, and data are ignored by default in the management root's `.gitignore`, preserving existing entries. Separately saved bootstrap manifests are not automatically ignored; never put credentials in them.

## Bash / curl installers

clim supports the `curl … | bash` distribution style, but **does not execute a network response through a pipe**. Download for review, then register and explicitly authorize. Registration calculates and pins SHA-256 automatically; installation rechecks the digest, saves `installer.sh`, and executes that local file using `/bin/bash`. Automatic hashing does not replace review. To require exactly the inspected content, explicitly supply that inspection's `--sha256`.

### Herdr: complete installation example

Replace the official `curl -fsSL https://herdr.dev/install.sh | sh` command with the following workflow. Inspect the returned `script`, `sha256`, and warning, and review the source and child downloads. No manual digest storage or input is needed.

```sh
clim setup bash
clim inspect-script https://herdr.dev/install.sh --json
```

After reviewing, run:

```sh
clim register herdr --backend bash \
  --url https://herdr.dev/install.sh --allow-script
clim setup --dry-run
clim setup
clim list herdr
"$HOME/cli/bin/herdr" --version
```

The exact URL `https://herdr.dev/install.sh` defaults to `HERDR_INSTALL_DIR={prefix}/bin` and `herdr=payload/bin/herdr`; explicit arguments override them, and alias registrations export their alias. The public entry is `~/cli/bin/herdr`; an existing `~/.local/bin/herdr` remains untouched. `setup` also installs other registrations; use `install herdr` to install only this tool. The earlier explicit-argument workflow installed Herdr **0.9.5** on macOS arm64 on 2026-12-27, with `--version` and SHA-256 verified. New defaults have only offline regression coverage; live upstream, interactive and agent integrations were not rerun. Upstream scripts and versions can change; review again whenever authorizing execution.

Bash receipts show `script-<digest-prefix>`; use the tool's `--version` for its actual application version. `clim update herdr` reports `up-to-date` without executing the installer when its digest and configuration match a verified installation. Use `clim install herdr` to explicitly rerun the same authorized script for application updates. Do not let `herdr update` change managed files outside clim. Review changed scripts before updating their digest in `tools.yaml`. The launcher retains a private HOME and restricted PATH; existing user configuration and all external CLIs are not inherited automatically.

### Antigravity: ID and command name differ

The inspected `https://antigravity.google/cli/install.sh` installs command `agy` to `$HOME/.local/bin/agy` by default. clim supplies a private HOME at `<generation>/home`, so the declared target is **`home/.local/bin/agy`**, not `antigravity`, `payload/bin/agy`, or your real `$HOME/.local/bin/agy`.

```sh
clim setup bash
clim inspect-script https://antigravity.google/cli/install.sh --json
```

Review the returned script, digest and child downloads before using the following registration. For the exact inspected script, additionally supply its actual `--sha256`; automatic hashing otherwise pins the content fetched during registration.

```sh
clim register antigravity --backend bash \
  --url https://antigravity.google/cli/install.sh \
  --command agy=home/.local/bin/agy --allow-script
clim list antigravity
clim install antigravity --dry-run
clim install antigravity
"$HOME/cli/bin/agy" --version
```

Manage this registration with `install/update/list antigravity`; invoke its public command as `agy`. To export `antigravity` instead, replace the command argument with `--command antigravity=home/.local/bin/agy`. The registration/path mapping was verified in an isolated root, but the upstream installer was **not executed** and full compatibility is unverified. Self-updates that modify the installed command can fail clim's later integrity checks; reinstall through clim rather than bypass those checks.

For another Bash installer, derive the path from its actual interface rather than copying this mapping:

| Installer destination | Generation-relative command target | Configuration needed |
| --- | --- | --- |
| `$HOME/.local/bin/tool` | `tool=home/.local/bin/tool` | Installer must honor the supplied HOME |
| `{prefix}/bin/tool` | `tool=payload/bin/tool` | Use the installer's supported directory argument or environment variable to select `{prefix}/bin` |

`{prefix}` is a template for script arguments/environment, not a literal prefix to put in a command target. For a supported `--dir` argument, pass separate literal values such as `--script-arg=--dir --script-arg='{prefix}/bin'`; for a documented environment variable, use `--script-env='APP_INSTALL_DIR={prefix}/bin'`. These are interface-dependent examples, not universal installer flags. Installers that ignore these settings, require interactivity or install outside the generation may be incompatible. Never redirect them to your real HOME just to make a managed target pass.

### Hermes: installer arguments and YAML example

```sh
clim inspect-script https://hermes-agent.nousresearch.com/install.sh --json
# Review the source, script, and subsequent downloads before authorizing; hashing is automatic.
clim register hermes --backend bash \
  --url https://hermes-agent.nousresearch.com/install.sh --allow-script \
  --command hermes=home/.local/bin/hermes \
  --script-arg=--dir --script-arg='{prefix}/hermes-agent' \
  --script-arg=--hermes-home --script-arg='{data}' \
  --script-arg=--non-interactive --script-arg=--no-gateway-service \
  --script-arg=--skip-browser --script-arg=--skip-computer-use \
  --script-env='HERMES_HOME={data}' \
  --script-env='HERMES_RUNTIME_DIR={generation}/hermes-runtime'
clim install hermes --dry-run
clim install hermes
```

This Hermes example is based on read-only inspection of the installer's interface. **No real installation was performed; compatibility is not verified.** Other installers need their own directory arguments and export paths. Arbitrary shell command strings are not accepted.

The corresponding complete YAML example follows. If registrations already exist, merge only `tools.hermes`, preserving other tools and root fields. It deliberately keeps `trusted: false`: review the source, script, child downloads, and actual SHA-256 before replacing the digest and enabling `true`.

```yaml
schema_version: 1
tools:
  hermes:
    backend: bash
    version: "latest"
    source:
      kind: script
      url: https://hermes-agent.nousresearch.com/install.sh
      sha256: "0000000000000000000000000000000000000000000000000000000000000000"
      trusted: false
      args:
        - --dir
        - "{prefix}/hermes-agent"
        - --hermes-home
        - "{data}"
        - --non-interactive
        - --no-gateway-service
        - --skip-browser
        - --skip-computer-use
      env:
        HERMES_HOME: "{data}"
        HERMES_RUNTIME_DIR: "{generation}/hermes-runtime"
    commands:
      hermes: home/.local/bin/hermes
```

- `--script-arg` passes an independent literal argument, not `eval` or `bash -c`. `--script-env` sets explicit `KEY=VALUE` entries, excluding reserved variables; never include secrets.
- Templates support only `{generation}` (new generation), `{prefix}` (its payload), `{home}` (its private HOME), and `{data}` (`~/cli/data/<id>`). Export paths are generation-relative and their executable targets must stay within it.
- Installation uses private HOME/XDG, closed stdin, and no inherited user environment configuration. Profile changes normally land in private HOME. Command wrappers retain that HOME and explicit tool environment.
- **This is not a sandbox.** Scripts and children have your permissions and may access a terminal, write absolute paths, use `sudo`, download unchecked content, or modify other programs. `--allow-script` authorizes that execution chain; it does not guarantee absence of side effects.
- SHA-256 pins the installer, not the application version it downloads. Receipts show `script-<digest>`; `install --dry-run` does not run installers to discover application updates. `update` does not rerun unchanged, verified installations; explicitly reinstall with `install <id>`. Changed upstream scripts require a new review and explicit digest update.
- Failure preserves old public entries but cannot undo persistent-data or external-system changes. Rollback only switches retained generations; uninstall neither runs an arbitrary upstream uninstaller nor deletes persistent data.

`args` / `env` default to empty and `trusted` defaults to `false`. HOME, PATH, BASH_ENV, XDG, and other reserved variables cannot be overridden. `version` must be `"latest"`; use installer-specific arguments to pin application releases. `trusted_hosts` does not restrict downloads initiated by the installer itself.

## Troubleshooting

| Symptom | Action |
| --- | --- |
| `initialize with clim setup or clim setup binary first` | Run `setup` or `setup binary` with the same `--root`; configuration is not automatically loaded from the working directory |
| `declare at least one command` during Bash registration | Supply `--command NAME=GENERATION_RELATIVE_PATH`; `--allow-script` is trust authorization, not executable discovery |
| uv/pnpm package name differs from executable | Set `--package` to the distribution name and ID/`--command` to the actual executable; e.g. `graphify` + `graphifyy`, `qmd` + `@tobilu/qmd` |
| Installed command not found | Put that root's `bin` on PATH and run `status --verify`; do not copy entire language environments into bin |
| Unsupported environment or changed digest | Choose supported program paths and rerun `setup`; do not edit `environments.yaml` to bypass checks |
| Existing registration, command conflict, or replaced entry | Edit the registration or choose a unique command alias; inspect ownership rather than force overwriting |
| Untrusted download host | Review the artifact/redirect hostname, then add the exact hostname to `trusted_hosts` |
| `HTTPS response exceeds size limit` | Metadata or an artifact exceeded its limit; PyPI history for packages such as Ruff now permits 16 MiB, so update clim and retry. If still oversized, stop and inspect the source rather than disable protection |
| Digest mismatch | Stop and verify the release source; never automatically accept the new digest |
| Python package needs source compilation | V1 uv accepts distributions that do not need building; disabling checks is not a solution |
| pnpm package needs installation scripts | After review, grant exact YAML build permissions; select a compatible runtime for engine failures, with no npm fallback |
| `update <id>` reports `not-installed` / `pinned` | Single-tool mode skips missing or fixed-version tools; use `install <id>` to apply configuration, or `update --all` to process every registration |
| Transaction remains after interruption | The next real mutation attempts recovery; preserve transaction and receipt files rather than deleting them to continue |
| No rollback generation or changed old runtime | Rollback does not download or repair environments; reinstall from current configuration if needed; external data is not rolled back |

## Safety and recovery boundaries

Every HTTPS redirect is checked against trusted hosts; explicitly configure additional download hosts. SHA-256 identifies content but does not independently authenticate the publisher. Unverified generations are never activated; failed installation preserves the old version. A global mutation lock and YAML transaction records support recovery, not cross-file atomicity or a security sandbox against same-permission malicious processes.

Unknown commands are not overwritten. Ownership is rechecked before replacement/deletion. Uninstall removes only the active pointer and managed command entries, **retaining registration, historical generations, and external data**. Rollback selects a verified earlier local generation without downloading or rolling back external data. Changed external runtimes block rollback; complete executable/dynamic-dependency immutability is outside V1's guarantees.

Receipts check both launch wrappers and declared command targets for existence, generation boundaries, and digests, not the entire dependency tree. `status --verify` and update's `up-to-date` decision also verify public command links; missing or user-replaced entries fail without overwriting user files. Same-version command-target, environment, or build-permission configuration changes trigger reinstallation rather than a false up-to-date result. Rollback validates only its selected nearest earlier generation; recovery removes temporary pointers only when they exactly match managed targets.

Retained runtime entries must also point to the recorded interpreter; missing, replaced or redirected entries fail verification and rollback. Index rebuilding ignores unrelated user files and directories under `tools/`, but corrupt managed `current` pointers still fail. Archives accept conventional `./` root directory entries without allowing escaping paths or unauthorized links. Python names are normalized by lowercasing and collapsing runs of `.`, `_` and `-`; nested source fields in receipts and journals also reject unknown fields.

The root must not resolve to filesystem root `/`, even through a symlink; ordinary directory aliases remain supported. Rollback ignores unrelated files, directories and links among historical generations, but fails on a corrupt or dangling selected receipt rather than choosing an older version. Executability is checked for the current user; another user's execute bit is not sufficient.

Archive limits: 256 MiB downloaded, 512 MiB total expanded data, 10,000 raw entries, and 64 KiB per extension-metadata entry; directories cannot carry data. Bounded temporary-file expansion and raw-entry checks precede parsing. Background children also remain subject to execution deadlines and output limits.

Network metadata defaults to 2 MiB. PyPI's latest-version endpoint also includes every historical distribution, so only that endpoint permits up to 16 MiB; fixed Python versions still use the 2 MiB release-specific endpoint. pnpm queries one version through the registry's `/<package>/latest` or `/<package>/<version>` endpoint, retaining exact-version matching and `dist.integrity` checks. Archive limits and HTTPS/digest validation are unchanged.

Previews may read metadata and existing environment versions but do not download/execute installation artifacts or write persistent state. Failed partial generation directories are removed automatically, and successful activation retains the active generation plus up to two earlier managed rollback generations while leaving non-generation files untouched.

Known minor limitation: `uninstall --dry-run` and `rollback --dry-run` report plans without full ownership/history feasibility checks. Real operations still perform strict checks and may refuse.

## Verification

```sh
cargo fmt --check
cargo test --locked
cargo clippy --all-targets -- -D warnings
cargo build --release --locked
```

See [verification evidence](verification.md) for real ecosystem checks that have and have not been run.
