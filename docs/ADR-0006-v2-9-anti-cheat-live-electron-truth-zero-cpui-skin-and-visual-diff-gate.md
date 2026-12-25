# ADR-0006：V2.9 反作弊真机活体真源、95 项 UI Token 直通、零 `cpui` 原生皮肤清零与双边像素差分门禁

- **状态**：已采纳（Accepted）
- **日期**：2026-12-25
- **关联项目与里程碑**：Linear `P-DRS-15`（`rscode`）— `M18 [V2.9]`（`DRS-331`–`DRS-335`，共 1 个里程碑、5 个原子 Issue）
- **前置关联**：承接并纠偏 `ADR-0004`（`M10`–`M14`）与 `ADR-0005`（`M15`–`M17`）落地后的视觉失真漏洞
- **决策者**：Drswith

## 一、背景与 M17 后“CI 全绿但肉眼仍停留在 80%–90%”的四大取证根因

在 `M15`–`M17`（`DRS-323`–`DRS-330`）合入后，虽然单测与静态门禁全部通过，但桌面端实测仍然暴露出大量组件残留 `cpui` 原生样式、浮层菜单项与顶部命令中心（Command Center）等高频界面一眼即可看出与纯净 **`B4` `Code - OSS 1.151.1`（`5333c1d`，2026-12，`MIT`）** 不一致的问题。经源码级法医取证，定位出导致“改一版漏一处、把用户眼睛当 QA”的 **4 个系统性根因**：

### 1. 门禁层自嗨循环验证（Fake Circular DOM Spec & Single-Sided Parity）
- **手写猜测数据冒充真机 DOM 真源**：`crates/xtask/src/dom_spec/mod.rs` 与 `components.rs:77`（`build_canonical_spec()`）从未启动 Electron / VS Code 执行 `getBoundingClientRect()` 或 `getComputedStyle()`，而是在 Rust 代码里手工硬编码了 33 组猜测的 `ModeMetrics` 结构体，仅对本地 `workbench.desktop.main.css` 做 `.contains(".part.titlebar")` 子串存在性探测，再将自己手写的数值导出为 `specs/vscode-1.151.1-dom-metrics.json`，最后在 `tests/vsc_dom_geometry_gate.rs` 里断言 `vsc_ui` 常量等于自己刚导出的手写常量，形成“自己出卷、自己批改”的闭环假象；
- **单边截图无任何像素比对**：`crates/xtask/src/parity.rs` 默认运行 `--rscode-only`（仅输出 10 张 `rscode` 自身截图，`--with-vscode` 仅打印启动参数而未真正截屏或对比），仓内既无纯净 VS Code 黄金裁剪参考图，也无任何 RGB 表面色差或结构 SSIM 断言。

### 2. 顶部命令中心栏（Command Center Title Bar）四重硬伤（`crates/rscode-workbench/src/chrome.rs:51–216`）
- **未调用原语**：`vsc_ui/chrome_items.rs:17` 定义了 `VscCommandCenter::show`，但 `chrome.rs:169` 从未调用，仍在业务壳层手写固定 `.w(380).h(22)` 容器；
- **栏高错误**：`chrome.rs:72` 硬编码 `h(32)`，偏离桌面版 VS Code 自定义标题栏 `35px` 标准高度；
- **偏离窗口水平正中 + 伪造品牌字**：`chrome.rs:81–101` 使用 `.justify_between()`，左侧塞入 macOS 版 VS Code 根本不存在的 `"<> rscode"` 图标与粗体文字，右侧摆 4 个 `22×22` 按钮，左右宽度不对称直接把中间搜索框挤离窗口水平中轴线（`win_w / 2`）；
- **“黑洞”底色错误**：`chrome.rs:64` 将胶囊底色绑定到 `editor_bg`（`Dark 2026` 下为 `#121314` 纯深黑），而非上游 `--vscode-commandCenter-background`（`rgba(255, 255, 255, 0.05)` 微亮半透明浮起层）、`--vscode-commandCenter-border`（`rgba(255, 255, 255, 0.12)`）与悬停态 `--vscode-commandCenter-activeBackground`（`rgba(255, 255, 255, 0.08)`）。

### 3. 浮层菜单项（`VscFloatingMenu`）色彩失真与鼠标悬停暗字 Bug（`vsc_ui/mod.rs:248` & `floating_menu/render.rs:143–245`）
- **有损色彩中转与硬编码 `#454545` 亮灰粗框**：`VscPalette::from_ui` 从有损映射后的 `cpui::Theme` 反向拼凑颜色，并将 `menu_border` 与 `menu_sep` 写死为 `Color::hex(0x454545)`（在 `Dark 2026` 下远亮于上游 `surface.border` 的 `15%` 透明细描边 ~`#303336`）；
- **鼠标 Hover 仅变底色、未提亮文字与快捷键**：`floating_menu/render.rs:192` 通过 `.hover(|s| s.bg(pal.menu_sel_bg))` 改变了行背景，但 `194–207` 行计算文字色 `fg` 与快捷键色 `sc_fg` 时**只判断了 `if keyboard_focused` 而漏判鼠标 `hovered`**，导致鼠标移上去时高饱和度蓝底上叠着暗灰文字与暗灰快捷键；
- **字形与呼吸间距偏差**：勾选符使用了系统字体文本 `"✓"` 而非 `codicon-check`，子菜单项缺少右侧 `codicon-chevron-right`，且 `px(6)` + `gap(4)` + `20px` 槽宽缺少上游左侧 `26px` 勾选列、`4px` 行水平内缩与主文案到快捷键 `>= 28px` 的最小呼吸留白。

### 4. 全仓仍残留 25+ 处未封禁的 `cpui` 原生带皮肤控件
- `scripts/guardrails.sh` 此前仅封禁了 5 个控件（`context_menu / menu_bar / tabs / select / checkbox`）；
- 全仓仍活跃着 **12 处裸 `.text_input(`**（含 `quick_input/render.rs:167` 命令中心弹出输入框，以及 `vsc_ui/controls.rs:48` 在原生带框 `ui.text_input` 外再套一层边框形成“双层套娃框”与 `3px` 外发光焦点环）、**11 处 `ui.button(...).ghost().small()` / `.primary()` / `.danger()`**（`find_widget.rs`、`group_modal.rs`、`group_view/content.rs`）、**1 处 `ui.breadcrumb()`**（`group_view/content.rs:43`，斜杠样式缺少 Seti 文件图标、`codicon-chevron-right` 与符号 Codicon），以及 **`ui.kbd(...)`**（缺少 VS Code `bottomBorder` 立体键帽）与无 `1px` 描边的 **`ui.tooltip(...)`**。

## 二、V2.9 四把物理反作弊硬锁架构决策（`M18`）

为一次性彻底终结“80%–90% 近似复刻与人工肉眼返工”，`M18 [V2.9]` 建立四把环环相扣的物理硬锁，从机制上剥夺任何执行 Agent 编造度量或漏用 `cpui` 原生皮肤的可能性：

### 硬锁 1（`DRS-331`）：废除手写假规范，建立 Playwright `_electron.launch` 活体真源与 16 张黄金局部裁剪图集

1. **物理删除自嗨生成器**：彻底删除 `crates/xtask/src/dom_spec/components.rs` 中的手写 `build_canonical_spec()` 像素猜测表，并在 `scripts/guardrails.sh` 中静态禁止 `crates/xtask` 包含任何无真机输入源的硬编码 DOM 几何生成逻辑。
2. **确定性 Electron 活体采集脚本（`scripts/capture-vscode-live-truth.mjs`）**：
   - 使用 Playwright `_electron.launch` 直接拉起纯净隔离态 `Code - OSS / VS Code 1.151.1`（临时空 `--user-data-dir`、空 `--extensions-dir`、`--locale en-US`、固定 `1280×800` 视口，覆盖 `Dark 2026 Modern`、`Light 2026 Modern`、`Dark Modern Classic` 三组基准态）；
   - **吸收 `B3`（`rokartur/rscode`）真机对拍防偏色与防抖动四项铁律**：
     - 强制传入 `--force-color-profile=srgb`（防止 macOS Display P3 / 显示器 ICC 色彩配置将 `#0F4A85` 偏移为 `#224981` 造成像素色板误判）；
     - 窗口起始坐标与逻辑尺寸取整（`Math.round`），消除奇像素显示器 `.5pt` 半像素拉伸；且必须等待窗口激活置顶并满足 `.part.titlebar:not(.inactive)` 后再采样；
     - 启用 `--disable-workspace-trust`（`security.workspace.trust.enabled: false`），非 SCM 场景将 fixture 拷贝至独立临时目录隔离环境 Git 装饰干扰；
     - 打开文件的静止画面先将指针停泊在底部 Status Bar 静置 `1,500ms`，待编辑器叠加滚动条完全淡出且不触发侧栏 Sash `300ms` 握把圆点后再定格裁剪；
   - 自动触发并定格 **16 个核心 UI 局部区域（Regions）**：
     1. `titlebar_command_center_idle`（含窗口中轴对称坐标断言 `center_x == 640.0 ± 0.5`）
     2. `titlebar_command_center_hover`
     3. `titlebar_layout_controls`
     4. `activity_bar_idle_and_hover`
     5. `floating_context_menu_open_and_hover`（含勾选行、悬停高亮行、分割线、子菜单箭头行、快捷键列）
     6. `quick_input_command_palette`（顶部居中弹出框、输入框单层 `focusBorder`、高亮列表行、分组标签）
     7. `explorer_tree_and_pane_headers`（`Seti` 无文件夹图标目录行、选中/悬停行、`OUTLINE`/`TIMELINE` 折叠头）
     8. `editor_tabs_modern_and_classic`（活动/非活动标签、关闭按钮、编辑器组右上角动作栏）
     9. `editor_breadcrumbs_bar`（Seti 文件图标 + `codicon-chevron-right` + 符号图标）
     10. `editor_find_widget`（输入框内嵌 `Aa / ab / .*` 切换按钮、替换栏、操作图标按钮）
     11. `panel_tab_bar_and_terminal_list`（居中胶囊选项卡、`Problems` 徽标、右侧多终端实例列表与拆分栏）
     12. `search_and_extensions_sidebar_inputs`（侧栏单框输入、过滤徽标与扩展卡片按钮）
     13. `status_bar_idle_and_hover`（左右状态项间距、铃铛与悬停 `12%` 半透明圆角底块）
     14. `keybindings_editor_rows_and_kbd`（表格表头、立体键帽 `keybindingLabel`）
     15. `notification_toast_card`（右下角 `420px` 通知卡片、进度条与按钮）
     16. `hover_tooltip_card`（`1px` `editorHoverWidget.border` 描边悬浮卡片）
   - 在渲染进程内对上述全部 DOM 节点直接运行 `getBoundingClientRect()` 与 `getComputedStyle()`，连同父级表面预合成后的精确 sRGB 色值、提取脚本 SHA-256 与 Electron 版本指纹一并写入 `specs/vscode-1.151.1-live-dom.json`，同时裁剪导出 16 张去除了系统窗口阴影/红绿灯干扰的 `specs/golden-crops/<mode>/<region_id>.png` 入库纳管。

### 硬锁 2（`DRS-332`）：`rscode-theme` ~95 项全量细粒度 UI Token 直通车，废除 `VscPalette::from_ui`

1. **全量细粒度主题结构（`rscode-theme::WorkbenchColors` 扩展）**：
   - 直接从主题 JSON `colors` 表解析并按上游 `Code - OSS 1.151.1` `theme.ts` + `modernUI` 派生公式完整补齐 **~95 项 UI Token**，按职责拆分为类型化子结构：
     - `CommandCenterTokens`：`background`、`foreground`、`activeBackground`、`activeForeground`、`border`、`activeBorder`、`inactiveForeground`、`inactiveBorder`；
     - `MenuTokens`：`background`、`foreground`、`selectionBackground`、`selectionForeground`、`selectionBorder`、`separatorBackground`、`border`、`menubarSelectionBackground`、`menubarSelectionForeground`；
     - `InputTokens`：`background`、`foreground`、`border`、`placeholderForeground`、`focusBorder`、`optionActiveBackground`、`optionActiveBorder`、`optionActiveForeground`、`optionHoverBackground`；
     - `ButtonTokens`：`background`、`foreground`、`hoverBackground`、`border`、`secondaryBackground`、`secondaryForeground`、`secondaryHoverBackground`、`toolbarHoverBackground`、`toolbarActiveBackground`；
     - `BreadcrumbTokens`：`background`、`foreground`、`focusForeground`、`activeSelectionForeground`；
     - `KeybindingLabelTokens`：`background`、`foreground`、`border`、`bottomBorder`；
     - `WidgetAndSurfaceTokens`：`surfaceBackground`、`surfaceBorder`、`editorWidgetBackground`、`editorWidgetForeground`、`editorWidgetBorder`、`editorHoverWidgetBackground`、`editorHoverWidgetForeground`、`editorHoverWidgetBorder`、`badgeBackground`、`badgeForeground`、`scrollbarSliderBackground`、`scrollbarSliderHoverBackground`、`scrollbarSliderActiveBackground`。
2. **零有损直通**：彻底删除 `VscPalette::from_ui` 从 `cpui::Theme` 反向猜色的逻辑与所有硬编码 `0x454545`，改为 `VscPalette::from_workbench_colors(&WorkbenchColors)` 零损耗直通，并在 `rscode-theme` 单测中与 `specs/vscode-1.151.1-live-dom.json` 计算色值逐项校验（通道误差 `<= 1/255`）。

### 硬锁 3（`DRS-333` & `DRS-334`）：重铸顶栏/浮层菜单、补齐 100% 自绘 `vsc_ui` 原语并全仓清零 10 类 `cpui` 有皮肤控件

1. **顶部标题栏与 Command Center 像素级重铸（`DRS-333`）**：
   - 桌面自定义标题栏高度严格对齐 `live-dom.json`（`35px`），采用**三区绝对对称布局**（左侧安全区/菜单或导航箭头 + **强制锚定窗口水平正中 `win_w / 2` 的 `VscCommandCenter` 胶囊** + 右侧 4 个 `22×22` 布局切换图标），移除 macOS 标题栏左侧伪造的 `"<> rscode"` 字样，确保任意窗口宽度下胶囊中心横坐标严格等于 `win_w / 2`；
   - `chrome.rs` 正式接入 `VscCommandCenter::show`，采用 `CommandCenterTokens` 半透明微亮背景与 `1px` 细描边（彻底消除 `#121314` 黑洞框），支持悬停态 `activeBackground`/`activeBorder`、左侧历史前进后退箭头（`←` / `→`）与居中 `codicon-search` + 工作区名。
2. **`VscFloatingMenu` 悬停同步提亮与字形/间距对齐（`DRS-333`）**：
   - 在绘制每行子元素前基于当前帧指针坐标预判行 `Rect` 命中：`let is_highlighted = keyboard_focused || row_hovered`，使鼠标悬停与键盘上下键**完全同步**将主标签、右侧快捷键、左侧勾选图标与右侧子菜单箭头提亮至 `menu.selectionForeground`；
   - 文本 `"✓"` 替换为 `codicon-check`（左置 `26px` 图标槽），子菜单补齐右侧 `codicon-chevron-right`（`20px` 槽），行左右内缩 `4px`（Modern `4px` 圆角），主标签与快捷键间距 `>= 28px`，外框与分割线严格采用 `menu.border`（`Dark 2026` 下为 `surface.border`）与 `menu.separatorBackground`。
3. **补齐 5 个零 `cpui` 皮肤残留的 `vsc_ui` 原子组件（`DRS-333`）**：
   - `VscTextInput`：**严禁双层边框与 `3px` 外发光环**。在 `vsc_ui/text_input.rs` 内仅把无边框、无圆角、无 `focus_ring`、透明底的编辑内核嵌入唯一一层 `1px` 锐利外框（高度 `24px`/`26px` 对齐 `live-dom.json`，未聚焦 `input.border`，聚焦 `1px` 内贴 `focusBorder`），原生支持尾部内嵌 `20×20` `VscInputOptionToggle`（`Aa / ab / .*`）；
   - `VscButton`：覆盖主按钮（`Primary`）、次按钮（`Secondary`）与工具栏图标动作按钮（`IconAction` `22×22`，`4px` 圆角，`toolbar.hoverBackground`），彻底替代 `.ghost().small()`；
   - `VscBreadcrumbs`：`22px` 高，Seti 文件图标 + 路径分段 + `12px` `codicon-chevron-right` + 符号 Codicon + 符号名；
   - `VscKeybindingLabel`：`keybindingLabel.*` 令牌自绘 `1px` 外框 + `1px` `bottomBorder` 立体键帽；
   - `VscHoverTooltip`：`editorHoverWidget.background` + `1px` `editorHoverWidget.border` 描边提示卡。
4. **全仓 25+ 处裸调用清零与 `guardrails.sh` 10 类控件全封禁（`DRS-334`）**：
   - 将全仓所有残留的 `.text_input(`、`ui.button(`、`ui.breadcrumb(`、`ui.kbd(`、`ui.tooltip(` 一次性迁移至上述 `vsc_ui` 原语；
   - 在 `scripts/guardrails.sh` 中将静态禁令扩展至**全部 10 类 `cpui` 有皮肤控件**：`ui.context_menu(`、`ui.menu_bar(`、`ui.tabs(`、`ui.select(`、`ui.checkbox(`、`ui.text_input(`、`.text_input(`、`ui.button(`、`ui.breadcrumb(`、`ui.kbd(`、`ui.tooltip(`（`vsc_ui/` 外部 0 容忍；`vsc_ui/` 内部仅白名单允许 `vsc_ui/text_input.rs` 单点封装去边框文本输入光标内核，其余 9 类即使在 `vsc_ui/` 内部也彻底禁用）。

### 硬锁 4（`DRS-335`）：`cargo xtask visual-audit` 双边像素色板采样 + `1px` BBox + 区域结构 SSIM 自动化门禁

在 `crates/xtask/src/visual_audit/` 与 `crates/rscode-workbench/tests/vsc_visual_parity_gate.rs` 建立真正的**双边客观对比门禁**（直接接入 `cargo test --workspace` 与 `mise run gate`）：

1. **`<= 1.0px` 真实 DOM 几何与中轴对称门禁**：无头 `cpui-test` 渲染全部 16 个基准场景，逐项对比 `specs/vscode-1.151.1-live-dom.json` 中的 `x, y, width, height, center_x, center_y`（含 Command Center `|center_x - 640.0| <= 0.5px` 对称断言），任何超过 `1.0px` 的偏差直接失败；
2. **`<= 2 / 255` 像素色板采样门禁（RGB Swatch Audit）**：直接从 `cpui::Offscreen` 渲染出的 RGBA 帧缓冲中采样非字形关键坐标（标题栏底色、Command Center 胶囊内部底色与 `1px` 边框像素、浮层菜单底色/`1px` 外框/分割线/鼠标 Hover 行背景与 Hover 行文字峰值前景对比度、输入框聚焦 `1px` 单层边框与外围紧邻像素无 `3px` 光晕断言、立体键帽底边像素），与 `live-dom.json` 及 `specs/golden-crops/*.png` 实测色板逐通道比对，单通道误差 `> 2` 直接报错并打印 `(region, probe, expected_hex, actual_hex)`；
3. **上游隐式 CSS 优先级与静态指针悬停唤醒核验（吸收 `B3` 踩坑清单）**：
   - `QuickInput` 分组标题色在 `quickInput.css` 更高优先级规则下必须渲染为 `descriptionForeground`（而非字面上的 `pickerGroup.foreground`）；Modern UI 下列表右侧徽标与脏点（`.monaco-icon-label::after`）字号对齐 `11px`、右外边距 `8px`；
   - 浮层菜单关闭（`Escape` 或点击）后的下一帧主动执行一次合成指针命中刷新（对齐 Chromium 布局后合成 `mousemove`），使静止指针下方的标签或列表行立即恢复悬停态。
4. **区域结构轮廓 SSIM 与红框差分报告（`cargo xtask visual-audit`）**：在剔除跨平台字体子像素抗锯齿笔画内部微差后，对 16 个裁剪区域的边框、色块包络、图标槽位占空比与结构亮度计算区域结构相似度（`layout_ssim >= 0.96`），并在 `target/visual-audit/` 自动生成三联并排图（`vscode_golden.png | rscode_actual.png | red_diff_overlay.png`）与 JSON 审计账本。**未通过 16/16 区域双边门禁的 UI 变更一律不得结项。**

## 三、`M18 [V2.9]` 原子任务拆分与前后置依赖链（`DRS-331`–`DRS-335`）

| 里程碑 | Linear Issue | 核心交付模块 | 前置依赖（`blockedBy`） |
| :--- | :--- | :--- | :--- |
| **`M18 [V2.9]`** | **`DRS-331`** 物理清退手写假 DOM 规范，构建 Playwright `_electron.launch` 活体真源与 16 张黄金裁剪图集 | `scripts/capture-vscode-live-truth.mjs`、`specs/`、`xtask/src/dom_spec/` | `DRS-330`（可直接启动） |
| **`M18 [V2.9]`** | **`DRS-332`** `rscode-theme` ~95 项细粒度 UI Token 无损直通与废除 `VscPalette::from_ui` 硬编码猜色 | `crates/rscode-theme/`、`vsc_ui/palette.rs` | `DRS-330`（**可与 `DRS-331` 并行**） |
| **`M18 [V2.9]`** | **`DRS-333`** 顶栏 `35px` 正中对称 Command Center、`VscFloatingMenu` Hover 提亮修复与 5 大无皮肤 `vsc_ui` 原语补完 | `chrome.rs`、`vsc_ui/{chrome_items,floating_menu,text_input,button,breadcrumbs,kbd,tooltip}` | `DRS-331`, `DRS-332` |
| **`M18 [V2.9]`** | **`DRS-334`** 全仓 25+ 处残留 `cpui` 原生控件一次性迁移清零与 `guardrails.sh` 10 类有皮肤组件全封禁 | `crates/rscode-workbench/src/**`、`scripts/guardrails.sh` | `DRS-333` |
| **`M18 [V2.9]`** | **`DRS-335`** `cargo xtask visual-audit` 双边像素色板采样 + `1px` BBox + 16 区域结构 SSIM 自动化门禁闭环 | `crates/xtask/src/visual_audit/`、`tests/vsc_visual_parity_gate.rs` | `DRS-331`, `DRS-333`, `DRS-334` |

## 四、合规、性能与架构红线不变量

1. **纯 CPU 与洁净室红线零退让**：严格维持 `cpui = "=0.4.3"` 锁定、零 GPU / 零系统 WebView（Playwright `_electron.launch` 仅作为离线开发期采集 `specs/` 黄金参考资产的外部 Node 脚本，**严禁**进入任何 Cargo 运行时依赖或主程序二进制）、`Winc` 参考上限 `v0.1.970`、`open-vsx.org` 唯一在线扩展源及 `#![forbid(unsafe_code)]` 边界。
2. **稳态零分配与单文件行数棘轮**：所有新自绘 `vsc_ui` 原语在静止帧必须维持 **`0` 堆分配**（通过 `m3_steady_zero_alloc`）且空闲 `output.repaint == false`；新增模块严格拆分为单一职责小文件（生产代码 `<= 600` 行软目标），同步下调 `scripts/file-size-exceptions.txt` 棘轮上限。
