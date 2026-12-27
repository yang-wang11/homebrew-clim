# 发布版本并通过 Homebrew 更新

[返回 README](../README.md) · [中文](releasing.md) | [English](releasing.en.md)

发布链路：**源码版本 → Git tag / GitHub Release → tap 中的 Formula → 用户升级**。只发布 tag 不会让 Homebrew 自动获得新版本。

当前仓库的 `Formula/clim.rb` 只有 HEAD 配置；以下是维护者的发布步骤，**不是已发布版本或公共 tap 的声明**。文中的 `0.1.1` 只是示例，必须替换为实际版本。

## 1. 发布源码版本

1. 更新 `Cargo.toml` 的版本和 `Cargo.lock` 中 clim 自身的版本；记录本次变化。
2. 在 macOS 上运行项目检查：

   ```sh
   cargo fmt --check
   cargo test --locked
   cargo clippy --locked --all-targets -- -D warnings
   cargo build --release --locked
   ./target/release/clim --version
   ```

3. 审核并提交对应源码，推送到 `yang-wang11/clim`。确认没有个人配置或敏感数据。
4. 为该提交创建并推送版本 tag，例如 `v0.1.1`，再在 GitHub 创建对应 Release。不要移动已发布的 tag；修复应使用新版本。

## 2. 固定归档和摘要

下载实际 tag 的源码归档并计算 SHA-256；下载失败则停止，不使用占位摘要：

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

在 `Formula/clim.rb` 的 `homepage` 后增加稳定版配置，替换版本和摘要：

```ruby
url "https://github.com/yang-wang11/clim/archive/refs/tags/v0.1.1.tar.gz"
version "0.1.1"
sha256 "REPLACE_WITH_THE_ACTUAL_ARCHIVE_SHA256"
```

保留已有 `head`、依赖、`fetch`、`install` 和测试块。稳定版安装不需要 `--HEAD`；当前 Formula 仍从源码构建，不提供预编译 bottle [二进制包]。

## 3. 发布并验证 tap

1. 创建公共 GitHub 仓库 **`yang-wang11/homebrew-clim`**，将更新后的 Formula 放在 **`Formula/clim.rb`**。Homebrew 对应 tap 名是 **`yang-wang11/clim`**。
2. 同步项目中的 Formula 和 tap 中的副本。在本地 tap 验证稳定版安装及 `brew test`；确认版本、归档和摘要一致后，将 Formula 提交并推送到公共 tap。
3. 在干净 macOS 环境验证用户安装流程：

   ```sh
   brew tap yang-wang11/clim
   brew install yang-wang11/clim/clim
   brew test yang-wang11/clim/clim
   brew list --versions yang-wang11/clim/clim
   command -v clim
   clim --version
   ```

4. 确认输出是发布版本后，把 README 的安装命令去掉 `--HEAD`，移除“未发布”的提示。

新源码版本必须同时更新 tag、归档 URL、版本、SHA-256 和已发布的 tap Formula。不要只更新本项目中的 Formula；用户读取的是 tap。仅修改打包方式而源码版本不变时，才使用 Formula 的 `revision`。

## 4. 用户更新

稳定版用户执行：

```sh
brew update
brew upgrade yang-wang11/clim/clim
brew list --versions yang-wang11/clim/clim
clim --version
```

HEAD 用户使用 `brew upgrade --fetch-HEAD yang-wang11/clim/clim` 检查远端提交，不依赖稳定版 tag。若切换到稳定版，先卸载 HEAD 安装再安装稳定版，见[安装指南](homebrew.md)。

`brew upgrade` 更新 **clim 程序**；裸 `clim setup` 准备 uv/pnpm 后安装或更新全部已注册工具；`clim update --all` 只处理已注册工具，不准备管理器。后两者都可能执行已授权的 Bash 安装器，未变化且校验通过的安装会跳过。升级 clim 不需要删除 `~/cli` 或重新注册工具。

参考：[Homebrew Taps](https://docs.brew.sh/Taps) · [Formula Cookbook](https://docs.brew.sh/Formula-Cookbook) · [Manpage](https://docs.brew.sh/Manpage)。当前说明已核对官方文档；尚未实际发布版本、tap 或运行完整 Homebrew 安装测试。
