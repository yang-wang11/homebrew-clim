# 使用与配置参考

[返回 README](../README.zh.md) · [中文](usage.md) | [English](usage.en.md)

本文保留完整的命令、配置和安全边界；快速上手见 [README](../README.zh.md)，开发约定见 [AGENTS.md](../AGENTS.md)。

## 基础操作

### 1. 构建、初始化与 PATH

要求 Rust 1.94 或更新版本；V1 面向 macOS arm64/x86_64。

通过 Homebrew 安装 clim 本身，见 [Homebrew 安装说明](homebrew.md)。它不增加 brew 工具后端；公共 `yang-wang11/homebrew-clim` 仓库同时存放源码和 Formula，tap 名为 `yang-wang11/clim`，当前使用 HEAD 从 `main` 构建。旧的 `tap-new --no-git` 目录须先按安装说明迁移。

```sh
cargo build --release --locked
./target/release/clim --help
./target/release/clim setup binary

# 在仓库根目录执行；保留已有文件、目录和链接，先确认其来源。
if [ ! -e "$HOME/cli/bin/clim" ] && [ ! -L "$HOME/cli/bin/clim" ]; then
  ln -s "$PWD/target/release/clim" "$HOME/cli/bin/clim"
fi
export PATH="$HOME/cli/bin:$HOME/.local/bin:$PATH"
clim --version
```

`setup binary` 只创建 `~/cli` 及初始配置，不下载管理器，不修改 shell 配置、不初始化 Git 仓库，也不安装程序自身。确认后可把上面的 `export` 行手动加入你的 shell 配置。符号链接指向当前仓库的构建产物；移动仓库后需要重新设置。

将 `~/cli/bin` 放在前面可优先使用 clim 管理的命令；若 `~/.local/bin` 已有同名工具，clim 会保留它，不自动接管。暂不修改 PATH 时，直接使用 `"$HOME/cli/bin/<command>"`。

不希望设置命令入口时，以下示例中的 `clim` 均可替换为 `./target/release/clim`。

### 2. 按发布方式准备后端

| CLI 发布形式 | 后端 | 先准备什么 |
| --- | --- | --- |
| 当前平台可运行的文件、tar、tar.gz 或 zip | `binary` | 不需要语言工具链；Go/Rust 工具有发行文件时也走此后端 |
| Python CLI 包 | `uv` | 执行 `setup uv` 安装管理器；另需可用的 Python |
| Node.js CLI 包 | `pnpm` | 执行 `setup pnpm` 安装管理器；另需可用的 Node |
| HTTPS Bash 安装脚本 | `bash` | `/bin/bash`、脚本审核与明确执行许可；注册自动固定摘要 |

默认从官方 GitHub Releases [发行页] 安装最新稳定版；已有管理器可用绝对路径显式选择，不下载：

```sh
clim setup --dry-run             # 预览管理器和已注册工具，不安装或创建目录
clim setup                       # uv/pnpm 默认 ~/.local/bin；工具默认 ~/cli/bin
clim status                      # 只读查看 uv、pnpm、Python、Node、Bash
clim setup uv                    # 只安装最新 uv
clim setup pnpm                  # 只安装最新 pnpm

# 不安装管理器；将占位路径替换为实际程序路径。
clim setup uv --manager /absolute/path/to/uv --runtime /absolute/path/to/python3
clim setup pnpm --manager /absolute/path/to/pnpm --runtime /absolute/path/to/node
```

不需要提前安装全部后端。首次使用需初始化；`setup binary` 不安装管理器，`setup bash` 初始化并检查系统 Bash。Python/Node 缺失不影响默认管理器安装，但对应工具安装仍需要运行时；可通过显式 `--runtime` 选择，或按后面的 `bootstrap.yaml` 私有安装。

完整发行物保存在管理目录的 `managers/` 下，`~/.local/bin/uv` 和 `pnpm` 是指向受管副本的链接。裸 `setup` 查询最新稳定版后，若已受管的同版本管理器、入口和运行时输入均校验通过，则报告 `up-to-date`，不重复下载或改变代次；否则安装新代，仅替换本目录已记录且校验通过的入口，保留旧代次。单后端 `setup uv/pnpm` 保留原有重新安装行为。不会覆盖已有用户文件或未知链接；冲突时用 `--manager` 选择已有程序，或自行处理冲突。不会修改 shell 配置。

默认 `setup` 用最多两个任务并发解析、下载、校验和解压 uv/pnpm，再串行发布入口和环境记录。每次发布重新读取状态，只合并对应后端；不会丢失另一后端或覆盖准备期间用户修改的选项。一个失败不阻止另一个安装，结果仍按 uv、pnpm 排列，总体失败返回非零。网络等待可以重叠，但慢下载仍影响总耗时，不保证固定加速倍数。`--dry-run` 只并发读取元数据、不下载发行物或写状态；单后端、显式路径和 bootstrap 用法不变。

裸 `setup` 随后处理所有已注册工具，遵守固定版本，校验并跳过未变化的安装；工具结果在 `tools.results`，管理器失败也不会阻止独立工具尝试，任何失败使总体返回非零。工具命令默认在 `~/cli/bin`，使用 `--root` 时为 `<root>/bin`；实际文件保存在独立代次以支持更新、回滚。uv/pnpm 的默认入口仍为 `~/.local/bin`，无需额外路径参数。`setup binary` 仍只初始化，显式后端准备不安装全部工具。

首次 `setup --dry-run` 可在管理器尚未安装时预览语言工具，但仍校验已有或选中的 Python/Node；不下载管理器、不执行安装器、不虚构管理器身份或写入环境状态。管理器目录冲突不阻止独立工具尝试；损坏或无法安全恢复的发布日志仍使真实 setup 停止。

真实 `setup` 创建缺失的管理根及 `bin`、`tools`、`state`、`cache`、`managers`、`runtimes`、`data`；管理器安装也会在网络请求前创建缺失的 `~/.local/bin`。新目录权限设为 `0755`，不受较严格 umask [权限掩码] 影响；已有目录权限不变。遇到未知入口、符号链接或不可写目录时报告错误，不提权、不使用 `777`。`--dry-run` 不创建目录或修改权限。

管理器发布先同步受管文件和目录，再写有界的 `state/manager-transaction.yaml`。中断后的真实变更会按实际入口完成或取消发布；日志、环境状态和入口必须匹配，用户替换的文件或未知链接不被覆盖。日志和恢复后的状态均受 2 MiB 上限约束。`--dry-run` 不修复未完成事务，`status --verify` 会报告它；保留日志供后续恢复，不要手工删除。

pnpm 官方管理器归档中的 hard links [硬链接] 只允许引用同一归档内的普通文件，解压时展开为独立副本，并计入大小限制；越界引用、链接链和符号链接仍拒绝。普通工具及 bootstrap 归档仍拒绝所有链接。

`status` 无需先初始化，不访问网络、不安装、不修改持久状态。它报告路径、版本、受管/已配置标记和后端就绪情况；`missing` / `unavailable` 表示缺失或无法运行，`changed` 表示受管文件变化，`unsupported` 表示当前管理器适配不支持。它会在临时 HOME 下运行 `--version`；这不是对外部程序的沙箱。管理器已就绪不代表 Python/Node 或所有包都兼容。

`status --verify` 另外检查 PATH、待恢复事务、配置、安装记录、命令目标及公共入口，返回 `issues` / `healthy`，但不修复。未初始化或配置损坏时也保留依赖报告并列出问题；`healthy` 只表示这些完整性检查通过，不代替 `backends` 中的就绪状态。诊断问题不会单独改变退出码，应检查 `healthy`。

输出中的 `config_file` 为当前管理目录下 `tools.yaml` 的绝对路径：默认是 `$HOME/cli/tools.yaml`，使用 `--root` 时指向该目录。普通输出和 `--json` 都包含此字段；即使文件尚不存在，也显示预期位置，`initialized` 表示配置是否已存在。

管理器更新不会把校验失败的受管运行时降级为外部程序；类型不匹配的环境会在执行前拒绝。初始化前探测 pnpm 时会使用选中或从 PATH 发现的 Node。`setup binary` / `setup bash` 不接受语言程序路径或 bootstrap 参数，错误组合不会创建状态。

### 3. 按后端安装 CLI

以下示例分别执行，不要求安装全部后端。`register` 只写 `tools.yaml`，不安装包。同一 ID 不能重复注册；已有工具直接执行 `install` 或 `update`，修改注册则编辑配置。`--command` 可以重复使用，格式为 `对外命令` 或 `对外命令=原命令/相对路径`。

uv/pnpm 默认用 ID 作为包名和命令名；仅在包名不同、使用 scoped package [带作用域包名] 或导出别名时提供 `--package` / `--command`。binary/bash 仍需显式命令目标，唯独精确的 Herdr 官方脚本 URL 自动补齐安装变量和命令路径；不猜测任意归档或脚本路径。`--url` 未提供 `--sha256` 时自动下载并计算摘要，写入严格 YAML；后续安装仍校验该摘要，不自动接受内容变化。已有摘要参数继续兼容，提供时注册不下载。`register --dry-run` 展示推断值及摘要，不保存配置；自动摘要需要网络。自动摘要只固定首次下载内容，不证明发布者身份。`--metadata` / `--repo` 的解析规则不变。

#### 注册：区分 ID、包名和导出命令

这三个名称可以分别选择：

| 字段 | 含义 | 示例 |
| --- | --- | --- |
| 位置参数 `<id>` | `tools.yaml` 中的键；供 `install`、`update`、`list` 使用 | `graphify` |
| `--package` | 要安装的 registry distribution [注册表发行包]；uv/pnpm 默认等于 ID | `graphifyy` 或 `@tobilu/qmd` |
| `--command NAME=TARGET` | `<root>/bin` 中的公共命令及其启动的包命令或安装文件 | `graphify=graphify` 或 `agy=home/.local/bin/agy` |

- uv/pnpm：`TARGET` 是包实际提供的可执行命令名，不是文件路径。不传 `--command` 时导出 `ID=ID`；仅设置 `--package` 不会发现或改变命令名。应查看包文档、Python console entry points [控制台入口] 或 npm `bin` 元数据。
- Bash：`TARGET` 是相对于安装代次的文件路径，目标必须留在该代内。不要填写绝对路径、`~/cli/bin` 或整段 Shell 命令。
- 提供任意一个 `--command` 就会替换默认导出集合。多个命令需要分别重复指定；若别名和原命令都需要，两者都要列出。所有注册项的公共命令名必须唯一，`clim` 为保留名。`--command NAME` 只是 `NAME=NAME` 的简写，不会自动查找可执行文件。
- `register` 要求配置已初始化，但不要求包已经安装。仅初始化、不下载管理器可用 `clim setup binary`，也可按下文准备指定后端。注册不检查声明的可执行文件是否存在，安装时才检查。它也不会把 `<root>/bin` 加入 PATH；PATH 中其他同名命令不证明 clim 已完成安装。
- 新 ID 只注册一次。已有 ID 先用 `clim list <id>` 检查，再用 `clim register <id> --update ...` 原地修改（或编辑 `tools.yaml` 中对应条目并保留其他项），最后预览并安装/更新。不要仅为修改包名、版本、运行时或导出命令就注销已安装工具。
- `--version` 默认为 `latest`；uv/pnpm 也支持精确包版本。不要把 `npm install`、`pip install` 整段命令或其全局安装参数传给 clim。

#### uv：注册 Python CLI 包

先确保已有可用的 Python；`setup uv` 安装的是 uv 管理器，不是 Python。需要选择解释器时，使用 `clim setup uv --runtime /absolute/path/to/python3`。

```sh
clim setup uv --dry-run
clim setup uv
clim status
clim register ruff --backend uv
clim install ruff --dry-run
clim install ruff
"$HOME/cli/bin/ruff" --version
```

`graphifyy` 的发行包名与命令名不同。把实际命令 `graphify` 用作 ID，即可导出它：

不要替换成 `pnpm install graphify`：npm 的 `graphify@1.0.0` 是随机图生成库，没有 `bin` 命令入口，不是 Python 的 `graphifyy` CLI [命令行工具]。依赖安装成功不会产生 `graphify` 可执行文件；修改 PATH 或添加全局安装参数不能解决包名不匹配。不要自动删除未知项目中的这个依赖。

```sh
clim setup uv
clim register graphify --backend uv --package graphifyy
clim list graphify
clim install graphify --dry-run
clim install graphify
"$HOME/cli/bin/graphify" --help
```

若 `clim list graphify --json` 已显示后端 `uv`、包 `graphifyy` 和 `installation: null`，说明注册正确，但尚未安装。跳过上面的 setup/register 行，直接继续安装预览和实际安装。同一个 ID 不能重复注册；修改注册前先检查已有安装。

#### 单工具运行时与安全安装诊断

从 clim 0.2.0 起，`register --runtime /absolute/path` 为 uv 工具选择**已安装**的 Python，为 pnpm 工具选择 Node。它不会修改其他工具的默认运行时、安装运行时或静默换解释器重试。未指定时保持原有 setup/默认选择；binary 与 Bash 注册不接受此参数。添加可选 YAML `runtime` 字段前，先升级旧版 clim。

例如 `graphifyy==0.9.134` 在 Python 3.15 下因依赖没有兼容 wheels [轮子包] 而失败；同样的仅轮子包安装在已有 Python 3.13 下成功。先检查下列路径在你的机器上存在，再将以下替代注册用于**新** ID：

```sh
clim register graphify --backend uv --package graphifyy \
  --runtime /opt/homebrew/bin/python3.13
```

对于已注册 ID，可用 `clim register graphify --update --runtime /opt/homebrew/bin/python3.13` 原地更新（也可用 `--runtime-policy latest-compatible`，或用 `--clear-runtime` 恢复后端默认运行时），也可以直接编辑 `~/cli/tools.yaml` 中的现有条目，不要重复注册，也不要为一个工具修改所有 uv 工具的默认解释器：

```yaml
graphify:
  backend: uv
  version: latest
  package: graphifyy
  runtime: /opt/homebrew/bin/python3.13
  commands:
    graphify: graphify
```

将此条目保留在现有 `tools:` 映射内，并保留其他设置。执行 `clim install graphify --dry-run`，再执行 `clim install graphify` 和 `"$HOME/cli/bin/graphify" --help`。预览验证运行时，但不会执行包解析器的依赖安装。安装失败提供所选 Python 和固定安全类别：轮子包、Python 要求、依赖解析、下载或访问错误；未分类错误仍隐藏子进程 stdout/stderr [标准输出/错误]。不要通过关闭仅轮子包构建限制或暴露凭据来获得更多信息。

pnpm 同样支持：`clim register qmd --backend pnpm --package @tobilu/qmd --runtime /absolute/path/to/node`。选择运行时不能保证所有包兼容；原生构建仍须精确、显式授权。

若需要包提供的两个命令，用下面的替代行换掉上面的注册行；不要重复注册 `graphify`：

```sh
clim register graphify --backend uv --package graphifyy \
  --command graphify --command graphify-mcp
```

若需要不同的公共命令名，另一种替代写法是 `--command my-graphify=graphify`：仍用 `install graphify` 选择注册项，运行时使用 `my-graphify`。除非同时提供 `--command graphify`，否则只导出该别名。Python 与包的兼容要求仍需满足；依赖需要源码构建时，uv 的 wheel-only [仅轮子包] 安装可能失败。注册成功不代表包兼容。

#### 自动兼容运行时策略

更新后的 0.2.0 包含这项明确启用的功能；已有旧 0.2.0 安装通过 Homebrew `revision 1` 升级。固定的 `runtime` 路径不会自动切换，省略字段保留原有默认选择。对**新**的 uv 或 pnpm 注册项，按需选择一个例子：

```sh
clim register ruff --backend uv --runtime-policy latest-compatible
clim register prettier --backend pnpm --runtime-policy latest-compatible
```

`--runtime-policy` 与 `--runtime` 互斥。已有 ID 可用 `clim register <id> --update` 原地更新（保留未指定字段如 `allow_builds`；更改 Bash 脚本 URL 或摘要会重置 `--allow-script` 信任授权），或编辑 `tools.yaml` 中的 `runtime` 字段：

```sh
clim register graphify --update --runtime-policy latest-compatible
clim register graphify --update --clear-runtime
```

```yaml
runtime:
  policy: latest-compatible
  # 可选：仅从这些已有的绝对路径中选择。
  candidates:
    - /opt/homebrew/bin/python3.15
    - /opt/homebrew/bin/python3.13
```

pnpm 改为 Node 路径。省略 `candidates` 时，从当前/已配置运行时、有限的 `PATH` 目录（覆盖 `/opt/homebrew/bin` 等大型目录）以及同级 Homebrew keg-only [独立版本] 目录 `opt/{node@,python@3}*/bin` 中发现带版本的 Python/Node 命令。发现阶段会先去重再最多探测 32 个路径，保留最多 8 个不同候选，按数字版本从新到旧排序；同一版本的正式版优先于预发布版。这不是全盘扫描全部运行时。显式清单须包含 1–32 个路径；不可用的候选会跳过，不会下载。

安装只解析一次目标包版本，冻结运行时身份，再逐个使用独立新代次尝试；共用五分钟安装器执行预算。失败的候选或安装代次会自动清理，激活新代次时仅保留当前活跃代次及最多两个较早的受管回滚代次，不触碰非受管用户文件。只有首次 uv Python/轮子包或 pnpm Node 版本不兼容错误允许尝试下一个候选。网络、访问、未知、完整性、导出及已授权构建失败立即停止该工具。构建权限不变，仍共用最多十个工具任务并串行激活。

`install`、`update --all` 和 setup 的工具阶段使用该策略。`update <id>` 仍跳过缺失或固定版本的工具。每次适用更新都会重新评估新候选，即使包版本相同；新候选不兼容后，可复用已验证且匹配的旧安装。新包版本重新检查。只有安装与导出验证成功才激活新记录；失败保留旧安装。回滚使用保留记录的原运行时，不使用今天的首选版本。安装验证不保证第三方命令的所有功能正常。

**`tools.yaml` 保留策略，不自动改写成实际运行时路径。**安装记录保存实际路径、版本与身份。升级 clim 本身不会升级已安装工具。预览列出候选并标为 `runtime_compatibility: untested`，不安装依赖。旧版 clim 不能读取新策略映射；降级前应改回固定路径或省略字段。

#### pnpm：注册 npm CLI 包

先确保已有可用的 Node；`setup pnpm` 不安装 Node。需要选择运行时时，使用 `clim setup pnpm --runtime /absolute/path/to/node`。

```sh
clim setup pnpm --dry-run
clim setup pnpm
clim status
clim register prettier --backend pnpm
clim install prettier --dry-run
clim install prettier
"$HOME/cli/bin/prettier" --version
```

把 `npm install -g @tobilu/qmd` 改为 pnpm 后端的 clim 注册，使用包实际提供的 `qmd` 命令：

```sh
clim setup pnpm
clim register qmd --backend pnpm --package @tobilu/qmd
clim list qmd
clim install qmd --dry-run
clim install qmd
"$HOME/cli/bin/qmd" --help
```

若要别名，用 `clim register qmd --backend pnpm --package @tobilu/qmd --command notes=qmd` 替换注册行。管理时仍用 ID `qmd`，运行时用 `notes`；两种公共命令都需要时，再加 `--command qmd`。npm scoped package [带作用域包名] 应写在 `--package`，不是 ID。clim 安装独立工具代次，不执行 npm/pnpm 全局安装，也不导入已有全局安装。

uv 后端只接受无需源码构建的发行包；pnpm 默认禁用包安装脚本。其他包若需要构建，必须先审核再配置精确的 `allow_builds`，不能为绕过失败而扩大许可，也不会回退 npm。上述步骤是安装用法，不代表所有包或运行时组合都兼容。

qmd 等包还需核对所选版本的 Node 要求和原生依赖。`register` 或 `--dry-run` 成功不证明依赖能安装。所需构建许可在对应工具的 YAML `allow_builds` 中编辑，限定精确依赖名和版本；没有 `register --allow-builds` 参数。见 [pnpm 构建许可](#pnpm-构建许可)。

#### bash：声明安装文件并授权脚本

`clim setup bash` 只检查系统 `/bin/bash`，不会安装另一个包管理器。使用 `inspect-script` 审核脚本及后续下载，再用 `--allow-script` 明确授权；注册自动计算摘要，无需复制填写。不要直接执行 `curl … | sh`。下文「Bash / curl 安装器」提供完整的 Herdr 实例及 Hermes 配置。

`--allow-script` 只授权执行，**不声明也不查找可执行文件**。除精确的 Herdr 预设外，必须提供 `--command NAME=RELATIVE_PATH`。`declare at least one command` 表示缺少这项导出声明，不是已经查找安装包后发现没有命令。参见 [Antigravity](#antigravityid-与命令名不同)，了解注册 ID 与实际命令名不同的情况。

#### binary：安装现成发行物

Binary [二进制] 注册示例：以下 `example.org` 和 `acme/demo` 均为占位值，实际使用前必须替换。直接 URL 自动计算并固定摘要；若发布者提供可信摘要，可用 `--sha256` 显式指定。

```sh
# 原始文件解压后的名称固定为 artifact。
clim register demo-url --backend binary \
  --url https://downloads.example.org/demo \
  --command demo-url=artifact

# 归档中的路径相对于解压后的 payload；不要填写 ~/cli/bin 路径。
clim register demo-tar --backend binary \
  --url https://downloads.example.org/demo.tar.gz \
  --format tar-gz --command demo-tar=bin/demo

# 版本元数据负责给出当前平台的 URL、格式和摘要。
clim register demo-meta --backend binary \
  --metadata https://updates.example.org/demo.json --command demo-meta=bin/demo

# GitHub Release 的资产名称必须唯一匹配；资产须有 SHA-256，否则补 --sha256。
clim register demo-release --backend binary --repo acme/demo \
  --asset-template 'demo-{tag}-{os}-{arch}.tar.gz' --command demo-release=bin/demo
```

### 4. 日常管理

`update --all` 按 `tools.yaml` 处理全部注册项：未安装的执行首次安装，已安装的按配置更新，固定版本也会处理但不会擅自升级到 `latest`。所有后端在来源摘要、目标版本和安装配置未变，且安装记录、命令目标和公共入口校验通过时报告 `up-to-date`，不重复安装或重跑脚本。任一项失败则返回非零并继续处理其他项；可先运行 `clim update --all --dry-run` 预览，预览不会安装或写入状态。即使 PATH 中已有其他方式安装的 Ruff，也不代表 clim 已管理它；受管安装不会自动接管未知入口。

单项命令保留原语义：`register ruff ...` → `install ruff` → `update ruff`。`update <id>` 对未安装项报告 `not-installed`，对固定版本报告 `pinned`；要首次安装或应用固定配置，使用 `install <id>`。

以下命令按需执行，不是连续执行脚本；回滚需要存在较早的保留代次。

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

| 命令 | 作用与边界 |
| --- | --- |
| `setup [backend]` | 创建目录、准备默认 uv/pnpm 并安装全部注册项；显式后端只准备该后端，`setup binary` 只初始化；可选程序路径或 bootstrap 清单 |
| `status` | 只读报告依赖版本、路径、配置和后端就绪情况；无需初始化 |
| `register <id> ...` | 新增注册，不安装；加 `--update` 可原地编辑已有注册项（`--clear-runtime` 清除运行时覆盖/策略）；uv/pnpm 默认包名和命令名为 ID，binary/bash 需命令目标 |
| `install <id> / --all` | 按配置准备新代，验证后激活；可用于重新安装 |
| `install <id> / --all --dry-run` | 解析目标并报告当前/目标版本，不执行安装、不写持久状态 |
| `install --list [id]` | 只读表格显示注册项、安装状态/版本与记录的运行时；`--json` 输出结构化行 |
| `update --all` | 处理全部注册项，安装缺失项并按配置更新，包括固定版本；已验证且未变化的安装不重装 |
| `update <id>` | 更新已安装且版本为 `latest` 的单项；否则报告 `not-installed` / `pinned` |
| `list [id]` | 无 ID 查看概览；有 ID 查看注册、来源和完整安装记录 |
| `status --verify` | 检查 PATH、待恢复事务、已装命令和安装记录；查看输出中的 `issues` / `healthy` |
| `rollback <id>` | 切换到最近的较早保留代次，验证该代，不下载 |
| `uninstall <id>` | 移除受管入口和活跃指针；保留注册、历史代次及数据 |
| `unregister <id>` | 删除注册；已安装时必须先卸载 |
| `inspect-script <url>` | 下载脚本，输出内容和摘要供审核，不执行 |

安装/更新操作必须指定一个 ID 或 `--all`，不能同时指定。独立的 `install --list [id]` 模式接受可选过滤项、拒绝 `--all`，无需初始化。它只报告记录事实，不获取变更锁、恢复事务、探测运行时或联系包仓库；完整性检查用 `status --verify`。批量失败继续报告其他工具，任一失败时总体返回非零。安装预览的 `planned` 不是安装成功或运行兼容性的保证。

#### 批量安装与并发

- `clim install --all` 使用 **uv、pnpm、Bash 和 binary 共用的最多 10 个并发任务**准备工具，不按后端分组串行执行，也不是每种后端各 10 个。解析、下载、后端安装与代次验证可以重叠进行。它会主动安装/重装工具；若要跳过已验证且未变的安装，用 `update --all`。
- `clim update --all` 和裸 `clim setup` 的工具安装阶段共用这个有上限的任务池。单项失败会记录并继续处理其他项，总体返回非零。全局初始化/锁/恢复失败可能在任务启动前终止命令。
- 只有一个协调者串行激活已完成的代次，保护共享事务日志、公共入口和安装索引。完成与激活顺序可能不同于 ID 顺序，但返回结果仍按 ID 排序。单个工具只用一个任务，空批次不启动任务。
- 裸 `setup` 先用最多两个任务准备 uv/pnpm 管理器，串行发布管理器状态，再启动工具任务池；两个阶段不重叠。工具并发上限固定为 10，没有 `--jobs` / `--parallel` 参数，包管理器内部任务不计入此上限。不要对同一 root 同时启动多个 clim 修改命令：变更锁仍会拒绝重叠命令。

有待恢复的管理器发布或安装事务时，安装预览会报错，不修复或改写状态；可先用 `status --verify` 查看，再由下一次真实操作尝试恢复。

旧入口 `init`、`check`、`info`、`doctor` 已移除，分别改用 `setup binary`、`install --dry-run`、`list <id>`、`status --verify`。配置和安装记录无需迁移；调用旧命令的脚本需要更新。

固定版本：运行 `clim register <id> --update --version <exact-version>`（或把 `tools.yaml` 对应工具的 `version` 改为带引号的精确版本），再执行 `install <id> --dry-run` 和 `install <id>`，或使用 `update --all` 批量应用配置。只有单项 `update <id>` 会跳过固定版本；恢复最新版本选择则改回 `"latest"`。没有单独的 `pin` / `unpin` 命令。

### 5. 全局选项与独立管理目录

| 选项 | 含义 |
| --- | --- |
| `--root <path>` | 指定管理目录；默认 `$HOME/cli`，不会自动读取当前目录的配置 |
| `--dry-run` | 预览，不写持久状态、不执行安装产物；仍可能读取网络元数据 |
| `--json` | 输出紧凑 JSON，适合自动化（且不在 stderr 输出进度）；普通模式下 `list`、`status`、`install`、`update` 输出易读表格/报告（批量运行时在 stderr 输出进度），其余命令输出缩进 JSON |

```sh
# 测试目录独立于默认 ~/cli；后续命令都要继续传同一个 --root。
ROOT="$HOME/cli-test"
clim --root "$ROOT" setup binary
clim --root "$ROOT" list --json
export PATH="$ROOT/bin:$PATH"
```

`--root` 只改变配置与受管副本的存储目录；默认管理器入口仍是 `$HOME/.local/bin`。不要仅靠 `--root` 隔离真实的 `setup` 测试；还应使用临时 HOME。`setup --dry-run` 不创建管理目录或入口，但会读取官方发行元数据。

## 环境准备

Python 和 Node **没有 clim 版本白名单或上限**，包括预发布版本。clim 使用选定的运行时，由 uv 的解释器/包兼容性检查和 pnpm 的 `engineStrict` 检查判断真实兼容性；不会仅因运行时发布新版本而拒绝 setup 或安装。运行时与包管理器版本不需要一一配对。

目前实现的管理器适配范围为 uv **0.14.x**、pnpm **>=10.19 <11 或 >=12.23 <13**。默认安装使用官方最新稳定版；若上游发布未适配版本或资产缺少 SHA-256，明确报错，不静默回退旧版。可用 `--manager` 选择兼容管理器，或使用有明确摘要的 bootstrap 清单。clim 不绕过真实的包兼容性错误。

pnpm 12 使用 `pnpm-workspace.yaml`、私有 `PNPM_CONFIG_HOME` 和 `allowBuilds`；pnpm 10 保留原有配置与 `onlyBuiltDependencies`。两者都先禁用脚本安装、验证完整性，再执行精确授权的构建，不继承用户全局配置。

- `setup` 默认安装管理器，Python/Node 从已有选择或 PATH 检测，也可以指定绝对路径。用 `--manager` 选择外部管理器时，记录解析符号链接前的路径；新安装计划重新读取外部来源，识别原地升级和运行时链接更新。检查不改写 `environments.yaml`。
- 升级 clim 后，旧的外部管理器配置可执行一次 `setup uv/pnpm --manager /实际路径`，记录来源路径。明确指定的运行时路径不会被静默替换；该路径消失时仍需重新选择。受管管理器、Bootstrap [环境引导安装] 副本与既有代次的安装记录仍严格校验快照完整性；旧解释器不可用时，回滚仍可能失败。
- 缺失环境时使用 `clim setup pnpm --bootstrap /path/bootstrap.yaml`。这是明确授权的私有安装，不修改全局环境；清单示例见 [examples/bootstrap.yaml](../examples/bootstrap.yaml)。
- Bootstrap [环境引导安装] 使用用户指定的 HTTPS 发行物和 SHA-256。程序下载后先验证，再读取版本；不执行远程安装脚本，不自动猜测安装来源。
- 清单仅支持 raw、tar、tar.gz；拒绝包含符号链接/硬链接的归档。因此并非所有上游运行时归档都能直接使用，需要提供符合约束的、对应当前平台的发行物。
- 公共 registry [包仓库] 固定为 PyPI / npm registry。V1 不支持私有 registry、代理或继承用户认证配置。

## Configuration [配置]

### 配置文件职责

| 文件 | 是否手动编辑 | 用途 |
| --- | --- | --- |
| `~/cli/tools.yaml` | 是 | 工具注册、期望版本、来源、命令映射和构建许可 |
| 自行保存的 `bootstrap.yaml` | 是 | `setup --bootstrap` 使用的可信环境发行物清单，不会自动加载 |
| `~/cli/environments.yaml` | 否 | `setup` 记录的程序绝对路径、版本、摘要和受管身份 |
| `~/cli/installed.yaml` | 否 | 从实际安装重建的索引，不是安装权威 |
| 各代 `receipt.yaml` / `state/transaction.yaml` | 否 | 安装事实和中断恢复记录，不要通过编辑它们切换版本 |

指定 `--root` 时，以上 `~/cli` 路径均替换为该目录。不要把令牌或密码放进 YAML、URL 或脚本环境。

### `tools.yaml`

下面是完整的配置结构，可在 `setup` 后编辑。未知字段、重复键、跨工具重复命令及逃逸路径会被拒绝。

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

| 字段 | 规则 |
| --- | --- |
| `schema_version` | 必填，当前为整数 `1` |
| `trusted_hosts` | 可省略，默认空列表；填写额外下载/重定向主机名，不是 URL、通配符或脚本执行授权 |
| `tools.<id>` | 工具 ID：首字符为 ASCII 字母或数字，其余仅字母、数字、`.`、`_`、`-`，最长 128 字符 |
| `backend` | 必填：`binary`、`uv`、`pnpm`、`bash` |
| `version` | 默认 `"latest"`；或精确版本字符串。数字外观也必须加引号，不支持版本范围 |
| `package` | 仅 uv/pnpm 必填；纯包名，不含版本、URL、Git 路径或本地路径 |
| `source` | 仅 binary/bash 必填；来源结构见下文，不能和 `package` 混用 |
| `commands` | 必填非空映射：键为公共命令名，值为原命令名或产物内路径；`clim` 为保留命令 |
| `allow_builds` | 仅 pnpm 可配置，默认空；每项明确 `package` 和精确字符串 `version`，不接受 `latest` |

命令映射取决于后端：

- uv/pnpm：`commands: {my-ruff: ruff}` 把包提供的 `ruff` 导出为 `my-ruff`；不能填写任意脚本或路径。
- binary：值相对于解压后的 `payload`；raw 文件使用 `artifact`，归档使用例如 `bin/demo`。
- bash：值相对于整个新代目录，例如 `home/.local/bin/hermes`；最终目标仍须在该代内。

修改配置不会立即安装或切换版本，先运行 `install <id> --dry-run` 再执行安装。每个工具只有一个后端，失败时不会自动切换来源。

#### pnpm 构建许可

pnpm 的构建许可示例为 `allow_builds: [{package: "example-plugin", version: "1.2.3"}]`。仅在审核包及精确版本后填写，不要为消除安装错误而扩大许可。即使存在许可，也先禁用所有脚本安装并核对计划摘要，再对固定依赖图执行授权构建；构建前后复核锁文件。

### Binary 来源配置

以下片段替换 binary 工具的 `source` 字段；URL 和全零摘要是占位值，**不可直接用于真实安装**。YAML 中格式为 `raw`、`tar`、`tar-gz` 或 `zip`。

**直接 URL**：需要事先核验的 64 位十六进制 SHA-256。

```yaml
source:
  kind: url
  url: https://downloads.example.org/demo.tar.gz
  sha256: "0000000000000000000000000000000000000000000000000000000000000000"
  format: tar-gz
```

没有版本元数据时，`"latest"` 使用 `content-<摘要前缀>` 标识固定内容，不保证发现远端最新版。更新 URL/摘要需明确修改配置；要自动发现版本变化，使用下面两类来源。

**版本元数据 URL**：

```yaml
source:
  kind: metadata
  url: https://updates.example.org/demo.json
```

该 URL 返回 JSON；例如：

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

Intel 平台键为 `darwin-amd64`，必须提供当前平台的条目。固定版本必须与 JSON 的 `version` 一致。此例的产物域名不同于元数据域名，应在 `tools.yaml` 的 `trusted_hosts` 中加入 `downloads.example.org`。

**GitHub Release**：

```yaml
source:
  kind: github-release
  repo: acme/demo
  asset_template: "demo-{tag}-{os}-{arch}.tar.gz"
  # 资产没有上游 SHA-256 时，补充审核过的 sha256 字段。
```

- `repo` 为 `owner/name`；V1 使用 github.com，不配置企业实例。
- 模板变量：`{tag}` 是原始 tag，`{version}` 去掉开头的 `v`，`{os}` 为 `darwin`，`{arch}` 为 `arm64` 或 `amd64`。不是 glob [通配模式]，必须唯一匹配资产名称。
- `"latest"` 按上游正式 release 策略选择，不承诺最高语义版本。固定版本须填写完整 tag，例如 `"v1.2.3"`。
- 根据资产名识别 `raw`/`tar`/`tar-gz`/`zip`（有界解压拒绝符号链接、加密条目、特殊 Unix 模式、路径穿越与超限膨胀）；不支持源码编译或自动跨架构运行。
- 上游无 SHA-256 时必须显式提供 `sha256`；若两者都有则必须一致。显式摘要不会随新版本自动更新。

### `bootstrap.yaml`

保存为你选择的文件路径，再传给 `setup`。以下为 pnpm/Node 的完整结构，先替换为当前平台、支持版本范围内的可信发行物和实际摘要：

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

`programs` 仅接受 `uv`、`python`、`pnpm`、`node`；uv 对应 uv/python，pnpm 对应 pnpm/node。列出的相关程序会私有安装，未列出的相关程序从 PATH 查找。`source` 使用上述 binary 来源结构；`command` 为该发行物解压后的相对路径。不能与 `--manager` / `--runtime` 同时使用，也不支持 Bash bootstrap。

### 目录与 `.gitignore`

```text
~/cli/
  tools.yaml                 # 注册及期望版本
  environments.yaml          # 管理器和运行时身份
  installed.yaml             # 可重建索引，不是安装权威
  .gitignore                 # 默认忽略个人配置和运行目录
  bin/<command>              # 指向工具 current/exports 的公共链接
  tools/<id>/
    current                  # 指向 generations/<generation>
    generations/<generation>/
      receipt.yaml           # 实际版本、来源摘要、环境与导出
      exports/               # 命令入口
      payload/               # binary 文件；语言后端使用各自私有目录
  managers/                  # 受管管理器
  runtimes/                  # Bootstrap 运行时
  data/<id>/                 # Bash 安装器显式使用的持久数据
  state/transaction.yaml     # 中断恢复记录
```

源码 `Cargo.lock` 和 `examples/` 中的示例配置保留在版本库。管理目录的个人 YAML、receipt 所在 tools 目录、bin、state、缓存、环境和 data 目录默认加入 `.gitignore`，不覆盖已有忽略项。自行保存的 bootstrap 清单不是自动忽略项，不要把凭据写入其中。

## Bash / curl 安装器

支持 `curl … | bash` 这类发行方式，但**不会直接把网络响应通过管道执行**。先下载供审核，再注册并明确授权；注册自动计算并固定 SHA-256，真正安装时重新校验，保存 `installer.sh`，通过 `/bin/bash` 执行本地文件。自动计算不代替审核；如需确保使用审核时的确切内容，可显式传入该次 `inspect-script` 的 `--sha256`。

### Herdr：完整安装示例

官方命令 `curl -fsSL https://herdr.dev/install.sh | sh` 可改为以下流程。先查看 `inspect-script` 返回的 `script`、`sha256` 和警告，审核来源及后续下载；无需手动保存或填写摘要。

```sh
clim setup bash
clim inspect-script https://herdr.dev/install.sh --json
```

完成审核后执行：

```sh
clim register herdr --backend bash \
  --url https://herdr.dev/install.sh --allow-script
clim setup --dry-run
clim setup
clim list herdr
"$HOME/cli/bin/herdr" --version
```

精确 URL `https://herdr.dev/install.sh` 自动使用 `HERDR_INSTALL_DIR={prefix}/bin` 和 `herdr=payload/bin/herdr`，显式参数仍可覆盖；别名注册默认导出别名。公共入口为 `~/cli/bin/herdr`，不会覆盖已有的 `~/.local/bin/herdr`。`setup` 也会安装其他注册项，单独安装可用 `install herdr`。此前显式参数流程于 2026-12-27 在 macOS arm64 上安装了 Herdr **0.9.5**，验证了 `--version` 和 SHA-256；新版默认值仅通过离线回归，未重做上游或交互/Agent [智能体] 集成测试。上游脚本和版本可能变化，每次授权都应重新审核。

Bash 安装记录显示 `script-<摘要前缀>`，应用实际版本应使用工具的 `--version` 查看。`clim update herdr` 在摘要和配置未变且安装校验通过时报告 `up-to-date`，不执行安装器；若只想重新运行同一已授权脚本以获取应用更新，使用 `clim install herdr`。不要让 `herdr update` 绕过 clim 修改受管文件；脚本摘要变化时先重新审核并更新 `tools.yaml`。启动包装器保留私有 HOME 和受限 PATH，不会自动继承现有用户配置或发现所有外部 CLI。

### Antigravity：ID 与命令名不同

已检查的 `https://antigravity.google/cli/install.sh` 默认把命令 `agy` 安装到 `$HOME/.local/bin/agy`。clim 提供的私有 HOME 位于 `<generation>/home`，因此应声明 **`home/.local/bin/agy`**，不是 `antigravity`、`payload/bin/agy`，也不是你的真实 `$HOME/.local/bin/agy`。

```sh
clim setup bash
clim inspect-script https://antigravity.google/cli/install.sh --json
```

先审核返回的脚本、摘要和后续下载，再使用下面的注册。要固定刚审核的确切脚本，可额外传入其真实 `--sha256`；否则自动摘要固定的是注册时再次下载的内容。

```sh
clim register antigravity --backend bash \
  --url https://antigravity.google/cli/install.sh \
  --command agy=home/.local/bin/agy --allow-script
clim list antigravity
clim install antigravity --dry-run
clim install antigravity
"$HOME/cli/bin/agy" --version
```

用 `install/update/list antigravity` 管理注册项，运行公共命令时用 `agy`。若想导出 `antigravity`，用 `--command antigravity=home/.local/bin/agy` 替换命令参数。注册与路径映射已在独立 root 验证，但**未执行上游安装器**，完整兼容性未验证。工具自行更新修改受管命令后，可能导致 clim 后续完整性校验失败；应通过 clim 重装，而不是绕过校验。

其他 Bash 安装器需根据实际接口确定路径，不要直接复制此映射：

| 安装器目标 | 相对于代次的命令目标 | 所需配置 |
| --- | --- | --- |
| `$HOME/.local/bin/tool` | `tool=home/.local/bin/tool` | 安装器必须遵守提供的 HOME |
| `{prefix}/bin/tool` | `tool=payload/bin/tool` | 用安装器支持的目录参数或环境变量选择 `{prefix}/bin` |

`{prefix}` 是脚本参数/环境变量的模板，不是命令目标中的字面路径前缀。若安装器支持 `--dir`，可分别传入 `--script-arg=--dir --script-arg='{prefix}/bin'`；若文档提供环境变量，可用 `--script-env='APP_INSTALL_DIR={prefix}/bin'`。这些写法取决于具体接口，不是通用安装器参数。忽略上述设置、要求交互或安装到代次之外的脚本可能不兼容；不要为了让受管目标检查通过而把它指向真实 HOME。

### Hermes：安装器参数与 YAML 示例

```sh
clim inspect-script https://hermes-agent.nousresearch.com/install.sh --json
# 审核脚本、来源及它继续下载的内容，再明确授权；摘要自动计算。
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

该 Hermes 示例依据只读检查到的安装脚本接口整理，**未执行真实安装，不能视为已验证兼容**。其他安装器需要配置自己的目录参数和导出路径；不接受任意整段 Shell 命令。

对应的完整 YAML 文件示例如下。已有注册时，只合并 `tools.hermes`，保留现有根字段和其他工具。示例保持 `trusted: false`；审核来源、脚本内容、后续下载和真实 SHA-256 后，才能替换摘要并改为 `true`。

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

- `--script-arg` 是独立参数，不经过 `eval` 或 `bash -c`；`--script-env` 为显式的 `KEY=VALUE`，禁止覆盖保留环境变量，不要存放密钥。
- 模板仅支持 `{generation}`（新代目录）、`{prefix}`（新代 payload）、`{home}`（新代私有 HOME）、`{data}`（`~/cli/data/<id>`）。导出路径相对于新代目录，最终可执行目标必须留在该代内。
- 安装使用私有 HOME/XDG、关闭输入、不继承用户环境配置，Shell 配置修改通常落在私有 HOME。命令 wrapper [启动包装器] 保留对应 HOME 和显式工具环境。
- **这不是 Sandbox [沙箱]。** 脚本及子进程拥有你的权限，仍可能访问终端、写绝对路径、使用 `sudo`、下载未校验内容或修改其他程序；`--allow-script` 授权的是这条执行链，而不是保证无额外副作用。
- SHA-256 固定的是安装脚本，不保证它下载的应用版本。版本记录显示 `script-<摘要>`；`install --dry-run` 不会运行脚本探测应用更新，`update` 对未变且校验通过的安装不重跑脚本。主动重装使用 `install <id>`；上游脚本变更必须先重新审核并显式修改摘要。
- 失败保留旧公共入口，但不能撤销脚本对持久数据或外部系统的修改。回滚同样只切换保留代；卸载不运行任意上游卸载脚本，也不删除持久数据。

脚本的 `args` / `env` 默认空，`trusted` 默认 `false`。不能覆盖 HOME、PATH、BASH_ENV、XDG 等保留变量；`version` 只能为 `"latest"`，如需固定应用版本，应使用该安装器自己的参数。`trusted_hosts` 不限制安装器自行发起的后续下载。

## 常见问题

| 现象 | 处理方式 |
| --- | --- |
| `initialize with clim setup or clim setup binary first` | 在同一个 `--root` 下执行 `setup` 或 `setup binary`；配置不从当前工作目录自动加载 |
| Bash 注册报 `declare at least one command` | 提供 `--command NAME=GENERATION_RELATIVE_PATH`；`--allow-script` 是信任授权，不是自动查找命令 |
| uv/pnpm 包名与命令名不同 | `--package` 填发行包名，ID/`--command` 填实际命令；如 `graphify` + `graphifyy`、`qmd` + `@tobilu/qmd` |
| 工具已安装但命令找不到 | 检查对应 root 的 `bin` 是否在 PATH，运行 `status --verify`；不要手工复制整个语言环境到 bin |
| 环境版本不支持，或摘要变了 | 提供支持的程序路径并重新 `setup`；不要直接修改 `environments.yaml` 绕过检查 |
| 工具已注册、命令冲突或用户替换入口 | 编辑现有注册或选择唯一命令别名；检查冲突文件的来源，不要强制覆盖 |
| 下载主机不可信 | 审核实际产物/重定向域名，再把精确主机名加入 `trusted_hosts` |
| `HTTPS response exceeds size limit` | 元数据或产物超过对应上限；Ruff 等包的 PyPI 历史元数据现在允许 16 MiB，更新 clim 后重试；仍超限时停止并检查来源，不要取消保护 |
| 摘要不一致 | 停止安装并核对发行来源；不要自动接受新摘要 |
| uv 包需要源码构建 | V1 uv 后端仅接受无需构建的发行包；不能通过关闭校验解决 |
| pnpm 包需要安装脚本 | 审核后在 YAML 中给出精确构建许可；环境/引擎不兼容则换兼容环境，不会自动回退 npm |
| `update <id>` 报 `not-installed` / `pinned` | 单项模式分别跳过未安装或固定版本；用 `install <id>` 应用配置，或用 `update --all` 处理全部注册项 |
| 中断后存在事务 | 下一次真实变更会尝试恢复；保留 transaction 和 receipt，不要手工删掉来强行继续 |
| 回滚没有可用代次或旧运行时变化 | 回滚不会下载或修复旧环境；可按当前配置重新安装，外部数据不会回滚 |

## 安全与恢复边界

HTTPS 每次重定向检查可信主机；需要额外下载主机时在 `trusted_hosts` 中明确登记。SHA-256 确认下载内容，不单独证明发布者身份。未验证的新代不激活；安装失败保留旧版。全局变更锁和 YAML 事务记录支持中断恢复，但不宣称跨文件完全原子，也不是针对同权限恶意进程的安全沙箱。

不覆盖未知命令；替换或删除前复核链接。卸载仅移除活跃指针和受管入口，**保留注册、历史代次和外部数据**。回滚切换到较早的已验证本地代次，不下载，不回滚工具外部数据。外部运行时改变时拒绝回滚；程序及其动态依赖的全面不可变性不在 V1 保证内。

安装记录同时校验启动包装器和声明的命令目标（存在性、代次边界、摘要），不承诺整个依赖树不可变。`status --verify` 和更新的 `up-to-date` 判断还检查公共命令链接；入口缺失或被用户替换时明确报错，不覆盖用户文件。相同版本的命令目标、环境或构建许可配置变化会触发重新安装，而不是误报已更新。回滚只验证选定的最近较早代次；事务恢复只清理目标完全匹配的受管临时链接。

保留代次的运行时入口也必须指向记录的解释器，入口缺失、被替换或重定向时拒绝校验及回滚。索引重建忽略 `tools/` 中与安装无关的用户文件和目录，但真实安装的损坏 `current` 指针仍报错。归档允许标准 `./` 根目录条目，仍拒绝逃逸路径和未经许可的链接。Python 包名按标准归一化（小写，并合并连续的 `. _ -` 分隔符）；安装记录及事务中的嵌套来源字段同样严格拒绝未知字段。

root 解析符号链接后仍不得为文件系统根目录 `/`，普通目录别名可用。回滚忽略历史目录中的无关文件、目录和链接，但选中的安装记录损坏或为悬空链接时失败，不改用更旧的版本。命令可执行性按当前用户检查；其他用户有执行位不代表当前用户可执行。

归档限制为下载 256 MiB、全部解压数据 512 MiB、原始条目 10,000 个、单个扩展元数据 64 KiB；目录不能携带数据。解析前进行有界临时文件展开和原始条目检查。后台子进程也受安装期限和输出限制约束。

网络元数据默认最多 2 MiB。PyPI 的最新版本接口还包含全部历史发行物，因此仅该接口允许最多 16 MiB；固定 Python 版本仍使用 2 MiB 的单版本接口。pnpm 通过注册表的 `/<package>/latest` 或 `/<package>/<version>` 查询单版本，保留精确版本匹配和 `dist.integrity` 检查。不扩大归档限制或改变 HTTPS/摘要校验。

预览可读取网络元数据和已有环境版本，但不下载/执行安装产物，不写持久状态。失败的不完整代次目录会自动清理；成功激活后默认保留当前代次和最多两个较早的受管回滚代次，不触碰无关文件或目录。

已知次要限制：`uninstall --dry-run` 与 `rollback --dry-run` 目前仅展示计划，不执行完整所有权/历史代次预检；真实执行仍严格检查并可能拒绝。

## 验证

```sh
cargo fmt --check
cargo test --locked
cargo clippy --all-targets -- -D warnings
cargo build --release --locked
```

验证范围与尚未运行的真实生态检查见 [验证记录](verification.md)。
