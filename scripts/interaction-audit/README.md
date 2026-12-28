# 工作台交互审计

在 macOS 从本机 VS Code 1.151.1 发现候选、扫描命中边界，按实际输入回放完整的 RSCode WorkbenchApp。现有视觉门禁和黄金图保持原样。这个工具输出定位线索，出现差异仍会写出报告。采集失败、回放缺帧或场景缺失会返回非零退出码。

## 运行

在仓库根目录使用项目的 Rust 和 Node 环境。依赖本地 Git、已安装的 VS Code 1.151.1、仓库固定的同版 VS Code 源码和 `scripts/ref-dump/common.mjs` 能找到的 Playwright。必要时将 `PLAYWRIGHT_PATH` 指向已有 Playwright 模块。自定义应用路径时需同时设置 `VSCODE_ELECTRON_BIN` 和 `VSCODE_APP_RESOURCES`。

```sh
mise exec -- node scripts/interaction-audit/run.mjs --jobs 2
open target/interaction-audit/latest/index.html

# 独立采集并回放扩展场景
mise exec -- node scripts/interaction-audit/run.mjs --suite state --jobs 2 --out target/interaction-audit/states

# 只重复终端组合按钮和 SCM 提交行，使用独立目录
mise exec -- node scripts/interaction-audit/run.mjs --out target/interaction-audit/spot terminalToolbar graphActions

# 仅用已有基线重新测试 RSCode，或仅重建总报告
mise exec -- node scripts/interaction-audit/run.mjs --stage replay --jobs 2
mise exec -- node scripts/interaction-audit/run.mjs --stage report

# 保留旧版 41 场景报告，用相同的 VS Code 轨迹验证改动（after 应为新目录）
cd target/interaction-audit && cp -R latest after && cd ../..
mise exec -- node scripts/interaction-audit/run.mjs --suite original --stage replay --jobs 3 --out target/interaction-audit/after
mise exec -- node scripts/interaction-audit/compare.mjs target/interaction-audit/latest target/interaction-audit/after > target/interaction-audit/after/comparison.md

# 检查探针、分组和回放
mise exec -- node --test scripts/interaction-audit/audit.test.mjs
mise exec -- cargo test -p rscode-workbench --example interaction_replay
```

- `--suite all` 默认运行 51 个场景。`--suite original` 保留原有 41 条轨迹，`--suite state` 运行 10 个扩展场景。比对两份报告时两边须使用相同场景及相同的 baseline.json。两边都是新版 51 场景时，去掉上例中的 `--suite original`。
- `--stage reference` 只采 VS Code。默认 `all` 依次采集、回放、汇总。只传入部分场景时报告也只汇总这些场景。单独更新后，用不带场景名的 `--stage report` 和原来的 `--suite`、`--out` 汇总。
- `--jobs` 可取 1 到 3，默认 1。每个入口使用独立的临时用户配置、扩展目录和 Git 工作区，保留同一次操作内的连续状态。请使用专门的输出目录，同名场景会更新。只回放本地生成的可信输入。原图和轨迹可能包含本机路径、用户名或终端提示符。
- 默认英文、1280 × 800、1 倍、Dark 2026。两端将工作台提示延迟设为 150 ms 以缩短批量运行，可用 `--delay 1500` 检查 macOS 默认延迟。可用 `--theme 'Light 2026'`、`--theme 'Default Dark Modern'` 切换。建议每套配置使用单独的 `--out`。
- `--dense` 对横纵命中段边界及相邻像素加点，并在包括子区域、边缘在内的每个探针上停留和截帧。graphActions、terminalToolbar、statusWithPanel 默认启用。普通扫描只在中心和窄控件交界停留，其他点快速记录。正数 `--limit` 只截断普通探针计划，不截断导航或拖动轨迹。

## 扩展状态探索

每次动作后重新扫描当前视图，将新目标保存在 `baseline.json` 的 `reached` 里。报告按动作计数，`stateSteps` 是记录的步骤数，`stateComparable` 排除前置状态偏离和已约定不做的目标，`stateDifferences` 统计可比步骤里有差异的次数。入口、按下等辅助帧仍可在报告里查看。能在新状态下发现控件，不代表已经递归执行每个新控件的命令。

|场景|输入和观测|
|---|---|
|stateWindow|先按 Electron 启动时的实测内窗尺寸布局，再缩放至 1280 × 800。逐个切换底部面板标签，检查激活项与面板矩形。原有轨迹缺少启动尺寸时，仍从 1280 × 800 开始。|
|stateScroll|在长文件双向滚动，比较编辑器纵向偏移。保留原始滚轮事件，回放按 Monaco 的 wheelDeltaY 每 120 单位换算 50 逻辑像素，输入不读取基线滚动结果。|
|stateModifiers、stateDrag|Shift 加方向键扩展、缩短和取消选区，鼠标从编辑器首行内拖选。检查是否存在选区，未核对精确字符范围。|
|stateReorder、stateSash|拖动两个标签交换顺序，拖动侧栏分隔线。比较松手后的标签顺序和拖动中各帧侧栏宽度。|
|stateBlurMenu、stateBlurQuick|串行使 Electron 窗口失焦和重新聚焦，在 RSCode 侧向 cpui 注入相同的宿主焦点事件。检查菜单、快速打开的关闭与恢复状态。|
|stateFiles、stateLayout|在隔离工作区创建、移除文件，观察两端资源管理器更新。切换主侧栏、辅助侧栏并拆分编辑器，检查可见性、宽度和分组数。|

## 怎样读报告

先看入口状态，确认同一视图、遮挡关系和焦点。选择“同一控件内响应分区不同”可在配对落点间跳转，点击“初始”对照动作前的布局。每个场景的 `baseline.json` 保存输入、DOM 矩形、横纵命中段、临时出现的操作和状态。对应 `replay.json` 保存实际回放点、光标、菜单、终端会话、标签和工作台状态。聚合数据见 `events.json` 和 `summary.json`。报告可离线打开，分享时需连同场景目录和 data.js 一起保留。

1. `scenes.mjs` 定义进入视图的按键或可见控件，涵盖五个活动视图、辅助侧栏、搜索结果与替换、Git 图、编辑器分组和差异、底部面板、分屏终端、偏好和弹层等。新入口只需补充作用域和进入动作。列表、标题、按钮、角标等实际测点从该版本的 DOM、ARIA、指针样式和悬停后出现的节点提取。横纵中心线上逐像素查询顶层命中节点，包括 Shadow DOM 菜单。矩形被挡、父子中心重合、专用导航只挑部分目标，都会使直接采样的目标数小于候选数。
2. `capture.mjs` 记录进入、快速移动、停留、移出、右击、按下、释放、拖动、关闭和复原等事件。左击仅针对限定的导航、弹层与可恢复控件。跳过直接在终端正文中右击，避免粘贴剪贴板。不会逐项执行菜单命令。扫描发生在可见内容内，长列表未滚动到的行和任意操作组合不在覆盖范围内。
3. `interaction_replay.rs` 用桌面字体和 cpui-test 注入输入，在入口完成后按底部面板实际顶边修正面板内的纵坐标，同时报告原布局差异。其余区域使用同窗坐标。菜单按各自开关状态清理。每张图保留完整画面。局部变化以各自场景初始帧为准，落点周围 29 × 21 范围内任一 RGB 通道变化超过 4 计为变化。只有右击无变化要求 RSCode 在本次右击前后整帧逐像素相同。
4. `report.mjs` 在同一场景、同一 DOM 候选、同一类响应内，检查两个落点“相同或不同”的关系是否一致。菜单比较命令标签，指针比较可识别形态，提示比较可见信号，文件点击比较打开标签。未注册到浮动菜单接口但有像素变化的右击单独列出。菜单文本、提示、按下变色都是待核信号。时序、布局、数据、焦点和自绘控件都可能影响读数。

另有一项独立检查会按场景对停留时的 RSCode 整帧 PNG 逐字节分组。若同一画面对应多种非空 VS Code 提示文字，可点击“相同画面”在落点间跳转。背景闪烁等任何画面变化都会拆散这一组。不同时间生成的提示也可能含有动态文本。

新版回放会给配对截图记录 `rgb`，依次是任一通道不同的像素数和三通道绝对差之和。`compare.mjs` 在两次都有这项记录时汇总整窗像素占比与平均通道绝对差。统计保留动态文本、插入符、字形抗锯齿和背景，口径与项目视觉门禁的结构差异率不同。旧报告缺少 `rgb` 时仍可对比交互信号。

右键菜单几何表只纳入基线和两轮回放都有主菜单矩形的右击事件。它逐项检查左边缘、上边缘、宽度和高度，沿用 1px 容差，保留底部面板自身的偏移。表下另合并原口径和两轮均可测量的主菜单矩形，包含初始、右击和松手帧。单轮报告的 `inclusiveIssues` 则按本轮全部可测主菜单矩形、实际菜单项与原口径合并去重。

新增的菜单检查从完成绘制的 `VscMenuEntry` 读取主菜单行，在初始帧、右击和松手后与 DOM 比较。匹配忽略大小写、空白差异和末尾省略号。两侧重名的项跳过状态和顺序比较。查看报告中的“菜单可用状态不同”“菜单勾选不同”“共同菜单项顺序不同”“实际菜单少项”“实际菜单多项”，或读取 `events.json` 中的 `menuCheck`。原“菜单命令缺项待核”仍按可访问性文字计算，可能包含被菜单挡住的控件。新增检查独立计数，避免改变旧报告的口径。

计数按场景内候选和坐标去重，同一根因可能跨多个场景触发。前置状态不同的后续操作以及已标识的 Ports、Integrated Browser、Navigation Controls 项保留原始记录，排除在差异目标数之外。无标记只代表观测项未报警。判定产品缺陷前应复核配对图、产品排除项和平台限制。原生窗口焦点、系统菜单、Retina 字形和真实时间仍需桌面复核。

### 菜单命中分区复核

`summary.json` 的 `counts.menuReview` 单独复核控件内部的右击事件。保留原矩形内标签统计，把 RSCode 的标签换成浮动菜单实际行，再按同一算法比较落点之间的响应。报告页可以分别筛选两次均报警、仅矩形标签报警、仅实际行报警，点击“菜单行”查看对应落点。任一落点打开了菜单但缺少行记录时跳过该控件整组，保留原有报警并标为缺数据。菜单行相同仍可能存在布局、禁用状态、命令执行或子菜单差异。
