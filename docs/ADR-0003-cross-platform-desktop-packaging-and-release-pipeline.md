# ADR-0003：采用 `cargo xtask dist` 原生三端桌面打包、双模 CLI 垫片与分阶段签名公证流水线

- **状态**：已采纳（Accepted）
- **日期**：2026-12-24
- **关联项目与任务**：Linear `P-DRS-15`（`rscode`）— `M6`（`DRS-308` 三端可安装包底座）与 `M9`（`DRS-309` 正式代码签名、Apple 公证、包管理器与自动更新）

## 一、背景与框架边界核查

1. **`cpui v0.4.3` 框架不含任何打包或更新器工具**：
   - 经对上游 `github.com/DEEIX-AI/cpui`（`v0.4.3`，`Apache-2.0`）全仓 6 个 Crate 与发布工作流的源码审计确认：`cpui` 仅向 `crates.io` 发布 Rust 库；`cpui-desktop` 仅提供运行期系统集成原语（`SingleInstance` 单实例锁与启动参数转发、`GlobalShortcuts` 全局快捷键、`Tray` 系统托盘），不包含任何 `.app`、`.dmg`、`.msi`、`.exe`、`.deb`、`.rpm`、`.AppImage` 封装、图标资源注入、代码签名或自动更新模块。
2. **编辑器具备“桌面 GUI + 终端 CLI（`rscode <dir/file>`）”双模启动诉求**：
   - 与普通纯点击 GUI 应用不同，代码编辑器既要支持双击桌面图标无黑框启动、文件/目录右键与拖拽关联打开，又必须在终端内同步响应 `rscode .`、`rscode --version`、`rscode --help` 输出，且在 `M9` 还需额外产出零图形依赖的无头静态远端守护进程 `rscode-server`。

## 二、方案对比与架构决策

### 1. 打包编排选型：采用工作区内建 `cargo xtask dist` 为主方案

| 候选方案 | 覆盖格式与特征 | 弃用或选用理由 |
| :--- | :--- | :--- |
| **`cargo-dist`（`v0.32.0`）** | 擅长 CLI 归档、`.sh`/`.ps1` 安装脚本、`.msi` 与 GitHub Attestations；不支持 `.app`/`.dmg`/`.deb`/`.AppImage` | **不用于桌面 GUI 主程序**；仅在 `M9` 可按需复用于无头静态 `rscode-server` 二进制分发。 |
| **`cargo-packager`（`v0.11.8`）** | 支持非 Tauri 原生 GUI 的 `.app`/`.dmg`/WiX/NSIS/`.deb`/`.AppImage`；不支持 `.rpm` | 黑盒封装较厚，缺省携带 Tauri 体系假设，且不易精细控制 Windows `bin/` 双模 CLI 垫片与 `PATH` 隔离。 |
| **`cargo xtask dist` + 轻量纯宽松协议工具（采纳）** | macOS `Info.plist` + `hdiutil`；Windows `embed-resource` + WiX `.msi` / NSIS `.exe` + `portable.zip`；Linux `cargo-deb` + `cargo-generate-rpm` + `.AppImage` + `.tar.gz` | **100% `MIT`/`Apache-2.0` 宽松依赖、纯 Cargo 驱动、零外部框架黑盒**，与上游 `Winc v0.1.970`（`Apache-2.0`）验证过的多端发行路线完全一致，可精确掌控四大平台级细节。 |

### 2. 三大桌面平台工程红线与避坑规范

1. **Windows（`10+`，`x86_64` / `aarch64` MSVC）—— GUI + CLI 双模垫片分离与 `PerMonitorV2`**：
   - **双模启动架构**：主程序 `rscode.exe` 在非 Debug 构建启用 `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` 消除双击启动时的 `cmd.exe` 黑框闪烁。由于 Windows 父终端不会等待 GUI 子系统进程退出（单靠 `AttachConsole(ATTACH_PARENT_PROCESS)` 会导致输出与提示符乱序交错），安装包必须将 `rscode.exe` 置于应用主目录且**不直接写入 `PATH`**，而在 `bin/` 子目录提供极薄的控制台启动垫片（`bin\rscode.com` 控制台子系统转发器或 `bin\rscode.cmd`，并附 LF 换行的 `bin/rscode` 供 WSL 调用），仅将 `bin/` 加入 `PATH`。
   - **图标与高分屏 DPI Manifest**：在 `crates/rscode/build.rs` 中通过 `embed-resource`（`MIT`，弃用已停更的 `winres`）以运行期环境变量 `CARGO_CFG_TARGET_OS == "windows"` 判断注入 `.ico` 图标与 `PerMonitorV2` DPI 感知清单；按需随包附带新版本 `conpty.dll` 与 `OpenConsole.exe` 以规避旧版 Win10 ConPTY 转义缺陷。
   - **安装器约束**：提供 `portable.zip`、NSIS 用户级安装器（`setup.exe`）与 WiX 机器级 `.msi`（锁定永久不变的 `UpgradeCode`，且 `.wxs` 内 `ProductVersion` 严格剥离预发布后缀保持纯数字三段式）。
2. **Linux（`x86_64` / `aarch64`）—— 桌面端锁死 `glibc 2.28` 基线 vs 远端 `rscode-server` 静态 `musl`**：
   - **严禁桌面端使用静态 `musl`**：`cpui` / `winit` 在 Linux 运行期依赖 `dlopen` 动态加载宿主系统的 `libwayland-client.so`、`libX11.so` 与 `libfontconfig.so`，静态 `musl` 不支持动态 `dlopen` 会导致窗口事件循环启动失败。桌面二进制必须在 `manylinux_2_28` 容器（或 `cargo-zigbuild --target *-unknown-linux-gnu.2.28`）中构建并校验 `GLIBC_FLOOR=2.28`，确保兼容 Ubuntu 20.04+ / Debian 10+ / RHEL 8+。
   - **桌面集成与多格式产物**：附带通过 `desktop-file-validate` 校验的 `rscode.desktop`（`Exec=rscode %F`、`StartupWMClass=rscode` 对齐 Wayland `app_id` 与 X11 `WM_CLASS`、`MimeType=text/plain;inode/directory;`）及 `hicolor` 多尺寸图标；由 `cargo-deb`（`MIT`）生成 `.deb`、`cargo-generate-rpm`（`MIT`，预执行 `strip`）生成 `.rpm`，辅以 `.tar.gz` 与免 `libfuse2` 运行时的 `.AppImage`。
   - **远端无头守护（`M9` `rscode-server`）**：因无任何图形与 `dlopen` 依赖，单独采用 `*-unknown-linux-musl` 纯静态链接构建（约 `5 MB` 单文件，拷入任意远端 Linux 即可运行）。
3. **macOS（`13+`，`arm64` / `x64`）—— `.app` 包结构、`PATH` 软链、`ApplePressAndHoldEnabled` 与签名页大小**：
   - **Bundle 与 `Info.plist`**：`xtask` 组装 `RSCode.app/Contents/{Info.plist, MacOS/rscode, Resources/rscode.icns, Resources/app/bin/rscode}`，声明 `NSHighResolutionCapable = true`、`NSSupportsAutomaticGraphicsSwitching = true`、`LSMinimumSystemVersion = 13.0` 与 `CFBundleDocumentTypes`（支持拖拽任意源码文件与文件夹至 Dock 图标打开），通过 `hdiutil` 封装 `.dmg`。
   - **终端与长按连发体验**：在工作台命令面板内置 `Shell Command: Install 'rscode' command in PATH`（创建 `/usr/local/bin/rscode` 软链），并提供应用级 `defaults write io.github.drswith.rscode ApplePressAndHoldEnabled -bool false` 指引/开关，确保长按方向/导航键连续触发而非弹出系统重音选字框。
   - **Apple Silicon 签名与替换安全**：针对 15–30 MB 规模的 Rust Mach-O 二进制，`codesign` 显式传入 `--pagesize=4096`（规避 macOS 26.5+ AMFI 对默认 16 KB 签名页偶发 `SIGKILL` 的兼容陷阱）；本地或自动更新替换二进制时严禁原地 `cp` 覆写已有 inode，必须同分区临时文件落盘后 `mv -f` 原子替换以防内核 vnode 签名缓存失效触发 `exit 137`。
4. **单行 `VERSION` 真源与两阶段里程碑落地**：
   - 根目录维护单行 `VERSION` 文件作为构建与打包唯一版本源，避免每次发版批量改动子 Crate `Cargo.toml` 击穿编译缓存。
   - **阶段一（`M6` `DRS-308`，紧接 `M5` 之后）**：落地 `xtask dist` 与 `.github/workflows/release.yml` 三端可安装包（macOS Ad-hoc 签名 `.dmg` 附 `xattr -d com.apple.quarantine` 指引、Windows `portable.zip` + 安装器与双模 `bin/` 垫片、Linux `glibc 2.28` `.deb`/`.rpm`/`.tar.gz`），立即解锁日常桌面狗粮自用。
   - **阶段二（`M9` `DRS-309`，V2.0 正式发行）**：在 GitHub 受保护 Release 环境中接入 Apple Developer ID + `xcrun notarytool` 公证装订、Windows Authenticode 代码签名 + RFC 3161 时间戳、`SHA256SUMS` + GitHub Artifact Attestations（`attest@v4`）、Ed25519 签名的更新元数据校验，以及 Homebrew Cask / WinGet / Scoop 与静态 `musl` `rscode-server` 分发闭环。

## 三、影响与合规校验

- 所有打包辅助工具（`xtask`、`embed-resource`、`cargo-deb`、`cargo-generate-rpm`）均为 `Apache-2.0` 或 `MIT` 许可，零生产运行时体积膨胀，完全符合 `deny.toml` 静态门禁。
