# ADR-0013：V3.6 承认 `Route B` 跨引擎物理基线（零物理死锁原则）与 macOS 真机 9 项确定性 UI/交互缺陷清零（`M25`）

- **状态**：已批准并生效（`ACTIVE CONTRACT` — 协调层冻结）
- **日期**：`2026-12-28`
- **关联项目与里程碑**：Linear `P-DRS-15`（`rscode`）— **`M25 [V3.6 Backlog] 承认 Route B 跨引擎物理基线与真机 9 项确定性 UI/交互修复`**
- **前置基线**：`v0.3.5`（`878022fb`），正式追认并固化 `ADR-0012` 末尾 `Route B Addendum` 的跨引擎物理像素容差基线，废止任何违反跨渲染引擎物理规律的死锁指标

## 一、背景与门禁工程哲学纠偏（严禁物理死锁，诚实对待跨引擎物理差异）

### 1.1 `M24`（`v0.3.5`）复盘：物理死锁如何消耗无效算力并漏掉真实缺陷

对 `v0.3.5` 的桌面真机实测与源码复盘表明，此前门禁设计同时存在两方面问题：

1. **像素门禁曾包含违反跨引擎物理规律的死锁条款**：
   - `cpui = "=0.4.3"` 纯 CPU 光栅化（`harfrust` / `skrifa` + `zeno` 线性几何覆盖率灰阶）与 Electron/Chromium 在 macOS 上调用的闭源 `CoreText + Skia`（暗色背景光学字干加粗 Stem Darkening + AAT 字距微调）存在客观、不可消除的物理成像差异。
   - 即使两边传入完全相同的 CSS 颜色 Token（如 `#EDEDED`）与相同字号的系统字体 `SF Pro`，`11px–13px` 细笔画在纯 CPU 线性覆盖率下的中心像素峰值天然可能比 `CoreText` 字干加粗低 `15–30/255`，`15` 字符以上的长词组末尾存在 `1–3px` 累计水平步进漂移，且无逐字遮罩的 `1280×800` 文本密集整窗（终端、菜单、设置页）天然存在 `1.2%–2.4%` 的字形笔画底噪。
   - 强卡 `MAX_FG_PEAK_DELTA = 8/255` 或要求文本密集整窗原始像素差 `<= 0.5%` 属于人为制造的物理死锁，迫使执行层耗费大量时间与字体边缘灰阶死磕。
2. **真机实测暴露出的 9 项明显 UI/交互问题，100% 属于确定性代码/状态机/布局错误（仅第 8 项含 30% 跨引擎笔画粗细物理观感）**：
   - 这 9 项缺陷之所以漏过无头像素门禁，是因为无头测试未覆盖对应悬停动作、使用了 mock `"zsh"` 与 `150ms` 测试延时覆盖、且未对图标码位存在性、同排同列坐标对齐、Token 悬停绑定与 `git log` 真实历史渲染做**确定性不变量断言**。

### 1.2 决策 A：正式追认并冻结 `ADR-0012 Route B` 跨引擎像素物理基线

本 ADR 正式承认并永久保留 `v0.3.5`（`Route B Addendum`）在 `crates/xtask/src/visual_audit/{dual_audit,pixel_check}.rs` 中实测校准的跨引擎物理参数，**严禁回退或制造新的像素死锁**：

1. **局部切片双审引擎（`dual_audit.rs`，`144/144` 帧）**：
   - 保留双侧紧墨迹 + `1px` 抗锯齿环豁免（`build_two_sided_tight_ink_exclusion`，保护键帽边框内缩 `(2, 2, 2, 3)`，绝不增加整行或整容器遮罩）；
   - 结构像素差异率 `MAX_STRUCTURAL_DIFF_RATIO = 0.005`（`< 0.50%`），结构通道容差 `MAX_STRUCTURAL_CHANNEL_DELTA = 3`；
   - 单行完整字形/图标锚点或质心漂移 `MAX_CENTROID_DELTA_PX = 1.5`；跨行容器（含 `\n`）与裁剪边界 `< 10px` 残片仅校验 `missing_ink` / `unexpected_ink` 与结构像素，跳过不稳定的单行质心与峰值检查；
   - 细笔画前景墨迹峰值容差固化为 `MAX_FG_PEAK_DELTA = 30`（仅用于跨引擎字形笔画覆盖率比较，绝不用于背景、边框或色块；组件文本颜色正确性改由渲染状态层 Token 色值直接断言）。
2. **整窗四支柱门禁（`pixel_check.rs`，`180/180` 帧 `1280×800`）**：
   - 全局中位数 `MAX_FULLWINDOW_MEDIAN_PCT <= 0.5`；
   - macOS 分类物理上限固化为：`InitialClassic <= 0.5%`、`InitialModern <= 0.5%`、`EditorsFindDiff <= 0.5%`、`ActivityViews <= 1.6%`、`FloatingModalPrefs <= 2.2%`、`WorkbenchShellMenusPalette <= 2.4%`、`PanelSplitTerminal <= 2.5%`（非 macOS 平台各类上限 `<= 5.0%`）。
3. **门禁只读治理纪律**：上述物理基线已消除所有跨引擎死锁；执行层（Antigravity）在 `M25` 执行期间**不得上调任何既有阈值，也不得未经用户确认擅自修改 `docs/ADR-0012-*.md`、`docs/ADR-0013-*.md` 或 `scripts/guardrails.sh`**。

## 二、macOS 真机 9 项确定性缺陷源码根因与零死锁验收契约

所有 9 项修复均对照本地只读 `$VSCODE_SRC`（`${VSCODE_SRC:-$HOME/.cache/rscode/vscode-1.151.1}`）精确实现，并通过**毫秒级确定性单元测试 / 几何坐标 / Token 状态断言**验收（写对代码一次即过，零跨引擎抗锯齿死锁）：

### 2.1 修复项 #1：终端面板新建终端 `+` 按钮 Hover 右侧被 `▾` 切边

- **现行错误代码**：`crates/rscode-workbench/src/terminal_panel/tree.rs:46-66` 在 `.gap(0)` 容器中将 `+` 按钮写为 `Style::row().size(22 - 3, 22).pl(3).rounded(4).center()`（宽 `19px`、左内边距 `3px`、右内边距 `0px`），导致 `16px` `+` 字形右缘贴死 `x = 19` 紧邻 `▾` 容器，悬停圆角底色右侧被齐根截断。
- **上游真源**：`$VSCODE_SRC/src/vs/base/browser/ui/dropdown/dropdown.css` & `actionbar.css`。
- **确定性修复与验收断言**：将 `+` 按钮恢复为完整对称的 `22×22` `rounded(4)` 居中热区（左右内边距对称），与右侧 `▾` 下拉热区互不裁切；单测断言 `plus_rect.w == 22.0`、`|icon_center_x - plus_rect.center_x()| <= 0.5` 且 `plus_rect.right() <= chevron_rect.x`。

### 2.2 修复项 #2：终端 `+` 左侧显示冗长 OSC 标题 `drs@Drs-MacBook-Pro:...` 而非 `zsh`

- **现行错误代码**：`crates/rscode-terminal/src/session.rs:141-143` 在收到终端 OSC `0`/`2` 序列（macOS `/etc/zshrc` 默认输出 `\e]2;user@host:cwd\a`）时直接覆盖 `session.title`，而 `crates/rscode-workbench/src/layout/panel.rs:372-379` 直接将 `session.title` 渲染在顶栏。
- **上游真源**：`$VSCODE_SRC/src/vs/workbench/contrib/terminal/common/terminalConfiguration.ts`（`terminal.integrated.tabs.title` 默认值为 `${process}`，`description` 才包含 `${sequence}`）。
- **确定性修复与验收断言**：在 `TerminalSession` 中解耦 `process_title`（shell/前台进程基名，如 `"zsh"`）与 `sequence_title`（OSC `0`/`2` 动态标题）；单终端顶栏默认按 `terminal.integrated.tabs.title`（默认 `${process}`）显示简短的 `zsh`，将 `sequence_title` 用于悬停提示或标签树副标题。单测向 `/bin/zsh` 会话注入 `\x1b]2;drs@Mac:~/repo\x07`，断言顶栏主标题仍为 `"zsh"` 且 `sequence_title() == "drs@Mac:~/repo"`。

### 2.3 修复项 #3：SCM（Git）面板左下角 `Graph` 未渲染历史图、折叠箭头下压且含 `[?]` 缺字框

- **现行错误代码**：
  1. `crates/rscode-workbench/src/scm_view/commit_form.rs:181-194` 中 `Graph` 正文仅为 5 行空壳桩代码（只画一行 `◎ main` 即 `return;`）；
  2. `commit_form.rs:110` 给左侧折叠箭头硬加 `.pt(if modern { 4 } else { 0 })` 导致下压 `4px` 失齐；
  3. `commit_form.rs:143` 传入 `@vscode/codicons` 中不存在的图标名 `"git-fetch"` 渲染出 `[?]` 豆腐块，且第 `200` 行手绘 `...` 圆点偏离 `16×16` 垂直中心。
- **上游真源**：`$VSCODE_SRC/src/vs/workbench/contrib/scm/browser/scmHistory.ts`、`media/scm.css` 及黄金真值 `fw_15_scm_changes_badges.png`。
- **确定性修复与验收断言**：
  1. **全仓 Codicon 存在性门禁**：新增静态/单测不变量，强制全仓所有传给 `render_codicon` / `codicon_glyph` 的图标名在 `codicon.ttf` 映射表中 `is_some()`（彻底杜绝 `[?]` 豆腐块），将 `Graph` 头部工具栏替换为真实有效 Codicon 并移除 `.pt(4)`，断言头部折叠箭头、标题与全部右侧动作按钮 `|center_y - header_center_y| <= 0.5px`。
  2. **后台 `git log` 历史快照与纯 CPU `Graph` 泳道绘制**：在 `rscode-workspace` 后台 Git 工作线程（严禁阻塞 `ui()` 主线程，保持稳态帧 `0` 堆分配）解析最近提交拓扑（commit hash、parent hashes、subject、author、HEAD/branch/tag refs），在 `Graph` 正文使用纯 CPU 矢量/画布绘制多分支彩色泳道连线、提交圆点、提交标题与右侧分支胶囊（如 `◎ main`）。单测喂入含分支与合并的 `>= 4` 提交临时 Git 仓，断言产出 `>= 4` 行历史节点、泳道连线与分支徽章。

### 2.4 修复项 #4：资源管理器 Hover 目录/文件出现多余右侧箭头尾巴且尾巴上下乱跳

- **现行错误代码**：
  1. `crates/rscode-workbench/src/explorer/tree/compact.rs:394` 与 `flat.rs:325` 给每行挂载了带尖角的 `Side::Right` 气泡（`workbench_tooltip_owned`）；
  2. `crates/rscode-workbench/src/vsc_ui/tooltip.rs:248-262, 355, 504` 在同一帧拿新建 `ui.overlay` 的 `resp.rect()`（暖态切换首帧仍为上一帧旧坐标）去 `clamp` 当帧新行的 `anchor.y`，且 `anchor_pos` 用 `.floor()`、`render_caret` 用 `.round()`，导致鼠标跨行/跨路径段移动时箭头尾巴上下跳动。
- **上游真源**：`$VSCODE_SRC/src/vs/workbench/contrib/files/browser/views/explorerViewer.ts` & `src/vs/base/browser/ui/hover/hoverWidget.ts`。
- **确定性修复与验收断言**：
  1. 资源管理器文件/目录行改为**无尖角指针（零 `render_caret`）、锚定于鼠标下方**的紧凑路径悬停框（受 `managed_delay(app)` 控制）；
  2. 修复 `VscHoverTooltip` 所有带尖角气泡的同帧几何计算：直接基于当帧确定性算出的 `target_card_rect`（统一 `.round()` 像素对齐）绘制尖角，严禁依赖滞后一帧的 `overlay` `resp.rect()`。单测断言 Explorer 行悬停零尖角绘制，且带尖角工具栏按钮在暖态快速横移切换的**第 1 帧**即满足 `|caret_center - anchor_center| <= 0.5px`（零首帧跳变）。

### 2.5 修复项 #5：工作台 90% 控件一 Hover 即 `100ms` 秒弹提示，未遵守 VS Code 默认延时

- **现行错误代码**：`crates/rscode-workbench/src/vsc_ui/tooltip.rs:37, 365-386` 虽实现了读取 `workbench.hover.delay`（macOS 默认 `1500ms`、Win/Linux 默认 `500ms`）的 `managed_delay(app)`，却仅用于顶栏和状态栏右侧 4 个条目；其余全部走硬编码 `TOOLTIP_DELAY = 100ms` 的 `show_attached`，且共用单一全局 `HoverGroup::Workbench`（跨区域 `500ms` 内 `0ms` 瞬弹）。
- **上游真源**：`$VSCODE_SRC/src/vs/workbench/browser/workbench.contribution.ts:794` & `src/vs/platform/hover/browser/hoverService.ts:153`。
- **确定性修复与验收断言**：将全工作台所有 Tooltip 统一接入 `managed_delay(app)`（保留 `vsc_ui_pair_parity_gate` 通过测试配置 `"workbench.hover.delay": 150` 驱动黄金帧的能力），并将暖态 `HoverGroup` 按独立控件带隔离（`TitleBar`、`ActivityBar`、`SidebarHeader`、`ExplorerTree`、`EditorTabs`、`PanelTabs`、`PanelActions`、`StatusBar`）。单测在默认 macOS 配置下悬停 Explorer 行、底栏 Tab、终端 `+`、Activity Bar、状态栏 `200ms` 断言 `active_tooltip_id().is_none()`，推进至 `1550ms` 断言正常弹出，且跨控件带不串扰暖态。

### 2.6 修复项 #6：底栏非激活选项卡（`Debug Console` 等）Hover 未隐藏两侧 `|` 分割线且间距失衡

- **现行错误代码**：`crates/rscode-workbench/src/layout/panel.rs:297` 绘制 `1×16px` `|` 分割线时仅判断 `!active && !next_is_active`，漏判 `!hovered && !next_is_hovered`；`crates/rscode-workbench/src/panel_tab_bar.rs:73-115` 外槽边距 `.pl(1).pr(2)` 不对称，`inset_y: 5.0` / `pad_x: 14.0` 比例失真，且 `panel_label` 用 `SF Pro` 测宽却用 `Font::ui` 绘制。
- **上游真源**：`$VSCODE_SRC/src/vs/workbench/contrib/modernUI/browser/media/connectedPaneTabs.css`、`tabs.css` 及黄金真值 `07_01_panel_tab_hover_and_switch.png`。
- **确定性修复与验收断言**：当任一相邻底栏 Tab 处于 `active` **或 `hovered`** 时隐藏中间的 `|` 竖分割线；对称化悬停胶囊内外边距与测绘字体，确保悬停紧邻激活态 `Terminal` 左侧的 `Debug Console` 时不碰撞凹肩、不残留左侧 `1px` 贴脸竖线，且 `07_01` 继续满足 `< 0.50%` 审计。

### 2.7 修复项 #7：资源管理器目录与文件图标/名称歪斜未对齐

- **现行错误代码**：`crates/rscode-workbench/src/explorer/tree/compact.rs:277-322`（及 `flat.rs`）在 `.gap(0)` 行容器中为目录绘制固定 `16px` 箭头框 + `4px` 间距（共 `20px`），而文件分支直接调用 `model.rs:289-301` 的 `render_resolved_icon` 裸调 `ui.text(&g.codepoint).font(font_kinds.seti).text_size(20.0)` 且无固定宽度容器与右间距；因 `seti.ttf` 各字形水平步进宽度不一，图标中心线与文件名起始列左右摇摆。
- **上游真源**：`$VSCODE_SRC/src/vs/base/browser/ui/tree/media/tree.css` & `src/vs/workbench/services/themes/browser/fileIconThemeData.ts`（固定 `16px` 居中图标框 + `6px` 右内边距）。
- **确定性修复与验收断言**：为文件与目录图标统一封装固定列宽居中槽位与固定间距，使同深度（`depth`）下所有文件图标中心 `x` 完全一致（误差 `0.0px`），且同深度目录名与文件名的文本起始横坐标 `label_x` 完全一致（误差 `0.0px`）。

### 2.8 修复项 #8：桌面端默认 UI 字体混用（`FontKind::Ui` vs `SF Pro`）与平台默认字号对齐

- **现行错误代码**：`crates/rscode-workbench/src/vsc_ui/system_font.rs:48-52` 将 `SF Pro` 注册为 `FontKind::Custom(2)` 却丢弃返回句柄，桌面启动未统一激活，导致工作台大部分 `ui.text(...)` 落入 `cpui` 内置默认 `FontKind::Ui`，仅少数标签显式使用 `SF Pro`，同一窗口两套字体混排；同时需核齐 macOS 默认编辑器/终端等宽字体与字号（`12px Menlo`，Win/Linux `14px`）。
- **物理边界诚实声明**：消除同一窗口混用两套字体及错配默认字号后，`cpui` 纯 CPU `skrifa + zeno` 线性灰阶与 macOS 原生 `CoreText` 字干加粗之间剩余的约 `0.2–0.3px` 笔画饱满度差异属于跨渲染引擎固有物理特性，按 §1.2 决策 A 诚实接受，严禁做破坏字形轮廓的伪加粗 hack。
- **确定性修复与验收断言**：桌面端启动统一激活同一系统 UI 字体栈（零 `measure(system_font)` vs `draw(Font::ui)` 分裂），平台默认等宽字号严格匹配 `ref-core-settings.json`，且无头 `144` 切片与 `180` 整窗门禁保持全绿。

### 2.9 修复项 #9：状态栏底部按钮（如 `Rust`）Hover 时文字未按主题高亮

- **现行错误代码**：`crates/rscode-theme` 未解析 `statusBarItem.hoverForeground`；`crates/rscode-workbench/src/status_bar/render.rs:42-48, 250-303` 悬停时仅改变背景 `hover_bg`，文本与图标颜色恒定写死为暗灰 `statusBar.foreground`（`Dark 2026` 下为 `#8C8C8C`）。
- **上游真源**：`$VSCODE_SRC/extensions/theme-defaults/themes/dark_2026.json`、`light_2026.json`、`dark_modern.json` 及 `src/vs/workbench/browser/parts/statusbar/media/statusbarpart.css`。
- **确定性修复与验收断言**：在 `rscode-theme` 解析 `statusBarItem.hoverForeground`（未定义时回退 `statusBar.foreground`）并直通 `WorkbenchColors` / `VscPalette`；`status_bar/render.rs` 在条目 `hovered` 时同步切换文本与 Codicon 颜色（兼顾远程/调试特殊背景条目）。单测断言 `Dark 2026` 下悬停 `"Rust"` / `"Ln 1, Col 1"` / `"main"` 时传入文本渲染节点的 `Color` 精确等于 `status_bar_item_hover_fg`。

## 三、`M25` 任务拓扑与无死锁交付序列

| 任务代号 | 范围与覆盖问题编号 | 依赖 | 确定性验收门禁（零像素死锁） |
| :--- | :--- | :---: | :--- |
| **`M25-T0`** | 固化 `Route B` 物理基线、全仓 `Codicon` 码位 100% 存在性门禁与桌面默认字体/字号统一（**#8 + #3 图标防线**） | — | 全仓 `Codicon` 名 `100% is_some()`；桌面 UI 字体零分裂；`guardrails.sh` 全绿 |
| **`M25-T1`** | 全局 `workbench.hover.delay`（macOS `1500ms`）按区域 `HoverGroup` 接入、Explorer 无尖角悬停与 `render_caret` 同帧零跳变（**#4 + #5**） | `M25-T0` | `200ms` 零弹窗 / `1550ms` 弹窗单测；Explorer 零尖角；暖态首帧尖角偏差 `<= 0.5px` |
| **`M25-T2`** | 终端 `+` `22×22` 对称热区、终端 `${process}` vs OSC `${sequence}` 解耦、底栏 Tab Hover 隐藏两侧 `\|` 分割线与状态栏 `statusBarItem.hoverForeground`（**#1 + #2 + #6 + #9**） | `M25-T0` | `+` 宽 `22px` 对称；OSC `2` 下顶栏仍显示 `zsh`；Hover Tab 两侧零 `\|`；状态栏 Hover 文本提亮 |
| **`M25-T3`** | Explorer 目录/文件固定图标槽严格同轴对齐 + SCM `Graph` 头部水平居中与后台 `git log` 纯 CPU 分支提交图渲染（**#7 + #3**） | `M25-T0` | 同深度目录/文件 `label_x` 误差 `0.0px`；`Graph` 头 `center_y <= 0.5px`；真 Git 仓 `>= 4` 提交泳道连线渲染 & 稳态 `0` 分配 |
| **`M25-T4`** | `M25` 确定性门禁总验收、`Route B` `144/144` + `180/180` 零退化回归与 `v0.3.6` 发布收官 | `T1, T2, T3` | 9 项确定性单测全绿 + `144/144` & `180/180` `Route B` 基线全绿 + `mise run gate` 零警告发布 `v0.3.6` |
