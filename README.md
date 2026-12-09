# Even Layout

Herdr 的独立 Rust 布局插件：按**列模型**等分布局，并支持把窗格"移出"为新的独立竖屏列。

## 设计目标

- 以竖屏列为基准组织布局：顶层左右分割定义列，列内上下分割堆叠窗格。
- 每列等宽（与列内窗格数无关），列内窗格等高。
- 移出（pop）当前窗格成为最左 / 最右的新列，其余窗格保持相对顺序；全程只做 pane 移动，不关闭、不重建任何窗格，运行中的 shell 与 agent 进程不受影响。

## 安装与入口

运行平台为 macOS / Linux，不支持 Windows；要求 Herdr 0.9.5+，编译要求 Rust / Cargo 1.100+。运行二进制不需要 Python。

平台验证范围为 macOS ARM64；Linux 尚未经过实机验证。

### 从 GitHub 安装（推荐）

本仓库为 SHA-256 对象格式。Herdr 0.9.5 的安装器以默认 SHA-1 初始化临时仓库，安装和更新时需要为 Git 指定对象格式：

```sh
GIT_DEFAULT_HASH=sha256 herdr plugin install EvoBloody/herdr-plugins-even-layout --ref master
GIT_DEFAULT_HASH=sha256 herdr plugin update evo.even-layout
```

安装按插件清单执行 `cargo build --release --locked` 并清理编译中间产物（安装体积仅数 MB；更新需重新编译）。

也可全局设置 `git config --global init.defaultObjectFormat sha256` 代替每条命令的前缀；这会使之后所有新建仓库默认 SHA-256，向仍是 SHA-1 的旧仓库推送时会再次出现格式不匹配，按需取舍。

### 源码构建 + 本地 link（开发者）

较新的 Git（实测 2.54）执行 `git clone` 时会自动匹配远端对象格式。克隆后切换到仓库根目录（包含 `Cargo.toml` 和 `herdr-plugin.toml`），在 Herdr 管理的终端内执行：

```sh
cargo build --release --locked
herdr plugin link "$PWD" --enabled
```

以 link 方式安装时，修改 Rust 源码后需要重新构建。

快捷键由 Herdr 主配置管理，插件不会自动添加绑定。以下示例把四个动作分别绑到 `prefix+f`、`prefix+d`、`prefix+left`、`prefix+right`（按键可自定）：

```toml
[[keys.command]]
key = "prefix+f"
type = "plugin_action"
command = "evo.even-layout.even"
description = "等分窗格（列等宽且列内等高）"

[[keys.command]]
key = "prefix+d"
type = "plugin_action"
command = "evo.even-layout.even-vertical"
description = "等分竖排（列内窗格等高）"

[[keys.command]]
key = "prefix+left"
type = "plugin_action"
command = "evo.even-layout.pop-left"
description = "当前窗格移出为最左新竖屏列"

[[keys.command]]
key = "prefix+right"
type = "plugin_action"
command = "evo.even-layout.pop-right"
description = "当前窗格移出为最右新竖屏列"
```

修改主配置后，用 `herdr config check` 校验，通过后再执行 `herdr server reload-config`。

## 动作

| 动作 | 行为 |
|---|---|
| `even` | 每列等宽 + 列内窗格等高，一次完成 |
| `even-horizontal` | 仅每列等宽（未绑键示例） |
| `even-vertical` | 仅列内窗格等高 |
| `pop-right` | 当前聚焦窗格移出，成为最右新独立列；原列剩余窗格保持原位 |
| `pop-left` | 当前聚焦窗格移出，成为最左新独立列；其余列保持相对顺序 |
| `move-right` | 聚焦窗格剥离为独立新列，插到原列与右邻之间（源列仅含它时与右邻交换） |
| `move-left` | 聚焦窗格剥离为独立新列，插到左邻与原列之间（源列仅含它时与左邻交换） |
| `move-up` | 列内聚焦窗格与上邻窗格交换（`pane.swap`，比例不变） |
| `move-down` | 列内聚焦窗格与下邻窗格交换（`pane.swap`，比例不变） |

- 左右移动、列内上下交换都**首尾相连**：最右列的窗格再往右绕到最前端，列顶再往上与列底交换。
- 示例：`[p1/p3 上下] [p2]` 聚焦 p1 执行 `move-right` 后变为 `[p3] [p1] [p2]`，三列等宽；`[p1/p2/p3 上下] [p4]` 聚焦 p2 执行 `move-right` 后变为 `[p1/p3 等高] [p2] [p4]`——剥离出的窗格独占全高列，原列剩余窗格等高。

## 行为细节与限制

- 等分只调整分割比例；比例已在容差（1e-3）内时跳过，避免布局抖动。列等宽按列数分配，与列内窗格数无关。
- 移出与左右移动通过 `pane.move` 的临时 tab 中转实现，窗格的 terminal 与进程全程保留；失败时报告中转 tab 位置以便找回窗格。左右移动通常只中转聚焦窗格本身（一次跳出跳回），其余窗格原地不动；目标位置在最前端（最右列绕回、单窗格列与首列交换）时无法直达，会经中转整表重建一次。移动后自动重新等分。列内上下移动只用一次 `pane.swap`（交换两个窗格的树位置），比例与进程完全不变。
- `pop-left` 会把其余窗格经中转重排（视觉上一次整体跳动），相对顺序保持不变；tab 以某个窗格为锚点，始终非空。前缀末列为多窗格列时，其顶部以下窗格先中转、重建后恢复，避免插入嵌套进列内部。
- 已是边缘独立列时执行对应移出动作为 no-op；单列布局时左右移动为 no-op；zoom 状态（先 `prefix+z` 退出）和"上下分割里嵌套左右分割"的异形树会被明确拒绝，不做破坏性操作。
- 顶层分割若为上下方向（整 tab 视作单列），等分退化为仅调列内等高。
- 奇数格数会有 ±1 格取整残差，与 tmux 行为一致。

## 架构

| 模块 | 职责 |
|---|---|
| `main.rs` | 解析动作与 `--tab` / `--pane` 参数，解析调用 tab |
| `client.rs` | 经 Unix socket 与 Herdr API 通信（一连接一请求） |
| `tree.rs` | 布局树模型：列分解、等宽/等高目标计算 |
| `pop.rs` | 等分执行、pop 移出与左右移动的中转序列 |

会话布局导出为 `tree::Node` 二叉分割树；列模型把顶层 `right` 分割链分解为列，`width_targets` / `height_targets` 产出 `layout.set_split_ratio` 更新计划。pop 动作先用 `pane.move` 把窗格移入临时 tab，再按目标列序移回原 tab，插入总是发生在链尾单窗格处以避免嵌套进列内部。

## 开发与测试

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
herdr plugin log list --plugin evo.even-layout
```

测试覆盖列模型树计算（列计数、等宽/等高目标、异形树拒绝）和真实 Unix socket 契约（pop 的完整中转序列、多列中转、左右移动的剥离与环形回绕、整表重建、no-op、失败报告、zoom 拒绝、等分比例更新）。
