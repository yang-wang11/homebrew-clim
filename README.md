# clim

[中文](README.md) | [English](README.en.md)

个人 CLI 管理工具：通过 **bash、pnpm、uv、binary** 安装工具，命令统一放在 `~/cli/bin`。Homebrew 只安装 clim 本身。

## 1. 用 Homebrew 安装

支持 macOS arm64/x86_64，Homebrew 会准备构建所需的 Rust。
**当前只有 HEAD Formula，公共 tap 尚未发布。** 先按[安装指南](docs/homebrew.md)配置本地 tap，并确保远端源码已发布，再执行：

```sh
brew install --HEAD yang-wang11/clim/clim
brew list --versions yang-wang11/clim/clim
command -v clim
clim --version
```

成功标准：Homebrew 列出 clim，`clim --version` 输出版本，`command -v clim` 指向 Homebrew 的命令入口。若命中旧的 `~/cli/bin/clim`，先检查 PATH 和该链接，不要直接覆盖。稳定版发布后，安装不再需要 `--HEAD`。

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

日常查看用 `clim list`，单项详情用 `clim list ruff`，完整性诊断用 `clim status --verify`。已移除 `init`、`check`、`info`、`doctor`：初始化用 `setup`（不下载管理器用 `setup binary`），安装预览用 `install --dry-run`。

`clim update --all` 处理全部注册项，安装缺失项、遵守固定版本；摘要和配置未变且安装校验通过时报告 `up-to-date`，Bash 也不重跑。主动重装用 `clim install <id>`。

- [Homebrew 安装与升级](docs/homebrew.md)：本地 tap、入口检查、更新和卸载 clim。
- [版本发布](docs/releasing.md)：发布版本和 tap，让用户通过 `brew upgrade` 更新 clim。
- [使用与配置](docs/usage.md)：binary、Hermes、YAML、运行时、命令列表和故障处理。
- [验证记录](docs/verification.md) · `clim --help`
