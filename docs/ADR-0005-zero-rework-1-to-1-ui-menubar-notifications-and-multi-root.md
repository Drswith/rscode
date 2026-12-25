# ADR-0005：V2.6–V2.8 零返工 1:1 视觉度量门禁、`vsc_ui` 原子组件库、跨平台菜单栏/通知中心与多根目录工作区架构

- **状态**：已采纳（Accepted）
- **日期**：2026-12-24
- **关联项目与里程碑**：Linear `P-DRS-15`（`rscode`）— `M15 [V2.6]` 至 `M17 [V2.8]`（`DRS-323`–`DRS-330`，共 3 个里程碑、8 个原子 Issue）
- **决策者**：Drswith

## 一、背景与 M14 后桌面实测 12 项体验差距根因审计

在 `M0`–`M14`（`DRS-290`–`DRS-322`）全部合入 `main` 后，对照纯净隔离态 **`B4` `Code - OSS 1.151.1`（2026-12，`MIT`）** 进行桌面真机核验，识别出“UI 整体相似度停留在 80%–90%、局部残留 `cpui` 原生样式、以及若干系统级交互尚未闭环”共 **12 项具体问题**：

1. **为什么会出现“85% 近似 → 人工挑错 → 反复返工”的系统性病因**：
   - `rscode` 从未在每帧调用 `ui.set_theme(...)` 同步 `cpui::Theme`，且在业务面板直接调用了 `cpui v0.4.3` 内部硬编码了非 VS Code 视觉基因的复合组件（如 `ui.context_menu` 硬编码 `10px` 圆角、`shadow(16, 4)`、滑动动画灰色选中底块 `bg(t.muted)` 以及**右置勾选号 `✓`**，而 VS Code 是左侧 `20px` 勾选槽与瞬时主题蓝高亮；`style.rs` 硬编码 `3px` 外扩焦点光晕；`scroll.rs` 硬编码圆头胶囊滚动条）；
   - 此前各面板由不同任务凭经验手写像素魔数，缺乏从上游 `Code - OSS 1.151.1` 自动导出的机器级 DOM 几何真源契约与 CI `1px` 几何断言门禁。
2. **现存 8 处具体 UI 形态与交互缺陷**：
   - **编辑器 Modern UI 标签栏（`group_view.rs`）**：在 `connected` 模式下错误保留了传统 `2px` 顶部蓝条（`group_view.rs:373`），标签高度写为 `35px` 方块（上游 `tabs.css` 应为 `24px`/`20px` 内容高、`4px` 圆角与 `1px` 外描边连通凹肩），`pill` 模式误写为 `.rounded(13)` 半圆药丸，内部拆分仍调裸 `ui.resizable`；
   - **底部 Panel 选项卡栏（`panels_shell.rs`）**：写死了 `56px × 2px` 截断粗下划线（上游 Modern UI 为 `32px` 栏内居中的 `24px` 高 `4px` 圆角胶囊或连通帽），`Problems` 缺少诊断计数徽标，且 `Maximize Panel Size (^)` 被错误锁在 `Terminal` 分支内；
   - **窗口顶栏右上角按钮（`chrome.rs:227`）**：多塞了一个 `Split Editor Right`（上游 `MenuId.LayoutControlMenu` 仅含主侧栏、面板、副侧栏与自定义布局 4 个图标，`Split Editor` 仅属于编辑器组标题栏）；
   - **Activity Bar 图标无 Hover 反馈（`chrome.rs:583, 670`）**：未挂载 `.hover` 底块且未在悬停时将 `inactive_fg`（含底部 `⚙` 齿轮）提亮至 `hoverForeground` / `active_fg`；
   - **分隔条与面板拖拽高亮失真（`sash.rs:165` & `view_host.rs:30`）**：Sash 悬停仅画了 `2px × 36px` 短胶囊而非 `300ms` 延迟后的 `100%` 全长 `sash.hoverBorder` 线；跨栏拖拽视图（`view_drag.active`）完全漏画目标容器的半透明 `sideBar.dropBackground`（`#53595D` `50%` alpha）投放热区蒙层；
   - **默认 `Seti` 主题目录多画了文件夹图标（`rscode-theme/src/icons/mod.rs:413`）**：`vs-seti-icon-theme.json` 原生未定义 `folder` 图标（出厂默认目录行应只有 `▸`/`▾` 箭头），但 `resolve_folder_icon` 强行回退了 `codicon-folder`；
   - **底部状态栏（`chrome.rs:296`）交互缺失**：混入了自造 `"Ready · Pure CPU"` 文本，写死 `"Spaces: 4"`，且除 `Problems` 外其余条目（Git 分支、`Ln, Col`、缩进、编码、换行符、语言）均无 Hover 样式与点击 QuickPick 响应；
   - **`Customize Layout` 位置错误且无法垂直滚动（`layout_popover.rs:230, 282`）**：上游复用顶部居中的 `QuickPick` 模态框，而本地做成了右上角固定 `376px` 高且未包 `ui.scroll()` 的裁切浮层，导致滚轮完全无法滑动。
3. **三大尚未实现的系统级核心能力**：
   - **顶部应用菜单栏**（`File / Edit / Selection / View / Go / Run / Terminal / Help`）；
   - **右下角铃铛全局通知中心（`Notifications Center` + 进度 `Toast` 卡片栈）**；
   - **Explorer 底部内嵌 `Outline` / `Timeline` 垂直手风琴栈（`PaneView`）与多根目录工作区（`.code-workspace`）**。

## 二、七大核心架构决策与接口契约

### 决策 A（`DRS-324`）：零返工三道防线 —— 上游 DOM 真源 JSON 契约 + `vsc_ui` 锁死原语库 + CI `1px` 几何断言

1. **机器级上游 DOM 度量抽取（`specs/vscode-1.151.1-dom-metrics.json`）**：通过隔离纯净态 `Code - OSS 1.151.1` 自动执行 `getBoundingClientRect()` 与 `getComputedStyle()` 导出 30+ 构件的精确几何与 `--vscode-*` 变量契约，彻底终结手工估像素。
2. **`cpui::Theme` 同步与 `vsc_ui` 纯 CPU 原语库**：每帧同步 `ui.set_theme(...)`（`motion: 0.0`），基于 `ui.container`/`ui.overlay` 构建 `VscFloatingMenu`（左置 `20px` 勾选槽、瞬时主题色高亮）、`VscEditorTab`、`VscPanelTab`、`VscStatusBarItem`、`VscActivityBarItem`、`VscInputBox`（`1px` 内贴 `focusBorder`）；在 `scripts/guardrails.sh` **静态禁止业务视图裸调 `ui.context_menu`、`ui.menu_bar`、`ui.tabs`、`ui.select`、`ui.checkbox`**。
3. **`cpui-test` `1px` 数值几何门禁**：在 `tests/vsc_dom_geometry_gate.rs` 自动比对无头渲染帧各区域 `Rect` 与 JSON 真源表，偏差超 `1.0px` 直接阻断 CI。

### 决策 B（`DRS-323`）：一次性清零 6 类壳层、标签、图标与拖拽高亮视觉偏差

- **Modern UI 标签栏**：去除顶部 `2px` 蓝条，对齐 `24px`/`20px` 高度、`4px` 圆角及 `connected` `1px` 外轮廓凹肩连通；
- **Panel 顶栏**：替换为 `32px` 栏内居中的 `24px` 高 `4px` 圆角胶囊（Classic 为等宽 `1px` 细线），补齐 `Problems` 计数角标并将 `Maximize Panel (^)` 提为全局常驻按钮；
- **顶栏右上角**：移除 `Split Editor Right`，仅保留标准 4 个布局图标并在侧栏置右时自动镜像换位；
- **Activity Bar 双模悬停**：绘制前预判槽位 `Rect` 命中，帧零延迟同时点亮 Modern `modernActivityBarItem.hoverBackground` 底块与高亮图标前景（含底部 `⚙` 齿轮）；
- **Sash 与投放蒙层**：Sash 悬停满 `300ms` 隐藏三点握把并绘制 `100%` 全长 `sash.hoverBorder` 线；`view_drag.active` 时绘制目标容器全尺寸 `#53595D80` / `#2677CB2E` 半透明投放热区蒙层；
- **默认 `Seti` 目录无文件夹图标**：`resolve_folder_icon` 改为返回 `Option<ResolvedFileIcon>`（主题未定义 `folder` 时返回 `None`，严禁回退 `codicon-folder`），并完整支持 `hidesExplorerArrows`。

### 决策 C（`DRS-325`）：Status Bar 全条目点击选择器闭环与 `Customize Layout` 归口顶部居中可滚动 `QuickInput`

- 移除状态栏 `"Ready · Pure CPU"` 与硬编码 `"Spaces: 4"`，所有条目采用 `VscStatusBarItem`（`statusBarItem.hoverBackground` `12%` alpha + `4px` 圆角）并接通 Git 分支、跳行、真实缓冲区缩进转换、编码、换行符与语言模式 QuickPick；
- 废弃 `layout_popover.rs` 右上角无滚动小浮层，将 `Customize Layout...` 合入顶部居中的 `QuickInput`（`hide_input = true`、`keep_open_on_select = true`、`Restore Defaults` 按钮、显式 `.max_h(...)` 约束的 `ui.scroll()` 平滑滚轮与键盘滚动）。

### 决策 D（`DRS-326`）：不改 `cpui = "=0.4.3"` 的跨平台顶部应用菜单栏体系

- 统一声明式 `MenubarModel` 定义纯净 `Code - OSS 1.151.1` 八大顶级菜单（`File / Edit / Selection / View / Go / Run / Terminal / Help`，不含第三方扩展的“对话”顶级菜单，支持扩展 `contributes.menus` 动态注入），勾选/禁用/快捷键实时联动 `WhenContext` 与 `Keymap`；
- **macOS** 通过 `objc2` 在主线程挂载 `[NSApplication sharedApplication] setMainMenu:` 系统原生顶栏菜单并隐藏窗口内重复菜单文字；**Windows / Linux** 在自定义标题栏左侧渲染 `vsc_ui` 水平菜单栏，支持 `window.menuBarVisibility`（`classic | compact | toggle | hidden`）。

### 决策 E（`DRS-327`）：右下角状态栏铃铛、悬浮进度 Toast 栈与全局 Notifications Center

- 状态栏最右端常驻铃铛入口（`bell` / `bell-dot` / 免打扰 `bell-slash`），右下角最多堆叠 3 张 `420px` Toast 卡片（含来源标注、纯 CPU 百分比/无界进度条与动作按钮），点击铃铛弹出可滚动 `NOTIFICATIONS` 历史面板，统一收口 LSP `window/showMessage*` + `$/progress`、Git/Tasks 报错与插件消息。

### 决策 F（`DRS-328`）：Explorer `PaneView` 垂直手风琴栈（默认内嵌 `Outline` 与 `Timeline`）

- 实现 `vsc_ui::VscPaneStack` 垂直可折叠、可拖拽分配高度的手风琴容器：Explorer 内部默认由上至下堆叠 `<WORKSPACE>` 文件树、**`OUTLINE` 大纲窗格**（支持嵌套符号折叠、`Follow Cursor`、`Filter` 与三向排序）与 **`TIMELINE` 文件历史窗格**（以及可选 `OPEN EDITORS`），同时保留将 `Outline`/`Timeline` 单独拖至对侧副侧边栏的能力。

### 决策 G（`DRS-329` & `DRS-330`）：`MultiRootWorkspace`（`.code-workspace`）、五层首选项与 LSP 热挂载

- 无头层 `rscode-workspace` 升级为 `MultiRootWorkspace`（支持单目录、未命名多根 `UNTITLED WORKSPACE` 会话晋升与 `.code-workspace` JSONC CST 无损读写）；首选项扩展第 5 层 `Folder`（`<folder>/.vscode/settings.json`，严格限制仅 `Resource` / `LanguageOverridable` 作用域生效，拦截子目录 `Window`/`Application` 越权配置）；
- 工作台打通 `Add/Remove Folder to Workspace`、单根平铺 vs 多根顶级目录树、同名标签目录消歧、多仓 `SOURCE CONTROL PROVIDERS` 折叠区，以及 `rscode-lsp` 的 `workspace/didChangeWorkspaceFolders` 零重启热通知。

## 三、三阶段里程碑矩阵与前后置依赖链（`M15`–`M17` / `DRS-323`–`DRS-330`）

| 里程碑 | Linear Issue | 核心交付模块 | 前置依赖（`blockedBy`） |
| :--- | :--- | :--- | :--- |
| **`M15 [V2.6]`** | **`DRS-324`** 上游 DOM 度量抽取、`vsc_ui` 锁死原语库与 `1px` 几何门禁 | `specs/`、`vsc_ui/`、`guardrails.sh` | `DRS-322`（可直接启动） |
| **`M15 [V2.6]`** | **`DRS-323`** Modern 标签、Panel 栏、顶栏、活动栏 Hover、Sash/投放蒙层与 Seti 目录修复 | `group_view`、`panels_shell`、`chrome`、`sash`、`icons` | `DRS-324` |
| **`M15 [V2.6]`** | **`DRS-325`** Status Bar 全条目交互闭环与 `Customize Layout` 居中可滚动模态重构 | `status_bar.rs`、`quick_input/` | `DRS-324`, `DRS-323` |
| **`M16 [V2.7]`** | **`DRS-326`** macOS 原生 `NSMenu` 与 Win/Linux 标题栏八大菜单及 `menuBarVisibility` | `menubar/`、macOS 菜单桥接层 | `DRS-324`, `DRS-325` |
| **`M16 [V2.7]`** | **`DRS-327`** 右下角状态栏铃铛、悬浮进度 Toast 栈与全局 `Notifications Center` | `notifications/`、`rscode-lsp` 进度桥接 | `DRS-324`, `DRS-325` |
| **`M17 [V2.8]`** | **`DRS-328`** Explorer `PaneView` 垂直手风琴栈（默认内嵌 `Outline` 与 `Timeline`） | `vsc_ui/pane_stack.rs`、`outline_view`、`timeline` | `DRS-324`, `DRS-323` |
| **`M17 [V2.8]`** | **`DRS-329`** 无头 `MultiRootWorkspace`、`.code-workspace` CST 与五层 `Folder` 级联 | `rscode-workspace/src/multi_root/` | `DRS-322`（纯无头，**可与 `M15` 并行**） |
| **`M17 [V2.8]`** | **`DRS-330`** 多根目录树、多仓 SCM 面板与 LSP `didChangeWorkspaceFolders` 热挂载 | `explorer`、`scm_view`、`rscode-lsp` | `DRS-326`, `DRS-328`, `DRS-329` |

## 四、合规、性能与持续验收门禁

1. **洁净室与纯 CPU 红线**：保持 `cpui = "=0.4.3"` 精确锁定、零 GPU/WebView、Winc 参考封顶 `v0.1.970`、`open-vsx.org` 唯一在线商店红线不变；macOS 原生 `NSMenu` 系统调用严格隔离在桌面壳平台桥接模块，其余业务与无头 Crate 保持 100% `#![forbid(unsafe_code)]`。
2. **稳态零堆分配与几何零漂移门禁**：全部新增组件在静止帧必须通过 `m3_steady_zero_alloc`（**0 堆内存分配**）、`tests/vsc_dom_geometry_gate.rs`（**`<= 1.0px` DOM 真源几何门禁**）以及 `./scripts/guardrails.sh` + `mise run gate`。
