# ADR-0010：V3.3 像素级边距、间距节奏、浮动模态微排版对齐与 Pass 5 `180`-帧上限收紧（`v0.3.3`）

- **状态**：已采纳（Accepted）
- **日期**：2026-12-26
- **关联项目与里程碑**：Linear `P-DRS-15`（`rscode`）— `M22 [V3.3]`（`DRS-353`–`DRS-355`，升版 `v0.3.3`）
- **前置关联**：承接 `ADR-0009` Rev 3（`v0.3.2`）四支柱 `180/180`（`60 × 3`）`1280×800` 活体 Electron 硬门禁；对 `Code - OSS 1.151.1` 真机截图进行逐区像素边距、缩进导轨、壳层节奏与浮动模态微排版审计后落地
- **决策者**：Drswith

## 一、背景

在 `M21`（`v0.3.2`）建立 `180/180` `1280×800` 活体 Electron 硬门禁（Pass 4：`min=0.43%`, `med=5.61%`, `p95=16.46%`, `max=34.84%`）后，对比真机 `Code - OSS 1.151.1` 与 `rscode` 的整窗视觉差异热力图，仍可见一批跨区域的 `2–12px` 边距/内缩、折叠分隔线、标签间距与浮动模态微排版偏差（尤其在 `FloatingModalPrefs`、`PanelSplitTerminal` 与侧栏列表中放大为结构像素差异）。

`M22`（`V3.3` / `v0.3.3`）在不改动 `Cargo.toml` / `Cargo.lock` / `deny.toml` / `dual_audit.rs` / `specs/vscode-1.151.1-ref/manifest.json` 的前提下，通过三条完全正交的并行变更流（Wave 1A / 1B / 1C）一次性收敛上述全部微观边距与微排版偏差，并将支柱 4（Pillar 4）分类结构像素上限与整体中位数上限进一步向下棘轮收紧。

## 二、三大对齐变更流

### 1. 侧栏列表边距、目录圆点装饰、缩进导轨与手风琴分隔线（Wave 1A / `DRS-353`）
- **列表行 `4px` 水平内缩**：Explorer（`explorer/tree.rs`, `multi_root.rs`, `open_editors.rs`）、Source Control（`scm_view/`）、Search（`search_view/render.rs`）、Outline（`outline_view/render.rs`）、Timeline（`timeline_view.rs`）与 Extensions（`extensions/view.rs`）统一将选中/悬停行背景胶囊左右内缩 `4px`，保持与 `sideBar.background` 呼吸留白。
- **修改文件夹 `•` 圆点装饰**：Explorer 中包含未提交修改的目录渲染圆点装饰（`•`），文件继续保持单字母 `M` / `U` / `A` Git 徽章。
- **一致树缩进导轨**：对齐目录与文件行缩进参考线绘制规则，消除断线与偏移。
- **Modern `8px` 内缩手风琴顶边分隔线**：`VscPaneStack` 在 Modern UI 下将 `Outline` / `Timeline` 等手风琴标题顶部 `1px` 分隔线左右内缩 `8px`；Classic 模式保持通栏全宽。
- **侧栏输入/提交框 `12px` 水平外边距**：对齐 SCM `Message` 输入框、`Commit` 分体按钮及搜索框的左右 `12px` 边距。
- **零空转重绘修正**：`VscPaneStack` 高度测量仅在已初始化布局变化（`prev_total > 1.0`）时触发 `ui.request_repaint()`，确保首帧闲置态严格 `repaint == false`。

### 2. 壳层顶栏、Modern 命令中心、标签栏、面包屑、状态栏与底栏边距（Wave 1B / `DRS-354`）
- **侧栏标题 `20px` 左边距与编辑器标签尾随 `⋯`**：统一 `Explorer` / `Source Control` 等 `35px` 侧栏标题栏左侧 `20px` 留白（`chrome.rs`, `view_host.rs`），并在编辑器标签栏尾部补齐 `⋯` 更多操作按钮。
- **Modern 命令中心左对齐与去搜索图标**：`2026 Modern` 顶栏 Command Center 移除放大镜前缀图标并左对齐工作区标题文本（`vsc_ui/chrome_items.rs`），Classic 模式保持原有居中检索形态。
- **宽松编辑器标签与 `16px` 面包屑**：微调标签内边距与关闭按钮占位（`group_view/tabs.rs`, `vsc_ui/tabs.rs`），面包屑栏补齐 `16px` 左侧内边距并展示当前活动符号（`group_view/content.rs`, `vsc_ui/breadcrumbs.rs`）。
- **Modern `28px` 状态栏底距**：`status_bar/render.rs` 在 Modern `28px` 高度下采用 `px(12)`、`pb(4)` 与右侧条目 `6px` 间距。
- **底栏拆分模块化与终端内边距**：将底部面板标签栏拆分为独立 `panel_tab_bar.rs`（`panels_shell.rs` 精简收敛）；`problems_panel.rs` 与底栏主体对齐 `8px/12px` 边距，终端画布增加 `10px/8px` 内边距且右侧会话树行保持 `4px` 水平内缩（`terminal_panel/`）。

### 3. 浮动模态顶栏、`Settings` TOC/行节奏与 `Keyboard Shortcuts` 边距（Wave 1C / `DRS-355`）
- **浮动模态顶栏分隔与底边框**：`preferences_modal.rs` 为 `35px` 顶栏补齐垂直分隔线与 `1px` 底边框。
- **`Settings` 模态全宽搜索、内缩 TOC 与仅脏项应用**：`settings_editor/render.rs` 将搜索框改为全宽对齐并内缩左侧分类目录树，右侧设置项优化描述/控件间距与标题层级，支持脏项高亮与 `Reset Setting` 右侧对齐（`fw_37` 降至 `4.32%–5.77%`）。
- **`Keyboard Shortcuts` `26px` 行边距与微排版**：`keybindings_editor/render.rs` 为快捷键表格行统一 `26px` 水平内缩边距，优化列对齐与键帽间距，显著收敛 `fw_39` / `fw_40` 整窗最大偏差（`34.84% -> 29.22%`）。

## 三、Pass 4 → Pass 5 `180`-帧 `1280×800` 活体 Electron 实测收敛与棘轮收紧

> 说明：单控件抗作弊门禁 `crates/xtask/src/visual_audit/dual_audit.rs`（`0.005`, `3/255`, `1.5px`, `8/255`）完全未动，全程零 `rscode-baseline` 自拍基线。

### 1. 全局聚合收敛（`180` × `1280×800`）
| 阶段 | Min | Median | P95 | Max | `bg <= 3/255` | 门禁结果 |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| Pass 4（`v0.3.2` / `ADR-0009` Rev 3） | `0.43%` | `5.61%` | `16.46%` | `34.84%` | `178/180` | `180/180` PASS |
| **Pass 5（`v0.3.3` / `ADR-0010`）** | **`0.44%`** | **`5.49%`** | **`15.82%`** | **`29.22%`** | **`175/180`**\* | **`180/180` PASS** |

\* 注：`fw_01` 三套主题背景色差均严格为 **`0/255`**（`bg_d=0`）；仅 `fw_39`/`fw_40`（`bg_d=7`，斑马纹行序错位）、`light_2026` `fw_48`/`fw_54`（`bg_d=5`）超过 `3/255`，未放宽任何支柱 3 校验。

### 2. 关键单帧 Pass 5 实测
| Frame | `dark_2026_modern` | `light_2026_modern` | `dark_modern_classic` |
| :--- | :---: | :---: | :---: |
| `fw_01_initial_explorer_300px` | `1.08%` (`bg_d=0`) | `1.40%` (`bg_d=0`) | `0.44%` (`bg_d=0`) |
| `fw_15_scm_changes_badges` | `1.80%` (`bg_d=0`) | `2.75%` (`bg_d=0`) | `2.04%` (`bg_d=0`) |
| `fw_28_panel_terminal_split` | `7.85%` (`bg_d=0`) | `8.11%` (`bg_d=0`) | `3.27%` (`bg_d=0`) |
| `fw_29_panel_terminal_split_sash_drag` | `7.19%` (`bg_d=0`) | `7.53%` (`bg_d=0`) | `2.64%` (`bg_d=0`) |
| `fw_37_editor_settings_gui` | `5.77%` (`bg_d=0`) | `5.67%` (`bg_d=0`) | `4.32%` (`bg_d=0`) |
| `fw_38_editor_settings_search` | `7.13%` (`bg_d=0`) | `7.21%` (`bg_d=0`) | `5.63%` (`bg_d=0`) |
| `fw_39_editor_keybindings_table` | `29.22%` (`bg_d=7`) | `28.35%` (`bg_d=0`) | `27.99%` (`bg_d=0`) |
| `fw_40_editor_keybindings_modal` | `28.58%` (`bg_d=7`) | `28.79%` (`bg_d=0`) | `26.50%` (`bg_d=7`) |

### 3. Pillar 4 分类结构像素上限向下棘轮收紧（`crates/xtask/src/visual_audit/pixel_check.rs`）
| 分类 | 帧数 | Pass 5 实测 Min / Med / Max | 原上限（macOS / 跨 OS） | **棘轮后上限（macOS / 跨 OS）** |
| :--- | :---: | :---: | :---: | :---: |
| `InitialClassic` | 1 | `0.44% / 0.44% / 0.44%` | `0.8% / 3.5%` | **`0.8% / 3.5%`** |
| `InitialModern` | 2 | `1.08% / 1.24% / 1.40%` | `1.8% / 3.5%` | **`1.8% / 3.5%`** |
| `WorkbenchShellMenusPalette` | 84 | `0.45% / 4.39% / 15.82%` | `20.0% / 22.0%` | **`19.0% / 21.0%`** |
| `ActivityViews` | 36 | `1.06% / 2.84% / 13.25%` | `18.0% / 20.0%` | **`16.5% / 19.0%`** |
| `EditorsFindDiff` | 15 | `1.23% / 4.24% / 13.78%` | `18.0% / 20.0%` | **`16.5% / 19.0%`** |
| `PanelSplitTerminal` | 30 | `2.64% / 8.11% / 25.12%` | `28.0% / 30.0%` | **`27.5% / 29.5%`** |
| `FloatingModalPrefs` | 12 | `4.32% / 16.85% / 29.22%` | `38.0% / 40.0%` | **`32.5% / 35.0%`** |
| **180 帧整体中位数** | 180 | **`5.49%`** | `6.5%` | **`6.0%`** |

## 四、后续跟进项
- `fw_39` / `fw_40` 当前主要差异来自内置快捷键表行排序及条目数量与 VS Code `1.151.1` 全量表不同（导致斑马纹错位与 `26.5%–29.2%` 结构差异）；后续可在 `M23` 中对齐默认排序与行密度，进一步将 `FloatingModalPrefs` 上限压缩至 `< 15%`。
