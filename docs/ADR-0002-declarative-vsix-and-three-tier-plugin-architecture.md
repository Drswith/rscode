# ADR-0002：采用零 JS 声明式 `.vsix` 双轨兼容引擎与三层漏斗插件架构（M7 & M9）

- **日期**：2026-12-24
- **状态**：Accepted（远期演进蓝图，关联 Linear `P-DRS-15` `M6`–`M9` Backlog）
- **决策者**：Drswith

## 1. 背景与问题陈述

在完成 `M0`–`M4`（V1.0 核心编辑器 + V1.1 原生 `stdio` LSP）并推进 `M5`（V1.2 Git SCM 与双栏 Diff）之后，`rscode` 面临两个决定长期生态上限的核心架构问题：

1. **如何低成本复用庞大的 VS Code 社区资产（主题、图标、代码片段与数百种长尾语言高亮）？**
2. **插件系统应当如何设计？是否应当像 `rokartur/rscode` 一样捆绑 Node/Bun 跑原版 JS 插件，或内嵌轻量 JS 引擎（如 QuickJS），还是采用 WebAssembly 沙箱？**

同时，任何扩展方案都不得破坏 ADR-0001 确立的四项硬红线：**100% 纯 CPU 软件渲染（零系统 WebView / 零 GPU 合成进程）、单文件极小体积（25 MB 量级）、宽松协议洁净（零 GPL 传染，不触犯微软商标与官方 Marketplace 服务条款）、以及主线程零阻塞与 `#![forbid(unsafe_code)]` 安全边界**。

## 2. 备选方案评估

| 评估维度 | 方案 A：Node/Bun 兼容 `vscode.*` API | 方案 B：仅内嵌 QuickJS 尝试直跑原版插件 | 方案 C（选定）：声明式 `.vsix` 直读 + `extension.toml` + `wasmi` 三层漏斗 |
| :--- | :--- | :--- | :--- |
| **二进制体积增量** | `+60 ~ 90 MB` | `+0.6 ~ 1.2 MB` | **`M7` 声明式层 `< 1.5 MB`；`M9` `wasmi` 解释器仅 `+0.4 MB`** |
| **原版主题 / 图标 / 语法兼容度** | 100% | 仍需单独写 JSON/TextMate 解析器 | **100% 原生直读 Open VSX `.vsix` 静态资产（零 JS 执行）** |
| **原版带代码 JS 插件兼容度** | 高（但插件 WebView 会拉起浏览器 GPU） | **几乎不可行**（QuickJS 缺少 Node `fs`/`net`/`child_process` 标准库） | 通过 `extension.toml` 降维覆盖 95% LSP/DAP 启动胶水；定制逻辑走 Wasm/脚本沙箱 |
| **内存安全与 `#![forbid(unsafe_code)]`** | 外部大型 C++ 运行时，无细粒度沙箱 | `quickjs-ng` 为 C 实现，引入 C FFI `unsafe` | **`rscode-vsix`、`syntect(default-fancy)` 与 `wasmi` 均为 100% 纯安全 Rust** |
| **纯 CPU 渲染红线一致性** | 违背（依赖系统 WebView） | 取决于宿主 API | **100% 坚守（严禁 HTML/DOM WebView，仅暴露纯 CPU 声明式语义 UI API）** |

## 3. 核心架构决策

### 决策 A（`M7` 落地）：建立零 JS 声明式 `.vsix` 直读层与 `tree-sitter` + `syntect` 双轨高亮引擎
1. **中立扩展源红线**：内置商店客户端**仅对接 Eclipse 基金会运营的 `open-vsx.org` REST API** 或读取本地 `.vsix` 文件，严禁在源码中连接 `marketplace.visualstudio.com`，彻底规避微软 Marketplace 服务条款限制。
2. **零代码静态消费 `.vsix`**：`rscode-vsix` 将 `.vsix` 作为标准 ZIP 解包，仅读取 `extension/package.json` 中的声明式贡献点（`themes`、`iconThemes`、`productIconThemes`、`languages`、`grammars`、`snippets`、`keybindings`），忽略 `main` / `browser` JS 入口，做到零脚本执行、零常驻内存负担。
3. **双轨语法高亮（零 C Oniguruma FFI）**：
   - 第一轨（内置核心语言）：继续使用 `tree-sitter` 提供增量 AST 高亮、语法折叠与符号面包屑；
   - 第二轨（任意 `.vsix` 长尾语言）：采用纯 Rust `syntect`（关闭默认 C `onig` 特性，强制启用纯 Rust `default-fancy` 正则后端，`MIT` 协议）直接加载 `.tmLanguage.json`，与 `rscode-theme` 共用同一套 TextMate Scope 着色匹配器。

### 决策 B（`M7`–`M8` 落地）：用声明式 `extension.toml` 替代 95% 语言/调试插件的启动胶水
- 针对第三方语言服务器（LSP）、格式化器与调试适配器（`M8` `rscode-dap`），定义简洁的 `extension.toml` 清单描述文件类型绑定、本机 `PATH` 探测名、GitHub Releases 跨平台下载模板、`stdio` 启动参数与默认 `initializationOptions`，免除为接入新语言工具链而编写命令式代码。

### 决策 C（`M9` 落地）：构建基于纯 Rust `wasmi` 的微内核扩展宿主（`rscode-ext-host`）与纯 CPU 语义 UI 协议
1. **以纯 Rust `wasmi` WebAssembly 解释器为标准动态扩展底座**：相比带 Cranelift JIT 的 `wasmtime`（`+8~12 MB`），纯解释型 `wasmi`（`MIT OR Apache-2.0`）二进制增量仅约 `400 KB` 且 100% 纯安全 Rust；插件运行于独立后台工作线程，受显式路径/进程能力白名单（Capability Sandbox）与 Fuel 步数配额约束，永不卡死 UI 主线程。
2. **可选 Feature-gated 本地脚本层**：如后续需支持免编译用户本地配置脚本（如 `~/.config/rscode/init.js`），仅作为可选 Cargo feature 在独立隔离子crate中封装 `rquickjs`，不污染默认纯 Rust 安全基线。
3. **纯 CPU 语义 UI 边界**：插件宿主 API 仅允许操作无头文档事务与声明式语义 UI（注册 `CommandId`、QuickPick 列表、侧边栏虚拟 `TreeView` 数据源、StatusBar 项、编辑器行内虚拟注解与纯 CPU Markdown 卡片），**永久禁止开放任意 HTML/DOM WebView**。

## 4. 演进节奏与验收护栏

- **里程碑依赖序**：在 `M5`（V1.2 Git & 双栏 Diff）收官后，依次按 `M6`（V1.3 进阶 LSP 重构与 Tasks）→ `M7`（V1.4 声明式 `.vsix` + `syntect` 双轨高亮 + Open VSX）→ `M8`（V1.5 纯 CPU MD/SVG 分屏预览 + `rscode-dap`）→ `M9`（V2.0 `rscode-ext-host` 三层漏斗沙箱 + `rscode-server` SSH 远程开发）推进。
- **静态门禁持续生效**：所有新增无头 Crate（`rscode-vsix`、`rscode-dap`、`rscode-ext-host`、`rscode-server`）必须纳入 `architecture_dag_gate.rs` 的 `#![forbid(unsafe_code)]` 与零 `cpui*` 依赖扫描，并通过 `cargo deny check licenses bans`。
