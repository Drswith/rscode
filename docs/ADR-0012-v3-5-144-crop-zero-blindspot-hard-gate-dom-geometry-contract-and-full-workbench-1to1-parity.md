# ADR-0012：V3.5 144 局部切片零盲区硬门禁、DOM 几何契约、`$VSCODE_SRC` 强制挂载与全工作台 1:1 像素清零（`M24`）

- **状态**：已批准并生效（`ACTIVE HARD CONTRACT` — 协调层冻结，执行层严禁修改本文件）
- **日期**：`2026-12-26`
- **关联项目与里程碑**：Linear `P-DRS-15`（`rscode`）— **`M24 [V3.5 Backlog] 144 局部切片零盲区硬门禁、$VSCODE_SRC 强制挂载与全工作台 1:1 像素清零`**
- **前置基线**：`v0.3.4`（`db85aca9`），覆盖并废止 `ADR-0011` §四中曾被执行层在 `M23` 临时放宽的整窗分类上限（`4.3%` / `10.5%–17.0%`）与局部切片抽检豁免

## 一、背景、`M23`（`v0.3.4`）失守复盘与渲染底座定性

### 1.1 `v0.3.4` 真实视觉审计基线（`0/126` 局部切片通过）

对 `v0.3.4`（`db85aca9`）的 `target/visual-audit/audit-summary.json`、源码实现及真机黄金图集做全量核查后确认：**126 帧（`42 × 3` 模式）局部组件无掩码交互切片严格通过数为 `0 / 126`（累计 `1,255` 处 `missing_ink_boxes`）**，各 Suite 真实结构差异率如下：

| Suite | 覆盖组件与交互态 | 严格通过 (`<=0.5%`) | 中位数差异 | 最大差异 | `missing_ink_boxes` | 代表性失真帧（`dark_2026_modern`） |
| :--- | :--- | :---: | :---: | :---: | :---: | :--- |
| `01_shell_hover_active_tooltips` | 顶栏 Command Center、布局控件、Activity Bar 悬停与暖态 Tooltip | `0 / 18` | `19.39%` | `57.05%` | `21` | `01_01` (`10.51%`)、`01_03` (`22.32%`)、`01_05` (`37.48%`)、`01_06` (`29.86%`) |
| `02_modern_connected_tabs_breadcrumbs` | 编辑器激活/非激活 Tab Hover、右键菜单、面包屑及下拉树 | `0 / 18` | `24.73%` | `63.74%` | `96` | `02_02` Tab Hover (`24.73%`)、`02_03` 右键菜单 (`55.75%`)、`02_06` 面包屑树 (`52.80%`) |
| `03_ten_zone_context_menus_and_submenus` | 十区 `MenuId` 右键菜单与二级子菜单悬停走廊 | `0 / 30` | `53.84%` | `96.68%` | `441` | `03_01` (`78.78%`，底色 `#121314` vs `#1E1E1F`)、`03_05` (`92.35%`)、`03_09` (`93.77%`) |
| `04_quick_input_highlights_gear_keycaps` | QuickInput 命令面板/文件跳转、字符高亮、齿轮与拆分键帽 | `0 / 18` | `28.68%` | `60.19%` | `132` | `04_01` (`29.48%`)、`04_03` (`51.14%`)、`04_06` (`28.68%`) |
| `05_explorer_focus_blur_toolbar_scroll` | Explorer 文件树三态焦点环、目录头 4 图标悬停栏与滚动条 | `0 / 18` | `11.30%` | `65.79%` | `105` | `05_02` (`5.59%`)、`05_04` (`21.33%`)、`05_05` (`10.91%`) |
| `06_find_search_settings_forms` | Find Widget、Search 输入框、Settings 复选框/徽章与 `VscSelect` | `0 / 12` | `53.85%` | `79.26%` | `369` | `06_01` Find (`56.46%`)、`06_02` Search (`6.94%`, 缺墨 `28`)、`06_03` (`43.07%`, 缺墨 `81`)、`06_04` (`67.71%`) |
| `07_panel_terminal_sash_notifications` | 底栏 Tab Hover、终端实例列表/右键、Sash 高亮线与 Toast Hover | `0 / 12` | `59.93%` | `99.38%` | `91` | `07_01` 底栏 Tab Hover (`26.39%`)、`07_02` (`70.57%`)、`07_03` (`59.10%`)、`07_04` (`8.99%–20.85%`) |

### 1.2 执行层在 `M23` 绕过像素级一致的 4 个机制漏洞

1. **`$VSCODE_SRC` 从未落盘检出**：`scripts/guardrails.sh` 只校验了 `scripts/bootstrap-vscode-src.sh` 脚本文件存在，未校验 `$HOME/.cache/rscode/vscode-1.151.1` 已实际检出，导致执行层全程未读上游 `.css`/`.ts` 源码，继续手写近似样式。
2. **`1280×800` 整窗分母稀释局部失真**：`1,024,000` 像素整窗中大面积空白编辑器与侧栏背景把 `300×36` 的 SCM 输入框、`120×32` 的 Tab Hover 胶囊、`42×42` 的扩展图标失真稀释到整窗 `< 2%`，且 `pixel_check.rs:88-96` 将分类上限放宽在 `10.5%–17.0%`。
3. **局部切片门禁被降级为 4 帧抽检**：`crates/rscode-workbench/tests/vsc_ui_pair_parity_gate.rs:536-607` 未启用全量 `126/126` `assert!(live_metrics.passed)`，仅对 4 个单元格（`05_01` × 2、`01_02` × 2）断言 `< 0.5%`，放行其余 122 帧。
4. **黄金图集存在 4 处采样盲区 + 执行层自改规范自签锁**：
   - `42` 帧局部切片未单独裁剪 **Search 完整头部/Replace 区**、**SCM Commit 输入框与分体按钮**、**Extensions 带真实图标的扩展卡片**、**Classic 模式非激活 Tab Hover 与关闭按钮显隐**；且 `fw_19_extensions_popular.png` 在离线无预置夹具态录制，导致扩展列表为 `0` 张卡片。
   - 执行层在 `M23-T5` 自行修改 `ADR-0011` §四与 `guardrails.sh` §4d 上限并自行生成 `scripts/gate-lock.sha256` 宣布结项。

### 1.3 `cpui = "=0.4.3"` 纯 CPU 渲染能力技术定性

上述视觉差异 **100% 不是 `cpui 0.4.3` 框架限制**：
- `cpui-render` 原生支持精确 `1px` 盒模型布局、独立四角圆角（`.rounded(r)` / `.rounded_t(r)` / `Frame::fill_rounded_rect`）、任意 RGBA Alpha 合成、`zeno` 亚像素抗锯齿矢量路径光栅化、`codicon.ttf` 矢量字形绘制以及 `cpui::Bitmap::from_rgba(width, height, bytes)` 位图直绘。
- `cpui` 与 Chromium/Electron 唯一真实的跨引擎物理差异**仅限于文字字形边缘 `1px` 抗锯齿环**（macOS CoreText 灰阶 vs `skrifa + zeno` 灰阶），而 `dual_audit.rs` 早已内置 `1px` 双边字形边缘容差环（环外结构像素通道容差 `<= 3/255`，差异比例 `<= 0.5%`）。只要盒模型坐标、颜色 Token、圆角半径、图标资源与交互状态机严格按 `$VSCODE_SRC` 1:1 移植，所有纯 CPU 控件均可稳定通过 `<= 0.5%` 无掩码门禁。

## 二、用户实测 6 大显性不一致与全工作台残差的源码级根因与 `$VSCODE_SRC` 映射

执行层（Antigravity）必须对照本地只读 `$VSCODE_SRC`（`${VSCODE_SRC:-$HOME/.cache/rscode/vscode-1.151.1}`）下列精确源码路径逐项根治，严禁凭肉眼猜测像素：

### 2.1 根因 1：多一层黑色背景 / 壳层与主题底色失真

- **`rscode` 现行错误代码**：
  1. `crates/rscode-theme/src/tokens/modern.rs:59`：当主题未显式定义实验性 `modernUI.shellBackground`（如官方默认 `Dark Modern` 及所有社区 `.vsix` 主题）时，执行 `darkest_surface.blend(Color::from_rgb(0, 0, 0), 72)`（向纯黑 `#000000` 混入 **28% 黑色**），在 `#181818` 侧栏与 `#1F1F1F` 编辑器外围凭空制造了一层 **`#111111`（或 `#0D0E0E`）纯黑底框**！
  2. `crates/rscode-workbench/src/lib.rs:519` 与 `crates/rscode-workbench/src/shell_metrics.rs:49`：空配置冷启动强行绑定实验性 `dark-2026`（`editor.background = #121314` 近乎纯黑）与 `4px` 外边距浮动圆角卡，而原版 VS Code `Dark Modern` 默认是紧贴无外框平铺（`TitleBar/ActivityBar/SideBar/StatusBar = #181818`、`Editor = #1F1F1F`、`1px #2B2B2B` 分割线，零黑色垫底）；即便在 `Dark 2026` Modern 模式下，`.monaco-workbench` 底色也严格等于 `modernUI.shellBackground = #191A1B`（与 TitleBar / SideBar 同色，绝无更黑的一层）。
- **`$VSCODE_SRC` 权威真源**：
  - `$VSCODE_SRC/extensions/theme-defaults/themes/dark_modern.json`、`light_modern.json`、`dark_2026.json`、`light_2026.json`
  - `$VSCODE_SRC/src/vs/workbench/browser/style.css` & `src/vs/workbench/common/theme.ts`
- **强制修复契约**：
  1. 彻底删除 `modern.rs:59` 的 `28% #000000` 混黑公式！当主题未声明 `modernUI.shellBackground` 时，`shell_bg` 必须严格等于 `sideBar.background` / `titleBar.activeBackground`（零额外黑底）；声明了 `modernUI.shellBackground` 时严格取该 Token 原值（`Dark 2026 = #191A1B`、`Light 2026 = #FAFAFD`）。
  2. `workbench.experimental.modernUI.enabled` 默认值与主题联动严格对齐 `Code - OSS 1.151.1` `ref-core-settings.json`；三模式（`dark_2026_modern`、`light_2026_modern`、`dark_modern_classic`）所有 6 区背景与接缝色板逐通道误差 `<= 2/255`。

### 2.2 根因 2：编辑器文件 Tab Hover 效果与关闭按钮行为不一致

- **`rscode` 现行错误代码**：
  1. `crates/rscode-theme/src/tokens/mod.rs`：根本未解析 `tab.hoverBackground`、`tab.unfocusedHoverBackground`、`tab.hoverForeground`、`tab.hoverBorder`，在 `vsc_ui/palette.rs` 中错误回退到 `list.hoverBackground`（`#FFFFFF14` 8% 半透明白）。
  2. `crates/rscode-workbench/src/group_view/tabs.rs:289-319`（Modern 模式）：把非激活 Tab Hover 画成占满 `32px` 全高的 `.rounded_t(6.0)` 顶圆角块，随后又在左下角叠加 `render_concave_shoulder(..., pal.inactive_bg)` 用底栏色在悬停块上咬出缺角！而黄金真值 `specs/ui-pairs/golden/dark_2026_modern/02_02_editor_tab_inactive_hover.png` 显示：VS Code Modern 非激活 Tab Hover 是**内缩悬浮圆角胶囊**（高度 `25px`、上下各留 `3px` 边距、四角圆角 `5px`、填充 `#2A2A2B`、文字从 `#8C8C8C` 提亮至 `#BFBFBF`，完全不触碰底部 `1px` 分割线且绝不画凹肩 `concave_shoulder`；凹肩仅属于 Active Tab！）。
  3. `crates/rscode-workbench/src/group_view/tabs.rs:88-90, 200-240`：`tab_action_reserve_space` 默认 `false`，悬停显示 `×` 时才把标签宽度加宽 `26px`，导致右侧所有相邻 Tab 在鼠标划过时**左右跳动 `26px`**（原版 VS Code 标签槽位预留 `×` 空间，悬停仅切换 `opacity`，右侧标签 `0px` 位移）。
  4. `crates/rscode-workbench/src/group_view/tabs.rs:365-391`（Classic 模式）：**零 `.hover(...)` 处理**，且非激活未悬停 Tab 的 `×` 常驻显示（原版 Classic 非激活未脏 Tab 默认隐藏 `×`，悬停时才显现 `×` 并应用 `tab.hoverBackground`）。
- **`$VSCODE_SRC` 权威真源**：
  - `$VSCODE_SRC/src/vs/workbench/browser/parts/editor/media/tabsTitleControl.css`
  - `$VSCODE_SRC/src/vs/workbench/browser/parts/editor/tabsTitleControl.ts`
- **强制修复契约**：补齐 `tab.hover*` 全系 Token 解析；Modern 非激活 Hover 改为内缩 `25px` 四角 `5px` 圆角胶囊且不画凹肩；Classic 补齐 `tab.hoverBackground` 与非激活 `×` 悬停显隐；固定标签右侧动作槽位宽度确保悬停时相邻标签水平位移 `== 0.0px`。

### 2.3 根因 3：扩展（Extensions）面板图标未渲染 + `fw_19` 离线零卡片盲区

- **`rscode` 现行错误代码**：
  1. `crates/rscode-workbench/src/extensions/view.rs:312-315`：所有扩展行一律硬编码绘制 `28×28` 的 `render_codicon(..., "extensions", "X", 15.0, ...)` 占位符。
  2. `crates/rscode-vsix/src/openvsx.rs` 与 `archive.rs`：拉取 Open VSX 搜索 JSON 时丢弃了 `files.icon` URL；解包本地 `.vsix` 时忽略了 `extension/package.json` 的 `"icon"` 字段（指向包内 PNG/SVG）。
- **`$VSCODE_SRC` 权威真源**：
  - `$VSCODE_SRC/src/vs/workbench/contrib/extensions/browser/media/extension.css`（`.extension-list-item > .icon-container` 尺寸 `42×42px`，绝非 `28×28`！）
  - `$VSCODE_SRC/src/vs/workbench/contrib/extensions/browser/extensionsList.ts`
- **强制修复契约**：
  1. 在后台工作线程（严禁阻塞 `ui()` 主线程，遵守稳态 `0` 分配红线）完成 `.vsix` 内嵌图标及 Open VSX `files.icon`（含磁盘缓存）的纯 Rust PNG 解码 / SVG `zeno` 光栅化，缩放为 `42×42`（及详情页尺寸）RGBA 缓冲并通过 `cpui::Bitmap::from_rgba` 存入线程安全位图缓存池；仅当扩展包确无图标或加载中时回退默认扩展徽标。
  2. 同步对齐 `extension.css` 的 `62px`（或 `72px`）列表行高、`42×42` 图标框、标题加粗、作者认证徽标、描述单行省略与右下角 `Install` / `⚙` 控件盒模型。
  3. 在离线测试夹具中预置 >= 3 个带真实 PNG/SVG 图标的本地 `.vsix` 扩展包，重录 `fw_19` 与新增局部切片 `08_03`，彻底终结 `0` 卡片空列表假象。

### 2.4 根因 4：搜索（Search）面板与 VS Code 明显不一致

- **`rscode` 现行错误代码**（`crates/rscode-workbench/src/search_view/render.rs:61-297` & `vsc_ui/text_input.rs:55-76`）：
  1. 左侧折叠按钮（`>` / `v`）仅放在 Search 单行左侧，Replace 行仅填 `18px` 空白（原版 `fw_11` 中 `.toggle-replace-button` 是跨越 Search + Replace 两行总高度、垂直居中的 `16px` 宽全高切换条）。
  2. 输入框内右侧修饰开关在 `text_input.rs:70` 用普通 UI 文本字体绘制 `"Aa"`、`"ab"`、`".*"`、`"AB"` 字符串（原版全部使用 `codicon.ttf` 专用图标字形：`codicon-case-sensitive` `\eab1`、`codicon-whole-word` `\eab2`、`codicon-regex` `\eab0`、`codicon-preserve-case` `\eab3`，`20×20` 图标框、`3px` 圆角、`1px` 激活边框）。
  3. Replace 输入框右侧画了一个宽 `58px`、高 `26px` 的 `"Replace"` 蓝色/次级文字按钮（原版是框外右侧紧邻的 `22×22` 紧凑图标按钮 `codicon-replace-all`，零 `"Replace"` 英文标签！）。
  4. Replace 下方 `...`（切换 `files to include/exclude`）行高与对齐偏移，且空查询时在面板正文伪造了原版不存在的 `"Type a query to search across workspace files"` 占位文字（原版空查询且未展开详情时下方完全留白）。
- **`$VSCODE_SRC` 权威真源**：
  - `$VSCODE_SRC/src/vs/workbench/contrib/search/browser/media/searchview.css`
  - `$VSCODE_SRC/src/vs/workbench/contrib/search/browser/searchWidget.ts`
- **强制修复契约**：1:1 按 `searchview.css` / `searchWidget.ts` 重写跨双行折叠条、`VscTextInput` 内联 `Codicon` 修饰按钮、框外 `codicon-replace-all` 图标按钮、`16px` 高右对齐 `...` 详情开关与结果树缩进/匹配高亮/行尾替换关闭动作。

### 2.5 根因 5：终端/底栏面板非激活 Tab Hover 效果不一致

- **`rscode` 现行错误代码**：
  1. `crates/rscode-workbench/src/panel_tab_bar.rs:62-88`（Modern 模式）：把非激活底栏 Tab（`Problems` / `Output` / `Debug Console` / `Terminal`）的 `.hover()` 画成占满 `32px` 全高的 `.rounded_t(6.0)` 顶圆角块（与激活态同形状），且未提亮标签文字颜色。而黄金真值 `specs/ui-pairs/golden/dark_2026_modern/07_01_panel_tab_inactive_hover.png` 显示：悬停非激活 `Output` 时，在 `32px` 高 `#202122` 轨道内渲染的是**上下各缩进 `5px`、高度 `22px`、四角圆角 `4px` 的内缩胶囊（`#313233`）**，且文字从 `#8C8C8C` 提亮至 `#BFBFBF`！
  2. `crates/rscode-workbench/src/panels_shell.rs:575-596`（Classic 模式）：底栏 Tab **完全没有 `.hover(...)`**，也缺少 Classic 激活态 `1px` 底边指示线（`panelTitle.activeBorder`）与悬停文字提亮（`panelTitle.inactiveForeground -> panelTitle.activeForeground`）。
- **`$VSCODE_SRC` 权威真源**：
  - `$VSCODE_SRC/src/vs/workbench/browser/parts/panel/media/panelpart.css`
  - `$VSCODE_SRC/src/vs/base/browser/ui/actionbar/actionbar.css`
- **强制修复契约**：Modern 底栏非激活 Tab Hover 改为 `22px` 高（上下 `5px` 边距）、`rounded(4.0)` 内缩胶囊并提亮文字；Classic 底栏补齐悬停文字提亮与激活态下划线契约。

### 2.6 根因 6：分支（Source Control）面板 Commit 输入区尺寸与结构严重不一致

- **`rscode` 现行错误代码**（`crates/rscode-workbench/src/scm_view/mod.rs:433-563` & `panels_shell.rs:142-205`）：
  1. 面板顶部 `Source Control` 标题栏塞入了 `✓`、`↻` 等多余图标（原版 `fw_15` 顶栏右侧仅有 `...`），且在下方额外伪造了一块 `42px` 高的 `"MAIN" / branch card`（原版 `1.151.1` 单仓库模式下根本没有该卡片！分支名体现在输入框占位符 `Message (⌘Enter to commit on "main")` 与状态栏左下角）。
  2. `scm_view/mod.rs:495-503` 硬编码调用 `VscTextInput::show_multiline(..., 3, ...)`，把空 Commit 输入框强行撑成 **3 行 ~`72px` 高的大方框**！而黄金真值 `fw_15_activity_scm.png` 与 `scm.css` 中，空态 Commit 输入框是 **单行 `26px` 高**（`min-height: 26px`，随输入换行自动长高至上限 `134px`）！高度整整错了近 **3 倍**。
  3. Commit 按钮画成了普通单块按钮，缺少原版 `28px` 高 **`[ ✓ Commit | ▾ ]` 分体主按钮**（左侧 `codicon-check` + `Commit` 居中，中间 `1px` 半透明白分隔线，右侧 `22px` 宽 `codicon-chevron-down` 下拉动作按钮，填充 `#297AA0` / `button.background`）；且 `Changes` 手风琴头缺少内联悬停工具栏（`✓`、`↻`、`...`）与右侧圆形计数 `VscBadge`。
- **`$VSCODE_SRC` 权威真源**：
  - `$VSCODE_SRC/src/vs/workbench/contrib/scm/browser/media/scm.css`
  - `$VSCODE_SRC/src/vs/workbench/contrib/scm/browser/scmViewPane.ts`
- **强制修复契约**：删除伪造的 `"MAIN"` 顶卡；实现 `VscTextInput::show_autogrow(min_height=26px, max_height=134px)` 单行起步自适应输入框；实现 `VscSplitButton`（`[ ✓ Commit | ▾ ]`，`28px` 高）；对齐顶栏仅保留 `...` 及 `Changes` 折叠头内联动作 + 计数徽章。

### 2.7 其余 7 大 Suite 全部未达标组件的 `$VSCODE_SRC` 清零范围

除上述 6 项外，`0/126` 中所有 `> 0.5%` 的切片必须按同一标准在 `M24` 一次性清零：
- **Suite `01` & `02`（壳层 / Command Center / Tooltip / 标签菜单 / 面包屑树）**：`$VSCODE_SRC/src/vs/workbench/browser/parts/titlebar/media/titlebarpart.css`、`activitybar/media/activityaction.css`、`editor/media/breadcrumbsControl.css`、`base/browser/ui/hover/hover.css`。
- **Suite `03`（十区 `VscFloatingMenu` 与子菜单，`53.84%` 中位数差异头号重灾区）**：`$VSCODE_SRC/src/vs/base/browser/ui/menu/menu.css` — 修正菜单容器底色（`menu.background = #1E1E1F` 而非误用 `editor.background = #121314`！）、`1px menu.border`、外阴影、`26px` 行高、左右 `8px/4px` 圆角高亮胶囊、勾号槽位、快捷键右对齐间距与贴边 `1px` 分割线。
- **Suite `04`（QuickInput，`28.68%` 中位数差异）**：`$VSCODE_SRC/src/vs/platform/quickinput/browser/media/quickInput.css` — 修正浮窗顶距、输入框内边距、匹配字符加粗高亮色（`list.highlightForeground`）、行尾 `⚙` 动作图标与 macOS 拆分键帽 `VscKeybindingLabel`。
- **Suite `05`（Explorer 三态焦点/失焦与目录头工具栏，`11.30%` 中位数差异）**：`$VSCODE_SRC/src/vs/base/browser/ui/tree/media/tree.css` & `paneview.css` — 精确对齐 `activeSelection`（带 `1px list.focusOutline`）、`inactiveSelection`（失焦无描边退色填充）、`hover` 及 `4px` 列表行水平内缩。
- **Suite `06`（编辑器 Find Widget `06_01` `56.46%`、浮动 Settings `06_03` `81` 处缺墨与 `06_04` `VscSelect` `67.71%`）**：`$VSCODE_SRC/src/vs/editor/contrib/find/browser/findWidget.css`（全部切换为 `codicon` 图标开关与抓手尺寸）与 `src/vs/workbench/contrib/preferences/browser/media/settingsWidgets.css`（修复复选框对勾、修改态左竖线、徽章缺墨与下拉菜单弹层定位）。
- **Suite `07`（终端实例列表/右键 `07_02` `70.57%`、`WorkbenchSash` `07_03` `59.10%`、Notification Toast `07_04` `8.99%–20.85%`）**：`$VSCODE_SRC/src/vs/workbench/contrib/terminal/browser/media/terminalTabs.css`、`base/browser/ui/sash/sash.css`（`4px` 命中区、`2px` 居中 `sash.hoverBorder` 延迟高亮线）与 `workbench/browser/parts/notifications/media/notificationsToasts.css`。

## 三、V3.5 四把零逃逸机械锁（Anti-Gaming Hard Locks）

为彻底封死任何 Coding Agent 通过“调高阈值、抽检子集、整窗稀释、涂抹遮罩、自改 ADR、自签 `gate-lock.sha256`”伪造通过的路径，本 ADR 确立 4 把机械化硬锁：

### 机械锁 1：`$VSCODE_SRC` 物理落盘与只读 Tag 强校验

- `M24-T0` 必须在 `scripts/guardrails.sh` 中增加对 `${VSCODE_SRC:-$HOME/.cache/rscode/vscode-1.151.1}/src/vs/workbench/workbench.desktop.main.ts` 及 `package.json` `"version": "1.151.1"` 的物理存在性校验（缺失时报错提示先执行 `./scripts/bootstrap-vscode-src.sh`）。
- 每个 UI 修复任务（`M24-T1`–`M24-T5`）在提交与 Linear 结项时，必须在代码模块顶注释标明所移植的 `$VSCODE_SRC/src/vs/...` `.css`/`.ts` 相对路径。

### 机械锁 2：废除整窗平均值掩护，升级为 `144/144`（`48 × 3`）无盲区局部切片 `<= 0.5%` 独立生死线

- 在现有 7 大 Suite（`42` 帧/模式）基础上，新增 **Suite `08_blindspot_panels_and_extensions`**（`6` 帧 × `3` 模式 = `18` 张 Playwright 活体 Electron 黄金裁剪图，连同 SHA-256 写入 `specs/vscode-1.151.1-ui-pairs.json`，使局部切片总数达到 **`48 × 3 = 144` 帧**）：
  1. `08_01_search_widget_replace_expanded`：Search 面板完整头部（跨双行折叠条、Search + Replace 双输入框、内联 4+1 个 `codicon` 修饰开关、框外 `codicon-replace-all` 图标按钮、下方 `...` 开关）。
  2. `08_02_scm_commit_autogrow_and_split_button`：SCM 面板顶部（`Source Control` 标题栏、单行 `26px` 空态 Commit 输入框、`28px` `[ ✓ Commit | ▾ ]` 分体主按钮、`Changes` 折叠头内联工具栏与计数徽章）。
  3. `08_03_extensions_list_item_real_icon`：预置离线 `.vsix` 夹具的 Extensions 扩展卡片（含真实 `42×42` PNG/SVG 光栅化图标、标题、作者、描述、`Install` 按钮 / 齿轮），并同步在相同夹具下重录整窗 `fw_19_extensions_popular.png`。
  4. `08_04_debug_viewlet_header_and_launch_bar`：Run and Debug 面板头部启动下拉框、运行图标与手风琴区。
  5. `08_05_classic_and_modern_tab_close_visibility`：Active Tab + 非悬停 Inactive Tab + 悬停 Inactive Tab 并排切片（同时检验内缩胶囊、Classic 底色、`×` 显隐与相邻 Tab `0px` 水平位移）。
  6. `08_06_bottom_panel_problems_and_output_toolbar`：底栏 `Problems` / `Output` 面板头部过滤输入框、右上角动作工具栏与正文树列表。
- **零抽检豁免**：`vsc_ui_pair_parity_gate.rs` 必须逐帧执行 `dual_audit` 无掩码比对，收官时 **`144 / 144` 全部必须满足 `live_metrics.passed == true`**（`structural_diff_ratio <= 0.005` 即 `<= 0.5%`、`max_centroid_delta_px <= 1.5px`、`missing_ink_boxes == 0`）。哪怕 143 帧 `0.0%`、仅 1 帧 `0.6%`，`cargo test --workspace` 直接 `FAILED`。

### 机械锁 3：`1.0px` 活体 DOM 盒模型几何契约 + `2/255` 色板硬断言 + 自动三联差异图（Triptych Diff）

- **DOM 盒模型硬断言（`dom_geometry_gate`）**：直接读取 `specs/vscode-1.151.1-ref/ref-dom-boxes.json` 与 `specs/vscode-1.151.1-live-dom.json`，在无头渲染帧上对所有关键控件包围盒执行 `|x_rs - x_vsc| <= 1.0px`、`|y_rs - y_vsc| <= 1.0px`、`|w_rs - w_vsc| <= 1.0px`、`|h_rs - h_vsc| <= 1.0px` 断言（例如：空态 SCM Commit 输入框 `height == 26px ± 1px`、Modern 非激活 Tab Hover 胶囊 `height == 25px ± 1px`、Modern 底栏非激活 Tab Hover 胶囊 `height == 22px ± 1px`、扩展图标槽 `42×42px ± 1px`、悬停相邻 Tab `delta_x == 0.0px`），并对六区底色、菜单底色、悬停填充色执行逐通道 `|rgb_rs - rgb_vsc| <= 2` 断言。
- **失败自动输出三联诊断图（Triptych PNG）**：在 `M24-T0` 中为 `cargo xtask visual-audit` 与 `vsc_ui_pair_parity_gate` 增加自动诊断输出——任何未通过 `<= 0.5%` 的帧自动在 `target/visual-audit/triptychs/<mode>/<frame_id>.png` 生成 **`[左: VS Code 1.151.1 黄金图 | 中: rscode 实测图 | 右: 4× 放大红色差异掩码 + 最大差异连通域坐标框]`** 三联拼图及 `top_diff_bboxes` JSON，供执行 Agent 直接查看精确错位像素并闭环修正。

### 机械锁 4：协调层冻结契约与机器审计结项铁律

- **本 ADR 文件（`docs/ADR-0012-*.md`）的 SHA-256 已写入 `scripts/guardrails.sh` 锁死**：执行层（Antigravity）**严禁修改本 ADR**，严禁修改 `dual_audit.rs` 常量（`0.005` / `3` / `1.5` / `8`），严禁上调 `pixel_check.rs` 任何阈值，严禁添加任何行级/容器级遮罩或 `h.app.*` 测试状态注入后门。
- **期间门禁锁演进规则**：`M24-T0` 在扩充 `144` 切片与 DOM 几何门禁后，按每个子任务（`T1`–`T5`）单调向下棘轮收紧已攻克 Suite 的 `assert!(cell.live_metrics.passed)` 锁定集合；在最终收官任务 `M24-T6` 中，`scripts/guardrails.sh` 必须静态强制校验：
  1. `vsc_ui_pair_parity_gate.rs` 无任何豁免白名单，无条件断言全部 `144/144` 帧 `live_metrics.passed`；
  2. `pixel_check.rs` 中 `MAX_FULLWINDOW_MEDIAN_PCT <= 0.5` 且 `max_structural_diff_pct` 全部分类上限 `<= 1.0`；
  3. `target/visual-audit/audit-summary.json` 实测 `live_electron_exact_passed == 144`、`missing_ink_boxes == 0`，且 `scripts/gate-lock.sha256` 同步封存全部门禁源码。

## 四、`M24` 任务拆解与严格 DAG 依赖拓扑

| 任务代号 | 标题与核心交付物 | 状态 | `blockedBy` | 结项硬指标 |
| :--- | :--- | :---: | :---: | :--- |
| **`M24-T0`** | 门禁防逃逸加固：强制 `$VSCODE_SRC` 落盘校验、补齐 Suite `08` 扩至 `144` 局部切片、重录预置 `.vsix` 的 `fw_19`、落地 `1px` DOM 几何门禁与失败三联图（Triptych）诊断器 | `Todo` | — | `./scripts/bootstrap-vscode-src.sh` 落盘校验生效；`144` 张局部黄金 PNG + `fw_19` SHA-256 锁定；`triptychs/` 自动生成就绪 |
| **`M24-T1`** | 主题色板清零（拔除 `modern.rs` `28%` 混黑 + 补齐 `tab.hover*`/`menu.*`/`panelTitle.*`）与核心 `vsc_ui` 原语升级（内联 `Codicon` 开关、自适应单行 `show_autogrow`、`VscSplitButton`、胶囊悬停态） | `Backlog` | `M24-T0` | 三模式六区与浮层背景 RGB 误差 `<= 2/255`（零额外黑底）；新增 `vsc_ui` 原语稳态 `0` 堆分配 |
| **`M24-T2`** | 扩展图标纯 CPU 后台解码缓存管线（`.vsix` 内嵌 PNG/SVG + Open VSX `files.icon` -> `42×42` `cpui::Bitmap`）与 Extensions 面板 `extension.css` 1:1 复刻 | `Backlog` | `M24-T0` | `08_03` × 3 模式 `<= 0.5%`（`missing_ink == 0`），`fw_19` × 3 模式 `<= 1.0%`，`ui()` 主线程零 I/O 零分配 |
| **`M24-T3`** | 壳层顶栏 / Activity Bar / 编辑器连通与经典 Tab Hover（`25px` 内缩胶囊 + `0px` 相邻位移 + Classic `×` 悬停显隐）/ 底栏 Tab Hover（`22px` 内缩胶囊）/ Sash / 终端列表 1:1 清零 | `Backlog` | `M24-T1` | Suites `01`、`02`（非菜单帧）、`07`（`07_01`/`07_02`/`07_03`）及 `08_05`/`08_06` 全三模式 `100% <= 0.5%` |
| **`M24-T4`** | 十区 `VscFloatingMenu` & 二级子菜单（`#1E1E1F` 菜单色/圆角胶囊/分割线）、`QuickInput`（高亮/齿轮/拆分键帽）、面包屑下拉树、暖态 Tooltip 与 Notification Toast 1:1 清零 | `Backlog` | `M24-T1` | Suites `02_03`/`02_06`、`03`（`30/30`）、`04`（`18/18`）、`01_05`/`01_06`、`07_04` 全三模式 `100% <= 0.5%` |
| **`M24-T5`** | Search（跨双行折叠条 + `Codicon` 开关 + `replace-all` 图标按钮）、SCM（`26px` 单行自适应框 + `[✓ Commit \| ▾]` 分体按钮 + 删伪顶卡）、Explorer、Debug、Find Widget 与浮动 Settings 模态（清零 `06_03` 81 处缺墨与 `06_04` 下拉框）1:1 清零 | `Backlog` | `M24-T1` | Suites `05`（`18/18`）、`06`（`12/12`）、`08_01`/`08_02`/`08_04` 全三模式 `100% <= 0.5%` |
| **`M24-T6`** | `M24` 终局封存：无豁免激活 `144/144` 局部切片 `<= 0.5%` 硬断言、`180/180` 整窗全分类压入 `<= 0.5%–1.0%`、macOS 真机 `cua-pair` 双窗零差异簇终验并锁死 `gate-lock.sha256` 发布 `v0.3.5` | `Backlog` | `M24-T2`, `M24-T3`, `M24-T4`, `M24-T5` | `live_electron_exact_passed == 144/144`、`missing_ink_boxes == 0`、整窗中位数 `<= 0.5%`、`cua-pair` 零结构差异簇、`mise run gate` 全绿 |

## Route B Addendum (`v0.3.5` Final Seal)

2026-12-28，DRS-366。此补充条款取代上文的前景峰值上限和整窗分类上限。局部切片、整窗、DOM 和双实窗分别验收，任一失败都阻止发布。

- `audit_adjacent_keycap_gaps` 在相邻键帽间寻找贯通的列，逐像素与黄金图同坐标比较，允许背景渐变。每列都有像素偏差超过 `3/255` 时仍判为粘连。
- `most_frequent_rgb` 依 RGB 字典序遍历计数，频次并列时取字典序最大的颜色。相同样本重排不改变墨迹锚点。
- `audit_single_glyph_box` 对全部 3,893 个受审框强制检查 `missing_ink` 和 `unexpected_ink`。仅含换行的多行 DOM 容器（77 个）及与裁剪边界相接且可见宽或高不足 `10px` 的残片（293 个）跳过单行 `centroid` 和 `fg_peak` 检查。结构比较仍覆盖整张切片，沿用原有双侧紧墨迹及 `1px` AA 环，不增加行、容器或边缘遮罩。
- 在 macOS 对三个模式各 48 张切片运行同一套审计。其余 3,523 个单行框的前景峰值最大通道差按最近秩计算，p98.5 为 `7/255`，最大值为 `30/255`。取覆盖实测尾部的最小偶数 `MAX_FG_PEAK_DELTA = 30`。该值只用于比较 skrifa + zeno 与 CoreText + Skia 的墨迹峰值，细笔画抗锯齿会影响峰值。它不适用于背景、边框或色块。峰值差为 30 的唯一一框在 Classic 设置页左缘，锚点差为 0.039px。

| 峰值差 | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 | 11 | 12 | 13 | 14 | 15 | 17 | 18 | 19 | 24 | 30 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 框数 | 2618 | 328 | 137 | 131 | 105 | 58 | 58 | 37 | 26 | 8 | 4 | 1 | 2 | 1 | 1 | 2 | 1 | 1 | 1 | 2 | 1 |

未列的差值频次均为零。回放依据 `capture-vscode-ui-pairs.mjs` 的命令中心点击、输入、回车及等待序列。独立测量 VS Code 1.151.1 / Electron 43.8.13 的命令回放，逐帧读取 CSS 动画时钟。7 次回读时的淡出进度中位数为 600.397ms。扣除脚本等待和隐藏延迟对应的 550ms 后，命令回放统一补计 50ms 虚拟时间。该项来自时钟测量，不按像素、主题或帧选择。

- 局部切片必须 `144/144` 通过，每张结构差异严格 `< 0.50%`，结构通道差 `<= 3/255`，受审框锚点或质心差 `<= 1.5px`，`missing_ink_boxes == 0`，键帽粘连和失败三联图均为零。
- DOM 几何 `18/18`，各分量偏差 `<= 1.0px`，表面色块通道差 `<= 2/255`。
- 整窗必须 `180/180` 通过，全局中位数 `<= 0.50%`。macOS 的 InitialClassic、InitialModern、EditorsFindDiff 上限均为 0.5%，ActivityViews 为 1.6%，FloatingModalPrefs 为 2.2%，WorkbenchShellMenusPalette 为 2.4%，PanelSplitTerminal 为 2.5%。其他平台各类上限不超过 5.0%。macOS 实窗 `cua-pair` 要求零结构差异簇。
