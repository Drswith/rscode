# ADR-0001：锁定纯 CPU 双层绘制管线、六大参考基线与零 GPU/GPL 静态门禁

- **日期**：2026-12-24
- **状态**：Accepted（关联 Linear `P-DRS-15` / `DRS-290` / `DRS-291`）
- **决策者**：Drswith

## 1. 背景与问题陈述

我们需要构建一款启动极快、内存占用极低、交互与审美 100% 契合 VS Code 肌肉记忆的轻量级 Rust 代码编辑器（`Drswith/rscode`，`Apache-2.0`），同时面临四项关键工程约束：

1. **渲染路线约束**：计划采用纯 CPU 软件渲染以保证跨平台一致性、低显存/内存开销与远程 X11/轻量桌面环境兼容性，不能混入 GPU 渲染管线或系统 WebView。
2. **上游协议断代风险**：`DEEIX-AI/Winc` 从 `v0.2.0`（PR #634，提交 `be2eb96ce63319ca27cc8719e960d9a5c0026040`）起切换为 `GPL-3.0-or-later`，且其从 `winc-render` 迁移至 `cpui-render` 的改造及后续 `v0.2.441` 的 LSP 模块均位于 GPL 提交区间内。
3. **习惯与审美偏差**：Winc `< 0.2.0` 的 GUI 层（`winc-app`）默认绑定 JetBrains `Preset::Idea` 快捷键、ToolWindow 布局与硬编码 Darcula “墨蓝”色板。
4. **避免过度工程化**：`rokartur/rscode` 为兼容全量 VS Code JS 插件引入了 Bun/Node 扩展宿主、系统 WebView、Zig `libghostty-vt` 与双 Wasmtime 运行时，违背轻量化初衷。

## 2. 核心架构决策

### 决策 A：锁定 `DEEIX-AI/cpui` `=0.4.3` 构建 100% 纯 CPU 双层绘制架构
- 外壳控件使用 `cpui = "=0.4.3"` 即时模式组件，高频字符矩阵（代码编辑器、终端、V1.2 双栏 Diff）使用 `ui.custom_area` + `cpui-render = "=0.4.3"` 的 `Frame::cell_*` 原语直绘。
- **版本精确锁定**：严禁降级至 `0.4.1`/`0.4.2`（这两个版本曾短暂包含 Windows D3D11/DXGI 交换链代码，已在 `0.4.3` 提交 `9b81701b` 中彻底删除并回归纯 GDI `softbuffer`）。
- **静态封禁 GPU 与 WebView**：通过 `deny.toml` 的 `[bans]` 规则在编译期显式阻断 `wgpu`、`glow`、`ash`、`vulkano`、`metal`、`d3d12`、`vello`、`skia-safe`、`femtovg`、`wry`、`webkit2gtk`、`webview2-com`、`objc2-web-kit`。

### 决策 B：确立六大锁定参考基线与 Winc `v0.1.970` 物理隔离边界
- 对 `DEEIX-AI/Winc` 的源码级参考最高封顶于最后一个 `Apache-2.0` 标签 **`v0.1.970`**（`b16b8282d8cbdbe6b7a2ec3e5e1d893231bf9fdf`；绝对上限不超过 PR #634 前最后一个 `dev` 提交 `d92e169e1ad59ee0512ce444d9adfd29a1ac541d`）。
- 仅参考 `v0.1.970` 中的无头基础设施（`winc-core`、`winc-pty`、`winc-search`、`winc-watch` 及 `winc-editor` 无头文档/目录树层），彻底丢弃 `winc-app`、`winc-render` 与 `winc-syntax`；V1.1 的 `rscode-lsp` 100% 基于 MIT `lsp-types` 原创实现。
- 主题与图标直接消费宽松协议上游标准资产：`microsoft/vscode` `1.151.1`（`MIT`）、`microsoft/vscode-codicons` `v0.0.46-61`（`CC-BY-4.0` + `MIT`）、Seti UI / Catppuccin / Material Icon Theme（`MIT`），所有版权与署名统一登记于根目录 `NOTICE`。

### 决策 C：7-Crate 单向依赖 DAG 与自动化架构门禁
- 仅 `rscode-workbench` 与 `rscode` 允许依赖 `cpui*`；全部无头业务 Crate（`rscode-core`、`rscode-syntax`、`rscode-theme`、`rscode-workspace` 及后续 `rscode-lsp`）与顶层 UI/CLI Crate 均强制标注 `#![forbid(unsafe_code)]`，仅 `rscode-terminal` 内部受控封装 OS PTY 系统调用。
- 在 `rscode-workspace/tests/architecture_dag_gate.rs` 落地自动化架构门禁测试，每次 `cargo test` 自动扫描所有子 Crate 的 `Cargo.toml` 与根源码属性。

## 3. 影响与验收验证

- **正面收益**：在保持 `Apache-2.0` 洁净授权与 100% 纯 CPU 渲染的前提下，无头核心测试可在毫秒级无窗口运行，UI 控件无需重复造轮子，且天然兼容 VS Code 官方主题、图标与快捷键生态。
- **持续校验命令**：
  - `cargo check --workspace --all-targets`
  - `cargo test --workspace`
  - `cargo deny check licenses bans`
