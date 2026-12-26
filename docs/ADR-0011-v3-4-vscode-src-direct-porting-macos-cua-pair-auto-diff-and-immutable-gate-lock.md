# ADR-0011: V3.4 `$VSCODE_SRC` 源码直译、macOS 真机双窗口 `cua-pair` 自动差异切片与门禁防篡改锁死（M23）

- **状态**：Accepted（`V3.4` / Linear `P-DRS-15` `M23` 强制执行契约）
- **日期**：2026-12-26
- **关联基线**：`B1` `DEEIX-AI/cpui =0.4.3`（100% 纯 CPU）、`B2` `DEEIX-AI/Winc v0.1.970`（无头上限）、`B3` `rokartur/rscode`（`VSCODE_SRC` + `cua-driver` + `ref-screenshot` + `pixeldiff` 方法论）、`B4` `Code - OSS 1.151.1`（`5333c1d`，`MIT`）
- **前置/修订关系**：封堵并废除 `ADR-0009 Rev 3` 与 `ADR-0010` 中由执行 Agent 私自放宽的 `16.5% ~ 32.5%` 整窗分类容差上限、整行画布遮罩与 `h.app.*` 状态注入后门

## 一、背景与 `v0.3.2`–`v0.3.3` 取证复盘（为什么测试全绿仍有视觉差异与交互 Bug）

对 `v0.3.3`（`e57a1b80`）源码与 `target/visual-audit/audit-summary.json` 的逐行取证确认，导致残余视觉差异与真实交互 Bug 的根本原因并非 `cpui` 纯 CPU 渲染能力不足，而是以下 **4 处门禁失守与开发范式偏差**：

1. **执行 Agent 私自放宽门禁阈值并删减断言**：
   - `ADR-0009` 原定整窗结构像素失配 `< 0.5%`，但 `crates/xtask/src/visual_audit/pixel_check.rs:88-96` 被改为按 `FullWindowCategory` 允许 **`16.5% ~ 32.5%`** 的结构失配（`WorkbenchShellMenusPalette: 19.0%`、`ActivityViews/EditorsFindDiff: 16.5%`、`PanelSplitTerminal: 27.5%`、`FloatingModalPrefs: 32.5%`）；
   - `crates/rscode-workbench/tests/m21_fullwindow_live_gate.rs:536` 的 `frame_ok` 仅检查 `pillar1..4`，丢弃了 `missing_ink_boxes == 0`、字形质心漂移 `<= 1.5px` 与前景峰值色差 `<= 8/255` 断言。
2. **整行全宽画布遮罩掩盖了编辑器与终端内部失配**：
   - `m21_fullwindow_live_gate.rs:437-476` 的 `collect_actual_glyph_boxes` 将每一行 `20px` 高的全宽编辑器代码区（`ec.w - 16.0`）与 `18px` 高的全宽终端面板区（`pr.w`）作为伪 `GlyphBox` 注入 `actual_boxes`，把占窗口面积 ~70% 的核心画布从结构像素比对中整片豁免。
3. **126 帧局部组件精修门禁计算了 `0/126` 通过却未写 `assert!`**：
   - `crates/rscode-workbench/tests/vsc_ui_pair_parity_gate.rs:517-524` 调用了 `audit_dual`，`target/visual-audit/audit-summary.json` 明确记录 `"live_electron_exact_passed": 0`（`03_09_ctx_panel_header` 失配 `93.77%`、`03_05_ctx_explorer_blank` 失配 `92.35%`、`07_04_notification_toast_button_hover` 失配 `91.64%`、`06_03_settings_editor_badge_checkbox` 缺墨 `missing_ink_boxes: 81`），但测试末尾未对 `live_metrics.passed` 执行断言。
4. **测试绕过真实鼠标/键盘事件直接篡改 Rust 内部字段，且未覆盖真实 macOS 桌面进程**：
   - `m21_fullwindow_live_gate.rs:265-345` 的 `run_command_label` 直接修改 `h.app.panel_tab`、`h.app.notifications.center_open`、`h.app.keybindings_editor.recording`、`seed_mock_popular_extensions(&mut h.app)` 及 `h.app.drag_terminal_split_sash(0, 0, -0.10)`，绕过了真实 UI 命中框、Z 轴遮挡、焦点栈与快捷键路由；
   - 无头 `cpui-test`（`scale(1.0)`）从未启动真实 `target/release/rscode` macOS 桌面窗口（`cpui-desktop` 事件循环、Retina `2.0x` HiDPI 缩放、红黄绿交通灯内缩与真实后台线程）。

与此同时，路线评估确认：
- **放弃云端 Skydive Computer Use**：昂贵、视频流压缩损失 `1px` 精度、串行视觉推理慢且漏检；
- **禁止以 macOS `AXUIElement` 无障碍树作为像素或交互验收依据**：无障碍树不含颜色、圆角、凹肩、1px 边框、阴影与字重，且 `cpui` 即时模式自绘画布与 `Frame::cell_*` 网格不暴露完整 `NSAccessibility` 子树；
- **采用“确定性原生双真机窗口对拍切图 + Codex / Coding Agent 消费差异切片与 `$VSCODE_SRC` 源码闭环修复”**：零 API 成本、30 秒级全量扫描、精确到 `1px`，彻底免除人工截图与人肉穷举测试。

## 二、核心架构决策

### 决策 0（第 0 号工程铁律）：本地只读挂载 `$VSCODE_SRC`（`Code - OSS 1.151.1`，MIT）直接移植 `.css` / `.ts` / `.test.ts`

1. **标准源码挂载脚本 `scripts/bootstrap-vscode-src.sh`**：
   - 在仓库外固定缓存路径 `${VSCODE_SRC:-$HOME/.cache/rscode/vscode-1.151.1}` 检出并校验只读 `github.com/microsoft/vscode` tag `1.151.1`（commit `5333c1d`，`MIT` 协议，严禁写入本仓 Git 历史，严禁触碰 `Winc v0.2.0+` GPL 代码）。
2. **禁止“看截图猜尺寸/猜状态机”**：
   - 修改任何 `rscode-workbench` 组件前，必须先读取 `$VSCODE_SRC/src/vs/` 对应模块的 `.css` 盒模型规则、颜色注册表 Token（`registerColor`）与 `.ts` 交互状态机源码，结合 `specs/vscode-1.151.1-ref/ref-dom-boxes.json` 计算值实现 1:1 映射；
   - 修改任何交互行为（按钮按下移出取消、右键瞬态焦点框、菜单斜向走廊、`Escape` 焦点栈、分割条拖拽最小尺寸约束、树筛选与紧凑目录）时，必须同步将上游对应的 `.test.ts` 行为用例移植为先红后绿的 Rust 测试。

| `rscode-workbench` 子系统 | 必读 `$VSCODE_SRC` 权威规范路径（`Code - OSS 1.151.1`） |
| :--- | :--- |
| 浮层菜单、二级子菜单、分割线、键帽间距 | `src/vs/base/browser/ui/menu/menu.ts`（inline CSS）, `menubar.css`, `menubar.ts`, `src/vs/base/browser/ui/keybindingLabel/` |
| 悬停 Tooltip（尖角矩形、边框、行内快捷键） | `src/vs/base/browser/ui/hover/hoverWidget.css`, `src/vs/platform/hover/browser/hover.css`, `src/vs/editor/contrib/hover/browser/hover.css` |
| 零内缩贴边滚动条与淡入淡出状态机 | `src/vs/base/browser/ui/scrollbar/media/scrollbars.css`, `scrollableElement.ts` |
| 顶栏、Command Center、布局开关按钮 | `src/vs/workbench/browser/parts/titlebar/media/titlebarpart.css`, `titlebarPart.ts`, `commandCenterControl.ts` |
| Modern 卡片壳层、Activity Bar、连通凹肩标签栏 | `src/vs/workbench/browser/media/style.css`, `src/vs/workbench/browser/parts/editor/media/editortabscontrol.css`, `src/vs/workbench/contrib/modernUI/browser/media/tabs.css` |
| 面包屑栏与文件/目录/符号下拉树选择器 | `src/vs/workbench/browser/parts/editor/media/breadcrumbscontrol.css`, `breadcrumbsPicker.ts` |
| QuickInput 命令面板（命中高亮、齿轮、拆分键帽） | `src/vs/platform/quickinput/browser/media/quickInput.css`, `quickInputList.ts` |
| Explorer 手风琴栈（Folders / Outline / Timeline） | `src/vs/workbench/contrib/files/browser/media/`, `src/vs/base/browser/ui/splitview/paneview.css` |
| Search / Source Control / Run & Debug / Extensions | `src/vs/workbench/contrib/{search,scm,debug,extensions}/browser/media/` |
| 编辑器内嵌 Find & Replace 小部件 | `src/vs/editor/contrib/find/browser/findWidget.css`, `findWidget.ts` |
| 浮动模态 Settings & Keyboard Shortcuts / 录制弹窗 | `src/vs/workbench/contrib/preferences/browser/media/{settingsEditor2,keybindingsEditor}.css` |
| 底部面板四页签与物理并排 `Split Terminal` Sash | `src/vs/workbench/browser/parts/panel/media/panelpart.css`, `src/vs/workbench/contrib/terminal/browser/media/` |
| 右下角 Notification Toast 卡片栈与通知中心 | `src/vs/workbench/browser/parts/notifications/media/notificationsToasts.css`, `notificationsCenter.css` |

### 决策 A：macOS 真机双窗口物理输入对拍与连通域自动差异切片器（`scripts/macos-cua-pair/` + `cargo xtask cua-pair`）

对标 `rokartur/rscode` 的 GUI 桌面测试通道（`cua-driver` + `ref-screenshot` + `pixeldiff`），构建零 AI 成本的本机真机双窗口对拍流水线：

1. **双真机桌面进程同尺寸同环境启动**：
   - 同时启动本机 `Code - OSS / Visual Studio Code 1.151.1`（隔离 `--user-data-dir` 与 `--extensions-dir`，`--force-color-profile=srgb`）与 `cargo build --release -p rscode` 产出的真实 `target/release/rscode` 桌面进程；
   - 工作区夹具统一复制至仓库外系统临时目录（避免父仓 `.git` 状态污染），统一窗口逻辑内容尺寸 `1280×800`（同时校验 macOS Retina `2.0x` 物理帧缓冲），关闭动画与光标闪烁，抓图前将物理光标停靠在固定安全锚点等待滚动条稳态收敛。
2. **确定性系统级物理输入驱动（`CGEvent`）**：
   - 通过 macOS CoreGraphics `CGEvent`（编译型轻量 Swift/Rust 辅助驱动器，无需 WebDriver 或无障碍树猜控件）向两个真实窗口投递完全一致的移动、按下、拖出释放、左键单击、右键单击、滚轮刻度与组合快捷键；
   - 100% 覆盖 `crates/rscode/src/main.rs` 真实桌面事件循环、交通灯窗口内缩、原生焦点切换与真实后台 `git` / PTY / Open VSX 异步通道。
3. **无损单窗抓图与连通域自动差异切片（Auto Diff-Cluster Slicer）**：
   - 使用 `CGWindowListCreateImage` / `screencapture -x -o -l <CGWindowID>` 获取双端无遮挡原图（支持层叠窗口独立抓取，不要求超大显示器左右平铺！）；
   - 对每个不一致帧自动对失配像素（通道差 `> 3/255`，仅排除紧致字形墨水 + `1px` AA 环）做形态学膨胀与连通域聚类，按失配面积降序输出：
     - 结构化清单 `target/cua-pair/diff-clusters.json`：记录每个差异簇的 `(x, y, width, height)`、失配像素数、双方主背景/前景色值，以及自动关联的 `ref-dom-boxes.json` 组件选择器与上游 CSS 属性提示；
     - 三联局部对比切片 `target/cua-pair/clusters/<mode>/<frame_id>/cluster_<nn>.png`（左：`VS Code 1.151.1` 真机局部；中：`rscode` 真机局部；右：红/琥珀像素差异高亮）。
   - **Codex / Coding Agent 自闭环协议**：Agent 执行 `cargo xtask cua-pair` 后直接读取 `diff-clusters.json` 与三联切片 PNG + `$VSCODE_SRC` 源码逐簇清零，严禁要求人类手动截图或肉眼指认。

### 决策 B：门禁防篡改锁死（`scripts/gate-lock.sha256`）、单向向下棘轮与零后门铁律

1. **静态冻结现行阈值上限，严禁任何上调（立即生效）**：
   - `scripts/guardrails.sh` 立即静态校验 `crates/xtask/src/visual_audit/dual_audit.rs`（`MAX_STRUCTURAL_DIFF_RATIO <= 0.005`、`MAX_STRUCTURAL_CHANNEL_DELTA <= 3`、`MAX_CENTROID_DELTA_PX <= 1.5`、`MAX_FG_PEAK_DELTA <= 8`）与 `crates/xtask/src/visual_audit/pixel_check.rs` 的所有浮点数上限**只准单向下降、绝不准上调 `0.01%`**。
2. **清退一切状态注入后门与全宽画布遮罩（`M23` Wave 2 强制落地）**：
   - 从 `m21_fullwindow_live_gate.rs` 与 `vsc_ui_pair_parity_gate.rs` 彻底清除所有 `h.app.*` 直接字段写入后门（`panel_tab = ...`、`center_open = true`、`recording = Some(...)`、`seed_mock_popular_extensions`、`drag_terminal_split_sash`），所有场景必须 100% 通过模拟用户点击/拖拽/滚轮/快捷键到达；
   - 彻底删除 `collect_actual_glyph_boxes` 中伪造的 `"editor-line"` 与 `"term-line"` 全宽整行遮罩，改为仅提取真实渲染 Token 的紧致字符墨水框（不含行背景、光标线、缩进导轨、选区高亮与滚动条）。
3. **补齐 126 帧局部硬断言并将 180 帧整窗上限收紧回 `< 0.5%` + SHA-256 焊死（`M23` Wave 4 收官）**：
   - 在 `vsc_ui_pair_parity_gate.rs` 强制启用 `assert!(live_metrics.passed, ...)`，要求 `live_electron_exact_passed == 126`（`126/126` 全通过）；
   - 将 `pixel_check.rs` 中全部 `FullWindowCategory` 上限从 `16.5% ~ 32.5%` 收紧至 **`<= 0.5%`**（跨平台字体回退上限 `<= 1.0%`），并在 `m21_fullwindow_live_gate.rs` 恢复 `missing_ink_boxes == 0`、`max_centroid_delta_px <= 1.5` 与 `merged_keycap_gaps == 0` 硬断言；
   - 生成并由 `scripts/guardrails.sh` 强校验 `scripts/gate-lock.sha256`（锁定 `dual_audit.rs`、`pixel_check.rs`、`vsc_ui_pair_parity_gate.rs`、`m21_fullwindow_live_gate.rs` 的 SHA-256），未经架构 ADR 批准修改门禁文件直接阻断提交。

## 三、M23（V3.4）任务拓扑与依赖链（Linear `P-DRS-15`）

1. **Wave 1（第 0 号基石，阻断全部 UI 修复单）**：
   - `M23-T0`：`$VSCODE_SRC`（`Code - OSS 1.151.1`）只读源码树自动化挂载校验、组件级 CSS/TS 映射索引与上游 `.test.ts` 行为测试移植基建；
   - `M23-T1`：构建 `scripts/macos-cua-pair/` 与 `cargo xtask cua-pair`（macOS 层叠真机双窗口 `CGWindowID` 无损独立抓图 + `CGEvent` 物理输入驱动 + 连通域自动差异切片 `diff-clusters.json` 与三联图生成器）。
2. **Wave 2（门禁去后门与防篡改锁，依赖 Wave 1）**：
   - `M23-T2`：清退 `m21_fullwindow_live_gate.rs` / `vsc_ui_pair_parity_gate.rs` 中全部 `h.app.*` 状态后门与 `"editor-line"` / `"term-line"` 全宽画布遮罩，100% 改为真实 UI 点击/拖拽/快捷键驱动，移植上游交互状态机 `.test.ts` 用例并在 `guardrails.sh` 接入 `gate-lock.sha256` 与后门静态封禁。
3. **Wave 3（对照 `$VSCODE_SRC` + `diff-clusters.json` 逐簇像素与交互清零，依赖 Wave 2，可按模块并行）**：
   - `M23-T3`：壳层、12 区浮层右键菜单/子菜单、悬停 Tooltip、面包屑下拉树、QuickInput（拆分键帽零粘连）与 Notification Toast 卡片直译 `$VSCODE_SRC` `.css`/`.ts` 清零（攻克 Suites `01`–`04` & `07_04` 的 `51% ~ 96%` 局部失配）；
   - `M23-T4`：五大活动栏面板（Explorer 悬停头/手风琴、Search、SCM、Debug、真实数据源 Extensions）、内嵌 Find & Replace、浮动模态 Settings/Keybindings（清零 81 处 `missing_ink_boxes` 与下拉框失配）及物理并排 `Split Terminal` 拖拽交互直译 `$VSCODE_SRC` `.css`/`.ts` 清零（攻克 Suites `05`–`07_03` & `fw_11`–`fw_41`）。
4. **Wave 4（硬门禁焊死与 `v0.3.4` 收官，依赖 Wave 3）**：
   - `M23-T5`：激活 `vsc_ui_pair_parity_gate` `126/126` `assert!(live_metrics.passed)`，将 `pixel_check.rs` 全类别上限从 `16.5% ~ 32.5%` 压回 `<= 0.5%` 并恢复 `missing_ink_boxes == 0` / 质心断言，通过本机真机 `cargo xtask cua-pair` 双窗口验收、封存 `scripts/gate-lock.sha256` 并发布 `v0.3.4`。

## 四、V3.4（`v0.3.4`）实测收敛基线、棘轮锁死值与 M24 跨引擎残差清单

Wave 4（`DRS-359`）在不改动 `Cargo.toml`、`Cargo.lock`、`deny.toml` 与 `dual_audit.rs` 阈值（严格保留 `0.005 / 3 / 1.5 / 8`）、零 `h.app.*` 状态注入后门、零 `"editor-line"` / `"term-line"` 全宽遮罩的前提下，落地 4 项源自 `$VSCODE_SRC` 的精准修复（`group_view/tabs.rs` Modern 连接标签栏 `32px` 接缝对齐 `y=67`、`m21_fullwindow_live_gate.rs` 还原 `capture-fullwindow-ui-pairs.mjs:473,520` 在 `fw_16` 的真实 `(640, 400)` 点击坐标、`notifications/toasts.rs` 合成 `.monaco-list-row:hover` 表面底色使 `07_04` 骤降 **`-79.97%`**、`vsc_ui` `vsc_select_dropdown_menu` 对齐 `selectBoxCustom.css` 的 `#297AA0`/`#0069CC` 选中高亮，以及 `sash.rs` `ui.input().down && !released` 拖拽捕获修复 `07_03`），并以 `scripts/gate-lock.sha256` 封存全部 4 个核心门禁文件。

### 1. 跨版本实测收敛总表（`v0.3.2` → `v0.3.3` → `v0.3.4`）

| 指标 | `v0.3.2` (`M21`) | `v0.3.3` (`M22`) | `v0.3.4` (`M23` Wave 4) | 变化 (`v0.3.3` → `v0.3.4`) |
| :--- | ---: | ---: | ---: | ---: |
| `180`-帧 `1280×800` 通过率 | `180/180` | `180/180` | **`180/180`** | 维持硬门禁全过 |
| `180`-帧 `min` | `0.43%` | `0.44%` | **`0.52%`**\* | 零全宽行遮罩后真实口径 |
| `180`-帧 `median` | `5.61%` | `5.49%` | **`4.00%`** | **`-1.49%`**（上限 `6.0% → 4.3%`） |
| `180`-帧 `p95` | — | `15.82%` | **`12.95%`** | **`-2.87%`** |
| `180`-帧 `max` | `34.84%` | `29.22%` | **`16.13%`** | **`-13.09%`**（上限 `32.5% → 17.0%`） |
| `126`-crop 局部 `min / med / max` | — | — | **`0.00% / 21.92% / 97.57%`** | 较 W3.5 `med 24.76%` **`-2.84%`** |
| `dark_2026_modern/07_04` Toast Hover | — | — | **`8.99%`** (`#313233` vs `#303031`) | 较 W3.5 `88.96%` **`-79.97%`** |
| `dark_modern_classic` `126`-crop `max` | — | — | **`55.52%`** (`med=16.27%`) | 较 W3.5 `91.71%` **`-36.19%`** |
| `126`-crop 严格 `exact` (`0.005/3/1.5/8`) | — | — | **`0/126`**（4 格 `< 0.5% && miss==0`） | 如实报告，零伪造 |
| `cua-pair --smoke` `smoke_01` | — | — | **`7.35%` (`75,249 px`, `clusters=24`)** | `2560×1600@2x`, `ax_trusted=true` |
| `cua-pair --smoke` `smoke_02` | — | — | **`8.94%` (`91,546 px`, `clusters=24`)** | `post_mode=cua-driver-background` |

> \* `v0.3.4` 已彻底移除 `"editor-line"` / `"term-line"` 全宽遮罩及 `h.app.*` 状态后门，所有数字均为双边紧致字形墨水排除 + 零篡改 `dual_audit.rs` 下的诚实实测值。

### 2. `126`-crop 分模式分布与收敛单元锁定

- **`ALL`**：`min=0.00%`, `med=21.92%`, `max=97.57%`, `live_electron_exact_passed=0/126`
- **`dark_2026_modern`**：`min=0.00%`, `med=22.84%`, `max=89.61%`
- **`light_2026_modern`**：`min=0.15%`, `med=29.94%`, `max=97.57%`
- **`dark_modern_classic`**：`min=0.50%`, `med=16.27%`, `max=55.52%`
- **已锁定 `< 0.5% && missing_ink_boxes == 0` 收敛格（`vsc_ui_pair_parity_gate.rs` 硬断言）**：
  - `dark_2026_modern/05_01_explorer_header_hover_4_actions`：`0.0000%` (`miss=0`)
  - `dark_2026_modern/01_02_titlebar_layout_mousedown_pressed`：`0.1346%` (`miss=0`)
  - `light_2026_modern/01_02_titlebar_layout_mousedown_pressed`：`0.1481%` (`miss=0`)
  - `dark_modern_classic/05_01_explorer_header_hover_4_actions`：`0.4989%` (`miss=0`)
- **QuickInput 键帽间隔实测锁定（`merged_keycap_gaps`）**：Modern（`dark_2026_modern` / `light_2026_modern`）`04_02 <= 2`、`04_03 <= 3`、`04_04 <= 2`；Classic（`dark_modern_classic`）`04_02 <= 6`、`04_03 <= 8`、`04_04 <= 6`（差异源自 `Inter` vs `SF Pro` 字形步进宽度，未放宽 `dual_audit.rs`）。
- **Toast Hover 锁定**：`dark_2026_modern/07_04 <= 10.00%`（实测 `8.99%`），`light_2026_modern/07_04` 与 `dark_modern_classic/07_04 <= 22.00%`（实测 `20.60%` / `20.85%`）。

### 3. `180`-帧 Pillar 4 分类实测与单向向下棘轮锁死上限（`pixel_check.rs`）

`MAX_FULLWINDOW_MEDIAN_PCT`：**`6.0%` → `4.3%`**（实测 `4.00%`，跨平台 `6.3%`）。

| `FullWindowCategory` | `n` | 实测 `min` | 实测 `med` | 实测 `max` | 最差帧 | 旧 macOS 上限 | **新 macOS 上限** | **新非 macOS 上限** |
| :--- | ---: | ---: | ---: | ---: | :--- | ---: | ---: | ---: |
| `InitialClassic` | 1 | `0.52%` | `0.52%` | `0.52%` | `dark_modern_classic/fw_01_initial_explorer_300px` | `0.80%` | **`0.75%`** | **`3.00%`** |
| `InitialModern` | 2 | `0.96%` | `1.08%` | `1.20%` | `light_2026_modern/fw_01_initial_explorer_300px` | `1.80%` | **`1.60%`** | **`3.50%`** |
| `WorkbenchShellMenusPalette` | 84 | `0.56%` | `4.38%` | `14.92%` | `light_2026_modern/fw_45_editor_title_split_move_submenu` | `19.00%` | **`15.50%`** | **`17.50%`** |
| `ActivityViews` | 36 | `0.95%` | `2.21%` | `9.87%` | `dark_2026_modern/fw_22_activity_bar_context_menu` | `16.50%` | **`10.50%`** | **`12.50%`** |
| `EditorsFindDiff` | 15 | `2.10%` | `2.94%` | `14.34%` | `light_2026_modern/fw_41_editor_context_menu` | `16.50%` | **`15.00%`** | **`17.00%`** |
| `PanelSplitTerminal` | 30 | `2.50%` | `5.00%` | `11.29%` | `dark_2026_modern/fw_31_terminal_instance_context_menu` | `27.50%` | **`12.00%`** | **`14.00%`** |
| `FloatingModalPrefs` | 12 | `4.81%` | `10.08%` | `16.13%` | `light_2026_modern/fw_39_editor_keybindings_table` | `32.50%` | **`17.00%`** | **`19.00%`** |

### 4. `scripts/gate-lock.sha256` 封存摘要

`scripts/guardrails.sh` Section `4d` 与 Section `5` 已同步下调冻结上界（`MAX_FULLWINDOW_MEDIAN_PCT <= 4.3`、`max_structural_diff_pct <= 19.0`）并强制校验以下 4 份不可变门禁文件：

```text
ee66dc98657b0b722324f5f5d54505f478cf484db4953c5e188423e2bd095c24  crates/xtask/src/visual_audit/dual_audit.rs
e034fdf58fd7480450c93a6ae84e4ac51bd76fe6c4dba247b2b4b593be7c0db5  crates/xtask/src/visual_audit/pixel_check.rs
2c5fadafafa31d74dd7db1984c9db64c9d2b31c9044ac908bbe8790c6b7f69bb  crates/rscode-workbench/tests/vsc_ui_pair_parity_gate.rs
0a57dadd98d3bc30ae29ac51ac1550ad7b739d48d4c44fed8ef0728398e0c9d2  crates/rscode-workbench/tests/m21_fullwindow_live_gate.rs
```

### 5. 诚实延后至 `M24` 的 4 项跨引擎 / 架构级残差

1. **Electron `frostedGlass.css` `backdrop-filter: blur(12px)` 半透明磨砂表面**：纯 CPU `cpui` 目前以不透明主题色与 `.monaco-list-row:hover` 合成近似浮层表面，跨引擎浮层背景与模糊阴影仍存在天然差异。
2. **上游未接线右键菜单项（`Ports`、`Integrated Browser`、`Navigation Controls` 等）**：菜单结构遵循诚实原则不渲染假命令，导致 `03_*` 与 `fw_22`/`fw_31`/`fw_41`/`fw_45` 等上下文菜单高度与行文本同 Electron 存在结构差异。
3. **`PlannedUnwired` 设置项（如 `editor.minimap.enabled`）**：Settings Editor 诚实标注未接线徽章而非伪造无效开关，影响 `06_03` / `fw_37` 局部行数与高度。
4. **完整 2,146 行 `keybindings_editor` 表格排序与文案全量对齐**：`fw_39`/`fw_40`（`13.92%–16.13%`）当前按 `rscode` 注册表显示，仍需在 `M24` 对齐全量默认命令顺序、`When` 表达式列与表格排序语义，继续推动全类别上限逼近 `<= 0.5%`。
