# ADR-0004：V2.1–V2.5 桌面体验与 `Code - OSS 1.151.1` 全面对齐路线图（分栏/光标/上下文交互、诚实热重连首选项、Dark 2026 Modern UI、六轴正交布局与纯净基线逐面板精修）

- **状态**：已采纳（Accepted）
- **日期**：2026-12-24
- **关联项目与里程碑**：Linear `P-DRS-15`（`rscode`）— `M10 [V2.1]` 至 `M14 [V2.5]`（`DRS-311`–`DRS-322`，共 5 个里程碑、12 个原子 Issue）
- **决策者**：Drswith

## 一、背景、V2.0 桌面体验差距审计与五阶段拆分动因

在 `M0`–`M9`（`DRS-290`–`DRS-310`，PR `#1`–`#13`）全部合入 `main` 后，`rscode V2.0` 已完成纯 CPU 双层绘制内核、LSP/DAP/SCM/PTY、声明式 `.vsix` + `wasmi` 三层插件漏斗与三端安装包流水线。但对照锁定基线 **`B4` `Code - OSS 1.151.1`（2026-12，`MIT`）** 桌面实测与源码审计后，共识别出 **7 项深层工程差距**；结合当前核心模块代码规模（`rscode-workbench/src/lib.rs` `7,581` 行、`editor_canvas.rs` `1,269` 行、`diff_editor.rs` `1,224` 行、`search.rs` `1,375` 行、`index.rs` `1,307` 行、`keymap.rs` `1,159` 行、`rscode-theme/src/lib.rs` `984` 行），为杜绝制造“界面能点但底层无响应的假开关”并有序拆解大文件棘轮，将其规划为 **`M10 [V2.1]`–`M14 [V2.5]` 五个演进里程碑**：

1. **分栏关闭死胡同与静态光标不闪烁**：
   - `lib.rs:7023` 分栏标题栏仅渲染拆分按钮、空白窗口拆分后无任何鼠标 `×` 关闭入口、`close_matching_tabs_in_node`（`lib.rs:3924`）删除文件后未调用 `remove_leaf` 回收空 `Split` 节点，且关闭含未保存脏文件的整组缺确认流；
   - `editor_canvas.rs:1156` 为保持空闲零重绘显式硬编码了静态 `2px` 竖条光标，`terminal_panel.rs:504` 与 `hash_terminal_revision` 同样无闪烁相位状态。
2. **全局 Hover Tooltip 与上下文右键菜单未接线**：
   - `chrome.rs` 与 `lib.rs` 中所有 `let _ = tip;` 丢弃了提示文案，全仓仅 `explorer.rs:446` 有 1 处静态菜单；完整补齐必须实时反查 `Keymap` 当前绑定、求值 `WhenContext`/`WhenExpr` 并合并 `.vsix` 的 `contributes.menus`。
3. **首选项仅 3 个硬编码键、写回抹除注释，且面临 850+ 上游键的“假开关”治理挑战**：
   - `settings.rs` 仅支持 3 个键且 `serde_json::to_string_pretty` 会抹除注释与未知键；
   - 解析 JSONC 仅占 25% 工作量，75% 在于跨编辑器/Diff/保存/索引/搜索/终端的运行期动态热重连（含 `editor.wordWrap` 软折行），且必须通过“三级诚实分级”严防未接线键渲染成假复选框。
4. **默认视觉停留在 2023 `Dark Modern` 扁平壳层，未跟进 2026 两代默认升级**：
   - 上游自 `1.113` 默认启用反转明暗纵深的 `Dark 2026`（编辑器 `#121314` 深于侧边栏 `#191A1B`），并在 `1.151.1` 默认开启 `workbench.experimental.modernUI`（悬浮圆角卡片、`default`/`compact` 双密度、`connected`/`pill` 标签、句首大写标题）；同时需解决第三方旧 `.vsix` 主题缺失 2026 新令牌的对比度回退推导，以及 `cpui 0.4.3` 内置 `ui.resizable` 不支持卡片间隙三点握把的问题。
5. **硬编码六区坐标阻碍 `Customize Layout` 数十种正交组合与对侧副侧边栏**：
   - `lib.rs:6470` 计算浮层锚点直接硬编码 `48.0 + side_bar_width` 与 `89.0`；复刻 `Customize Layout` 需先彻底动态锚定 `Rect`，再实现 6 轴正交四序矩形切分及**视图容器跨栏自由迁徙（View Container Relocation）**。
6. **顶栏 Command Center 快捷访问与 `keybindings.json` 自定义快捷键差最后一公里**：
   - `quick_input.rs` 虽已有 `>`/`@`/`#`/`:` 骨架，但缺顶栏 `←`/`→` 导航历史、`?` 帮助前缀、`@:`/`view `/`term `/`task ` 路由、MRU 置顶与 `path:line:col` 一体跳转；
   - `keymap.rs:644` 虽已实现 `apply_keybindings_jsonc`（含 `"-command"` 解绑），但仅在单测调用，尚未接通磁盘 `keybindings.json` 热加载与 `Cmd/Ctrl+K Cmd/Ctrl+S` 按键录制/冲突检测面板。
7. **终端/搜索/扩展等子面板与纯净默认 VS Code 存在原型级 UI 差距，且缺乏隔离本机插件的对比基准**：
   - `terminal_panel.rs:201` 仍保留早期 `"Integrated Terminal Panel (80x24)"` 调试子栏与横向胶囊（上游多实例应在右侧垂直树列表），`search_view.rs` 开关未内嵌进输入框，`extensions/` 点击未打开主编辑区详情页；且开发者本机常装有中文包与主题插件，需建立纯净隔离态自动视觉对标流水线。

## 二、七大核心架构决策与接口契约

### 决策 A（`M10 [V2.1]`）：分栏关闭闭环、2Hz 零空转光标闪烁、动态键位暖态 Tooltip 与 `WhenExpr` 右键菜单

1. **分栏关闭与空节点回收不变量**：
   - 在分栏标签条右侧（分栏数 `> 1` 时）及**空白分栏中心水印区**渲染 `Close Group` 按钮；补齐 `CLOSE_EDITOR_GROUP`（`Cmd/Ctrl+K W`）、`CLOSE_OTHER_GROUPS`、`JOIN_ALL_GROUPS`、跨组移标签命令与脏缓冲整组关闭保存确认流；修复 `close_matching_tabs_in_node` 统一走 `prune_empty_groups` 折叠已清空的 `Split` 叶子节点。
2. **2 Hz 低频按需唤醒光标闪烁状态机（零 60fps 空转）**：
   - 仅当窗口激活、对应编辑器/终端拥有输入焦点且闪烁开关开启（上游默认：编辑器 `editor.cursorBlinking = "blink"` 开启闪烁，终端 `terminal.integrated.cursorBlinking = false` 默认常亮、开启后闪烁）时，后台休眠计时器每 `500ms`（2 Hz）翻转一次 `blink_visible`（同步纳入 `hash_terminal_revision`）并调用 `Waker::wake()`；
   - 按键或移动光标时重置 `last_activity` 保持 `500ms` 常亮（Solid Hold）；失焦立即停表归零空闲 CPU；`cpui-test` 无头模式默认固定常亮以保持快照确定性。
3. **暖态 Tooltip（`tooltip.rs`）与 8 大区域 `WhenExpr` 右键菜单（`menus/`）**：
   - 复用 `cpui 0.4.3` 原生 `ui.tooltip_with`（保持默认 `100ms` 延迟与 `500ms` 暖态跨按钮零延迟切换，严禁传自定义 `.delay(...)`，`Button` 上 `.tooltip(...)` 先于 `.action(...)`），从 `Keymap` 动态反查快捷键渲染 `ui.kbd(...)`；
   - 复用支持 `custom_area` 的 `ui.context_menu(&resp)` 覆盖编辑器画布、Tab/分栏头、Explorer 行与空白区、SCM 与 Diff、Problems、终端、三栏显隐勾选及左下角管理齿轮菜单，接入 `WhenExpr` 控制与 `.vsix` `contributes.menus` 动态合并。

### 决策 B（`M11 [V2.2]`）：`jsonc-parser` CST 四层级联、“三级诚实分级门禁”与全管线热重连

1. **无损 JSONC CST 与四层安全级联（`crates/rscode-workspace/src/settings/`）**：
   - 引入纯安全 Rust `jsonc-parser`（`0.34`，`MIT`，`features = ["cst"]`），仅对目标键做 CST 节点原地更新，逐字节保留注释、尾随逗号与全部未知键；
   - 求值优先级：`Default -> User -> Workspace (.vscode/settings.json) -> LanguageOverride ("[rust]")`；外部可执行路径键（`git.path`、`terminal.integrated.shell.*`、`lsp.servers`）强制锁定 `SettingScope::Application`（仅 `User` 层生效）以防恶意仓库注入。
2. **首选项三级诚实分级（1:1 消费与单测门禁，零假开关）**：
   - **`TierA::WiredAndTested`（首批约 120 项）**：必须绑定 Rust 业务模块强类型消费字段并具备行为验证单测，方可在 `Cmd/Ctrl+,` `Settings Editor` 渲染为可交互控件；打通字体/字号/行高网格重排、`editor.wordWrap` 软折行、`editor.cursorBlinking` / `terminal.integrated.cursorBlinking`、`[lang]` 独立缩进、`files.autoSave` 状态机与 `files.exclude`/`search.exclude` 后台索引热重建；
   - **`TierB::PlannedUnwired`（合法上游键但当前未实现子特性，如 Minimap / Sticky Scroll）**：CST 100% 无损保留，浏览列表默认隐藏，精确搜索键名时仅展示只读 `Planned` 徽标，**严禁渲染成可点击假复选框**；
   - **`TierC::IgnoredPureCpu`（`telemetry.*`、`update.*`、`webview.*`）**：CST 原样保留，运行期永久忽略。

### 决策 C（`M12 [V2.3]`）：`Dark/Light 2026` 默认主题、第三方 `.vsix` 回退推导与双密度 `Modern UI` 壳层

- 内置 `Code - OSS 1.151.1`（`MIT`）的 `2026-dark.json`（`#121314` 编辑器 / `#191A1B` 侧栏 / `#202122` 标签槽 / `#377B9F` 强调边）与 `2026-light.json` 并设为默认主题；对未声明 2026 新令牌的第三方 `.vsix` 旧主题实现相对亮度对比度自动回退推导，并支持叠加 `colorCustomizations` / `tokenColorCustomizations`；
- 落地 `ShellMetrics` 三态壳层（`Modern default` 悬浮圆角卡片 + 支持 `panels.spacing` 三点握把与双击复位的自定义 `WorkbenchSash`、`Modern compact` 无缝紧凑拼接、`Classic` `1px` 传统兼容模式）、`connected`/`pill` 标签与句首大写视图标题。

### 决策 D（`M13 [V2.4]`）：动态 `Rect` 去硬编码、六轴正交 `Customize Layout` 与视图容器跨栏迁徙

- 彻底清除 `lib.rs` 中所有硬编码坐标常数，所有浮层统一锚定当帧容器 `Rect`；在 `layout.rs` 以 6 个正交轴驱动 `panel.alignment`（`center|justify|left|right`）四序矩形切分及 `Centered`/`Zen` 模式；
- 解耦 `ViewContainerId` 与宿主槽位死绑定，支持将内置视图（Outline / SCM / Problems / Terminal / Preview）与扩展 `TreeView` 在主侧栏、对侧 `Secondary Side Bar`（`Cmd/Ctrl+Alt+B`）及 Panel 之间自由迁移持久化，并在标题栏右上角提供 `Customize Layout` 快捷配置浮层。

### 决策 E（`M14 [V2.5]`）：顶栏 Command Center 导航胶囊与 Unified Quick Access 全前缀路由

- 顶栏 Command Center 左侧补齐 `←`/`→` 光标历史导航按钮并动态展示工作区/文件名（受 `window.commandCenter` 控制）；
- 在 `QuickInput` 补齐 `?`（帮助引导）、`@:`（分类符号大纲实时滚动预览）、`view `、`term `、`task `、`ext ` 前缀 Provider，无前缀模式默认置顶 **MRU 最近打开文件**、支持 `path/to/file.rs:42:10` 一体跳转及结果行右侧 `Open to the Side` 分栏打开图标。

### 决策 F（`M14 [V2.5]`）：磁盘 `keybindings.json` 无损热加载与 `Cmd+K Cmd+S` 快捷键录制编辑器

- 将 `keymap.rs:644` 已有的 `apply_keybindings_jsonc`（含 `"-command"` 解绑）接通后台磁盘读取与文件监听，按 `内置默认 -> .vsix contributes.keybindings -> 用户 keybindings.json` 三层叠加并联动刷新全局 Tooltip/菜单徽标，使用 `jsonc-parser` CST 无损写回；
- 扩充全动作 `CommandId` 覆盖与 `WhenContext` 变量，交付 `Cmd/Ctrl+K Cmd/Ctrl+S` 可视化快捷键编辑器（支持**单步与两步和弦按键录制 Record Keys**、同 `When` 上下文实时冲突高亮警告与源码双向跳转）。

### 决策 G（`M14 [V2.5]`）：纯净隔离态 Vanilla VS Code 黄金对标流水线与逐面板 UI 精修

- 在 `xtask` 建立 `cargo xtask parity-report`：使用 `--user-data-dir <tmp> --extensions-dir <tmp> --locale en-US` 启动 100% 隔离本机中文包与个人插件污染的纯净出厂态 VS Code，与 `cpui-test` 同尺寸渲染帧生成 10 大标准场景并排 HTML 对比报告；
- 按黄金基准重构三大差异重灾区：① **集成终端**移除 `"Integrated Terminal Panel (80x24)"` 调试子栏，对齐 `>= 2` 会话时右侧垂直终端实例树列表（`tabs.location = "right"`）；② **全局搜索**采用左侧跨行折叠箭头并将 `Aa`/`ab`/`.*` 内嵌进输入框内部；③ **扩展管理器**补齐内嵌漏斗筛选、手风琴分组及点击在主编辑区打开纯 CPU 富排版 `Extension Detail` 详情标签页。

## 三、五阶段里程碑矩阵与前后置依赖链（`M10`–`M14` / `DRS-311`–`DRS-322`）

严守单文件 `<= 600` 行软上限，随每个里程碑持续剥离并下调 `scripts/file-size-exceptions.txt` 中 `lib.rs`（7,581 行）、`editor_canvas.rs`、`diff_editor.rs`、`keymap.rs` 与 `rscode-theme/src/lib.rs` 的行数阈值：

| 里程碑 | Linear Issue | 核心交付模块 | 前置依赖（`blockedBy`） |
| :--- | :--- | :--- | :--- |
| **`M10 [V2.1]`** | **`DRS-311`** 分栏关闭闭环、2Hz 零空转光标闪烁与脏组确认流 | `editor_groups`、`editor_canvas`、`terminal_panel` | `DRS-309` |
| **`M10 [V2.1]`** | **`DRS-312`** 全局动态键位暖态 Tooltip 与 8 大 `WhenExpr` 右键菜单 | `tooltip.rs`、`menus/`、扩展 `contributes.menus` | `DRS-309`, `DRS-311` |
| **`M11 [V2.2]`** | **`DRS-313`** 无损 CST 首选项内核、四层级联与三级诚实分级门禁 | `rscode-workspace/src/settings/` | `DRS-309`（可与 `M10` 并行） |
| **`M11 [V2.2]`** | **`DRS-314`** 编辑器/软折行/光标策略/自动保存/索引全管线热重连 | `editor_canvas`、`diff_editor`、`index`、`search` | `DRS-312`, `DRS-313` |
| **`M11 [V2.2]`** | **`DRS-315`** 零假开关表驱动 `Cmd/Ctrl+,` 可视化 `Settings Editor` | `rscode-workbench/src/settings_editor.rs` | `DRS-313`, `DRS-314` |
| **`M12 [V2.3]`** | **`DRS-316`** `Dark/Light 2026` 内置与第三方 `.vsix` 令牌回退合成 | `rscode-theme` + `assets/themes/2026-*.json` | `DRS-313` |
| **`M12 [V2.3]`** | **`DRS-317`** `ShellMetrics` 双密度圆角卡片壳层与 `WorkbenchSash` | `chrome.rs`、`sash.rs`、三态视觉快照矩阵 | `DRS-312`, `DRS-315`, `DRS-316` |
| **`M13 [V2.4]`** | **`DRS-318`** 去硬编码坐标锚点与 `layout.rs` 六轴四序矩形切分 | `rscode-workbench/src/layout.rs` | `DRS-314`, `DRS-317` |
| **`M13 [V2.4]`** | **`DRS-319`** 对侧副侧边栏、视图容器跨栏迁徙与快捷布局浮层 | `view_containers.rs`、`layout_popover.rs` | `DRS-318` |
| **`M14 [V2.5]`** | **`DRS-320`** 顶栏 Command Center 导航胶囊与全前缀 Quick Access | `chrome.rs`、`quick_input/` | `DRS-312`, `DRS-317` |
| **`M14 [V2.5]`** | **`DRS-321`** 磁盘 `keybindings.json` 热加载与 `Cmd+K Cmd+S` 录制面板 | `keymap/`、`keybindings_editor.rs` | `DRS-313`, `DRS-315` |
| **`M14 [V2.5]`** | **`DRS-322`** 纯净 Vanilla VS Code 黄金对标流水线与终端/搜索/扩展精修 | `xtask`、`terminal_panel`、`search_view`、`extensions/` | `DRS-317`, `DRS-319`, `DRS-320`, `DRS-321` |

## 四、合规、性能与持续验收门禁

1. **洁净室与纯 CPU 红线**：唯一新增生产依赖 `jsonc-parser`（`MIT`，零 `unsafe`）与 `Code - OSS 1.151.1` `2026-dark/light.json`（`MIT`）均登记 `NOTICE`，锁定 `cpui = "=0.4.3"`、零 GPU/WebView、Winc 参考封顶 `v0.1.970`、`open-vsx.org` 唯一在线商店红线不变。
2. **稳态零堆分配与空闲零空转门禁**：所有新增浮层、菜单、2Hz 光标翻转帧、圆角卡片、分隔握把与六轴布局必须通过 `m3_steady_zero_alloc`（**0 堆内存分配**）、失焦 **0 后台唤醒** 以及 `./scripts/guardrails.sh` + `mise run gate` 全套门禁。
