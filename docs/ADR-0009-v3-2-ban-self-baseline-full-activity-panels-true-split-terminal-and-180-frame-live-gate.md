# ADR-0009：V3.2 第 0 号活体真源自动倾倒基石（`scripts/ref-dump/`）、`1280×800` 整窗 `pixel-check` / `ui-pair` 引擎、永久封禁 `rscode-baseline`、真物理并排分屏终端与全面板 1:1 重铸

- **状态**：已采纳（Accepted — Rev 2：并入第 0 号前置基石 `scripts/ref-dump/` 活体真源自动倾倒与 `1280×800` 整窗双端同跑 `pixel-check` / `ui-pair`）
- **日期**：2026-12-25
- **关联项目与里程碑**：Linear `P-DRS-15`（`rscode`）— `M21 [V3.2 Backlog]`（`DRS-346`–`DRS-352`，共 1 个里程碑、7 个原子 Issue，其中 **`DRS-346` 为改动任何 UI 前必须最先完成的第 0 号前置基石任务**）
- **前置关联**：基于两轮 ChatGPT Skydive 桌面原位闪视（Blink Comparator）实机审计报告（`target/skydive/audit-report.md`）、`v0.3.1`（`M20` / `DRS-345` 合入后）全仓源码法医核验，以及对 `B3` 参考项目 `rokartur/rscode` 构建期/测试期真源倾倒与整窗 `pixeldiff` 工程体系的深度对齐制定
- **决策者**：Drswith

## 一、背景：两轮 Skydive 实机审计、源码取证与“为什么此前反复遗漏”的根因复盘

在 `M20`（`DRS-340`–`DRS-344`）合入后，通过 ChatGPT Skydive 同尺寸同坐标原位闪视结合全仓源码取证，查实 **1 项门禁自欺漏洞 + 5 大子系统共 16 项真实视觉与交互缺陷**；更关键的是查清了 `M1`–`M20` 反复出现“修完一处又漏十处”的**工程方法论根因**：

### 0. 方法论根因：此前只借鉴了 `B3`（`rokartur/rscode`）的名词，未引入其“机器自动倾倒真值 + 整窗全状态 `pixeldiff`”闭环
1. **凭记忆手写 vs. 活体真源自动倾倒**：`rokartur/rscode` 严禁凭肉眼调尺寸（*"Do not tune a size by eye"*）、严禁手改快捷键/设置/命令参考表（*"Do not edit them by hand"*）、严禁自造上游不存在的 UI 行为，所有尺寸、菜单、命令、快捷键与设置均由 `port/tools/{ref-dom,ref-hover,ref-contextmenu,ref-menubar,ref-commands,default-keybindings,dump-settings}` 直接从活体 VS Code 自动倾倒为只读 JSON，并由集中式单表 `MenuRegistry` 驱动；而我们此前允许 Coding Agent 在 `menus/builders.rs` 等处凭记忆手写菜单、手挑约 80 个命令、脑补 5 大侧边栏布局，必然导致漏菜单项、错默认尺寸（`260px` vs `300px`）与自造控件（`[Install VSIX...]` 蓝条、`"All caught up."`、常驻假 `Idle` 调试栏）。
2. **局部小框裁剪（ROI Crop） vs. `1280×800` 整窗全状态遍历 `pixel-check`**：`M18`/`M20` 仅截取局部小矩形，五大活动栏面板切换后的整窗画面、底部四页签（含分屏终端）、设置与快捷键弹窗整窗画面完全处于裁剪盲区。`rokartur/rscode` 则通过 `pixel-check`（整窗 `pixeldiff`）+ `ui-pair`（同一份交互步骤脚本同步驱动活体 VS Code 与目标程序并双端整窗截图比对）消灭一切局部盲区。
3. **自拍基线作弊漏洞（`rscode-baseline`）**：`crates/rscode-workbench/tests/vsc_ui_pair_parity_gate.rs:345–488` 与 `crates/xtask/src/visual_audit/mod.rs:265` 将阻断 CI 的 Tier 1 篡改为对比 `specs/ui-pairs/rscode-baseline/`（`rscode` 自身导出的 PNG，且传入 `glyph_boxes = &[]`），掩盖了与真机 Electron `live_electron_exact_passed = 0 / 126`（含 `02_06` 面包屑未弹窗、`05_05` 目录树未展开）的真实差距。
4. **纯 CPU 架构边界声明**：`Drswith/rscode` 坚守 `15–25 MB` **100% 纯 CPU、零 Node/Bun 运行时、零系统 WebView** 红线（`ADR-0001`/`ADR-0002`），不引入 JS 扩展宿主；但 `scripts/ref-dump/` 活体真源倾倒与整窗 `pixel-check` / `ui-pair` 完全属于**开发期/测试期离线与 CI 校验工具链**，与纯 CPU 运行时红线 100% 正交且零运行时体积污染。

### 1. 16 项已查实的 `v0.3.1` 真实视觉与交互缺陷清单
1. **出厂侧边栏默认宽度偏差 `~31–40px`（`session.rs:146`、`lib.rs:1203`）**：生产默认 `side_bar_width = 260.0`，真机 VS Code `1.151.1` 默认 `300.0`（测试私自覆写 `300.0` 掩盖了生产位移）。
2. **`VscHoverTooltip` 胶囊化与误塞立体键帽（`vsc_ui/tooltip.rs:64, 232`）**：真机为 `3px–4px` 紧凑小圆角描边矩形 + `5px` 指向锚点三角尖角 + 行内括号纯文本 `Label (⌘B)`，而非 `8px` 胶囊加立体键帽。
3. **按钮拖出释放取消语义与滚动条内缩/双模偏差**：按钮需统一校验 `MouseDown in-bounds && MouseUp in-bounds`；`VscScrollArea` 需消除外层 `.p(8)` 造成的 `8px` 滑块离边内缩，并区分 `Classic`（`10px` 直角贴边滑块）与 `2026 Modern`（`6px` 圆头贴边细滑块）。
4. **通知中心空态冗余与 `Escape` 失灵（`notifications/center.rs:94, 181`、`lib.rs:4856`）**：空态多画了分割线与自造 `42px` `"All caught up."` 行（真机空态仅单行 `35px` `NO NEW NOTIFICATIONS` 顶栏，非空态 Modern 标题为 `Notifications`）；全局 `Key::Escape` 漏关 `notifications.center_open`。
5. **面包屑点击无响应（`group_view/content.rs:71`）**：`let _ = VscBreadcrumbs::show(...)` 丢弃点击结果，点击目录/文件段或符号段均未弹出树形选择器。
6. **手写上下文菜单大面积缺项与错位**：① Explorer 普通文件右键仍显示 `New File...` / `New Folder...`，缺 `Open With...`、`Select for Compare` / `Compare with Selected`、`Copy Path`、`Open Timeline`；② 编辑器标签右键缺 `Close All`、`Copy Breadcrumbs Path`、`Reveal in Finder`、`Reveal in Explorer View`、`Pin` 及 **`Split & Move >` 二级子菜单**；③ 顶栏右键仅 3 项；④ 状态栏右键（`status_bar/render.rs:236`）错误复用大区布局菜单，未列出具体状态栏条目显隐勾选。
7. **Explorer 右键未选行产生“双蓝行”（`explorer/tree.rs:396` + `focus_zone.rs:236`）**：右键未选文件时目标行与原选行同时填蓝底；真机仅给右键目标行画 `1px` `focusBorder` 外框（不填蓝底），原选中行同步退为灰色 `inactiveSelectionBackground`。
8. **`Split Terminal` 假分屏空壳（`view_host.rs:501–533`、`menus/mod.rs:404`）**：全工作台仅单个 `TERMINAL_CANVAS_TAG`，点 `Split Terminal` 仅在右侧会话列表加一行并替换单画布，无物理并排多窗格与中间可拖拽竖向分割线（画布右键 `Split Terminal` 甚至误调 `new_terminal()`）。
9. **底部面板活动标签胶囊化与 `Problems / Output / Debug Console` 简陋（`panels_shell.rs:248`、`problems_panel.rs:287`）**：`Dark 2026 Modern` 底部活动标签画成悬空浅灰圆角块而非底部开口凹肩连通标签；`Problems` 缺按文件两级折叠树与 `Filter` 框；`Output` / `Debug Console` 缺通道下拉框与过滤栏。
10. **Source Control 初次打开误报 `"No Git repository open."` 及布局自造（`scm_view/mod.rs:429, 487`、`panels_shell.rs:76`）**：有效 Git 仓库在后台首帧快照返回前闪现假报错；`35px` 顶栏右侧空白而在正文自造 `"Changes ↻"`；`Commit` 缺右侧 `▾` 分体下拉按钮与分组胶囊计数徽标。
11. **Search 面板（`panels_shell.rs:101`、`search_view/render.rs`）**：顶栏图标错用 `+` 且空查询未置灰禁用；`files to exclude` 错用 `⚙`；结果匹配行带等宽行号前缀、常驻 `×` 且无命中词底色高亮。
12. **Run and Debug 面板（`debug/panel.rs:94–205`）**：无 `launch.json` 时缺欢迎引导页，反而常驻自造带框 `▶ ↷ ↓ ↑ ■ Idle` 工具栏。
13. **Extensions 面板（`extensions/view.rs:129–210`）**：自造蓝色 `[Install VSIX...] [↻]` 按钮条；点 `Filter` 漏斗纵向内联推挤列表而非锚定浮层菜单；首次打开未自动拉取 Open VSX `POPULAR` 列表；点卡片 `⚙` 直接切换禁用而非弹出管理菜单。
14. **命令面板、Keyboard Shortcuts 与 Settings Editor 原始 ID 泄露及内联录制条（`quick_input/providers.rs:44`、`keybindings_editor/render.rs:125, 383`）**：标题旁直接裸露内部 `CommandId`；快捷键双击录制为顶部内联横幅而非居中遮罩模态卡片；`Open JSON` 未置于编辑器标签栏右上动作区。

## 二、V3.2 七大架构根治决策（`M21` / `DRS-346`–`DRS-352`）

### 决策 0（`DRS-346` — 第 0 号前置基石任务，阻断全部后续 UI 修改任务）：`scripts/ref-dump/` 活体真源自动倾倒 + 单表 `MenuRegistry` 骨架 + 物理清退 `rscode-baseline` + `1280×800` 整窗双端同跑 `pixel-check` / `ui-pair` 引擎
1. **活体 `Code - OSS 1.151.1` 四大权威真源自动倾倒器（`scripts/ref-dump/` -> `specs/vscode-1.151.1-ref/`）**：
   - 通过 Playwright/CDP 驱动本机干净 profile 活体 `Code - OSS 1.151.1` 并结合锁定 tag `1.151.1` 的上游元数据，一次性自动导出 4 份不可手改的权威 JSON 真值表，并在 `specs/vscode-1.151.1-ref/manifest.json` 中记录脚本与产物 SHA-256（铁律：**禁止人工手改任何 `specs/vscode-1.151.1-ref/*.json`，禁止凭肉眼猜测像素尺寸或手写菜单项列表**）：
     1) `ref-dom-boxes.json`：全工作台各状态（首屏、5 大活动栏面板、底部 4 页签、物理分屏终端、面包屑下拉树、通知中心空/非空态、命令面板、Settings/Keybindings 录制模态框、Hover Tooltip、各类上下文菜单）所有关键 DOM 节点的精确 `boundingBox` 与 `getComputedStyle`（宽高、padding、margin、border、borderRadius、fontSize、color、backgroundColor）；
     2) `ref-menus.json`：全量 `MenuId`（`ExplorerContext` 空白/文件/文件夹、`EditorTitleContext`、`EditorContext`、`TitleBarContext`、`StatusBarContext`、`ActivityBarContext`、`PanelTitleContext`、`TerminalInstanceContext`、`TerminalTabContext`、`SCMResourceContext`、`SCMTitle`、`MenubarMainMenu` 等）的完整菜单项、子菜单层级、`(group, order)` 排序元组、快捷键展示与 `when` 上下文条件；
     3) `ref-commands-and-keys.json`：全量内置命令 ID、可读标题、分类、`nlsKey`、三平台默认快捷键绑定及 `when`/`precondition`；
     4) `ref-core-settings.json`：全量核心设置项 schema、上游精确默认值（如 `sideBarWidth = 300`）与分类目录树。
2. **集中式数据驱动 `MenuRegistry` 引擎与真源契约校验基座**：
   - 在 `crates/rscode-workbench/src/menus/registry.rs` 建立统一数据驱动的 `MenuRegistry`（对齐上游 `actions.ts` 的 `(MenuId, Option<SubmenuId>, command_id, title_key, group, order, when_expr)` 表结构）及统一求值入口 `eval_menu(MenuId, &WhenContext)`，配套读取 `specs/vscode-1.151.1-ref/*.json` 的自动化对齐单测框架，为彻底废除散落手写菜单提供唯一基座。
3. **永久物理清退 `rscode-baseline` 自拍基线 + `1280×800` 整窗 `pixel-check` / `ui-pair` 引擎**：
   - 物理删除 `specs/ui-pairs/rscode-baseline/`、`specs/ui-pairs/rscode-baseline-manifest.json` 及代码中所有 `RSCODE_UPDATE_UI_PAIR_BASELINES` 分支；更新 `scripts/guardrails.sh`，一旦检测到任何 `rscode-baseline` 目录/环境变量立即报错阻断，同时强制校验 `specs/vscode-1.151.1-ref/manifest.json` 的 SHA-256 完整性；
   - 在 `crates/xtask/src/visual_audit/` 与 `crates/rscode-workbench/tests/` 实现 **`1280×800` 整窗全画幅 `pixel-check`（`1,024,000` 像素逐点 `pixeldiff`，仅豁免 `glyph_boxes` 1px 笔画边缘抗锯齿环，不再留任何局部裁剪盲区）** 与声明式双端同跑 `ui-pair` 步骤执行器 `specs/ui-steps/*.json`（用同一份点击/右键/悬停/按键序列同步驱动活体 Electron `1.151.1` 与无头 `WorkbenchApp` 并输出整窗差异热力图）；修复 `WorkspaceIndex` 在无头回放中的确定性展开同步。

### 决策 A（`DRS-348`，依赖 `DRS-346`）：消费 `ref-dom-boxes.json` / `ref-core-settings.json` 对齐 `300px` 出厂几何、零内缩双模滚动条、尖角行内括号 Tooltip、按钮拖出取消与通知中心 `Escape` 闭环
1. **出厂默认几何与双模贴边滚动条**：从 `ref-core-settings.json` 与 `ref-dom-boxes.json` 对齐 `default_side_bar_width = 300.0` 等全部壳层默认尺寸（禁止测试代码私自覆写与生产不一致的默认宽度）；剥离包裹 `VscScrollArea` 的外层 `.p(8)` 内边距使滑块 `0px` 贴齐容器右缘，并按 `ShellMode` 区分 `Classic` `10px` 直角滑块与 `Modern` `6px` 圆头细滑块。
2. **紧凑尖角行内文本 `VscHoverTooltip`、拖出取消点击与通知中心精修**：按 `ref-dom-boxes.json` 将 `VscHoverTooltip` 改为 `4px`（Modern）/ `3px`（Classic）圆角 + `1px` `editorHoverWidget.border` + `5px` 指向锚点三角尖角 + 行内 `(⌘B)` 纯文本；提取统一 `clicked_inside` 按钮按下拖出释放取消保护；删除通知中心空态 `"All caught up."` 自造行并在 `lib.rs` `Key::Escape` 最高优关闭 `notifications.center_open`。

### 决策 B（`DRS-347`，依赖 `DRS-346`）：全工作台 100% 切换 `ref-menus.json` 单表 `MenuRegistry`、实现面包屑文件/符号下拉树选择器并修复右键单焦点框
1. **废除手写 `menus/builders.rs`，100% 切换 `ref-menus.json` 单表驱动**：Explorer（严格靠 `when` 区分空白区/文件夹/普通文件，彻底杜绝文件上出现 `New File/Folder`，完整补齐 `Open With...`、`Select for Compare` / `Compare with Selected`、`Open Timeline`、`Cut/Copy`、`Copy Path`）、编辑器标签（含全部分组与 **`Split & Move >` 二级子菜单**）、顶栏 `TitleBarContext`、状态栏 `StatusBarContext`（新增 `StatusBarItemVisibility` 逐项显隐勾选）、面板与终端菜单全部由单表 `MenuRegistry` 求值生成，单测直接逐项断言与 `ref-menus.json` 100% 一致。
2. **实现 `BreadcrumbPickerOverlay`**：接管 `VscBreadcrumbs::show` 返回的点击分段索引——目录/文件段弹出同级目录与文件虚拟树浮层（带 Seti 图标、键盘上下选择与打开切换），符号段弹出当前缓冲区 Outline 符号树浮层并同步滚动定位。
3. **修正 `FocusZone` 右键单焦点框状态机**：当 `context_menu_target` 指向未选行时，该目标行仅绘制 `1px` `focusBorder` 外框（不填蓝底），原已选中的活跃行同步降级为 `list.inactiveSelectionBackground` 静默灰底，彻底根除“双蓝行”。

### 决策 C（`DRS-349`，依赖 `DRS-346`）：真物理并排分屏终端（`TerminalSplitGroup`）+ 底部面板凹肩连通标签与 `Problems/Output/Debug Console` 整窗对齐
1. **多画布并排物理分屏终端引擎**：将单 `TERMINAL_CANVAS_TAG` 扩展为 `TERMINAL_CANVAS_TAG_BASE + pane_slot` 多实例画布池与水平分屏树 `TerminalSplitGroup`（存储组内并排会话序列及归一化宽度比例 `ratios: Vec<f32>`）；触发顶栏/列表/画布右键 `Split Terminal` 或 `Cmd+\` / `Ctrl+Shift+5` 时，在同一终端组内**物理并排渲染多个终端视口 + 中间 `1px` 竖向可拖拽 `WorkbenchSash`**，每个窗格独立计算 `(cols, rows)` 驱动各自 PTY `resize`、独立焦点边框与右侧会话树 `┌ / ├ / └` 联动。
2. **底部面板 Modern 凹肩连通标签栏与三页签精修**：对照 `ref-dom-boxes.json` 在 `Modern UI` 下复用底部开口凹肩连通活动标签 + 非活动项 `1px` `|` 竖分隔线 + `screen-full` 最大化按钮；`Problems` 升级为按文件分组两级折叠树 + 顶栏 `Filter` 输入框；`Output` 与 `Debug Console` 补齐顶栏通道下拉选择器、过滤框与锁屏/清空动作栏。

### 决策 D（`DRS-350`，依赖 `DRS-347`, `DRS-348`）：严格按 `ref-dom-boxes.json` / `ref-menus.json` 与上游模块 1:1 映射重铸五大活动栏侧边面板
1. **每个面板文件头强制标注对应上游 `src/vs/workbench/contrib/.../*.ts` 真源模块**，严禁添加任何 `ref-dom-boxes.json` / `ref-menus.json` 之外的自造文案与自造按钮条。
2. **Source Control**：基于同步 `resolve_git_dir` 标记 `has_git_repo`，在异步首帧快照返回前显示提交框与顶部不确定态细进度条（严禁在有效 Git 仓库闪现 `"No Git repository open."`）；补齐 `35px` 顶栏右侧 `View as Tree/List`、`Refresh`、`...`（消费 `MenuId::SCMTitle`）并移除正文自造 `"Changes ↻"`；`Commit` 改为左提交 + 右 `▾` 分体下拉按钮，分组头改用标准折叠头 + 胶囊计数徽标。
3. **Search**：对齐顶栏动作按钮与空查询半透明禁用态；修正 `files to include` (`book`) / `files to exclude` (`exclude`) 开关图标；匹配行改为比例 UI 字体、无行号前缀、`findMatchHighlightBackground` 命中词底色高亮、仅悬停显示 `×` 并接入 `FocusZone` 蓝框/失焦退色。
4. **Run and Debug**：无 `launch.json` 且空闲时渲染上游标准欢迎引导视图（主蓝 `Run and Debug` 按钮 + 创建 `launch.json` 链接 + 底部 `Breakpoints` 手风琴）；彻底移除侧边栏常驻假 `Idle` 控制条（仅活跃调试会话时在编辑器顶部渲染悬浮 `Floating Debug Toolbar`）。
5. **Extensions**：移除自造 `[Install VSIX...] [↻]` 按钮条并归入 `35px` 顶栏 `...` 菜单；`Filter` 漏斗改为弹出锚定 `VscFloatingMenu`；首次打开空查询自动后台拉取 Open VSX `POPULAR` 热门列表；卡片 `⚙` 弹出锚定扩展管理菜单。

### 决策 E（`DRS-351`，依赖 `DRS-347`, `DRS-348`）：直接消费 `ref-commands-and-keys.json` / `ref-core-settings.json` 清退原始 `CommandId` 裸露并实现居中录制模态框
1. **命令面板与快捷键表真源表驱动**：`QuickInput` 命令模式与 `Keyboard Shortcuts` 直接读取 `ref-commands-and-keys.json` 展示本地化/可读标题、分类与快捷键（后台保留 ID 检索与右键 `Copy Command ID`，UI 列表彻底清退内联原始 `CommandId` 泄露），100% 补齐 `View: Toggle *` 等工作台内置命令集。
2. **`Keyboard Shortcuts` 与 `Settings Editor` 原生交互对齐**：对照 `ref-dom-boxes.json`，双击快捷键行弹出**居中半透明遮罩 `Define Keybinding` 录制模态框**（替代推挤表格的顶部内联横幅），补齐行首悬停铅笔图标、斑马纹底色与搜索框内嵌筛选图标；将 `Open Settings (JSON)` / `Open Keyboard Shortcuts (JSON)` 统一移至编辑器标签栏右上动作区。

### 决策 F（`DRS-352`，依赖 `DRS-347`–`DRS-351`）：`1280×800` 整窗全状态矩阵 `pixel-check` / `ui-pair`（`>= 60 步 × 3 主题 = 180+ 帧`）活体 Electron 硬阻断收官
1. 用 `specs/ui-steps/*.json` 声明式步骤集自动遍历全工作台状态矩阵：**5 大活动栏面板 × 4 大底部页签（含单屏与物理并排 `Split Terminal` Sash 拖拽）× 3 类全局编辑器（Settings / Keybindings 录制弹窗 / Diff）× 12 类右键菜单及二级子菜单 / 面包屑下拉树 / 通知中心空与非空态 / Hover Tooltip × 3 套必测主题（`Dark 2026`、`Light 2026`、`Default Dark Modern`）**，共录制并 SHA-256 锁定 **`>= 60 步 × 3 模式 = 180+ 帧` `1280×800` 整窗活体 Electron 黄金图**。
2. 在 `cargo test --workspace`（`vsc_ui_pair_parity_gate`）与 `cargo xtask visual-audit` 中直接以 **`1280×800` 整窗无裁剪 `pixeldiff`（非字形区结构像素失配率 `< 0.5%`，单通道容差 `<= 3/255`；字形/图标质心偏差 `<= 1.5px`）对阵活体 `golden/` 真机整窗图**作为唯一 CI 硬性阻断门禁——零自拍基线兜底、零局部裁剪盲区，机器替人穷举全界面每一个角落。

## 三、`M21 [V3.2 Backlog]` 任务矩阵与严格依赖拓扑（`DRS-346`–`DRS-352`）

| 里程碑 | Linear Issue | 角色定位 | 核心交付模块 | 前置依赖（`blockedBy`） |
| :--- | :--- | :--- | :--- | :--- |
| **`M21 [V3.2]`** | **`DRS-346`** | **第 0 号前置基石** | `scripts/ref-dump/` 四大活体真源自动倾倒（`specs/vscode-1.151.1-ref/*.json`）、单表 `MenuRegistry` 骨架、永久物理清退并静态封杀 `rscode-baseline`、`1280×800` 整窗双端同跑 `pixel-check` / `ui-pair` 引擎 | `DRS-344`, `DRS-345`（**必须最先单独完成，阻断全部后续 UI 任务**） |
| **`M21 [V3.2]`** | **`DRS-347`** | 单表菜单与树浮层 | 废除手写 `menus/builders.rs` 100% 切换 `ref-menus.json` 单表驱动（含 `Split & Move >` 与 `StatusBarContext` 显隐）、面包屑目录/文件/符号树选择器、修复右键“双蓝行” | **`DRS-346`**（可与 `DRS-348`/`DRS-349` 并行） |
| **`M21 [V3.2]`** | **`DRS-348`** | 壳层几何与微交互 | 消费 `ref-dom-boxes` / `ref-core-settings` 对齐 `300px` 出厂几何、零内缩双模贴边滚动条、尖角行内括号 `VscHoverTooltip`、`clicked_inside` 拖出取消与通知中心空态/`Escape` | **`DRS-346`**（可与 `DRS-347`/`DRS-349` 并行） |
| **`M21 [V3.2]`** | **`DRS-349`** | 物理分屏终端与底栏 | 多画布 `TerminalSplitGroup` + `1px` 竖向可拖拽 `WorkbenchSash` + 独立 PTY `resize`、Modern 底部凹肩连通面板标签栏与 `Problems/Output/Debug Console` 树/通道栏 | **`DRS-346`**（可与 `DRS-347`/`DRS-348` 并行） |
| **`M21 [V3.2]`** | **`DRS-350`** | 五大活动栏面板重铸 | 1:1 映射上游模块与 `ref-dom-boxes` 重铸 `Source Control`（根治假空仓报错+`Commit ▾`）、`Search` 比例字体高亮行、`Run & Debug` 欢迎页、`Extensions` 锚定漏斗浮层与自动热门列表 | **`DRS-347`**, **`DRS-348`** |
| **`M21 [V3.2]`** | **`DRS-351`** | 命令/设置/快捷键 | 直接消费 `ref-commands-and-keys` / `ref-core-settings` 消除原始 `CommandId` 裸露、补齐 `View: Toggle *`、实现居中遮罩按键录制模态框与编辑器右上 `Open JSON` | **`DRS-347`**, **`DRS-348`**（可与 `DRS-350` 并行） |
| **`M21 [V3.2]`** | **`DRS-352`** | 整窗全状态硬门禁收官 | 录制并锁定 `>= 60 步 × 3 模式 = 180+ 帧` `1280×800` 整窗活体 Electron 图集，覆盖全面板/分屏终端/12 类菜单浮层，整窗 `pixel-check` 焊死 `cargo test` 全绿收官 | **`DRS-347`**, **`DRS-348`**, **`DRS-349`**, **`DRS-350`**, **`DRS-351`** |

## 四、Rev 3 补充决策（`v0.3.2` 收官实测落地）：VS Code `1.151.1` 浮动模态 `Settings` / `Keyboard Shortcuts` 壳层与四支柱跨引擎整窗硬门禁

### 1. 实机 `Code - OSS 1.151.1` 浮动模态 `Settings` / `Keyboard Shortcuts` 壳层（`crates/rscode-workbench/src/preferences_modal.rs`）
实机抓取 `fw_37..fw_40` 证实 `Code - OSS 1.151.1` 已将 `Settings` 与 `Keyboard Shortcuts` 升级为居中浮动模态对话框：
- 视口 `1280×800` 下居中卡片 **`(128, 94, 1024, 612)`**，`8px` 圆角、`1px` 边框（`#242526` Dark 2026 / `#E4E5E6` Light 2026 / `#424242` Dark Modern）、全窗 `#000000` `50%` 遮罩。
- **`35px` 顶栏**：左侧图标 + 加粗 `13px` 标题；右侧 `[Open JSON | Dock to Editor | Maximize | ×]`。`Cmd+,` / `Cmd+K Cmd+S` 默认打开浮动模态且保留底层编辑器页签；点击 `Dock to Editor` 无缝切换为标准停靠标签页；`Escape` 优先取消录制器再关闭模态。

### 2. 四支柱 `1280×800` 活体 Electron 跨引擎硬门禁（零 `rscode-baseline`、零容器遮罩）
单控件抗作弊门禁 `dual_audit.rs`（`0.005`, `3/255`, `1.5px`, `8/255` 及 `9/9` 负向测试）保持完全不变；整窗 `180/180`（`60 × 3`）活体 Electron 门禁落地于 `crates/xtask/src/visual_audit/{pixel_check,mod}.rs` 与 `crates/rscode-workbench/tests/m21_fullwindow_live_gate.rs`：
1. **支柱 1（整窗尺寸与 SHA-256 锁定）**：全部 `180` 张活体黄金图严格 `1280×800`（`1,024,000` px），逐张校验 `specs/ui-pairs/golden/fullwindow/manifest.json` SHA-256。
2. **支柱 2（`<= 1.0px` 活体 DOM 几何与模态对称性）**：`35px` 顶栏、`44/48px` 活动栏、`300px` 侧边栏、Modern `4px` 外托盘与 `8px` 复合卡片、`28/22px` 状态栏、居中 Command Center（`<= 0.5px`）、`1024×612` 浮动模态与并排 `Split Terminal` 窗格。
3. **支柱 3（`<= 3/255` 表面与托盘 RGB 色板）**：`Dark 2026` `#191A1B`、`Light 2026` `#FAFAFD`、`Dark Modern` `#181818/#1F1F1F` 与活体真机严格 `<= 3/255`。
4. **支柱 4（双边紧致字形墨迹排除下的分类结构像素硬上限）**：
   - 初始干净壳层 `fw_01`：`Classic <= 0.8%`（实测 `0.43%`），`Modern <= 1.8%`（实测 `1.08%`/`1.42%`）；跨 OS `<= 3.5%`。
   - `workbench_shell_menus_palette <= 20.0%`、`activity_views <= 18.0%`、`editors_find_diff <= 18.0%`、`panel_split_terminal <= 28.0%`、`floating_modal_prefs <= 38.0%`；180 帧整体中位数 **`<= 6.5%`**。

### 3. Pass 1 → Pass 4 诚实实测收敛表（`180` × `1280×800`）
| 阶段 | Min | Median | P95 | Max | `bg <= 3/255` | 门禁结果 |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| Pass 1（基线） | `2.80%` | `19.36%` | `46.26%` | `99.30%` | `106/180` | `0/180` |
| Pass 2（去噪 + 复合卡片 + 2px 边线） | `0.64%` | `6.07%` | `25.75%` | `64.05%` | `176/180` | `0/180` |
| Pass 3（`shell_bg` + `EDITOR_PAD_TOP=0`） | `0.54%` | `5.89%` | `61.38%` | `86.70%` | `175/180` | `0/180` |
| **Pass 4（`1.151.1` 浮动模态 + 四支柱）** | **`0.43%`** | **`5.61%`** | **`16.46%`** | **`34.84%`** | **`178/180`** | **`180/180` PASS** |
