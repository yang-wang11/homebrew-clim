# 用 Homebrew 安装 clim

[中文](homebrew.md) | [English](homebrew.en.md)

`Formula/clim.rb` 只安装 **clim 本身**，不增加 brew 工具后端。要求 macOS；Homebrew 提供构建所需的 Rust，Cargo 使用锁文件构建。

**目前是 HEAD Formula：从 GitHub 的 `main` 拉取源码。必须先把对应源码发布到远端，以下安装才可用；本次没有发布源码、公共 tap 或二进制发行物。** 没有正式版本及归档摘要时，不虚构稳定版安装链接。

## 本地 tap

在仓库根目录执行。先创建本地 tap；若已存在，跳过第一行。不会创建远端仓库。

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

安装后不必再创建 `~/cli/bin/clim` 链接。已有入口不会自动删除；用 `command -v clim` 检查实际命中的版本。裸 `clim setup` 准备默认 `~/.local/bin` 中的 uv/pnpm，再安装或更新全部已注册工具；工具入口位于 `~/cli/bin`。

```sh
command -v clim
clim --version
brew test yang-wang11/clim/clim
clim status
clim setup --dry-run
```

Formula 测试只检查版本、临时目录初始化、列表和 Bash 预览，不安装工具或 uv/pnpm，不修改 shell 配置。明确执行裸 `clim setup` 才会准备管理器并处理全部已注册工具，其中可能执行已授权的 Bash 安装器。只初始化、不安装时使用 `clim setup binary`。

## 更新 clim

当前 HEAD 安装通过远端提交判断更新；本地 tap 不会自动获得维护者的 Formula 变化，需自行同步已审核的副本：

```sh
brew update
brew upgrade --fetch-HEAD yang-wang11/clim/clim
clim --version
```

稳定版及公共 tap 发布后，用户可执行 `brew tap yang-wang11/clim`、`brew install yang-wang11/clim/clim`，随后用 `brew update` 和 `brew upgrade yang-wang11/clim/clim` 更新。维护者步骤见[版本发布](releasing.md)。从 HEAD 切换到稳定版时，先卸载 clim 再安装；`~/cli` 保留。

## 卸载

```sh
brew uninstall clim
```

Homebrew 卸载只移除 clim 程序，不删除 `~/cli`、工具数据或 `~/.local/bin` 中的管理器。

## 验证边界

已用安装的 Homebrew 加载 Formula；本地发布构建的对应 CLI 检查在临时 HOME 中通过。当前 Homebrew 测试依赖 `minitest` / `mutex_m` 不齐，未完成 Formula 测试块或远端 HEAD 的完整安装；没有创建或发布公共 tap。日后发布稳定版本时，再提供固定版本、归档 URL 和真实 SHA-256。
