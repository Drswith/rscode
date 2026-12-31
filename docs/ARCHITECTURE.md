# `rscode` 纯 CPU 渲染轻量版 VS Code 架构设计方案与演进蓝图（V1.0 – V4.0）

> **状态**：`V1.0–V3.6`（`M0–M29`、`M31`，`v0.3.6`）已完成；`M30` 全量像素对拍策略正式归档收口，当前活跃战略里程碑为 **`V4.0`（`M32` / `ADR-0014`：路线 B 定稿——`2026 Modern UI` 去脆弱化、零硬编码 `.vsix` 动态生态、六轴自由布局组合矩阵门禁与半成品 UI 诚实冻结）**
> **开源协议**：`Apache-2.0`

工作台验证自 `V4.0`（`ADR-0014`）起正式退役耗时的 Electron 截图像素对拍流水线，升级为毫秒级纯 Rust **六轴自由布局组合几何不变量矩阵门禁**（`v4_layout_permutation_matrix_gate`）与声明式 `.vsix` 动态主题/图标兼容断言。

## 一、项目定位与核心刚性红线

`Drswith/rscode` 基于 `DEEIX-AI/cpui`（`v0.4.3`，`Apache-2.0`）构建一款**毫秒级冷启动、100% 纯 CPU 软件渲染、原生对齐 Code - OSS（VS Code 开源底座）核心交互与视觉生态**的轻量级代码编辑器：

1. **100% 纯 CPU 软件渲染（零 GPU 混入）**：全链路基于 `cpui 0.4.3` 的纯 CPU 光栅化（`harfrust` + `skrifa` + `zeno`）与操作系统共享内存 / GDI 送显（macOS `IOSurface`、Windows GDI `softbuffer`、Linux `wl_shm` & `x11rb`），严禁引入任何 GPU API（`wgpu` / Metal / DirectX / Vulkan / OpenGL）或会在后台拉起浏览器 GPU 合成进程的系统 WebView（`WKWebView` / `WebKitGTK` / `WebView2`）。
2. **GPL-3.0 洁净隔离**：对 `DEEIX-AI/Winc` 的源码级参考严格封顶于最后一个 `Apache-2.0` 标签 `v0.1.970`（`b16b8282d8cbdbe6b7a2ec3e5e1d893231bf9fdf`），严禁检出、查阅或移植 PR #634（`v0.2.0`）及之后的任何 `GPL-3.0-or-later` 代码（包括 Winc 在 `v0.2.441` 新增的 GPL LSP 模块）。
3. **100% VS Code 工作台与肌肉记忆优先**：彻底废除 Winc 默认的 JetBrains 习惯（`Preset::Idea`、`Cmd+D` 复制行、`Ctrl+W` 扩展选区、双击 `Shift` 等），像素级复刻六区工作台、双键和弦快捷键、官方 `Dark Modern` / `Light Modern` JSONC 主题与 `@vscode/codicons` / Seti 图标体系。
4. **商标脱敏与 Open VSX 中立市场红线**：`B4` 基线严格指向 `Code - OSS`（`github.com/microsoft/vscode`，`MIT`），使用独立原创应用图标，不冒用微软受保护商标；任何在线扩展/主题包检索与 `.vsix` 下载**仅允许对接 Eclipse 基金会中立运营的 `open-vsx.org` 或本地文件导入**，严禁连接微软官方 `marketplace.visualstudio.com`。
5. **轻量化纯 Cargo 单一工具链构建与原生发行**：不引入 `rokartur/rscode` 的 Bun/Node JavaScript 扩展宿主、系统 WebView、Zig `libghostty-vt` 与重型 JIT 运行时，V1.0 Release strip 后单二进制体积控制在 `15–25 MB`，冷启动控制在 `80 ms` 以内，并通过工作区内建 `cargo xtask dist` 产出三端原生安装包。

## 二、纯 CPU 双层绘制架构

本工程在同一纯 CPU 软件帧缓冲区之上划分两层职责：

- **高层外壳层（`cpui = "=0.4.3"` 即时模式标准控件）**：承载 Title Bar（macOS `integrated_title_bar`）、Activity Bar（`48px`）、`resizable` 侧边栏与底栏分割器、可关闭滚动 `tabs`、`breadcrumb`、侧边栏虚拟化多选 `tree`（Explorer / Search / Git SCM / Open VSX 商店 / DAP 变量树）、`floating_panel`（Quick Open / Command Palette / 文件内查找框 / LSP 补全与纯 CPU Hover 卡片）、`context_menu`、`tooltip` 与 `toast`。
- **底层等宽网格与矢量画布层（`ui.custom_area` + `cpui-render::Frame::cell_*` + `zeno`）**：代码编辑器视口、双栏同步滚动 Diff 视口与底部集成终端视口通过 `ui.custom_area` 获取裁剪矩形与输入焦点，直接调用 `Frame::cell_char`、`cell_ascii_run`、`cell_text`、`cell_ligatures` 与 `zeno` 抗锯齿矢量路径（诊断波浪线、Diff 贝塞尔连接带、SVG 预览）完成纯 CPU 直绘，单帧 CPU 绘制耗时控制在 `2 ms` 以内。

> **Windows 平台锁定 `=0.4.3` 的原因**：`cpui` 曾在 `0.4.1`/`0.4.2` 短暂试验过 D3D11/DXGI 交换链送显，并在 `0.4.3`（上游提交 `9b81701b`）中因 Win11 MPO/FXAA 悬停抖动与驱动显存开销将其彻底移除，回归纯 CPU 的 GDI `softbuffer`。

## 三、六大锁定参考基线总表

| 编号 | 基线名称与上游仓库 | 锁定版本 / Commit SHA | 开源协议 | 取用范围与红线约束 |
| :--- | :--- | :--- | :--- | :--- |
| **B1** | `github.com/DEEIX-AI/cpui` | `v0.4.3` (`1ae45c625a4f63c00e7c4814a406711393dda7bc`) | `Apache-2.0` (`cpui-test` 含 `OFL-1.1`) | 直接 Cargo 依赖：`cpui`、`cpui-render`、`cpui-desktop` 与测试期 `cpui-test`；跳过 `cpui-icons`，禁止回退至 `0.4.1`/`0.4.2`。 |
| **B2** | `github.com/DEEIX-AI/Winc` | `v0.1.970` (`b16b8282d8cbdbe6b7a2ec3e5e1d893231bf9fdf`) | `Apache-2.0` | 仅限无头层（`winc-core`、`winc-pty`、`winc-search`、`winc-watch`、`winc-editor` 无头模块与 `xtask` 跨平台打包思路）；上限不超 `d92e169e`，严禁触碰 `0.2.0+` GPL 代码，弃用 `winc-app`/`winc-render`/`winc-syntax`。 |
| **B3** | `github.com/rokartur/rscode` | `v1.151.0.5` (`2026-12-21`) | `Apache-2.0` | 架构与工程资产对标（坚守纯 CPU 红线）：借鉴无头解耦、中央 `CommandId` 总线、Open VSX 官方语言包静态 NLS 映射（`ADR-0007`）、442 模块覆盖率账本、`--force-color-profile=srgb` 双边像素比对防坑细节（`ADR-0006`）与本机 VS Code 配置迁移体验；严禁引入 `gpui`、WebView、Bun/Node、Zig、C `onig` 与 Wasmtime。 |
| **B4** | `Code - OSS` (`github.com/microsoft/vscode`) | `1.151.1` (`5333c1d`, `2026-12-19`) | `MIT` | 提取 `extensions/theme-defaults/themes/`（`Dark/Light Modern` 继承链）、`extensions/theme-seti` 默认文件图标及六区布局/默认快捷键规范；严禁使用微软官方品牌 Logo 与官方 Marketplace API。 |
| **B5** | `github.com/microsoft/vscode-codicons` | `v0.0.46-61` (`05cd078`, `2026-12-14`) | 字体 `CC-BY-4.0` + 代码 `MIT` | 内嵌 `dist/codicon.ttf`（含 `#546` 轮廓绕向修正）与 `mapping.json`，在 `NOTICE` 中保留 `CC-BY-4.0` 署名。 |
| **B6** | `github.com/catppuccin/vscode-icons` 等 | Catppuccin `v1.26.0` / Material `v5.41.0` | `MIT` | 标准 `*-icon-theme.json` 兼容验证集，SVG 路径经 `zeno` 纯 CPU 光栅化后缓存于内存位图池。 |

## 四、Crate 拓扑与主线程零阻塞契约

### 1. Workspace 依赖图与安全门禁
- `crates/rscode-core`（`#![forbid(unsafe_code)]`）：`Rope` 文本缓冲（`cr_lines`）、多光标 `SelectionSet`、Undo/Redo、行/字符对齐 Diff 与 Snippet 占位符展开。
- `crates/rscode-syntax`（`#![forbid(unsafe_code)]`）：核心语言原生 `tree-sitter` 后台增量解析 + V1.4 `M7` 纯 Rust `syntect`（`default-fancy`，零 C 语言 Oniguruma FFI）TextMate `.tmLanguage.json` 双轨高亮兜底。
- `crates/rscode-theme`（`#![forbid(unsafe_code)]`）：JSONC 去注释解析、主题继承合并、统一 Scope 语法着色表、Codicons/Seti/SVG 纯 CPU 图标解析。
- `crates/rscode-workspace`（`#![forbid(unsafe_code)]`）：中央 `CommandId` 注册表、`WhenContext`/`WhenExpr` 求值、双键和弦状态机 `KeychordMachine`、虚拟文件树、`Cmd+P` 模糊检索、全局正则搜索、Git SCM 子进程引擎与 V1.3 任务运行器。
- `crates/rscode-terminal`（唯一允许受控 OS PTY FFI `unsafe`）：Unix `libc` PTY / Windows ConPTY 守护与 `vte` 屏幕网格。
- `crates/rscode-lsp`（`#![forbid(unsafe_code)]`，V1.1 `M4` 已落地）：100% 基于 MIT `lsp-types` 原创实现的 `stdio` JSON-RPC LSP 客户端与 UTF-16 桥接。
- `crates/rscode-workbench`（`#![forbid(unsafe_code)]`，唯一依赖 `cpui`/`cpui-render` 的 UI Crate）：六区布局、递归分屏标签树、悬浮 Quick Input、纯 CPU Markdown/SVG 分屏预览与编辑器/Diff/终端纯 CPU 网格画布。
- `crates/rscode`（`#![forbid(unsafe_code)]`）：CLI 参数解析、Windows `embed-resource` `PerMonitorV2` 清单注入与 `cpui-desktop::SingleInstance` 单实例唤醒入口。
- *(V1.3–V2.0 扩展无头/工具 Crate，均已交付并强制 `#![forbid(unsafe_code)]`)*：
  - `xtask`（`M6` `DRS-308` / `M9` `DRS-309`，已完成）：跨平台桌面打包、Ed25519 签名、原子更新与静态 ELF 验证编排器（`cargo xtask dist`，封装 macOS `.app`/`.dmg`、Windows `portable.zip`/WiX `.msi`/NSIS `.exe` 与双模 `bin/` CLI 垫片、Linux `glibc 2.28` `.deb`/`.rpm`/`.AppImage`/`.tar.gz`、Homebrew/Scoop/WinGet 清单）。
  - `crates/rscode-vsix`（`M7`，已完成）：`open-vsx.org` REST 检索下载与零 JS 声明式 `.vsix` ZIP 解包加载器。
  - `crates/rscode-dap`（`M8`，已完成）：原生 `stdio` JSON-RPC Debug Adapter Protocol 调试客户端。
  - `crates/rscode-ext-host` & `crates/rscode-server`（`M9`，已完成）：三层漏斗插件能力沙箱（Tier 2 `extension.toml` + Tier 3 纯 Rust `wasmi` Wasm 解释器）与静态单文件 `musl` SSH 远程无头服务端。

### 2. 即时模式主线程零阻塞原则
`cpui` 在输入与动画帧同步执行 `App::ui()`。任何磁盘读写、目录遍历、全局搜索、Tree-sitter / `syntect` 解析、PTY 读取、LSP / DAP `stdio` 通信、`git` 子进程、`.vsix` 下载解包与 Wasm 插件执行**一律禁止**在 `ui()` 内同步运行，必须由后台工作线程投递只读快照并调用 `cpui::Waker::wake` 触发重绘。

## 五、V1.4–V2.0 插件生态兼容战略：声明式 `.vsix` 直读与三层漏斗插件架构

为在不引入 90 MB Node/Bun 运行时与系统 WebView 的前提下最大化复用现有 VS Code 社区生态，`rscode` 采用**“三层漏斗插件架构”**（详见 `docs/ADR-0002-declarative-vsix-and-three-tier-plugin-architecture.md`）：

1. **第一层（覆盖 80% 生态，零代码执行，`M7` 落地）—— 零 JS 声明式 `.vsix` 资产直读层**：
   - 标准 `.vsix` 本质是内含 `extension/package.json` 的 ZIP 归档。`rscode-vsix` 直接从 `open-vsx.org` 或本地 `.vsix` 解包解析 `contributes.{themes, iconThemes, productIconThemes, languages, grammars, snippets, keybindings}`。
   - **双轨语法高亮**：高频主流语言走内置 `tree-sitter`（增量 AST + 语法折叠 + 面包屑），数百种长尾/专有语言走纯 Rust `syntect`（开启 `default-fancy` 纯 Rust 正则引擎，MIT 协议，零 C Oniguruma 依赖）直接加载 `.tmLanguage.json`，共用统一 TextMate Scope 调色板；`language-configuration.json` 自动接管 `Cmd+/` 注释与括号自动配对。
2. **第二层（覆盖 15% 语言工具链，零图灵完备脚本，`M7–M8` 落地）—— `extension.toml` 进程桥接清单层**：
   - 将传统语言插件中 95% 用于“查找/下载 Language Server 或 Debug Adapter 二进制并拼装 `stdio` 参数”的胶水代码收敛为声明式 `extension.toml`（语言匹配规则、二进制探测路径、GitHub Release 下载模板、`stdio` 启动参数与默认 `initializationOptions`），直接复用 `rscode-lsp` 与 `rscode-dap`。
3. **第三层（覆盖最后 5% 动态扩展，`M9` 落地）—— 后台沙箱微内核（`wasmi` + 可选 `rquickjs`）与纯 CPU 语义 UI 护栏**：
   - **统一底座采用纯 Rust `wasmi`（WebAssembly 解释器，`MIT/Apache-2.0`，体积增量约 `400 KB`）**：100% 满足 `#![forbid(unsafe_code)]`，无需 `wasmtime` Cranelift JIT 的 10 MB 体积开销；通过显式能力授权（Capability-based Host API）与 Fuel 指令计量防止恶意越权或死循环卡死。第三方扩展可用 Rust / Go / TS（编译为 `.wasm`）编写。
   - **可选用户本地脚本层（Feature-gated `rquickjs`，`MIT`，体积约 `1 MB`）**：供高级用户在 `~/.config/rscode/init.js` 免编译编写本地快捷键宏与文本处理钩子（独立 feature 门控，保持主工程纯安全 Rust 默认构建）。
   - **纯 CPU 语义 UI 铁律**：严禁向任何插件开放 HTML / CSS / DOM WebView 接口；插件只能通过声明式语义协议向 `rscode-workbench` 申请原生纯 CPU 控件（注册 `CommandId`、弹出 QuickPick 候选框、提供侧栏虚拟 `TreeView` 数据节点、更新 StatusBar 徽章、输出行内虚拟文本注解）。

## 六、跨平台桌面打包、双模 CLI 垫片与签名发行架构（关联 `ADR-0003`）

由于 `cpui v0.4.3`（`cpui-desktop`）仅提供运行期单实例、全局热键与托盘接口，不含任何打包封装器，`rscode` 通过工作区内建 **`cargo xtask dist`** 与 GitHub Actions 发布流水线实现三端原生交付（详见 `docs/ADR-0003-cross-platform-desktop-packaging-and-release-pipeline.md`）：

1. **Windows（`x86_64` / `aarch64` MSVC）双模 CLI 垫片与 `PerMonitorV2`**：
   - `rscode.exe` 启用 `windows_subsystem = "windows"` 消除双击启动黑框，且不直接暴露于 `PATH`；在 `bin/` 目录放置控制台子系统启动垫片（`bin\rscode.com` 或 `bin\rscode.cmd` + WSL 用 LF `bin/rscode`）并将 `bin/` 加入 `PATH`，确保终端执行 `rscode .` / `--help` / `--version` 同步输出且不乱序。
   - `build.rs` 使用 `embed-resource`（`CARGO_CFG_TARGET_OS == "windows"`）注入图标与 `PerMonitorV2` 高分屏清单；产出 `portable.zip`、NSIS 用户安装器与锁定固定 `UpgradeCode` 的 WiX `.msi`。
2. **Linux（`x86_64` / `aarch64`）桌面 `glibc 2.28` 基线 vs 远端静态 `musl`**：
   - 桌面版因需运行期 `dlopen` 加载系统 Wayland/X11/Fontconfig 动态库，严禁静态 `musl`，统一在 `manylinux_2_28` 容器（`GLIBC_FLOOR=2.28`）构建，配合 `rscode.desktop`（`StartupWMClass=rscode`、`MimeType=text/plain;inode/directory;`）、`cargo-deb`（`.deb`）、`cargo-generate-rpm`（`.rpm`）、`.tar.gz` 与免 `libfuse2` `.AppImage` 分发；`M9` 无头 `rscode-server` 则采用纯静态 `musl` 构建。
3. **macOS（`13+`，`arm64` / `x64`）`.app`/`.dmg`、终端软链与签名公证**：
   - 组装 `RSCode.app`（`Info.plist` 开启 `NSHighResolutionCapable` 与文件/目录 `CFBundleDocumentTypes`）并打包 `.dmg`；内置命令面板一键挂载 `/usr/local/bin/rscode` 软链及应用级 `ApplePressAndHoldEnabled = false` 连发设置；签名显式指定 `--pagesize=4096` 并遵守同分区 `mv -f` 原子替换规则。
4. **分阶段上线节奏**：`M6`（`DRS-308`）率先交付三端可安装包与 Nightly 产物以支撑桌面狗粮实测；`M9`（`DRS-309`）补齐 Apple Developer ID + `notarytool` 公证、Windows Authenticode 签名、`SHA256SUMS` + GitHub Attestations、Ed25519 更新校验及 Homebrew Cask / WinGet 分发闭环。

## 七、里程碑全周期路线图（V1.0 – V3.0，`M0–M19` 全部已完成 / Done）

- **V1.0 初版可用闭环（`M0` – `M3`，已完成）**：
  - `M0`（`DRS-290`、`DRS-291`，Done）：架构/ADR 冻结、Workspace 地基、`NOTICE`、`deny.toml` 零 GPU/GPL 门禁与中央命令和弦总线。
  - `M1`（`DRS-292`、`DRS-293`，Done）：`rscode-theme`（`Dark/Light Modern` JSONC + Codicons/Seti）与 `rscode-workbench` 六区工作台及悬浮 Quick Input / 实时换肤。
  - `M2`（`DRS-294`、`DRS-295`，Done）：`ropey` 多光标缓冲、后台 `tree-sitter` 着色、`Frame::cell_*` 高性能代码视口、虚拟资源管理器与 `Cmd+P` / `Cmd+F`。
  - `M3`（`DRS-296`、`DRS-297`，Done）：`rscode-terminal` 彩色交互终端、`Cmd+Shift+F` 全局正则搜索替换、单实例会话恢复与 V1.0 纯 CPU 终验。
- **V1.1 代码智能跃迁（`M4`：`DRS-298`、`DRS-299`，已完成）**：原生 `stdio` LSP 客户端（`rscode-lsp`）、补全浮层、`zeno` 纯 CPU 波浪线联动 `PROBLEMS`、`F12` 跳定义、零 WebView 纯 CPU Hover 卡片与保存自动格式化。
- **V1.2 版本控制闭环（`M5`：`DRS-300`、`DRS-301`，已完成）**：基于 `git` porcelain v2 子进程的 Source Control 面板、`Frame::cell_*` + `zeno` 贝塞尔连接带纯 CPU 双栏同步滚动 Diff 视图与外部文件修改冲突守护。
- **V1.3 进阶重构、任务与桌面可安装包底座（`M6`：`DRS-302`、`DRS-308`，已完成）**：LSP 跨文件重命名预览（`F2`）、Quick Fix 代码动作（`Cmd+.`）、全局符号搜索（`Cmd+T`）、`.vscode/tasks.json` 任务运行器，以及 `cargo xtask dist` 三端安装包、Windows 双模 CLI 垫片与 Linux `glibc 2.28` 构建底座。
- **V1.4 声明式 `.vsix` 生态直读（`M7`：`DRS-303`、`DRS-304`，已完成）**：`rscode-vsix` 零 JS 解包引擎、`open-vsx.org` 扩展商店面板、`tree-sitter` + 纯 Rust `syntect (default-fancy)` 双轨语法高亮，原生直装社区主题、图标、Snippets 与长尾语言包。
- **V1.5 纯 CPU 预览与原生调试（`M8`：`DRS-305`，已完成）**：零 WebView 纯 CPU Markdown / SVG 实时分屏预览 + 无头 `rscode-dap` 原生 `stdio` 调试面板（断点、调用栈、变量树、单步执行）。
- **V2.0 三层漏斗插件系统、远程开发与正式签名发行（`M9`：`DRS-306`、`DRS-307`、`DRS-309`，已完成）**：无头 `rscode-ext-host`（`extension.toml` 工具桥接 + 纯 Rust `wasmi` 字节码能力沙箱 + 纯 CPU 语义 UI API）、静态单文件 `musl` `rscode-server` SSH 远程开发模式（`--remote ssh://...`），以及 macOS Developer ID 公证、Windows Authenticode 签名、包管理器分发与 Ed25519 原子更新校验。
- **V2.1–V2.5 `Code - OSS 1.151.1` 桌面体验全面对齐（`M10` – `M14`，全部已完成 / Done，详见 `docs/ADR-0004-v2-1-modern-ui-settings-layout-and-context-ux.md`）**：
  - `M10 [V2.1]`（`DRS-311`、`DRS-312`，Done）：分栏关闭闭环、2Hz 零空转光标闪烁与脏组确认流；全局动态键位暖态 Tooltip 与 8 大 `WhenExpr` 右键菜单。
  - `M11 [V2.2]`（`DRS-313`–`DRS-315`，Done）：`jsonc-parser` 无损 CST 四层级联首选项与三级诚实分级门禁、全管线运行期热重连（含 `editor.wordWrap`）与零假开关 `Cmd/Ctrl+,` `Settings Editor`。
  - `M12 [V2.3]`（`DRS-316`、`DRS-317`，Done）：默认 `Dark/Light 2026` 主题与第三方 `.vsix` 回退推导；`ShellMetrics` 双密度圆角卡片壳层与自定义 `WorkbenchSash`。
  - `M13 [V2.4]`（`DRS-318`、`DRS-319`，Done）：动态 `Rect` 去硬编码与 `layout.rs` 六轴四序矩形切分；对侧副侧边栏、视图容器跨栏迁徙与快捷布局浮层。
  - `M14 [V2.5]`（`DRS-320`–`DRS-322`，Done）：顶栏 Command Center 导航胶囊与全前缀 Quick Access；磁盘 `keybindings.json` 热加载与 `Cmd+K Cmd+S` 录制面板；纯净隔离态 Vanilla VS Code 黄金对标流水线（`cargo xtask parity-report`）与终端/搜索/扩展三大面板精修。
- **V2.6–V2.8 零返工 1:1 视觉门禁、跨平台菜单栏、通知中心与多根目录工作区（`M15` – `M17`，全部已完成 / Done，详见 `docs/ADR-0005-zero-rework-1-to-1-ui-menubar-notifications-and-multi-root.md`）**：
  - `M15 [V2.6]`（`DRS-323`–`DRS-325`，Done）：`Code - OSS 1.151.1` DOM 度量契约与 `vsc_ui` 锁死原语库、`1px` 几何断言门禁；Modern 标签/Panel 胶囊/顶栏/活动栏 Hover/Sash 延迟线与投放蒙层/Seti 目录修复；Status Bar 全条目点击选择器与居中可滚动 `Customize Layout`。
  - `M16 [V2.7]`（`DRS-326`–`DRS-327`，Done）：macOS 原生 `NSMenu`（隔离 `objc2` 桥接层）与 Win/Linux 标题栏八大菜单及 `window.menuBarVisibility`；右下角状态栏铃铛、悬浮进度 Toast 栈与全局 `Notifications Center`（打通 LSP `window/showMessage*` 与 `$/progress`）。
  - `M17 [V2.8]`（`DRS-328`–`DRS-330`，Done）：`VscPaneStack` Explorer 默认垂直手风琴栈（`Folders` / `Outline` / `Timeline` + 可选 `Open Editors`）；无头 `MultiRootWorkspace`、`.code-workspace` JSONC CST 无损读写与五层 `Folder` 级联；多根目录树、同名标签消歧、多仓 `SOURCE CONTROL PROVIDERS`、`Settings Editor` `Folder` 页签与 `LspSupervisor` `workspace/didChangeWorkspaceFolders` 零重启热挂载（并完成 `supervisor.rs` 模块化出清与 `v0.2.8` 升版）。
- **V2.9 反作弊活体真源、零 `cpui` 原生皮肤清零与双边像素差分门禁（`M18`：`DRS-331`–`DRS-335`，全部已完成 / Done，详见 `docs/ADR-0006-v2-9-anti-cheat-live-electron-truth-zero-cpui-skin-and-visual-diff-gate.md`）**：
  - `M18 [V2.9]`（`DRS-331`–`DRS-335`，Done）：Playwright `_electron.launch` 活体真源（`specs/vscode-1.151.1-live-dom.json` + 48 张 SHA-256 锁定黄金裁剪图）；~95 项 `WorkbenchColors -> VscPalette` 直通车；10 类 `cpui` 有皮肤原语全仓清零（`VscTextInput`、35px 对称 Command Center、悬停提亮 `VscFloatingMenu`）；`cargo xtask visual-audit` 双边 RGB 色板 + `1px` BBox + 区域 SSIM 门禁（`v0.2.9`）。
- **V3.0 Open VSX 零 JS 语言包 NLS、本机 VS Code 一键迁移与 638 单元机读覆盖率账本（`M19`：`DRS-336`–`DRS-339`，全部已完成 / Done，详见 `docs/ADR-0007-v3-0-openvsx-nls-language-packs-coverage-ledger-and-vscode-import.md`）**：
  - `M19 [V3.0]`（`DRS-336`–`DRS-339`，Done）：`rscode-vsix::localization` + `rscode-workspace::nls` 稳态零分配 `NlsCatalog`；全工作台 NLS 接入、`Configure Display Language` 热切换与 `cargo xtask nls-audit`（`>= 95%`，`unreferenced=0`）；`Preferences: Import from VS Code, Cursor or VSCodium…` 跨平台无损迁移向导（`rscode-workspace::import` + `rscode-workbench::settings_import`）；机读 `specs/vscode-1.151.1-coverage-ledger.toml`（638 真实上游单元，`cargo xtask ledger-check` 零断链）+ `explorer.compactFolders`、树 `TypeNavigation`（`800ms`）/ `Cmd/Ctrl+Alt+F` 筛选浮层与 `Local History`（驱动 `TIMELINE`，升版 `v0.3.0`）。
  - `M20 [V3.1]`（`DRS-340`–`DRS-344`，Done）：18 类 `cpui` 视觉包装器全封禁（`VscScrollArea` / 暖态 `VscHoverTooltip` / `VscBadge` / 单键拆分 `VscKeybindingLabel`）及 `IsolatedWidgetApp` 清零；42 帧 × 3 模式（126 帧）双端交互对拍剧本与 Playwright 真机黄金图集（`specs/ui-pairs/`）；Modern UI 凹肩连通标签栏、Activity Bar 圆角竖卡、顶栏 `TitleBarContext` 右键菜单与 `VscFloatingMenu` 贴边分割线/子菜单 `250ms` 斜向安全三角走廊；`QuickInput` 字符级高亮 + 行尾 `⚙` 齿轮 + macOS 单键拆分键帽 + `Close All Editor Groups`/`Close All Editors`、全局 `FocusZone` 三态聚焦/失焦退色与 Explorer 目录头 4 图标悬停工具栏；废除 `glyph_interior_mask` 涂抹遮罩并落地两层诚实无掩码门禁（`v0.3.1`）。
  - `M21 [V3.2]`（`DRS-346`–`DRS-352`，Done）：`scripts/ref-dump/` 活体真源倾倒（`specs/vscode-1.151.1-ref/*.json`）与单表 `MenuRegistry`、永久封禁 `rscode-baseline`、真物理并排分屏终端 `TerminalSplitGroup`、五大活动栏面板 1:1 重铸、命令面板/快捷键表清退原始 ID 并落地 `1.151.1` 浮动模态 `Settings`/`Keyboard Shortcuts` 壳层（`1024×612`、`35px` 顶栏 `[Open JSON | Dock to Editor | Maximize | ×]`、居中 `Define Keybinding` 录制器）；对齐 `Dark/Light 2026` 托盘色 `#191A1B`/`#FAFAFD`、`4px` 外边距、`8px` 复合 `ActivityBar+SideBar` 卡片与 `EDITOR_PAD_TOP = 0.0`；焊死四支柱 `180/180`（`60 × 3`）`1280×800` 活体 Electron 硬门禁（`min=0.43%`, `med=5.61%`, `max=34.84%`，升版 `v0.3.2`）。
  - `M22 [V3.3]`（`DRS-353`–`DRS-355`，Done）：侧栏列表行 `4px` 水平内缩、修改目录 `•` 圆点装饰、一致树缩进导轨、Modern `8px` 内缩手风琴分隔线、`12px` 输入/提交边距；`20px` 侧栏标题栏留白、Modern 命令中心左对齐去放大镜、宽松标签与尾随 `⋯`、`16px` 面包屑、`28px` 状态栏 `pb(4)`、拆分独立 `panel_tab_bar.rs`、底栏 `8px/12px` 与终端 `10px/8px` 内边距；浮动模态顶栏分隔与底边、`Settings` 全宽搜索/内缩 TOC、`Keyboard Shortcuts` `26px` 行边距；Pass 5 四支柱 `180/180` 收敛（`min=0.44%`, `med=5.49%`, `p95=15.82%`, `max=29.22%`）并向下棘轮收紧 Pillar 4 上限（中位数 `<= 6.0%`，`FloatingModalPrefs <= 32.5%`，升版 `v0.3.3`）。
  - `M23 [V3.4]`（`DRS-356`–`DRS-359`，Done，详见 `docs/ADR-0011-v3-4-vscode-src-direct-porting-macos-cua-pair-auto-diff-and-immutable-gate-lock.md`）：本地只读挂载 `$VSCODE_SRC`（`Code - OSS 1.151.1` MIT）直接移植 `.css`/`.ts`/`.test.ts`；构建 macOS 真机双窗口 `CGEvent` 物理输入驱动与 `CGWindowID` 独立抓图 + 连通域自动差异切片器（`scripts/macos-cua-pair/` + `cargo xtask cua-pair`）；彻底清除测试 `h.app.*` 状态注入后门与全宽代码/终端行遮罩；Wave 4 修复 Modern `32px` 标签接缝、`fw_16` 真实点击对齐、Toast Hover `.monaco-list-row:hover` 合成（`07_04` `88.96% → 8.99%`）、`VscSelect` `#297AA0` 列表焦点填充及 `sash.rs` 拖拽捕获，`180/180` 实测 **`median=4.00%` / `p95=12.95%` / `max=16.13%`** 并陡降棘轮上限（中位数 `<= 4.3%`，`PanelSplitTerminal <= 12.0%`，`FloatingModalPrefs <= 17.0%`），以 `scripts/gate-lock.sha256` 封存 4 份不可变门禁文件并发布 `v0.3.4`（4 项跨引擎残差诚实延后至 `M24`）。
  - `M24 [V3.5 Backlog]`（`DRS-360`–`DRS-366`，Done，`v0.3.5`，详见 `docs/ADR-0012-v3-5-144-crop-zero-blindspot-hard-gate-dom-geometry-contract-and-full-workbench-1to1-parity.md`）：针对 `v0.3.4` 审计暴露的局部切片 `0/126` 失守与 6 大显性 UI 偏差，落地四把零逃逸机械锁——强制 `$VSCODE_SRC` 落盘只读校验、补齐 Suite `08` 将局部无掩码切片扩至 `144/144`（`48 × 3`，含 Search Replace 头、SCM `26px` 单行自适应框与 `[✓ Commit | ▾]` 分体按钮、Extensions `42×42` 真实 PNG/SVG 位图图标、Debug 面板、Classic/Modern Tab Hover 内缩胶囊与 `0px` 位移、底栏 `22px` 内缩胶囊）独立 `<= 0.5%` 生死线、`1.0px` 活体 DOM 盒模型与 `2/255` 色板硬断言（拔除 `modern.rs` `28%` 纯黑混色）、失败自动输出三联诊断图（Triptych PNG）以及协调层 SHA-256 冻结防篡改门禁，收官发布 `v0.3.5`。
  - `M25 [V3.6]`（`DRS-375`–`DRS-379`，Done，`v0.3.6`，详见 `docs/ADR-0013-v3-6-honest-cross-engine-baseline-and-nine-deterministic-desktop-fixes.md`）：正式追认并固化 `ADR-0012 Route B` 跨渲染引擎物理容差基线（保留双侧紧墨迹 `1px` AA 环、`MAX_FG_PEAK_DELTA = 30` 与文本密集整窗 `1.6%–2.5%` 物理上限，彻底消除纯 CPU `skrifa+zeno` 对战 macOS `CoreText` 的物理死锁），并以毫秒级确定性单测/几何/Token 状态断言一次性清零 macOS 真机实测暴露的 9 项 UI 与交互缺陷（终端 `+` `22×22` 对称悬停热区、终端 `${process}` `zsh` 与 OSC `${sequence}` 标题分离、SCM `Graph` 头部垂直居中 + 全仓 `Codicon` 码位 100% 存在性门禁 + 后台 `git log` 纯 CPU 分支泳道图、Explorer 无尖角悬停与 `VscHoverTooltip` 同帧零跳变尖角、全局 `workbench.hover.delay` `1500ms` 按栏隔离 `HoverGroup`、底栏非激活 Tab Hover 隐藏两侧 `|` 分割线与对称间距、Explorer 固定列宽图标槽目录/文件同轴对齐、桌面端 `SF Pro` 统一激活与平台默认等宽字号、状态栏 `statusBarItem.hoverForeground` 悬停文字提亮），收官发布 `v0.3.6`。

## 八、V4.0 路线 B 战略收敛：`2026 Modern UI` 去脆弱化、全自由布局矩阵门禁与半成品模块诚实冻结（`M32` / `ADR-0014`）

在完成 `M0–M29` / `M31`（`v0.3.6`）功能铺设与 `M30` 跨引擎像素对拍实验后，项目在 `V4.0`（`M32`，详见 `docs/ADR-0014-v4-0-modern-pill-defragilization-free-layout-matrix-and-honest-feature-freeze.md`）正式确立 **“不与浏览器拼 CSS 黑魔法截图，深耕纯 CPU 现代圆角美学与 VS Code / Cursor 肌肉记忆自由流”** 的路线 B 定稿架构：

1. **`2026 Modern UI` 去脆弱化（对称 `Modern Pill` + 纯净无尾浮层）**：
   - 保留 `ModernDefault` 悬浮圆角分层卡片（`4px` 间距、`8px` 圆角、`1px` `card_border`、左右自动镜像的 `ActivityBar + PrimarySideBar` 一体式复合卡片）及 `ModernCompact` / `Classic` 模式。
   - 编辑器与面板选项卡在 Modern 模式下全面统一为四圆角对称内缩胶囊（`Modern Pill`），彻底移除双圆裁剪凹肩（`concave_shoulder`）、跨帧相邻 `:hover` `|` 分割线隐藏与亚像素借位；物理移除 `vsc_ui/tooltip/glass.rs` CPU 高斯模糊与 `render_caret` 旋转菱形尾巴，统一为 `1500ms`/`500ms` 延迟、视口四边自适应防遮挡（完美支持右置/顶置/底置活动栏）的纯净圆角浮层。
2. **零硬编码与 100% `.vsix` 声明式生态兼容**：
   - 几何组件严禁硬编码业务颜色与写死图标；100% 动态消费内置及第三方 `.vsix` 颜色主题（含缺失 2026 令牌自动对比度派生）、文件图标主题、产品图标主题、`tree-sitter + syntect` 双轨语法、Open VSX 语言包 NLS 与 `settings.json` / `keybindings.json`。
3. **100% 保留六轴自由 `Customize Layout` + 多布局组合矩阵门禁**：
   - 完整保留 `SideBar(Left/Right)`（契合 Cursor 右置资源管理器习惯）、`ActivityBar(Default/Top/Bottom/Hidden)`、`SecondarySideBar`、`Panel(Bottom/Top/Left/Right)` × `Alignment(Center/Justify/Left/Right)` 与跨栏 `Move View` 自由拖拽。
   - 退役 324 帧黄金截图与 `rokartur` 240 分钟 CI 像素对拍作业，以毫秒级纯 Rust `v4_layout_permutation_matrix_gate` 遍历 `>= 48` 种布局组合 × 3 套主题/图标配置，硬性断言零重叠、恒定 `4px` 卡片间隙、Sash 可命中零遮挡与四边 Tooltip 零越界。
4. **半成品次级 UI 诚实冻结**：
   - 移除空壳 `Ports` 面板标签；保留底层无头 `rscode-dap` / `rscode-ext-host` / `rscode-server` Crate，通过 `workbench.experimental.enableFrozenViews`（默认 `false`）默认隐藏未打磨闭环的 `RunAndDebug`、`DebugConsole`、`Remote SSH` UI 与 `wasmi` 动态 `ExtensionTree` UI，使出厂界面纯粹聚焦 **4 大核心侧边栏（Explorer / Search / Source Control / Extensions）+ 3 大核心面板（Problems / Output / Split Terminal）** 的极致顺手体验。
