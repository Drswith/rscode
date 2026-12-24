# `rscode` 纯 CPU 渲染轻量版 VS Code 架构设计方案与锁定参考基线

> **状态**：已冻结（对应 Linear `P-DRS-15` 原生规范 `68edb3654b7a` / `baf8418f1abb` 与 `DRS-290`）
> **开源协议**：`Apache-2.0`

## 一、项目定位与核心刚性红线

`Drswith/rscode` 基于 `DEEIX-AI/cpui`（`v0.4.3`，`Apache-2.0`）构建一款**毫秒级冷启动、100% 纯 CPU 软件渲染、原生对齐 VS Code 核心交互与视觉体系**的轻量级代码编辑器：

1. **100% 纯 CPU 软件渲染（零 GPU 混入）**：全链路基于 `cpui 0.4.3` 的纯 CPU 光栅化（`harfrust` + `skrifa` + `zeno`）与操作系统共享内存 / GDI 送显（macOS `IOSurface`、Windows GDI `softbuffer`、Linux `wl_shm` & `x11rb`），严禁引入任何 GPU API（`wgpu` / Metal / DirectX / Vulkan / OpenGL）或会在后台拉起浏览器 GPU 合成进程的系统 WebView（`WKWebView` / `WebKitGTK` / `WebView2`）。
2. **GPL-3.0 洁净隔离**：对 `DEEIX-AI/Winc` 的源码级参考严格封顶于最后一个 `Apache-2.0` 标签 `v0.1.970`（`b16b8282d8cbdbe6b7a2ec3e5e1d893231bf9fdf`），严禁检出、查阅或移植 PR #634（`v0.2.0`）及之后的任何 `GPL-3.0-or-later` 代码（包括 Winc 在 `v0.2.441` 新增的 GPL LSP 模块）。
3. **100% VS Code 工作台与肌肉记忆优先**：彻底废除 Winc 默认的 JetBrains 习惯（`Preset::Idea`、`Cmd+D` 复制行、`Ctrl+W` 扩展选区、双击 `Shift` 等），像素级复刻 VS Code 六区工作台、双键和弦快捷键、官方 `Dark Modern` / `Light Modern` JSONC 主题与 `@vscode/codicons` / Seti 图标体系。
4. **轻量化纯 Cargo 单一工具链构建**：不引入 `rokartur/rscode` 的 Bun/Node JavaScript 扩展宿主、系统 WebView、Zig `libghostty-vt` 与双 Wasmtime 运行时，V1.0 Release strip 后单二进制体积控制在 `15–25 MB`，冷启动控制在 `80 ms` 以内。

## 二、纯 CPU 双层绘制架构

本工程在同一纯 CPU 软件帧缓冲区之上划分两层职责：

- **高层外壳层（`cpui = "=0.4.3"` 即时模式标准控件）**：承载 Title Bar（macOS `integrated_title_bar`）、Activity Bar（`48px`）、`resizable` 侧边栏与底栏分割器、可关闭滚动 `tabs`、`breadcrumb`、侧边栏虚拟化多选 `tree`（Explorer / Search / V1.2 Git SCM）、`floating_panel`（Quick Open / Command Palette / 文件内查找框 / V1.1 补全与纯 CPU Hover 卡片）、`context_menu`、`tooltip` 与 `toast`。
- **底层等宽网格画布层（`ui.custom_area` + `cpui-render::Frame::cell_*`）**：代码编辑器视口、V1.2 双栏同步滚动 Diff 视口与底部集成终端视口通过 `ui.custom_area` 获取裁剪矩形与输入焦点，直接调用 `Frame::cell_char`、`cell_ascii_run`、`cell_text`、`cell_ligatures` 完成高速等宽网格直绘，单帧 CPU 绘制耗时控制在 `2 ms` 以内。

> **Windows 平台锁定 `=0.4.3` 的原因**：`cpui` 曾在 `0.4.1`/`0.4.2` 短暂试验过 D3D11/DXGI 交换链送显，并在 `0.4.3`（上游提交 `9b81701b`）中因 Win11 MPO/FXAA 悬停抖动与驱动显存开销将其彻底移除，回归纯 CPU 的 GDI `softbuffer`。

## 三、六大锁定参考基线总表

| 编号 | 基线名称与上游仓库 | 锁定版本 / Commit SHA | 开源协议 | 取用范围与红线约束 |
| :--- | :--- | :--- | :--- | :--- |
| **B1** | `github.com/DEEIX-AI/cpui` | `v0.4.3` (`1ae45c625a4f63c00e7c4814a406711393dda7bc`) | `Apache-2.0` (`cpui-test` 含 `OFL-1.1`) | 直接 Cargo 依赖：`cpui`、`cpui-render`、`cpui-desktop` 与测试期 `cpui-test`；跳过 `cpui-icons`，禁止回退至 `0.4.1`/`0.4.2`。 |
| **B2** | `github.com/DEEIX-AI/Winc` | `v0.1.970` (`b16b8282d8cbdbe6b7a2ec3e5e1d893231bf9fdf`) | `Apache-2.0` | 仅限无头层（`winc-core`、`winc-pty`、`winc-search`、`winc-watch` 及 `winc-editor` 无头模块）；上限不超 `d92e169e`，严禁触碰 `0.2.0+` GPL 代码，弃用 `winc-app`/`winc-render`/`winc-syntax`。 |
| **B3** | `github.com/rokartur/rscode` | `v1.151.0.5` (`2026-12-21`) | `Apache-2.0` | 仅架构理念对标（零代码复制）：借鉴无头 Crate 解耦、中央 `CommandId` 总线与主线程非阻塞契约；剔除 `gpui-fast`、WebView、Bun/Node、Zig 与 Wasmtime。 |
| **B4** | `github.com/microsoft/vscode` | `1.151.1` (`5333c1d`, `2026-12-19`) | `MIT` | 提取 `extensions/theme-defaults/themes/`（`Dark Modern` / `Light Modern` 继承链）、`extensions/theme-seti` 默认文件图标（转 TTF）及官方六区布局/默认快捷键规范。 |
| **B5** | `github.com/microsoft/vscode-codicons` | `v0.0.46-61` (`05cd078`, `2026-12-14`) | 字体 `CC-BY-4.0` + 代码 `MIT` | 内嵌 `dist/codicon.ttf`（含 `#546` 轮廓绕向修正）与 `mapping.json`，在 `NOTICE` 中保留 `CC-BY-4.0` 署名。 |
| **B6** | `github.com/catppuccin/vscode-icons` 等 | Catppuccin `v1.26.0` / Material `v5.41.0` | `MIT` | 标准 `*-icon-theme.json` 兼容验证集，SVG 路径经 `zeno` 纯 CPU 光栅化后缓存于内存位图池。 |

## 四、Crate 拓扑与主线程零阻塞契约

### 1. Workspace 依赖图与安全门禁
- `crates/rscode-core`（`#![forbid(unsafe_code)]`）：`Rope` 文本缓冲、多光标 `SelectionSet`、Undo/Redo、行/字符对齐 Diff。
- `crates/rscode-syntax`（`#![forbid(unsafe_code)]`）：原生 `tree-sitter` 后台增量语法解析、折叠区间与面包屑符号提取。
- `crates/rscode-theme`（`#![forbid(unsafe_code)]`）：JSONC 去注释解析、VS Code 主题继承合并、Tree-sitter `O(1)` 语法着色表、Codicons/Seti/SVG 纯 CPU 图标解析。
- `crates/rscode-workspace`（`#![forbid(unsafe_code)]`）：中央 `CommandId` 注册表、`WhenContext`/`WhenExpr` 求值、双键和弦状态机 `KeychordMachine`、虚拟文件树、`Cmd+P` 模糊检索、全局正则搜索与 V1.2 Git SCM 子进程引擎。
- `crates/rscode-terminal`（唯一允许受控 OS PTY FFI `unsafe`）：Unix `libc` PTY / Windows ConPTY 守护与 `vte` 屏幕网格。
- `crates/rscode-workbench`（`#![forbid(unsafe_code)]`，唯一依赖 `cpui`/`cpui-render` 的 UI Crate）：VS Code 六区布局、递归分屏标签树、悬浮 Quick Input 以及编辑器/终端纯 CPU 网格画布。
- `crates/rscode`（`#![forbid(unsafe_code)]`）：CLI 参数解析与 `cpui-desktop::SingleInstance` 单实例唤醒入口。
- *(V1.1 M4 预留扩展)* `crates/rscode-lsp`（`#![forbid(unsafe_code)]`）：100% 基于 MIT `lsp-types` 原创实现的 `stdio` JSON-RPC LSP 客户端。

### 2. 即时模式主线程零阻塞原则
`cpui` 在输入与动画帧同步执行 `App::ui()`。任何磁盘读写、目录遍历、全局搜索、Tree-sitter 增量解析、PTY 读取、LSP `stdio` 通信与 `git` 子进程调用**一律禁止**在 `ui()` 内同步执行，必须由后台工作线程通过通道投递只读快照并调用 `cpui::Waker::wake` 触发重绘。

## 五、里程碑分阶段路线（V1.0 主线 + V1.1/V1.2 Backlog）

- **V1.0 初版可用闭环（`M0` – `M3`）**：
  - `M0`（`DRS-290`、`DRS-291`）：架构/ADR 冻结、7-Crate Workspace、`NOTICE`、`deny.toml` 零 GPU/GPL 门禁与中央命令和弦总线。
  - `M1`（`DRS-292`、`DRS-293`）：`rscode-theme`（`Dark/Light Modern` JSONC + Codicons/Seti）与 `rscode-workbench` 六区工作台及悬浮 Quick Input / 实时换肤。
  - `M2`（`DRS-294`、`DRS-295`）：`ropey` 多光标缓冲、后台 `tree-sitter` 着色、`Frame::cell_*` 高性能代码视口、虚拟资源管理器与 `Cmd+P` / `Cmd+F`。
  - `M3`（`DRS-296`、`DRS-297`）：`rscode-terminal` 彩色交互终端、`Cmd+Shift+F` 全局正则搜索替换、单实例会话恢复与 V1.0 纯 CPU 终验。
- **V1.1 Backlog（`M4`：`DRS-298`、`DRS-299`）**：原生 `stdio` LSP 代码智能（补全浮层、`zeno` 纯 CPU 波浪线联动 `PROBLEMS`、`F12` 跳定义、零 WebView 纯 CPU Hover 卡片与保存自动格式化）。
- **V1.2 Backlog（`M5`：`DRS-300`、`DRS-301`）**：基于 `git` porcelain v2 子进程的 Source Control 面板、`Frame::cell_*` + `zeno` 贝塞尔连接带纯 CPU 双栏同步滚动 Diff 视图与外部文件修改冲突守护。
