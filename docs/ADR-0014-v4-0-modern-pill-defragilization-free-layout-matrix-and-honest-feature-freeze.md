# ADR-0014：V4.0 路线 B 战略定稿——`2026 Modern UI` 去脆弱化、零硬编码 `.vsix` 动态生态、全自由布局组合矩阵门禁与半成品模块诚实冻结（`M32`）

- **状态**：已批准并生效（`ACTIVE CONTRACT` — 协调层冻结，正式取代 `ADR-0006` 至 `ADR-0013` 中的 Electron 像素截图比对门禁与 `M30` 全量像素对拍策略）
- **日期**：`2026-12-30`
- **关联项目与里程碑**：Linear `P-DRS-15`（`rscode`）— **`M32 [V4.0] 路线 B 定稿：Modern UI 去脆弱化、全自由布局矩阵门禁与半成品 UI 诚实冻结`**
- **前置基线**：`v0.3.6`（`M25`–`M31`），坚守 `Apache-2.0` 纯 CPU 渲染（`cpui = "=0.4.3"`）、`DEEIX-AI/Winc <= v0.1.970` 洁净室红线与稳态帧 `0` 堆分配契约

## 一、战略背景与架构复盘：为什么必须从“浏览器像素模仿秀”转向“原生纯 CPU 现代工作台”

回顾项目立项初衷，`Drswith/rscode` 的核心目标非常明确：
1. 规避 `DEEIX-AI/Winc` 自 `v0.2.0` 起的 `GPL-3.0` 传染性协议，打造干净的 **`Apache-2.0`** 纯 CPU 极速轻量代码编辑器；
2. 摒弃 Winc 自造的按钮位置与交互标准，**100% 优先遵循 VS Code 与 Cursor 的肌肉记忆习惯**（含资源管理器从左到右的平滑过渡、熟悉的活动栏/标题栏按钮位置、复刻 VS Code 的 `Customize Layout` 全自由度布局调整、`2026 Modern UI` 现代圆角分层美学，以及直接复用现成的 VS Code `.vsix` 颜色主题与图标插件）。

然而在 `M18`–`M30` 期间，工程验证陷入了“跨引擎像素级复刻 Chromium/Electron 截图”的边际收益陷阱（`144` 局部裁剪 + `180` 整窗 + `rokartur` `1,359` 张 `2×` 图与 `6,073` 张位置扫描图）：
- **框架物理差异导致的脆弱性**：`cpui = "=0.4.3"` 是纯 CPU 即时模式渲染器，没有浏览器的 CSS 层叠状态机与硬件合成 `backdrop-filter`。为了凑齐默认布局下的 Electron 截图，代码中引入了双圆裁剪凹肩选项卡（`concave_shoulder`）、跨帧相邻 `:hover` `|` 分割线显隐、亚像素 `carry` 借位、纯 CPU 高斯卷积假毛玻璃（`vsc_ui/tooltip/glass.rs`）以及旋转 `6px` 菱形尾巴（`render_caret`），甚至在 `show_activity` 中硬编码了 `Side::Right`。一旦用户在真实桌面上切换左右侧边栏、调整面板停靠方位或高频移动鼠标，这些方向耦合的脆弱拼凑就会出现切边、歪斜或遮挡。
- **单一布局截图门禁激励错位**：数千张静态截图只锁定了单一默认布局，既消耗了 80% 以上的研发时间与 CI 算力（单次 macOS 交互对拍长达 240 分钟），又迫使工作台保留了 `Ports` 空壳标签等未打磨闭环的“布景板 UI”。

为此，`V4.0`（`M32`）正式确立 **路线 B 四大定稿契约**。

## 二、V4.0 四大核心架构契约

### 2.1 契约一：`2026 Modern UI` 去脆弱化（对称 `Modern Pill` 胶囊 + 无尾纯净浮层 + 零 CPU 假毛玻璃）

1. **完整保留 `2026 Modern UI` 悬浮圆角分层卡片美学**：
   - 默认启用 `ShellMode::ModernDefault`（同时保留 `ModernCompact` 紧凑无缝模式与 `Classic` 传统模式切换）：窗口底层托盘色 `shell_bg`、区域间 `spacing`（默认 `4.0px`，支持 `workbench.sizeCustomizations` `0..=16px`）、区域悬浮卡片 `corner_radius`（默认 `8.0px`）与 `1px` `card_border`，以及 `ActivityBar + PrimarySideBar` 一体式复合圆角卡片（`compound_ab_sb`）。
2. **编辑器与面板选项卡全面统一为四圆角对称胶囊（`Modern Pill`）**：
   - **编辑器标签栏（`group_view/tabs.rs` & `shell_metrics.rs`）**：Modern 模式下默认且唯一采用四圆角对称内缩胶囊 `EditorTabStyle::Pill`（`VscInsetTabPill`）；物理删除 `group_view/tab_geometry.rs`（`render_concave_shoulder` / `render_convex_top_corner`）、`render_connected_tab` 分支以及 Modern 标签间的 `|` 竖分割线。若用户历史配置写有 `"connected"`，在 `ShellMetrics::from_resolved` 中平滑归一为 `EditorTabStyle::Pill`。始终固定预留右侧 `20×20` 关闭/脏点槽，确保悬停与激活切换文字 `0.0px` 抖动。
   - **面板标签栏（`panel_tab_bar.rs` & `layout/panel.rs`）**：删除 `render_modern_connected_panel_tab`、凹肩/凸角圆裁剪、`render_panel_tab_divider` 与 `carry` 亚像素借位；面板顶栏底部绘制连续闭合的 `1px` `card_border`（四向停靠均严丝合缝），每个面板标签采用对称内边距的四圆角 `Modern Panel Pill` 内缩胶囊（激活态与悬停态胶囊清晰区分，零 `|` 分割线，零凹肩切角）。
3. **纯净无尾巴圆角 Tooltip + 物理拔除 `vsc_ui/tooltip/glass.rs`**：
   - 删除 `crates/rscode-workbench/src/vsc_ui/tooltip/glass.rs` 及 `InputBackdrop` / `capture_toast` CPU 高斯模糊合成管线。
   - 删除 `VscHoverTooltip::render_caret` 旋转菱形尾巴；全工作台所有 Tooltip 统一为不透明主题 `editorHoverWidget.background` + `1px` `editorHoverWidget.border` + Modern `6px`（Classic `4px`）圆角 + 轻量阴影（`14%` alpha）的纯净无箭头卡片。
   - 保持 `workbench.hover.delay`（macOS 默认 `1500ms`，Win/Linux 默认 `500ms`）与分栏 `HoverGroup` 隔离；**根治 `show_activity` 硬编码 `Side::Right` 缺陷**——活动栏在左侧时向 `Side::Right` 弹出，镜像到右侧时自动向 `Side::Left` 弹出，置于侧边栏 `Top` / `Bottom` 水平条时自动向 `Side::Bottom` / `Side::Top` 弹出，贴近窗口四边时自动翻转防裁切且绝不遮挡被悬停按钮。
4. **全工作台对称几何槽位纪律**：
   - 所有工具栏图标动作按钮统一采用对称居中圆角热区（标准 `22×22` `rounded(4)` `.center()`，禁止单侧偏置内边距拼凑）；所有树视图（Explorer / Search / SCM）保持固定列宽居中图标槽（同深度目录与文件 `label_x` 误差 `0.0px`）与全仓 `Codicon` 码位 `100% is_some()` 硬断言。

### 2.2 契约二：零硬编码与 100% VS Code `.vsix` 主题 / 图标 / 配置动态生态兼容

1. **几何骨架与主题皮肤严格解耦（严禁硬编码颜色与写死图标）**：
   - `rscode-workbench` UI 组件只负责对称几何盒模型，所有填充色、前景色、边框色、状态色与语法高亮色必须 100% 动态取自 `rscode-theme`（`WorkbenchColors` / `VscPalette`），所有文件图标与产品图标必须经由 `VsCodeIconTheme` / `ProductIconTheme` 动态解析。
   - 严禁在 `crates/rscode-workbench/src/` 业务渲染代码中新增硬编码字面量色值（如 `Color::hex(...)` / `Color::rgb(...)` 绕过主题表）。
2. **第三方 `.vsix` 生态即装即用（保留 `ADR-0002` Tier 1 全部能力）**：
   - 100% 兼容 `open-vsx.org` 在线检索安装与本地 `.vsix` 导入的 **Color Themes**（`contributes.themes`，含缺失 2026 专属令牌的第三方主题自动明度对比度回退推导与 `workbench.colorCustomizations` 覆盖）、**File Icon Themes**（`contributes.iconThemes`，含 Seti / WebFont / `zeno` 纯 CPU 光栅化 SVG 图标包）、**Product Icon Themes**（`contributes.productIconThemes`）、**TextMate 语法与 Snippets**（`tree-sitter + syntect` 双轨）、**Open VSX 语言包（NLS）**，以及 `Import from VS Code, Cursor or VSCodium…` 一键配置/快捷键/主题迁移。

### 2.3 契约三：100% 保留 `Customize Layout` 六轴自由布局 + 多布局组合几何不变量矩阵门禁

1. **一行不砍，完整保留并加固六轴正交自由布局引擎（`layout/mod.rs` + `quick_input/customize_layout.rs`）**：
   - **活动栏 4 态自由度**：`ActivityBarLocation::{Default, Top, Bottom, Hidden}`（`Default` 竖向活动栏在主侧栏左右切换时自动镜像贴齐最外侧边缘并闭合复合圆角卡片；`Top` / `Bottom` 为 Cursor 风格侧边栏内嵌水平紧凑图标条；`Hidden` 隐藏）。
   - **主/副双侧边栏镜像与跨栏迁徙**：Primary Side Bar `Left ↔ Right` 一键无损切换（完美契合 Cursor 右置资源管理器习惯）、Secondary Side Bar（`Cmd/Ctrl+Alt+B`）独立开关与最大化，以及视图在 `PrimarySideBar`、`SecondarySideBar` 与 `Panel` 间的自由拖拽与右键 `Move View` / `Reset View Locations`。
   - **面板四向停靠与四向对齐**：`PanelLocation::{Bottom, Top, Left, Right}` × `PanelAlignment::{Center, Justify, Left, Right}` 及面板一键最大化。
   - **全局模式与持久化**：`ModernDefault / ModernCompact / Classic` 密度切换、`QuickInput` 顶置/居中、`Zen Mode`、`Centered Layout`、`Restore Defaults`，实时无损写回 `settings.json`，且标题栏右上角三枚布局切换图标实时镜像反映当前方位与开合状态。
2. **正式退役 Electron 像素截图比对门禁与 240 分钟对拍流水线**：
   - 退役并清理：`vsc_ui_pair_parity_gate.rs`（144 帧）、`m21_fullwindow_live_gate.rs`（180 帧）、`vsc_visual_parity_gate.rs`（48 帧）、`vsc_dom_geometry_gate.rs`、`crates/xtask/src/visual_audit/`、`scripts/gate-lock.sha256`、`specs/golden-crops/`、`specs/ui-pairs/`、`scripts/capture-vscode-*.mjs`、`scripts/macos-cua-pair/`，以及 `scripts/rokartur/`、`scripts/interaction-audit/` 与 `.github/workflows/ci.yml` 中的 `interaction` / `accessibility` / `visual-audit` 作业。
   - **保留纯声明式静态参考表**：保留 `specs/vscode-1.151.1-ref/{ref-menus,ref-commands-and-keys,ref-core-settings}.json` 供 `MenuRegistry`、标准 `CommandId` 默认键位与默认配置项使用（零 Electron 运行时依赖）。
3. **新建毫秒级纯 Rust `Layout Permutation Matrix Gate`（`crates/rscode-workbench/tests/v4_layout_permutation_matrix_gate.rs`）**：
   - 在 `cargo test --workspace` 中以纯内存 `cpui-test` 毫秒级遍历 **不少于 48 种核心布局组合**（`SideBar Left/Right` × `ActivityBar Default/Top/Bottom/Hidden` × `Panel Bottom/Top/Left/Right` × `PanelAlignment Center/Justify/Left/Right` × `SecondarySideBar Off/On` × `ShellMode ModernDefault/ModernCompact/Classic`）× **3 套代表性主题与图标组合**（`Dark 2026`、`Light 2026`、模拟缺失 2026 令牌的第三方 `.vsix` 颜色主题 + 自定义文件图标主题），硬性断言以下 5 大确定性几何与交互不变量：
     1. **零卡片重叠与精确间距**：任意两块可见区域卡片交集面积 `== 0.0`；`ModernDefault` 相邻悬浮卡片间距精确等于 `spacing`（默认 `4.0px`，误差 `<= 0.5px`），且 `100%` 落在窗口 `[0..win_w, 0..win_h]` 内。
     2. **复合卡片左右镜像与内嵌顶/底栏对称性**：`ActivityBar = Default` 时左/右侧栏切换自动镜像外贴（`ab.right() == sb.x` 或 `sb.right() == ab.x`）；`ActivityBar = Top / Bottom` 时水平图标条完整内嵌于主侧边栏卡片内部且图标按钮等距居中、零切边。
     3. **Sash 分隔条可命中且零遮挡按钮**：所有活动分隔条（主侧栏 Sash、副侧栏 Sash、四向面板 Sash）拖拽均能精确缩放对应区域，且 Sash 热区与相邻标题栏/面板栏动作按钮（`+`、`▾`、`⋯`、最大化、`×`）交集面积 `== 0.0`。
     4. **边缘 Tooltip 自适应零越界零遮挡**：在左置活动栏、右置活动栏、顶置水平活动栏及标题栏最右按钮处推进 `1550ms` 触发悬停，Tooltip 矩形 `100%` 位于视口安全边距 `[2.0..win_w-2.0, 2.0..win_h-2.0]` 内，且与锚点按钮图标中心零重叠。
     5. **跨栏视图迁移与标题栏布局图标联动一致性**：执行 `PrimarySideBar -> SecondarySideBar -> Panel -> Reset View Locations` 迁移往返与左右侧栏翻转后，视图归属、持久化快照及标题栏右上角三枚布局状态图标完全一致。

### 2.4 契约四：半成品与低频重型 UI 入口诚实冻结（保留无头 Crate，纯净暴露核心闭环）

1. **物理移除空壳 `Ports` 面板标签**：清除 `layout/panel.rs` 与 `view_containers.rs` 中无后端支撑的 `Ports` 伪选项卡分支。
2. **默认冻结未闭环重型 UI 入口（`workbench.experimental.enableFrozenViews`，默认 `false`）**：
   - 完整保留 `rscode-dap`、`rscode-ext-host`、`rscode-server` 等无头 Crate 的编译与单元测试资产（不破坏 Workspace Cargo DAG，便于未来逐个精品化解冻）。
   - 当 `workbench.experimental.enableFrozenViews == false`（出厂默认）时，工作台 UI 层隐藏以下半成品/低频重型入口：
     - 隐藏 `RunAndDebug` 活动栏视图与 `DebugConsole` 面板视图（及对应默认可见菜单入口）；
     - 隐藏状态栏左下角 `Remote SSH` 连接徽标及 `Remote: Connect to Host...` UI 命令；
     - 隐藏 `wasmi` 动态扩展 `ExtensionTree` 侧栏入口（`Extensions` 侧边栏纯粹聚焦于 100% 扎实可用的声明式 `.vsix` 颜色主题、文件/产品图标、语法高亮、Snippets 与语言包检索安装管理）。
   - 出厂默认活动栏精炼为 **4 大核心高频视图**（`Explorer`［含 `Folders` / `Outline` / `Timeline`］、`Search`、`Source Control`［含 `Git Graph` 与双栏 `Diff`］、`Extensions`），默认面板精炼为 **3 大核心高频标签**（`Problems`、`Output`［含 Tasks］、`Terminal`［含多实例树与物理分屏终端］）。

## 三、`M32`（`V4.0`）任务拓扑与交付序列

| 任务代号 | 核心交付范围 | 依赖 | 确定性验收标准（零像素死锁） |
| :--- | :--- | :---: | :--- |
| **`M32-T0`** | 退役 Electron 像素截图门禁与 `rokartur` 240 分钟对拍流水线；移除空壳 `Ports` 标签并落地 `enableFrozenViews = false` 半成品 UI 默认冻结 | — | 旧截图对拍测试与 CI 240m 作业清退；出厂默认仅暴露 4 活动栏 + 3 面板核心视图；`guardrails.sh` 与 `cargo check` 全绿 |
| **`M32-T1`** | `2026 Modern UI` 标签与按钮去脆弱化：编辑器与面板全面切换四圆角对称 `Modern Pill` 胶囊，清退凹肩切角、`\|` 竖分割线与亚像素 `carry` | `M32-T0` | `tab_geometry.rs` 凹肩代码清零；编辑器/面板四向停靠下 Pill 胶囊对称、`card_border` 闭合、Hover `0.0px` 文字位移；按钮统一 `22×22` 居中 |
| **`M32-T2`** | 纯净无尾圆角 Tooltip、物理移除 `vsc_ui/tooltip/glass.rs` CPU 假毛玻璃，修复右置/顶置活动栏与视口边缘 Tooltip 自适应防遮挡定位 | `M32-T0` | `glass.rs` 与 `render_caret` 清零；`1500ms`/`500ms` 延迟与 `HoverGroup` 保持；右置/顶置/底置活动栏悬停零越界、零遮挡按钮 |
| **`M32-T3`** | 零硬编码 `.vsix` 第三方主题/图标动态兼容审计 + 落地 `v4_layout_permutation_matrix_gate.rs`（`>= 48` 种自由布局组合 × 3 套主题/图标矩阵） | `T1, T2` | `rscode-workbench` 零新增硬编码色值；第三方 `.vsix` 主题与图标包动态切换零错位；48+ 布局组合几何与交互不变量 100% 全绿 |
| **`M32-T4`** | 核心编码安全防线（脏标签关闭保护、仅工作区自动保存、外部修改冲突提示）回归、稳态 `0` 分配与 `< 80ms` 性能终验，发布 `v0.4.0` | `M32-T3` | `./scripts/guardrails.sh` + `mise run gate` + `mise run bench` 全绿；稳态帧 `0` 堆分配；升版 `VERSION = 0.4.0` |
