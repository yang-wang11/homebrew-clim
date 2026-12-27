# 发布版本并通过 Homebrew 更新

[返回 README](../README.zh.md) · [中文](releasing.md) | [English](releasing.en.md)

发布链路：**源码版本 → Git tag / GitHub Release → tap 中的 Formula → 用户升级**。只发布 tag 不会让 Homebrew 自动获得新版本。

公共仓库已改名为 **`yang-wang11/homebrew-clim`**，源码与 `Formula/clim.rb` 共用这个仓库；Homebrew tap 名仍是 **`yang-wang11/clim`**。当前 Formula 只有 HEAD 配置；以下是未来稳定版的维护者步骤，**不是已发布稳定版本的声明**。文中的 `0.1.1` 只是示例，必须替换为实际版本。当前没有自动发布工作流。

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

3. 审核并提交对应源码，推送到 `yang-wang11/homebrew-clim`。确认没有个人配置或敏感数据。
4. 为该提交创建并推送版本 tag，例如 `v0.1.1`，再在 GitHub 创建对应 Release。不要移动已发布的 tag；修复应使用新版本。

## 2. 固定归档和摘要

下载实际 tag 的源码归档并计算 SHA-256；下载失败则停止，不使用占位摘要：

```sh
VERSION=0.1.1
archive=$(mktemp "${TMPDIR:-/tmp}/clim-release.XXXXXX")
if curl --fail --location --proto '=https' --proto-redir '=https' \
  "https://github.com/yang-wang11/homebrew-clim/archive/refs/tags/v${VERSION}.tar.gz" \
  --output "$archive"; then
  shasum -a 256 "$archive"
else
  exit 1
fi
```

在 `Formula/clim.rb` 的 `homepage` 后增加稳定版配置，替换版本和摘要：

```ruby
url "https://github.com/yang-wang11/homebrew-clim/archive/refs/tags/v0.1.1.tar.gz"
version "0.1.1"
sha256 "REPLACE_WITH_THE_ACTUAL_ARCHIVE_SHA256"
```

保留已有 `head`、依赖、`fetch`、`install` 和测试块。稳定版安装不需要 `--HEAD`；当前 Formula 仍从源码构建，不提供预编译 bottle [二进制包]。

Formula 的归档摘要是在 tag 创建后计算的，因此将稳定版 Formula 作为**后续打包提交**放到 `main`；不要移动源码 tag 让它包含自己的归档摘要。tag 固定源码，`main` 中的 Formula 指向该 tag。

## 3. 发布并验证 tap

1. 在**当前仓库**更新 `Formula/clim.rb`，不需要创建第二个仓库或维护另一份 Formula。确认归档、版本和摘要一致，并在独立的本地测试 tap 中验证配方；不要覆盖已有的用户 tap。
2. 将更新后的 Formula 作为后续打包提交，推送到 `yang-wang11/homebrew-clim` 的 `main`。`brew update` 获取的正是本仓库中的 Formula。
3. 在干净 macOS 环境验证用户安装流程：

   ```sh
   brew tap yang-wang11/clim
   brew install yang-wang11/clim/clim
   brew test yang-wang11/clim/clim
   brew list --versions yang-wang11/clim/clim
   command -v clim
   clim --version
   ```

4. 确认输出是发布版本后，同步两种 README，把稳定版安装命令的 `--HEAD` 去掉，移除“尚无稳定版”的提示；保留明确的 HEAD 开发版说明。

新源码版本必须更新 tag、归档 URL、版本、SHA-256，并推送本仓库的 Formula。仅修改打包方式而源码版本不变时，才使用 Formula 的 `revision`。只推送源码或创建 Release 不会自动修改稳定版配方。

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

参考：[Homebrew Taps](https://docs.brew.sh/Taps) · [Formula Cookbook](https://docs.brew.sh/Formula-Cookbook) · [Manpage](https://docs.brew.sh/Manpage)。公共仓库改名已通过 GitHub 查询确认；稳定版发布和完整 Homebrew 安装测试仍未执行。提交推送配置与文档不等于创建 tag/Release 或完成真实安装验证。
