# 工作台对拍

输入固定在 [rokartur/rscode 的 edb1012d](https://github.com/rokartur/rscode/tree/edb1012db1568dacd019ace713bf8994a307dcd4/port/tools/ui)。应用参考固定在 VS Code 1.151.1。已有的视觉门禁、阈值和黄金图独立运行。

## 运行

在仓库根目录使用 Node 24、Python 3、Git、sqlite3、项目的 Rust 工具链及已登录的 macOS 桌面。Playwright 通过 `scripts/ref-dump/common.mjs` 解析，可用 `PLAYWRIGHT_PATH` 指向 Playwright 1.66.1 模块。应用默认位于 `/Applications/Visual Studio Code.app`，可同时覆盖 `VSCODE_ELECTRON_BIN` 和 `VSCODE_APP_RESOURCES`。CI 安装脚本校验官方 arm64 发行包的 SHA-256 与签名。

```sh
./scripts/bootstrap-vscode-src.sh
node --test scripts/interaction-audit/audit.test.mjs scripts/rokartur/*.test.mjs
python3 -B scripts/rokartur/behavior_test.py
python3 -B scripts/rokartur/cleanup_test.py
mise exec -- python3 scripts/rokartur/behavior.py --run
mise exec -- node scripts/rokartur/registry.mjs
node scripts/rokartur/inputs.mjs
PAIR_JOBS=3 mise exec -- node scripts/rokartur/run.mjs all
node scripts/rokartur/report.mjs
PAIR_JOBS=3 mise exec -- node scripts/rokartur/run.mjs all probe
node scripts/rokartur/report.mjs --probes
PAIR_JOBS=3 mise exec -- node scripts/rokartur/run.mjs all debug-hit
node scripts/rokartur/report.mjs --debug-hits
mise exec -- node scripts/rokartur/regions.mjs
mise exec -- node scripts/rokartur/corner-check.mjs
mise exec -- node scripts/interaction-audit/run.mjs --jobs 3 --out target/rokartur/interaction
node scripts/rokartur/summary.mjs
```

### 本地清理

`mise run gate` 的工作区测试和 `behavior.py --run` 使用独立临时目录，正常退出或测试失败后自动回收。在 macOS 和 Linux 上，门禁通过后和默认对拍汇总结束时会尝试锁定 `target/debug` 与 `target/release`。跳过正忙的目录，仅清理已完成链接的旧批次 Rust 对象文件，以及已有更新版本且超过 24 小时的测试构建和增量缓存。

本地全量汇总将最近两轮不同的完整报告保存到 `target/rokartur-history/`。先核对截图、日志及汇总文件，再轮换有归档标记的目录。严格模式报告的差异仍会保留。重复汇总、缺失证据、设置 `PAIR_OUT` 或 `SWEEP_OUT` 的调试运行均不会挤掉旧报告。当前工作目录 `target/rokartur/`、参考基线、手动导出和 CI 产物不参与轮换。

从 `target/rokartur/regions.html` 按标题栏、活动栏、侧栏、编辑器、标签、底部面板、状态栏或弹层定位像素差异。点击坐标放大 VS Code、RSCode 和差异图的同一位置，再点图片可看原图。控件表按场景与信号去重，两个坐标分别跳转到同一控件的两个落点。采样表只纳入可比较且位于目标矩形内的命中。多点悬停要求同类指针或停留提示至少有两个不同坐标。按下、释放、右击各列单独计数，未采到的动作不视为通过。

静态画面按当前 DOM 分区。交互帧只使用当帧实测到的底部面板、命中控件和弹层。四主题脚本跟踪同一控件从进入、显示到离开的变化。矩形按物理像素中心裁切，前景覆盖背景，未测到的区域归入其余画面。每帧检查面积、红色差异、黄色抗锯齿像素是否分别与原图统计相等。区域差异率用所有无前置限制帧的变化像素总数除以区域总面积。定位方框取该区域变化最多的 32 × 32 逻辑像素格。对比沿用原始窗口坐标，布局偏移也会体现为像素差异。

`target/rokartur/index.html` 默认只列 UI 和交互，可切换为全部声明、内部项或既定排除项。展开条目查看复现命令和日志。统计见 `target/rokartur/verification.md`。打开 `target/rokartur/runs/index.html` 按控件、动作名或字段筛选。选择「首次状态差异」会筛出每条无前置限制的操作脚本中第一次出现非计时字段变化的截图点，避免重复计算后续步骤。点击「并排查看」可同时检查两端截图和差异图，按 Escape 返回。每组的 `baseline.json` 记录原始坐标、输入、实际 DOM、焦点、菜单、悬停框、指针、样式及显示时间，`replay.json` 记录 cpui-test 的状态和实际绘制的标签。`vs-*.png`、`rs-*.png`、`diff-*.png` 由同一事件序号关联。计时值会受系统负载影响。连续操作的首次偏离可能改变此后所有命中点。

四主题鼠标记录见 `target/rokartur/reference/index.html`。控件边界、分区与按键状态见 `target/rokartur/interaction/index.html`。失焦检查依赖真实前台窗口，请在其余采集完成后独立运行位置扫描。

支持分阶段 `reference`、`replay` 和路径前缀。全量报告总是要求完整清单。调试单个失败项时可用独立目录，保留全量证据。

```sh
export PAIR_OUT=target/rokartur/inspect
mise exec -- node scripts/rokartur/run.mjs reference ui-pair/m12/terminal-tab-list-menu
mise exec -- node scripts/rokartur/run.mjs replay ui-pair/m12/terminal-tab-list-menu
unset PAIR_OUT
```

在本地设置 `PAIR_CACHE=target/rokartur-cache` 可以复用 VS Code 侧文件。缓存键覆盖参考版本、启动环境、脚本、驱动和工作区数据。每次读取校验文件哈希，切换 `REF_FRESH=1` 可重采。Timeline 的 `refCache: false` 强制使用新参考。CI 默认重新采集，CPU 端始终重新执行。

底部面板会记住首次布局时的高度。首次打开与每次重启分别记录 VS Code 的调整前逻辑视口 `startupViewport`。RSCode 用该尺寸先完成布局，再缩放到 1024 × 768。报告逐帧校验各次启动尺寸。旧轨迹缺少启动尺寸且显示过面板，或缺少重启尺寸时必须重采。全窗对拍仍拒绝手填 `initialSize`，避免用目标矩形反推布局。

原生辅助功能检查需要 `cua-driver`、Swift 及已授权的辅助功能读取权限。独立运行，避免干扰焦点。脚本不会申请权限。参考树不完整时判为参考失败。先用 ⌘1 聚焦编辑器，再按两次向下键。最后发送 ⌘⇧N，检查 4 秒后测试子进程是否既保留主窗口，又新增一个独立窗口。两个窗口的编号分别保存在 `a11y/{vs,rs}-new-window.json`。

```sh
mise exec -- cargo build --locked -p rscode --bin rscode
node scripts/rokartur/a11y.mjs
```

汇总时同时生成如下两份明细。

- `target/rokartur/differences.md` 保留本轮实际复现的失败编号、复现命令、上游源码链接、适配范围与测试日志。
- `target/rokartur/coverage.tsv` 每个上游工作台测试一行，包括声明位置、本地测试与实测结果、未注册命令及设置引用。一个上游函数可能拆为多个测试，一条测试也可以为多个上游函数提供证据。部分覆盖项和未迁移项都保留在表中。

## 对照范围

| 上游 | 适配路径与证据 |
| --- | --- |
| pixel-check、ref-screenshot | 13 种窗口 × 13 个主题，包含 git、chord 和 titlebar。按原设置启用 Modern UI。检查主题是否激活、面板、组和快捷键产生的视图状态。 |
| ui-pair、ui-steps、product-icons-pair | 141 + 34 份脚本，另含 62 份语言、问题、引用、终端等目录脚本。布局密度分别用默认和紧凑设置，工作台语言分别用挪威语和波兰语，共 239 组、681 个交互截图点。保留等待、拖动中截图、滚轮、双击、重启、离线图标主题和原始坐标。 |
| pixeldiff | 移植 YIQ 色差和邻域抗锯齿判定。逻辑视口 1024 × 768，双端 2×，检查真实 PNG 为 2048 × 1536。零阈值，无蒙版。分别输出总变化、抗锯齿与其余变化。单独调试可指定 `PAIR_SCALE=1`，全量 CI 汇总只接受 2×。 |
| ref-dom、ref-hover、ref-contextmenu | 169 个静态场景各保留 `dom.json`，含可见节点、样式、圆角、边框和主题变量。四个主题各跑 27 个悬停及 11 个右键目标，共 608 对截图。通过 DOM 解析位置，记录落点，再给 CPU 窗口同一坐标。悬停分早期、显示、刚移出和移出后四帧，右键分关闭、展开、首个可用项悬停和方向键聚焦四帧。另由 [位置扫描](../interaction-audit/README.md) 扫描 55 个场景的子元素、边界、相邻位置、停留、按下、释放、右键、子菜单与键盘焦点。 |
| ref-menubar、ref-commands、ref-nls-clone | `registry/` 分开保存 Electron 菜单、IPC 数据、AX、菜单模型、运行时注册表、快捷键目录和 NLS。通过带索引的独立参考实例关联本地化键。打包版不公开全部来源、参数与未激活贡献。标签相同不保证命令可执行，内部和扩展命令也会进入注册表。 |
| corner-lab | 33 个 2× 绘制样例，分别比较上游固定 Chromium 图、当前 Electron 与 cpui。保留原阈值 4、9、1。背景模糊样例使用 CPU 高斯卷积配合圆角裁剪。 |
| a11y-check | `a11y/summary.json` 单列资源树、文件行、编辑器、当前行和帮助。 |
| scroll_frame_time | 保留 12 组真实滚轮输入，每组 600 帧。使用 release 构建检查可见滚动位移和绘制响应时间，保留原 8 ms 门槛。缺少扩展、装饰和笔记本的滚动输入仍列为缺口。 |
| shell-gui-check | 核对 Help 菜单的 Open Process Explorer 入口，记录进程树可达性。 |
| workbench | [逐项范围](ui-scope.tsv)按上游 2,737 个声明的原始顺序记录可观察断言或排除原因。UI 和混合项单列直接验证、部分对应、差异探针及缺口。Tree-sitter 抽取的命令字面量仅作查找线索。 |

`catalog.mjs` 与 `steps.mjs` 逐项保留原因。22 组依赖 JS 扩展宿主或嵌入式 WebView，包括 custom-document-pair。缺少提供程序、调试进程或原生输入条件的样本保留证据并单列前置要求。cpui-test 的单窗口表面无法呈现次窗口，主窗口可拍部分继续执行，未执行的动作写入 `unavailable.json`。带次窗口的脚本及新建窗口脚本会在 `window-inputs.json` 逐步记录主窗口按键、鼠标释放与等待帧发出的 `Ui::open_window` 请求。开窗请求、成功创建 OS 窗口、跨窗口输入是三种不同证据。报告校验并链接只有参考图的画面，参考侧也没找到窗口时单列。

`extensions/ui-localized-workbench` 与 `-pl` 复用上游同一动作序列，分别加载 nb、pl，最后重启到英文。实测 DOM 语言、侧栏和折叠区标题、问题面板标题与空状态、命令面板可见条目。语义上的活动面板与实际绘制的翻译分开检查。参考语言未启动时采集失败。

`steps/languages/` 仅含声明文件和翻译，来源、版本和包校验值见根目录 NOTICE。用固定上游的 `extensions/builtin/language-pack-nb` 和 Open VSX 波兰语包的 `extension/` 目录生成。按首个 `contributes.localizations` 的 translations 顺序读取 UTF-8 文件并去掉 BOM，波兰语清单删去 scripts、icon。将 `{manifest,files}`（files 为翻译 ID 到原文字符串）序列化为无空白的 UTF-8 JSON 再 gzip 压缩，`languages.mjs` 校验解压后的 SHA-256。

`steps/trusted-publisher` 和 `extensions/ui-display-language` 使用与上游相同的 Open VSX 产品配置思路。只为这两组在临时目录复制 VS Code 1.151.1 工作台资源，启用三个入口中读取 `product.overrides.json` 的分支，保留打包版的本地化加载。运行使用独立的 Electron 43.8.13（macOS arm64）。默认从 [Electron 发布包](https://github.com/electron/electron/releases/tag/v43.8.13) 下载，可设 `RSCODE_ELECTRON_ARCHIVE` 指向同一 zip，解压前校验 SHA-256。已安装的 VS Code 保持原样。

`steps/publisher/` 固定 Open VSX 的语言包查询、响应和德语包 1.148.0 清单，来源见 NOTICE。回环服务只应答该查询，参考端仅接收该包的清单。两组均实测初始语言与 MS-CEINTL 信任弹窗，含 typed 截图的脚本还检查筛选后唯一的 Deutsch。CPU 端通过 `set_locale_transport` 提供同版本 REST 元数据，计数并阻止 VSIX 下载。画面中的测试拦截通知来自夹具，判据为确认之前的包请求数量。两组都不涉及安装后行为。

图标验证分开加载 [Fluent Icons 0.0.19](https://open-vsx.org/extension/miguelsolorio/fluent-icons) 和上游的 fixture-icons。前者仅保留 MIT 授权的字体、图标声明和精简的扩展清单，原包校验值见 NOTICE。参考端检查 CSS 中生效的搜索图标字体与码位，RSCode 端从已加载扩展和当前图标提供者读取结果，截图保留实际绘制差异。

节点调试使用规范化临时目录，避免同一文件从 `/var` 与 `/private/var` 打开两次。参考端核对断点行、停下的文件与行号、六个控制项以及菜单或悬停对象。回放端分别检查会话状态和暂停位置。另有 4 组 15 帧按 DOM 重新定位的 `debug-hit`，以栈帧、变量、监视表达式、编辑器标识符和惰性属性按钮为目标。原始坐标和按控件位置的结果分开计数。变量菜单先展开局部作用域。编辑器查找框不计作悬停树内查找。

25 组脚本在两端的独立临时工作区启用 zsh PTY。包括原有四组专用脚本、编辑区恢复和滚动条，另含 13 个 panel 主题、m33/panel、corners/workbench、layout-positions 和三组用户任务。用户任务按上游原件写入隔离配置，参考端只记录四条固定命令的顶层进程退出码，再检查任务选项、终端显示与复用。Cmd+J 在 RSCode 的实时终端模式下才会请求终端焦点，未开启 PTY 会把测试条件差异记作焦点偏差。执行前核对固定脚本中的键序列，运行后记录实际子进程数和滚动历史行数。缺少终端会话的脚本保留差异，重启恢复另外标注。其余工作区沿用无 PTY 的确定性终端。回放器每帧提供进程内剪贴板。菜单扩展仅安装命令与菜单元数据，去掉 JS 入口和激活事件。

工作台的 2,737 项声明中，[逐项排除表](behavior-exclusions.tsv)依据 [ADR-0002](../../docs/ADR-0002-declarative-vsix-and-three-tier-plugin-architecture.md) 单列 2 个必须启动 JS 扩展宿主的测试和 13 个专测 WebView 页面协议、渲染或宿主通信的测试。1,357 项直接涉及界面和交互，718 项混合测试只保留可观察结果。647 项内部机制不参与 UI 验收。缓存、序列化、磁盘字节、请求数或单个命令的注册信息均不能单独证明画面正确。弹窗未出现或交互首步不符时，后续不可达的操作仍需核验。CI 校验范围表及排除表的哈希、逐行顺序、映射和缺口。

## CI 判定

非纯文档变更运行全量对拍。缺组、乱序、输入变更、参考版本错误、静态场景未到达、图像损坏、未跑完位置扫描、行为探针出现新失败或已通过的圆角样例退化，均使对应作业失败。行为作业执行全部 `rokartur_*` 测试入口、悬停和菜单布局单元测试以及映射涉及的既有测试，显式包含 Cargo 通常忽略的差异探针。CI 按上游声明和本地测试名逐项核对第一父提交的映射表，允许新增独立探针或提升验证范围。删除或替换原映射、将直接验证降为部分验证或探针、将部分验证降为探针，以及未映射项缺少逐条说明，都会阻断 CI。`behavior-gaps.tsv` 逐条说明已分析但仍缺失的断言，仍计入未迁移。已知行为失败按名称、原断言和实测值核对。新增断言失败时保留日志、复现命令和对应截图索引，行为作业与汇总仍返回失败。修复后应将探针转为常规测试并删除相应记录。圆角原始结果在 `corners/summary.json`，单独运行 `node scripts/rokartur/corners.mjs` 会对任何超限退出非零。

默认作业报告逐帧差异，绿色表示采集与回归检查通过。手动触发 `strict_interactions` 或执行 `node scripts/rokartur/summary.mjs --strict` 会把差异、未覆盖和不完整证据视为失败。托管机缺少 AX 授权时保留菜单模型比对。可将仓库变量 `RSCODE_AX_RUNNER` 设为已授权 macOS 自托管运行器的标签，限主分支手动触发独立 AX 作业。该运行器还需提供上述 VS Code、Playwright、Swift 和 cua-driver。托管作业会读取同一次运行的 AX 和菜单产物，并校验版本后生成报告。没有配置 AX 时，其他检查照常运行，严格模式将其列为未验证。CI 产物保留 7 天。

### 单独的上游环境

`port/tools/checks` 中的 settings-check、shell-check、user-data-fs-check 和 app-smoke 使用 Bun 扩展宿主执行验证。项目不加载这些 JS 测试扩展。能独立验证的设置界面、语言选择器及菜单仍在原生测试中逐项列出。上游整机启动基准、220 万文件的 large-tree、安装包验证与发布流程不属于此工作台比对。

## 复核来源

将 `UPSTREAM` 设为固定提交的只读检出目录，需要 `port/fixtures`、`native/crates/app/src/workbench`。数据导入只读取静态资源。全量运行不需要下载、构建或启动 GPUI 工程。

```sh
python3 scripts/rokartur/import.py "$UPSTREAM"
node scripts/rokartur/steps-import.mjs "$UPSTREAM"
python3 scripts/rokartur/behavior.py --verify-source "$UPSTREAM"
mise exec -- cargo run --locked -p rscode-syntax --example rokartur_inputs -- "$UPSTREAM" > target/rokartur/inputs.json
cmp target/rokartur/inputs.json scripts/rokartur/behavior-inputs.json
```

升级输入时核查来源、许可、脚本前置条件和哈希。改变参考启动或输入发送语义时更新 `protocol.mjs` 的驱动版本。详见 [原始许可](LICENSE.txt)、[原始声明](NOTICE.txt) 与[本项目 NOTICE](../../NOTICE)。
