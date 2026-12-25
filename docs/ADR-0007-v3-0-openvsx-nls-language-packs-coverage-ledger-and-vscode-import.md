# ADR-0007：V3.0 Open VSX 官方语言包零 JS 直读（NLS）、本机 VS Code 一键无损迁移与上游 442 模块覆盖率对标账本

- **状态**：已采纳（Accepted）
- **日期**：2026-12-25
- **关联项目与里程碑**：Linear `P-DRS-15`（`rscode`）— `M19 [V3.0]`（`DRS-336`–`DRS-339`，共 1 个里程碑、4 个原子 Issue）
- **参考基线**：`B4` `Code - OSS 1.151.1`（`MIT`）与 `B3` `rokartur/rscode`（`Apache-2.0`，仅吸收其零重依赖的 NLS 映射清单方法论、442 模块对标账本机制、高频纯 CPU 交互细节与本机配置迁移体验）
- **决策者**：Drswith

## 一、背景与架构选型动因

在推进 `M18 [V2.9]`（`ADR-0006`）像素级视觉清零的同时，对照同为 `Apache-2.0` 协议的 `B3` 参考基线（`rokartur/rscode`）与日常主力开发需求，`Drswith/rscode` 还存在三项高价值产品力缺口：

1. **多语言界面（NLS）尚未打通**：当前全仓工作台菜单、命令面板、设置编辑器与右键菜单均为英文硬编码。而 VS Code 官方发布的 16 国语言包（如简体中文 `MS-CEINTL.vscode-language-pack-zh-hans`）在 `open-vsx.org` 上本质是**100% 纯静态 JSON 字典 `.vsix` 包（零 JS 代码执行）**，与我们 `ADR-0002` 的 **Tier-1 零 JS 声明式 `.vsix` 直读架构**天然契合，无需自行维护一行人工翻译即可获得与官方完全一致的多语言术语体系。
2. **缺少零摩擦冷启动迁移通道**：首次从 VS Code / Cursor / VSCodium 切换到 `rscode` 的用户希望一键继承本机现成的 `settings.json`、`keybindings.json`、代码片段、界面布局习惯以及对应的主题、图标包和中文语言包。
3. **缺少面向 `Code - OSS 1.151.1` 全模块树的机读覆盖率总账**：需要借鉴 `B3` 将上游 `src/vs/` 拆分为 **442 个可验证单元 + 显式剔除单元**并逐行绑定自动化测试的 `ledger` 机制，系统性识别并补齐适合纯 CPU 架构的高频体验细节（如 `explorer.compactFolders` 紧凑单子目录合并、列表首字母输入跳转/过滤 `TypeNavigation`、`TIMELINE` 内的 `Local History` 本地保存历史快照）。

## 二、四大核心架构决策与模块契约（`M19 [V3.0]`）

### 决策 A（`DRS-336`）：零 JS 官方语言包 `.vsix` 直读与稳态零分配 `NlsCatalog`

1. **`rscode-vsix::localization` 静态语言包解析器**：
   - 解析语言包 `.vsix` 内 `extension/package.json` 的 `contributes.localizations`（`languageId`、`languageName`、`localizedLanguageName` 及 `translations` 数组指向的 `translations/main.i18n.json`）；
   - 同时解析任意已安装第三方/内置声明式扩展目录下的 `package.nls.<locale>.json` 与回退 `package.nls.json`，自动替换 `contributes.{commands, menus, submenus, configuration, views, viewsContainers, keybindings}` 中的 `%key%` 占位符；
   - 支持 `{0}`、`{1}` 位置参数格式化与菜单助记符 `&&X` 解析（macOS `NSMenu` 自动剥离 `&&` 保留纯净文案，Win/Linux 自定义菜单栏提取助记键）。
2. **`rscode-workspace::nls` 语言优先级与只读快照**：
   - 语言解析优先级：CLI `--locale <tag>` > `~/.config/rscode/argv.json`（`"locale"`）> 操作系统首选语言（自动归一化 `zh-Hans* -> zh-cn`、`zh-Hant* -> zh-tw`）> 默认 `en`；
   - 语言包加载在后台线程一次性驻留为不可变 `Arc<NlsCatalog>`，`App::ui()` 通过编译期 `(module_path, nls_key, default_en)` 静态键实现 `O(1)` `&str` 借用读取，**稳态渲染帧严格保持 `0` 堆分配**。

### 决策 B（`DRS-337`）：全工作台 UI 位点 NLS 接通、`Configure Display Language` 热切换与 `xtask nls-audit`

1. **全界面位点接入上游标准 `(module_path, nls_key)`**：
   - 覆盖八大顶级菜单与子菜单（含 macOS 原生 `NSMenu` 实时重挂）、命令面板与 `Quick Access` 帮助前缀列表、8 大上下文右键菜单、侧边栏/底栏视图标题与空状态文案、状态栏提示与选择器、`Settings Editor` 分类树与设置项描述、`Keyboard Shortcuts` 表头与录制提示、全局通知与确认对话框；
   - 内置 `Configure Display Language`（`workbench.action.configureLocale`）命令：列出已安装语言与 Open VSX 官方热门语言包（`zh-cn`、`zh-tw`、`ja`、`ko`、`de`、`fr`、`es`、`ru` 等），选中未安装语言时后台自动从 `open-vsx.org` 下载解包对应官方 `.vsix`、以 `jsonc-parser` 无损更新 `argv.json` 并热替换当前窗口 `Arc<NlsCatalog>`。
2. **离线漏译审计门禁（`cargo xtask nls-audit`）**：
   - 静态扫描 `crates/rscode-workbench/src/` 与 `crates/rscode-workspace/src/` 注册表及菜单/面板构建器，核验核心 UI 位点与官方 `zh-cn` 语言包键值的命中覆盖率（目标核心固定文案位点命中率 `>= 95%`），杜绝新增硬编码裸英文 UI 标签漏接 NLS。

### 决策 C（`DRS-338`）：`Preferences: Import from VS Code, Cursor or VSCodium…` 本机一键无损迁移向导

- 首次启动且用户配置尚不存在时提供一次非侵入导入提示（记录 `settingsImport.offered`），并常驻命令面板 `Preferences: Import from VS Code, Cursor or VSCodium…`；
- 自动探测本机 macOS / Linux / Windows 下已安装的 `VS Code`、`VS Code Insiders`、`Cursor`、`VSCodium` 用户目录，在顶部居中可勾选 `QuickInput` 中支持分项导入：
  1. **`settings.json`**：JSONC CST 无损合并（自动剔除按设计不实现的 AI / 遥测私有键，保留用户注释）；
  2. **`keybindings.json`**：去重合并自定义快捷键与 `-command` 解绑规则；
  3. **`snippets/*.json`**：增量导入用户代码片段；
  4. **扩展、主题、图标与语言包**：扫描源编辑器 `extensions/extensions.json`，后台并发向 `open-vsx.org` 匹配安装兼容的 Tier-1/Tier-2 扩展（含主题、图标包、`zh-cn` 等语言包、语法高亮与 `extension.toml` 语言服务），对 Open VSX 未收录的本地纯声明式主题/语法包支持离线洁净导入（剥离源编辑器私有 `__metadata`），并在到账后立即激活对应 `colorTheme`、`iconTheme` 与 `locale`；
  5. **最近打开列表与布局偏好**：迁移本地 `file://` 最近打开目录/工作区及用户级布局定制（侧栏位置、视图迁徙、状态栏显隐），**严禁**拷贝任何云账号 Token、密码钥匙串或未确认的受信任发布者豁免列表。

### 决策 D（`DRS-339`）：上游 442 模块机读覆盖率账本与三大纯 CPU 高频细节补完

1. **机读对标账本（`specs/vscode-1.151.1-coverage-ledger.toml` + `cargo xtask ledger-check`）**：
   - 对照上游 `Code - OSS 1.151.1` 模块目录建立全量跟踪表，每个单元显式标记为四态之一：`verified_1_to_1`、`pure_cpu_semantic_equivalent`、`excluded_by_adr`（如 WebView / JS 宿主 / AI / 遥测，必须指向具体 ADR 条款）、`open_gap`；
   - 凡标记为 `verified_1_to_1` 或 `pure_cpu_semantic_equivalent` 的行，必须绑定仓内真实存在的测试函数名；`cargo xtask ledger-check` 在 CI 中交叉扫描测试源码与账本，测试缺失或统计不一致直接阻断门禁。
2. **三大高频纯 CPU 体验缺口一次性补完**：
   - **`explorer.compactFolders`（默认开启）**：单子目录链自动折叠为 `a / b / c` 单行渲染，支持逐段悬停下划线、`Left / Right` 键盘切段焦点以及针对命中父段的新建/重命名/右键菜单操作；
   - **列表首字母输入跳转（`TypeNavigation`）与 `Cmd/Ctrl+Alt+F` 树内过滤高亮**：Explorer 与快捷键表格支持直接敲击字母瞬时定位匹配行（`800ms` 自动重置词缓冲），`Cmd/Ctrl+Alt+F` 呼出树内右上角迷你筛选浮层（支持 `Highlight` 高亮匹配字符 + 折叠目录计数徽标 / `Filter` 仅显示匹配路径双模切换）；
   - **`Local History` 本地保存历史（驱动 `M17` `TIMELINE` 窗格）**：每次保存脏缓冲区时由后台线程在 `User/History/<uri-hash>/` 写入时间戳快照与 `entries.json`（完整支持 `workbench.localHistory.{enabled, maxFileEntries, maxFileSize, mergeWindow, exclude}`），点击 `TIMELINE` 内历史条目直接打开纯 CPU 双栏 Diff 对比并支持一键恢复或重命名快照。

## 三、`M19 [V3.0]` 任务矩阵与前后置依赖链（`DRS-336`–`DRS-339`）

| 里程碑 | Linear Issue | 核心交付模块 | 前置依赖（`blockedBy`） |
| :--- | :--- | :--- | :--- |
| **`M19 [V3.0]`** | **`DRS-336`** `rscode-vsix` 官方语言包零 JS 直读（`contributes.localizations` / `package.nls`）与稳态零分配 `NlsCatalog` | `rscode-vsix/src/localization.rs`、`rscode-workspace/src/nls/` | `DRS-330`（纯无头，**可与 `M18` 并行**） |
| **`M19 [V3.0]`** | **`DRS-337`** 全工作台 UI 位点 NLS 汉化接入、`Configure Display Language` 在线安装切换与 `xtask nls-audit` 门禁 | `rscode-workbench`、`rscode/src/macos_menu/`、`xtask/src/nls_audit.rs` | `DRS-334`, `DRS-335`, `DRS-336` |
| **`M19 [V3.0]`** | **`DRS-338`** `Preferences: Import from VS Code, Cursor or VSCodium…` 本机配置/快捷键/主题/语言包一键无损迁移 | `rscode-workspace/src/import/`、`rscode-workbench/src/settings_import.rs` | `DRS-335`, `DRS-336` |
| **`M19 [V3.0]`** | **`DRS-339`** 上游 442 模块机读覆盖率账本（`xtask ledger-check`）与紧凑目录、树内筛选、`Local History` 纯 CPU 补完 | `specs/vscode-1.151.1-coverage-ledger.toml`、`explorer/`、`local_history/` | `DRS-335`, `DRS-337` |

## 四、合规、安全与架构红线不变量

1. **严格坚守纯 CPU 与零重型运行时红线**：吸收 `B3` 经验仅限其 `Apache-2.0` 工程方法论、上游模块映射与静态语言包机制；**严禁**引入 GPUI、Metal/DirectX/Vulkan、Bun/Node、系统 WebView、Zig `libghostty-vt`、C 语言 `onig` 或 `rusqlite`。所有在线语言包与迁移扩展检索下载**唯一允许对接 `open-vsx.org`**。
2. **零主线程阻塞与零稳态分配**：语言包 JSON 解析、本机外部编辑器目录扫描、Open VSX 批量安装与 `Local History` 快照落盘全部运行在后台 `std::thread` 工作线程；`NlsCatalog` 在 `ui()` 中只读借用，静止帧维持 `0` 堆分配（`m3_steady_zero_alloc`）。
