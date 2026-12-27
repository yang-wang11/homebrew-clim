# 用 Homebrew 安装 clim

[中文](homebrew.md) | [English](homebrew.en.md)

`Formula/clim.rb` 只安装 **clim 本身**，不增加 brew 工具后端。要求 macOS；Homebrew 提供构建所需的 Rust，Cargo 使用锁文件构建。

**公共仓库为 `yang-wang11/homebrew-clim`，同时存放源码和 `Formula/clim.rb`；tap 名为 `yang-wang11/clim`。** 当前只有 HEAD Formula，从此仓库的 `main` 构建。尚无正式版本或预编译包，不虚构稳定版安装链接。

## 安装

首次安装直接执行，无需检出源码、创建本地 tap 或复制 Formula。若之前执行过 `tap-new --no-git`，先完成下文迁移。

```sh
brew tap yang-wang11/clim
brew install --HEAD yang-wang11/clim/clim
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

## 替换之前创建的本地 tap

`tap-new --no-git` 创建的目录不是 Git 克隆，无法通过 `brew update` 获取远端 Formula。下列步骤只适用于这个旧目录：先完整备份，再正常 untap [移除配方源] 并从公共仓库重新 tap [添加配方源]。若已是 Git 克隆，先检查其状态和远端，不覆盖本地修改。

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

若 `brew untap` 因已安装的工具而拒绝操作，停止并保留备份；不要使用 `--force`，也不要直接删除 tap。检查现有安装后再决定如何迁移。正常 tap 的远端应为 `https://github.com/yang-wang11/homebrew-clim`，Formula 位于 `Formula/clim.rb`。

## 更新 clim

正常 Git tap 通过 `brew update` 获取远端 Formula；`--fetch-HEAD` 另外检查源码 `main` 的新提交。无需手动复制配方：

```sh
brew update
brew upgrade --fetch-HEAD yang-wang11/clim/clim
clim --version
```

稳定版发布且 Formula 添加真实版本、归档 URL 和 SHA-256 后，用户可执行 `brew install yang-wang11/clim/clim`，随后用 `brew update` 和 `brew upgrade yang-wang11/clim/clim` 更新。维护者步骤见[版本发布](releasing.md)。从 HEAD 切换到稳定版时，先卸载 clim 再安装；`~/cli` 保留。

## 卸载

```sh
brew uninstall clim
```

Homebrew 卸载只移除 clim 程序，不删除 `~/cli`、工具数据或 `~/.local/bin` 中的管理器。

## 验证边界

公共仓库改名已通过 GitHub 只读查询确认，旧地址重定向到同一仓库。新的 Ruby 语法检查及安装的 Homebrew 只读加载验证了规范主页、HEAD 地址、`main` 分支、Rust 依赖和缺少稳定版元数据。此前临时 HOME 中的 CLI 检查因测试依赖 `minitest` / `mutex_m` 不齐，未完成 Formula 测试块或远端 HEAD 的完整安装。本次不安装 clim、不迁移实际 tap，也不发布稳定版本；本地配方修正需要提交推送后才会被远端用户获取。
