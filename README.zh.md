# clim

[English](README.md) | [中文](README.zh.md)

个人 CLI 管理工具：通过 **bash、pnpm、uv、binary** 安装工具，命令统一放在 `~/cli/bin`。Homebrew 只安装 clim 本身。

## 1. 用 Homebrew 安装

支持 macOS arm64/x86_64；源码构建时 Homebrew 会准备所需的 Rust。
**公共仓库为 `yang-wang11/homebrew-clim`，同时存放源码和 `Formula/clim.rb`。** Homebrew 的 tap 名仍是 `yang-wang11/clim`。稳定版 **0.3.0**（MIT 协议）使用已验证的 `v0.3.0` 源码归档（发布对应预编译包后可通过 GitHub Actions 提供的 macOS bottles [预编译包] 安装）。若之前执行过 `tap-new --no-git`，先按[本地 tap 迁移说明](docs/homebrew.md#替换之前创建的本地-tap)处理。首次安装：

```sh
brew tap yang-wang11/clim
brew install yang-wang11/clim/clim
brew list --versions yang-wang11/clim/clim
command -v clim
clim --version
```

成功标准：Homebrew 列出 clim，`clim --version` 输出 `clim 0.3.0`，`command -v clim` 指向 Homebrew 的命令入口。若命中旧的 `~/cli/bin/clim`，先检查 PATH 和该链接，不要直接覆盖。开发版仍可用 `brew install --HEAD yang-wang11/clim/clim` 安装；已有 HEAD 安装需显式切换到稳定版。见[安装与验证边界](docs/homebrew.md)。

## 2. 初始化

```sh
clim setup --dry-run
clim setup
clim status
export PATH="$HOME/cli/bin:$HOME/.local/bin:$PATH"
```

`setup` 创建缺失目录并设为 `0755`，保留已有权限；uv/pnpm 默认在 `~/.local/bin`，已注册工具入口在 `~/cli/bin`，校验并跳过同版本管理器及未变化的工具。不修改 shell 配置，也不安装 Python/Node。
成功标准：命令退出码为 0，`status` 中 uv/pnpm 为 `ready`，`config_file` 指向 `~/cli/tools.yaml`。Python/Node 缺失不阻止目录创建或独立管理器安装，但已注册的对应工具会失败，并使裸 `setup` 返回非零；[指定运行时](docs/usage.md#环境准备)。只初始化可用 `clim setup binary`。PATH 设置仅对当前终端生效。

## 3. 安装工具

流程：**注册 → 预览 → 安装 → 检查版本**。`register` 不安装，同一 ID 只注册一次；`setup` 安装全部注册项，`install <id>` 可单独安装。uv/pnpm 的包名和命令名默认取 ID；需要别名时才提供 `--package` / `--command`。

详见[注册说明](docs/usage.md#注册区分-id包名和导出命令)：作用域包 `@tobilu/qmd`、包名与命令名不同的 `graphifyy` / `graphify`，以及 Bash 命令目标 `agy`。`--allow-script` 只是信任授权，不会创建命令入口；通用 Bash 安装器还须声明 `--command`。
uv/pnpm 工具可用 `register --runtime /absolute/path` 独立选择已安装的 Python/Node，或用 `register <id> --update` 原地更新已有 ID（如 `--runtime`、`--runtime-policy`、`--clear-runtime`、`--version` 等）。固定路径不会回退，也不会自动下载运行时。参见 [Graphify 与安全诊断](docs/usage.md#单工具运行时与安全安装诊断)。
**0.3.0 功能：**`register <id> --update` / `--clear-runtime` 支持原地编辑已有注册项，`binary` 在 `raw`/`tar`/`tar-gz` 之外新增有界 `.zip` 归档支持，`list`/`status`/`install`/`update` 默认输出易读表格与 stderr 进度（`--json` 保持紧凑 JSON），失败的候选代次自动清理，激活后保留当前代及最近两个历史回滚代次。用 `register --runtime-policy latest-compatible` 明确启用工具更新时重新选择已有兼容 Python/Node（含大型 `PATH` 目录与 Homebrew keg-only `opt` 路径）；`clim install --list [id]` 只读显示注册项、安装状态和版本。见[自动兼容运行时策略](docs/usage.md#自动兼容运行时策略)。
`install --all`、`update --all` 和 setup 的工具阶段由 **uv、pnpm、Bash 和 binary 共用最多 10 个并发任务**，不是每种后端各 10 个；激活和共享状态发布仍串行。详见[批量并发](docs/usage.md#批量安装与并发)。

### bash：Herdr

先审核安装脚本及其后续下载：

```sh
clim inspect-script https://herdr.dev/install.sh --json
```

审核后再授权。注册时自动下载、计算并固定 SHA-256，无需手动填写；摘要不证明发布者身份。**私有 HOME 不是沙箱，脚本仍有你的用户权限**。

```sh
clim register herdr --backend bash \
  --url https://herdr.dev/install.sh --allow-script
clim setup --dry-run
clim setup
"$HOME/cli/bin/herdr" --version
```

### pnpm：Prettier

需要可用的 Node.js：

```sh
clim register prettier --backend pnpm
clim install prettier --dry-run
clim install prettier
"$HOME/cli/bin/prettier" --version
```

### uv：Ruff

需要可用的 Python：

```sh
clim register ruff --backend uv
clim install ruff --dry-run
clim install ruff
"$HOME/cli/bin/ruff" --version
```

## 更新与更多说明

本地代码修改不会自动更新 Homebrew 安装。开发时直接构建并运行 `./target/release/clim`；推送到 `main` 后，已有 HEAD 安装可用 `brew upgrade --fetch-HEAD yang-wang11/clim/clim` 更新。

正式发布链路：**修改代码并通过检查 → 更新版本并提交推送到 `homebrew-clim` → 发布版本 tag 和 GitHub Release → 更新并推送本仓库的 Formula（版本、tag 归档 URL、真实 SHA-256）→ 可选运行 bottle 工作流 → 用户运行 `brew update` 和 `brew upgrade yang-wang11/clim/clim`**。源码和 tap 共用一个仓库，不需要第二个仓库或复制 Formula。GitHub Actions 在 push/PR 时运行 macOS CI（`.github/workflows/ci.yml`），并提供手动触发的 bottle 构建工作流（`.github/workflows/release-bottles.yml`）。详见[发布指南](docs/releasing.md)。

本项目使用 [MIT 协议](LICENSE)。

日常查看用 `clim list`，单项详情用 `clim list ruff`，完整性诊断用 `clim status --verify`。已移除 `init`、`check`、`info`、`doctor`：初始化用 `setup`（不下载管理器用 `setup binary`），安装预览用 `install --dry-run`。

`clim update --all` 处理全部注册项，安装缺失项、遵守固定版本；摘要和配置未变且安装校验通过时报告 `up-to-date`，Bash 也不重跑。主动重装用 `clim install <id>`。

- [Homebrew 安装与升级](docs/homebrew.md)：本地 tap、入口检查、更新和卸载 clim。
- [版本发布](docs/releasing.md)：发布版本和 tap，让用户通过 `brew upgrade` 更新 clim。
- [使用与配置](docs/usage.md)：binary、Hermes、YAML、运行时、命令列表和故障处理。
- [验证记录](docs/verification.md) · `clim --help`
