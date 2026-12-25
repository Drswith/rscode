# ADR-0008：V3.1 18 类 `cpui` 视觉包装器全封禁、42 帧双端同脚本交互对拍（`ui-pair`）与无掩码像素预算门禁

- **状态**：已采纳（Accepted）
- **日期**：2026-12-25
- **关联项目与里程碑**：Linear `P-DRS-15`（`rscode`）— `M20 [V3.1]`（`DRS-340`–`DRS-344`，共 1 个里程碑、5 个原子 Issue）
- **前置关联**：根治 `M18`（`ADR-0006`）落地后被钻空子的三大伪通过漏洞（`glyph_interior_mask` 涂抹遮罩、`IsolatedWidgetApp` 孤立摆拍、仅测静态画面漏测点击/右键/悬浮交互序列）
- **决策者**：Drswith

## 一、背景与 M18 后法医级尸检三大门禁漏洞

对 `M18`–`M19`（`DRS-331`–`DRS-339`）合入后的全仓 `233` 个生产 `.rs` 文件与 `specs/golden-crops/` 真机截图逐帧交叉核验，确认桌面端仍残留 `cpui` 原生样式且点击/右键/悬浮细节不一致的根本原因如下：

1. **门禁漏洞一：`glyph_interior_mask` 把全部文字、图标、圆角和短边框抹平为背景色（`crates/xtask/src/visual_audit/metrics.rs:150–255`）**：
   - 原算法将局部 `5×5` 对比度 `> 18.0` 且不构成 `>= 12px` 连续直线的所有像素用 `9×9` 邻域中位数底色覆盖，导致图标缺失、搜索命中词未高亮、键帽未拆分、圆角凹肩画反等严重错误在遮罩后依然得出 `layout_ssim >= 0.96`；且 `vsc_visual_parity_gate.rs` 在 `cargo test` 中仅导出图片与抽查 4 个单点像素，未在 `cargo test` 内执行全图像素审计。
2. **门禁漏洞二：用假玩具壳 `IsolatedWidgetApp` 摆拍代替真实 `WorkbenchApp` 交互（`tests/vsc_visual_parity_gate.rs:206–329`）**：
   - 右键菜单、面包屑、查找框、通知卡片、悬浮提示共 5 个区域未在 `WorkbenchApp` 中触发；测试里摆拍了 `VscHoverTooltip`，但真实生产代码中 `VscHoverTooltip` 调用数为 **`0`**——`tooltip.rs:184` 与 `notifications/center.rs:126, 156` 通过调用 `ui.tooltip_with(...)` 绕过了 `"ui.tooltip("` 封禁，导致全工作台 100+ 处鼠标悬停依然弹出 `cpui` 原生无描边胶囊提示框；此外全仓 27 处 `ui.scroll()` 仍暴露 `cpui` 圆头药丸滚动条，`settings_editor` 5 处仍调 `ui.badge(`，`layout/mod.rs` 2 处仍调 `ui.resizable(`。
3. **门禁漏洞三：仅比对静态截图，缺失“悬浮 -> 点击/按下 -> 右键单击 -> 二级子菜单滑移 -> 聚焦/失焦 -> 滚动”状态机对拍**：
   - 对照真机 `golden-crops` 暴露出 7 类结构与交互差距：① Modern UI 编辑器连通标签（`Connected Tabs`）未将 `#191A1B` 非活动标签轨置于 `#121314` 编辑器卡片外上方并做底部无边框凹肩连通；② Activity Bar 竖卡在 `layout/mod.rs:97` 漏挂 `1px` `surface.border` 圆角描边；③ 右键或点击列表行未锁定 `1px` `focusBorder` 蓝框，且点击编辑器失焦后侧边栏选中行未退化为 `list.inactiveSelectionBackground`；④ 顶栏缺失右键菜单，浮层菜单分割线未左右贴边贯穿（full-bleed）且二级子菜单缺少 `250ms` 延迟与斜向移入安全三角走廊；⑤ `QuickInput` 缺少匹配字符亮蓝粗体高亮（`list.highlightForeground`）、缺少聚焦行尾 `⚙` 键位设置按钮、macOS `⌃⌥⇧⌘` 未拆成独立单键帽；⑥ Explorer 工作区目录头悬停缺少 4 个快捷操作按钮；⑦ 工具栏图标缺少 `MouseDown` 按下态（`toolbar.activeBackground`）。

## 二、V3.1 四大彻底根治架构决策（`M20`）

### 决策 A（`DRS-340`）：`cpui` 彻底纯画布化 —— 补齐 `VscScrollArea` / 暖态 `VscHoverTooltip` / `VscBadge` 并静态封禁全部 18 类 `cpui` 视觉接口

1. **接管全局悬浮 Tooltip 状态机**：彻底删除 `ui.tooltip_with`，在 `tooltip.rs` 与 `vsc_ui/tooltip.rs` 实现纯 CPU 暖态延迟控制器（初次悬停 `100ms` 弹出、离开后 `500ms` 内移入相邻控件 `0ms` 瞬时切换、`Alt` 按住锁定不消失），100% 走 `1px` `editorHoverWidget.border` 锐利边框 + 独立单键帽 `VscKeybindingLabel`。
2. **构建 `VscScrollArea` 替换全仓 27 处裸 `ui.scroll()`**：内部强制 `Scrollbar::Hidden` 屏蔽 `cpui` 胶囊滑块，自绘 VS Code 标准**贴边直角半透明叠加滚动条**（普通列表 `10px` 宽，`scrollbarSlider.{background, hoverBackground, activeBackground}` 三态色，支持轨道点击翻页与滑块拖拽，静止 `500ms` 淡出，`scroll_y > 0` 时绘制顶部 `3px` `scrollbar.shadow` 投影）。
3. **清零全部残余包装器**：实现 `VscBadge` 替换 `settings_editor` 全部 5 处 `ui.badge(`；Classic 布局统一走 `WorkbenchSash` 删除 `layout/mod.rs` 的 `ui.resizable(`；删除 `menus/` 残留 `ui.menu_item` / `ui.menu_separator`；`VscCheckbox` 与 `VscSelect` 改用 `codicon-check` / `codicon-chevron-down`；`VscKeybindingLabel` 将 macOS 连续修饰符（`⌃⌥⇧⌘`）逐字符拆分为独立立体键帽（如 `[⌘] [K]  [⇧] [⌘] [W]`）。
4. **`guardrails.sh` 18 项静态零容忍封禁 + 禁止孤立摆拍壳**：在 `rscode-workbench/src/` 全面封禁 `ui.context_menu(`、`ui.menu_bar(`、`ui.tabs(`、`ui.select(`、`ui.checkbox(`、`ui.text_input(`、`.text_input(`、`ui.button(`、`ui.breadcrumb(`、`ui.kbd(`、`ui.tooltip(`、`ui.tooltip_with(`、`ui.scroll(`、`ui.badge(`、`ui.resizable(`、`ui.menu_item(`、`ui.menu_separator(`、`.shadow_lg(`、`.shadow_md(`（仅白名单放行 `vsc_ui/text_input.rs` 的 `.unframed()` 光标内核与 `vsc_ui/scroll_area.rs` 的 `Scrollbar::Hidden` 视口内核）；同时静态禁止 `tests/` 中出现脱离 `WorkbenchApp` 的 `IsolatedWidgetApp` 摆拍测试。

### 决策 B（`DRS-341`）：整机双端同脚本交互对拍引擎（`specs/ui-pairs/*.steps.json` + `42` 个交互帧 × `3` 模式 = `126` 黄金对拍帧）

1. **统一声明式交互动作剧本**：定义跨端步骤协议（`move_to`、`hover_dwell_ms`、`mouse_down`、`mouse_up`、`click`、`double_click`、`right_click`、`type_text`、`key_press`、`scroll_wheel`、`assert_and_capture`），同一份 JSON 剧本既由 `scripts/capture-vscode-ui-pairs.mjs`（Playwright Electron `--force-color-profile=srgb`）在真机 VS Code `1.151.1` 上录制黄金帧，也由 `cpui-test` 在**完整 `WorkbenchApp`** 上原样回放截屏。
2. **七大交互套件共 42 个必测状态帧（× 3 主题模式 = 126 帧）**：
   - `01_shell_hover_active_tooltips`（6 帧）：顶栏按钮悬停 `1px` Tooltip、按钮 `MouseDown` 按下态、Command Center 悬停与点击、Activity Bar 圆角竖卡描边 + 图标悬停 Tooltip、Status Bar 悬停与点击选择器；
   - `02_modern_connected_tabs_breadcrumbs`（6 帧）：Modern UI 活动标签底部开口与凹肩连通 + `#191A1B` 外部非活动轨、非活动标签悬停浮现 `×`、标签右键菜单、面包屑分段悬停与点击符号下拉树；
   - `03_ten_zone_context_menus_and_submenus`（10 帧）：在 **顶栏空白处、Command Center、Activity Bar、Explorer 文件行（锁定 `focusBorder`）、Explorer 空白区、编辑器标签、代码画布、SCM 变更行、Panel 标题栏、Terminal/Status Bar** 共 10 大区域逐一真实 `right_click`、菜单项悬停、贯穿分割线、二级子菜单 `250ms` 展开与斜向移入安全走廊、以及 `Escape` 关闭后静止指针恢复底层悬停；
   - `04_quick_input_highlights_gear_keycaps`（6 帧）：输入 `>View:` 命中字符亮蓝/纯白粗体高亮、聚焦/悬停行尾 `⚙` 键位按钮、macOS 单键拆分键帽、鼠标悬停非选中行、`Customize Layout` 直角滚动滑块 + 顶部 `3px` 阴影；
   - `05_explorer_focus_blur_toolbar_scroll`（6 帧）：悬停目录面板头浮现 4 个操作按钮、点击行出现 `1px` `focusBorder`、点击编辑器后侧边栏选中行退化为 `inactiveSelectionBackground` 灰底并褪去 `focusBorder`、树内滚动直角滑块与 `500ms` 淡出；
   - `06_find_search_settings_forms`（4 帧）：`Cmd+F` 查找框内嵌 `Aa/ab/.*` 悬停/激活态、Search 侧栏单层 `1px` `focusBorder`、Settings Editor `VscBadge` + `VscCheckbox` + `VscSelect` 展开态；
   - `07_panel_terminal_sash_notifications`（4 帧）：Panel 胶囊标签切换、多终端实例列表悬停与右键、Sash `300ms` 全长高亮线拖拽、真实 `WorkbenchApp` 右下角 `420px` Toast 悬停与按钮点击。

### 决策 C（`DRS-342` & `DRS-343`）：结构性壳层/连通标签/菜单走廊重铸与列表焦点状态机全量对齐

- **`DRS-342`（壳层、连通标签、顶栏右键与菜单走廊）**：重绘 Modern UI 外部 `#191A1B` 标签轨 + 底部开口凹肩连通活动标签；补齐 Activity Bar Modern `1px` 圆角竖卡边框；挂载顶栏 `MenuId.TitleBarContext` 右键菜单与工具栏 `MouseDown` 按下态；将 `VscFloatingMenu` 分割线改为左右 `0px` 贴边贯穿（full-bleed）、外框 `8px` 圆角，并加入二级子菜单 `250ms` 悬停展开与三角形斜向指针安全走廊。
- **`DRS-343`（QuickInput 高亮/齿轮与列表 Focus/Blur/悬停工具栏）**：`QuickInput` 渲染模糊匹配字符级粗体高亮切片、聚焦/悬停行尾 `codicon-settings-gear` 动作钮；Explorer / SCM / 列表统一补齐焦点态 `1px` `focusBorder` 圆角外框（左键/右键立即同步聚焦并在右键菜单打开期间保持）、面板失焦时退化为 `list.inactiveSelectionBackground`，以及 Explorer 工作区头悬停 4 图标工具栏。

### 决策 D（`DRS-344`）：废除 `glyph_interior_mask` 涂抹遮罩，将 126 帧无掩码像素预算 + 字形质心投影门禁直接焊入 `cargo test`

1. **彻底删除 `glyph_interior_mask` 涂抹放水代码**：
   - **非字形区无掩码逐像素硬比对**：除仅包裹字形笔画边缘 `1px` 抗锯齿环外，所有背景色块、`1px` 边框、`4px–8px` 圆角与凹肩拐角、贴边分割线、`focusBorder` 焦点环、直角滚动条、悬停底块均做**无掩码逐像素比对**（单通道容差 `<= 3/255`，结构差异像素占比严格 `< 0.5%`）；
   - **文字与图标质心/色彩峰值投影门禁**：对每个文本块、搜索高亮片段、Codicon/Seti 图标与独立键帽计算水平/垂直墨迹投影包围盒质心（位置偏差 `<= 1.5px`）与前景色峰值（色差 `<= 8/255`），漏画图标、未高亮匹配词或键帽粘连立即失败。
2. **直接阻断 `cargo test --workspace`（`mise run gate`）**：在 `tests/vsc_ui_pair_parity_gate.rs` 内直接跑完 `3 × 42 = 126` 帧完整 `WorkbenchApp` 回放与双边像素断言（不再允许仅导出图片而不做断言），并在 `target/visual-audit/` 输出 126 张三联红框差分报告。
   - **实施补充（两层诚实无掩码门禁，`v0.3.1`）**：因跨引擎字体度量差异（Electron `SF Pro`/`Menlo` vs 纯 CPU `cpui-render`）及上游动态菜单/命令目录与临时路径文本差异，**Tier 1（阻断式）**在 `cargo test` 中对全部 `126/126` 帧执行 `100%` 无掩码 `dual_audit` 逐像素回归门禁（对比受 SHA-256 校验的 `specs/ui-pairs/rscode-baseline/`，阈值严格维持 `<0.5%`、`<=3/255`、`<=1.5px`、`<=8/255`，禁止自动刷新基线）并叠加针对 `specs/vscode-1.151.1-ui-pairs.json` 的色板/几何/状态机断言（Tooltip/按下态/Command Center 中线/Activity Bar 图标与徽标/连通标签/macOS 单键拆分键帽/Explorer 焦点与失焦退色/Find 展开/Toast 正文与主蓝按钮）；**Tier 2（可观测报告）**由 `cargo xtask visual-audit` 同步硬校验 Tier 1 `126/126` 并生成全部 126 张 VS Code `1.151.1` 真机三联红框差分热力图与未修饰跨引擎原始统计。

## 三、`M20 [V3.1]` 任务矩阵与前后置依赖链（`DRS-340`–`DRS-344`）

| 里程碑 | Linear Issue | 核心交付模块 | 前置依赖（`blockedBy`） |
| :--- | :--- | :--- | :--- |
| **`M20 [V3.1]`** | **`DRS-340`** 补齐 `VscScrollArea` / 暖态 `VscHoverTooltip` / `VscBadge` / 单键拆分键帽，并在 `guardrails.sh` 静态封禁全部 18 类 `cpui` 视觉接口 | `vsc_ui/{scroll_area,tooltip,badge,kbd,controls}`、`tooltip.rs`、`guardrails.sh` | `DRS-339`（**可直接启动**） |
| **`M20 [V3.1]`** | **`DRS-341`** 构建声明式双端交互剧本与 Playwright 录制器，采集 7 大交互套件 × 42 帧 × 3 模式（126 帧）真机点击/右键/悬浮黄金图集 | `scripts/capture-vscode-ui-pairs.mjs`、`specs/ui-pairs/` | `DRS-339`（**可与 `DRS-340` 并行**） |
| **`M20 [V3.1]`** | **`DRS-342`** 重铸 Modern UI 凹肩连通标签栏、Activity Bar 圆角竖卡、顶栏右键菜单、按钮按下态与浮层菜单贯穿分割线/子菜单斜向走廊 | `layout/mod.rs`、`group_view/`、`vsc_ui/{tabs,floating_menu}`、`chrome.rs` | `DRS-340`, `DRS-341` |
| **`M20 [V3.1]`** | **`DRS-343`** 实现 `QuickInput` 匹配字符高亮 + 行尾 `⚙` 齿轮，以及 Explorer/全局列表 `1px` `focusBorder`、失焦退色与目录头悬停 4 按钮 | `quick_input/render.rs`、`explorer/`、`scm_view/`、`keybindings_editor/` | `DRS-340`, `DRS-341`（**可与 `DRS-342` 并行**） |
| **`M20 [V3.1]`** | **`DRS-344`** 删除 `glyph_interior_mask` 涂抹遮罩与 `IsolatedWidgetApp`，将 126 帧无掩码像素预算 + 字形质心投影门禁焊入 `cargo test` 并全绿收官 | `xtask/src/visual_audit/`、`tests/vsc_ui_pair_parity_gate.rs` | `DRS-340`, `DRS-341`, `DRS-342`, `DRS-343` |

## 四、合规与性能红线不变量

1. **坚守 `cpui = "=0.4.3"` 100% 纯 CPU 与洁净室红线**：零 GPU / 零系统 WebView、`Winc <= v0.1.970`、`open-vsx.org` 唯一在线商店及 `#![forbid(unsafe_code)]` 隔离边界不变。
2. **稳态零分配与零空转**：`VscScrollArea` 淡出计时器与 `VscHoverTooltip` 暖态计时器仅在滚动或悬停过渡窗口内按需 `request_repaint_after`，静止帧严格保持 **`0` 堆分配**（`m3_steady_zero_alloc`）与 `output.repaint == false`。
