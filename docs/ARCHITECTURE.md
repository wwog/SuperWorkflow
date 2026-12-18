# SuperWorkflow 架构

## 运行边界

SuperWorkflow 是运行在开发机上的单用户控制面，监听 `0.0.0.0:4317`，允许本机与同一局域网内的设备访问。Rust 服务负责持有凭据、维护调度与事件基线、调用外部 API 和启动 CLI；浏览器页面只通过受 Host 校验、登录 Cookie 和 `X-Workflow` 请求头保护的同源 API 读取状态和提交配置。启动时会打印本机及局域网访问地址。

```text
React 页面
  │ POST /api  (Host + X-Workflow + 会话 Cookie)
  ▼
Axum / Tokio 服务
  ├─ Graph      草稿校验、节点与分支约束
  ├─ Store      SQLite 全量快照、增量事件、分页运行记录、修复记录与分析查询
  ├─ Runner     统一 step 管线、迭代控制、审批恢复、编程工具子进程
  ├─ Boards     TAPD/Jira 项目、状态、写入与归一模型
  └─ Cards      模板编译、TMM 22 型发送、卡片响应关联校验
         │
         ├─ TAPD Open API
         ├─ Jira Cloud REST API
         ├─ imsdk-v3（TMM 扫码实例）
         └─ codex CLI

本机私有状态：.superworkflow/state.json（0600）
看板缓存与运行记录：.superworkflow/boards.db（SQLite，0600）
imsdk-v3 数据库与运行目录：.superworkflow/{dev,prod}/<auid>
```

服务启动时读取状态和 SQLite 仓库，恢复待审批/待回复任务，尝试用保存的登录态恢复 TMM SDK。后台会对所有已绑定项目做一次增量同步，把服务停机期间新增或变化的事项写入数据库。正在执行的任务无法安全续跑，会标记为中断并暂停。`boards.db` 使用 `PRAGMA user_version` 标记缓存结构；未发版阶段版本不一致时直接删除派生缓存并重新同步，不执行数据库迁移，首次 `state` 响应带 `cacheReset` 提示。

## 模块

| 模块 | 职责 |
| --- | --- |
| `src/providers.rs` | 应用绑定、TAPD/Jira 单条读取、CLI 版本探测、TMM SDK 初始化 |
| `src/boards.rs` | 看板列表、状态元数据、分页扫描、附件名归一、状态写回 |
| `src/store.rs` | SQLite 项目全量同步、增量事件、工作流游标、分页运行记录、修复记录与统计查询 |
| `src/graph.rs` | 节点白名单、唯一入口、端口、无环、输入来源和红框问题列表 |
| `src/runner.rs` | 统一 step 执行、开放 JSON 管线上下文、迭代栈、审批/Agent 恢复、编程工具修复 |
| `src/schema.rs` | 统一节点数据包、字段说明、模板变量解析、帮助文档以及节点数据预览 |
| `src/cards.rs` | 消息模型校验、安全富文本编译、类型 22 发送、回复监听与权限校验 |
| `src/qr.rs` | TMM 二维码登录、授权码交换、扫码绑定 |
| `src/schedule.rs` | 按服务器本地时间计算日历触发点，供 `schedule_preview` 和调度循环共用。每周用 1 到 7 表示周一至周日，每月用 0 表示月末 |
| `src/main.rs` | API 路由、状态持久化、调度循环、项目/目录绑定与公开状态 |
| `web/` | 按功能拆分的 React 组件：`app`、`access`、`applications`、`cards`、`projects`、`runs`、`shared`、`workflow` |
| `.storybook/` | 组件浏览与样例展示；消息卡片、触发器、数据契约和节点帮助均有 Story |

## 工作流模型

每条工作流独立保存：

```text
Flow     名称、来源、项目、周期、提醒模式、行动状态、标题/状态筛选、工具
Graph    nodes（id/kind/x/y/text）+ edges（source/target/port）
Work    revision、enabled、next、event_cursor、running、pending、last
```

SQLite 数据库 `.superworkflow/boards.db` 包含五张表：

- `projects` 记录首次全量基线、最近同步时间和最近错误。
- `issues` 保存规范化后的项目事项快照，以 `(source, project, issue_id)` 为主键。
- `issue_events` 保存基线之后首次入库的 `new` 事件和状态变化 `status` 事件，作为工作流通知来源。
- `workflow_repairs` 保存工作流成功修复的事项、任务标识和时间，供日报和看板统计。
- `run_records` 保存运行摘要和完整步骤载荷；列表按 `(workflow_uid, id desc)` 索引分页读取摘要，任务详情按 `task_id` 读取完整载荷。

项目绑定时先执行全量分页读取并提交基线，服务启动时同步已绑定项目。工作流通过事项拉取节点按需增量同步，停机期间新增或变化的事项会在下一次拉取时写入数据库和事件表，再通过查库筛选节点读取。`analytics` API 可直接统计新增、重新打开、工作流修复、状态分布和修复来源。

项目页通过 `issues` API 分页读取数据库中的项目事项，默认 `limit=20`，支持编号/标题搜索、状态筛选和 offset 翻页。页面提供完整页码、上一页/下一页和每页条数切换。手动运行工作流在工具栏选择，表格操作列对非 `resolved` 事项提供手动运行，并统一提供事项详情；已 `resolved` 且由本系统修复的事项提供 Agent 撤回和任务详情。`issue` 操作由服务端验证工作流包含查库筛选节点、来源/项目匹配且事项确实存在于该项目数据库并拒绝 `resolved` 事项；执行时拉取节点跳过远端同步，查库节点直接把这个手动事项放入上下文，再继续现有节点链。事项详情接口读取完整看板内容；任务详情汇总原 worktree、切出提交、候选提交、合并前目标提交、合并提交和关联工作流执行历史。Agent 撤回会校验事项仍为 `resolved` 且原修复已合并，为新任务冻结原 Git 上下文和原差异，要求 Agent 在最新隔离 worktree 中只撤销本次修复并保留后续提交，再由宿主校验与合并。

删除工作流前会校验任务不在运行或待审批状态。删除会先从 `run_records` 取出该工作流的全部记录，写入私有归档文件 `.superworkflow/archives/<uuid>.json`（0600）和小型索引文件 `.meta.json`，持久化状态移除工作流后再清理数据库记录。公开状态只暴露归档摘要，完整运行记录通过 `archive` API 按 ID 读取；归档写入或状态持久化失败时不会完成删除。

运行时的上下文是版本化但开放的 JSON 文档 `superworkflow.node-data/4`。服务端只维护必需的基础字段和执行元数据，节点可以写入任意字段，刷新运行信息不会丢弃自定义键：

```text
pipeline  status、current、lastStep（仅上一节点标识、状态、分支与消息）
workflow  name、source、project、issueKey、event
runtime   taskId、startedAt、generatedAt、date、time、datetime、weekday
issues    完整问题批次；迭代 issues 时收窄为当前项，结束后恢复并合并更新
item/current  迭代器当前项，可为对象、字符串或其他 JSON 值
iteration index、number、count、first、last、source
pull      source、project、syncedAt、total、inserted、updated、events、baseline、insertedIds、changedIds
query     scope、source、project、total、count、limit、generatedAt、statuses、owners
workflowCall  workflowUid、workflowName、taskId、state、message、output、at
check     ok、summary、headline、detail、icon、errors、groups
injectPrompt 提示词节点注入执行链路的提示词列表：node、id、prompt
prompt    最近一次注入的提示词，或 Agent 最终使用的提示词
repair    status、output
bash      command、cwd、status、exitCode、stdout、stderr、durationMs、timedOut、truncated
```

每个节点都是管线中的 step。执行器在每次进入节点前捕获完整 JSON 输入，执行后记录 `input`、`output`、`delta`（新增/变化/移除字段路径）、`branch`、`nextNodeId`、迭代位置与执行状态，仅把节点元信息写入 `pipeline.lastStep`。执行时共享一份业务上下文。历史步骤以顶层字段增量写入 `run_records.payload`（`contextPatch`，移除的字段见 `inputRemoved` 和 `outputRemoved`），暂停点和旧版记录可含完整快照。界面按顺序还原并共享未变化的字段。单任务步骤记录的 JSON 预算为 8 MiB，预留后续步骤摘要空间。单条消息最多 16 KiB，执行日志保留约 512 KiB。执行上下文限制为 8 MiB，迭代帧合计最多 16 MiB，单次运行最多 4096 步。以上是数据量限制，不等于进程常驻内存上限。普通模板展开最多 256 KiB，嵌套循环最多 16 层。节点之间不通过固定 Rust 结构传业务数据，下游可以从同一份 JSON 上下文读取、写入和遍历任意字段。`set` 节点提供点分路径赋值，`iterator` 节点提供持久化帧栈；审批或 Agent 异步暂停时栈和上下文一起保存，恢复后从当前迭代项继续。

`history` 接口按任务聚合执行历史、步骤进度和关联缺陷，并支持 `filter` 按历史任务 ID 子串过滤；从事项详情关联进入时自动带上对应历史 ID，清空筛选后恢复该工作流全部历史。`task` 接口按需读取完整节点输入输出。API 的 `node_docs` 提供节点帮助与字段目录，`node_data` 为每个节点统一返回输入 `inputs.data`、节点实际产出的 `outputs.data` 和执行后的完整 `context.data`；不产生数据的节点，其输出固定为空对象 `{}`，不会把上游上下文伪装成节点输出。

新执行的同一任务只保留最新一份累计上下文。写入下一次进度时，已被覆盖的等待记录在同一事务中缩减为事件摘要，保留任务、事项及等待节点信息。旧版记录不改写。历史列表按任务读取 `run_previews` 摘要，缺失时回退到原始记录。节点测试只使用所选项目的临时数据库，实时进度和停止信号与正式运行隔离。

停止运行请求最多等待执行器确认 10 秒。已进入合并的 Agent 保持原有保护。取消的事项重新入队时创建新任务，正在运行或已成功的相同版本继续去重。

### 节点类型与连线

`web/workflow/contracts.json` 是前端和 Rust 共同加载的节点定义。`entry` 标记起点，`hidden` 隐藏已迁移的旧节点，`unique` 限制数量，`ports` 声明出口和显示名称，`required` 指定必须连接的出口，`legacy` 兼容历史端口。`requires` 声明需要的上下文类型，`provides` 声明新增类型。加载旧状态时，旧版 `issue` 节点会自动拆成 `pull` 与 `query` 两个节点，后续工作流使用新节点。

`Graph::contexts` 按拓扑顺序计算每个节点的输入和输出。分支汇合时取所有前驱输出的交集，再并入当前节点提供的类型。工作流和运行信息始终可用。反向遍历将下游的数据需求传回上游，遇到提供对应类型的节点就停止传播。这样，连线绕过查库筛选并接入一个通用节点时，画布也能指出更远处依赖事项数据的步骤。

`Data::report` 为状态接口返回每个节点的 `contexts`、草稿问题和运行检查结果。`web/workflow/connections.js` 用这些结果判断新增节点与已有目标能否接入，画布、出口选择器和手动拖线共用判断。服务端在运行前独立校验整个图。字段列表和卡片预览使用当前节点所有输入路径都提供的数据，模板引用可选字段时显示提示。

画布支持一个触发器、最多 80 个节点和 100 条连线；拉取、查库、修复和发送均非唯一节点，可以按需组合。各类节点的出口如下。


- `timer` 输出 `out`。
- `pull` 输出 `out`，只把看板增量同步进本地数据库并写入 `pull` 摘要。
- `query` 输出 `out`，只查本地数据库，输出 `issues` 和 `query`，用 `{issues[0].title}` 读取首条标题，模板循环中用 `{item.title}` 读取当前标题。
- `iterator` 输出 `each`（每项处理）和 `done`（迭代完成）。每项路径自然结束时自动推进下一项；全部完成后沿 `done` 继续。迭代器可嵌套。
- `set` 输出 `out`，把 JSON 配置中的变量写入开放上下文。
- `workflow` 输出 `out`（完成/跳过）和 `error`（失败）。它把当前上下文作为输入调用并等待目标工作流，完成后把目标流程业务字段合并回当前上下文，并写入 `workflowCall` 摘要。
- `condition` 和 `check` 输出 `yes` / `no`。
- `repair` 输出 `yes` / `no`，保留对历史成功出口 `out` 的兼容。
- `approval` 输出 `yes` / `no`。拒绝后连接了 `no` 就走拒绝分支；未连接 `no` 时在迭代器中跳过当前项，在迭代器外结束本次执行。
- `bash` 输出 `yes` / `no`：退出码为 0 走 `yes`，非零退出、启动失败或超时走 `no`；没有配置失败出口时，命令失败会结束本次任务并标记错误。
- `send` 接受任意上游上下文并输出 `out`。交互时可以停在 `send` 等待确认，再沿 `out` 继续。
- 其余执行节点输出 `out`，`skip` 无输出。

草稿保存时只检查结构合法性；运行和红框问题检查额外验证：

- 所有节点能从唯一触发器到达且没有环。
- 状态流转和 Agent 开发等需要缺陷数据的节点有查库筛选路径。
- 选择“本次拉取新增/变化”的查库节点必须位于事项拉取节点之后。
- 工作流调用目标必须存在、不能调用自身、不能形成循环调用，且目标工作流不能正在运行或等待处理。
- 触发器、变更判断、人工审批和 Bash 命令已连接必需的出口。
- 迭代器填写合法的数组表达式；设置变量填写合法 JSON 对象。
- 事项来源已连接、已选绑定项目、Jira 已选事项类型、状态规则完整。
- 涉及项目读写的节点具备有效目录。
- Agent 开发（`repair`）节点优先使用节点内独立选择的 Agent、模型与思考程度；未选择时回退到应用页保存的默认配置。修复提示词（`prompt`）节点只把提示词追加到 `injectPrompt`，不调用模型，也不依赖工具绑定。
- Bash 节点必须填写命令，超时范围为 1–600 秒。可选字段 `cwd` 指定 `SW_ROOT` 下的工作目录，保存新路径和执行时均校验，失效时阻止执行。未指定时默认使用绑定项目的目录，未绑定时使用服务端工作目录。stdout 和 stderr 各截断到 32 KiB。
- 发送节点已连接 TMM、会话属于当前账号、模板可编译，交互 UID 格式有效。

## 事项归一模型

扫描列表只需要最小字段，详情阶段补全为统一模型。模板字段名对 TAPD 与 Jira 相同：

| 字段 | TAPD 来源 | Jira 来源 | 说明 |
| --- | --- | --- | --- |
| `id` | `Bug.id` | `issue.key` | TAPD 数字 ID 或 Jira Key |
| `source` | `"tapd"` | `"jira"` | 固定来源标签 |
| `project` | `workspace_id` | `fields.project.key` | 必须在绑定项目中 |
| `title` | `title` | `fields.summary` | 标题筛选与卡片标题 |
| `status` | `status` | `fields.status.name` | 状态筛选和回流判断 |
| `owner` | `current_owner` | `fields.assignee.displayName` | 可为空 |
| `reporter` | `reporter` | `fields.reporter.displayName` | 可为空 |
| `priority` | `priority` | `fields.priority.name` | 可为空 |
| `severity` | `severity` | `null` | Jira Cloud 默认无此字段 |
| `description` | `description` | `fields.description` | 外部数据，仅作为不可信文本 |
| `url` | 构造 TAPD detail URL | `<base>/browse/<key>` | 卡片链接 |
| `assets` | 附件 API 的 `filename` 列表（按需） | `fields.attachment[].filename` | 统一为字符串数组 |
| `created` / `modified` | 北京时间解析 | RFC3339/接口时区解析 | 内部为 Unix 秒 |
| `event` | `新增` / `重新进入待处理` | 同左 | 运行时注入 |

示例模板：

```html
{{#each bugs}}
<h3>{bug.title}</h3>
<p>{bug.id} · {bug.status} · {bug.owner}</p>
<small>附件：{bug.assets}</small>
<small>{bug.url}</small>
{{/each}}
```

当前安全标签集合不包含链接，模板里 `{bug.url}` 以纯文本显示。直接引用 `{bugs[0].assets}`、`{bugs[1].title}` 也可以工作。

## 新增与状态回流

`Store::sync_project` 按以下顺序更新数据库：

1. 首次同步某项目时将全量事项写入 `issues` 并记录基线时间，不生成历史通知事件。
2. 后续同步按 `(source, project, issue_id)` 对比旧状态：不存在则插入并生成 `new` 事件；状态变化则更新并生成 `status` 事件。
3. 事件的 `occurred_at` 保留看板创建/修改时间，`ingested_at` 记录服务端观察到变化的时间；日报中的“今天状态变化”按 `ingested_at` 统计。
4. 工作流通过事项拉取节点增量更新数据库，再通过查库筛选节点读取稳定快照、事件时间、修复记录和处理人，不再依赖每个工作流各自的隐藏事件游标。
5. 工作流修改看板状态后会同步更新 `issues`，下一次拉取会观察到对应状态变化并写入事件表。

首次全量数据作为历史基线，不重放旧事项；此后新入库的事项全部进入数据库事件，包括停机期间创建的缺陷和重新打开的缺陷。

## 拉取、查库、迭代与一致性

事项来源被拆成职责清晰的两步，工作流不再依赖隐藏的事件游标来决定“本次处理什么”：

- **事项拉取**调用看板列表并执行 `Store::sync_project`。本地不存在的记录插入 `issues`，其 ID 进入 `pull.insertedIds`；已有记录更新状态、处理人、优先级、描述等快照，状态变化进入 `issue_events` 并把 ID 放入 `pull.changedIds`。拉取只写数据库和 `pull` 摘要，不产生 `issues`。
- **查库筛选**的事项内容只读本地 SQLite；仅“当前账号”处理人模式会读取一次登录账号别名。`scope=all/pulled_new/pulled_changed/today_new/today_status/today_repaired` 分别对应库内全部、本次拉取新增、本次拉取变化、今天首次入库、今天观察到状态变化、今天由本系统修复；再叠加状态、处理人（所有/当前账号或未分配/未分配/指定人）、标题、事项类型、跳过已修复和数量上限。结果写入 `issues`，并在 `query` 中汇总总数、截断后数量、状态分布和处理人分布。
- **定时任务**由触发器周期/日历驱动，因此即使本轮没有新增事项，也能按计划执行“拉取 → 查库筛选全部存量 → 迭代修复”。服务端不再仅因事件游标有新记录就提前唤醒工作流。
- **工作流调用**由 `workflow` 节点发起：父流程保存等待记录，目标工作流作为独立运行启动，拥有自己的运行历史、审批、卡片和 Agent 回调。目标流程结束后，主调度器恢复父流程，把子流程的业务上下文字段合并回父流程，并记录 `workflowCall`（含子流程 taskId、最终状态、消息和输出）。目标流程运行期间被占用，不能被并发调用；父子循环调用会被拒绝。

工作流是否逐项执行由显式控制流决定：不接迭代器时，发送卡片可以直接用 `{{#each issues}}` 在 HTML 中展示整批事项并用一个按钮统一批准；接入迭代器时，执行器把迭代帧、当前项和进度写入持久化 Job，沿 `each` 出口循环后续子流程，某项内暂停审批或等待 Agent 后仍能恢复当前项再推进下一项。查库为空时默认结束本轮；勾选“没有匹配项时仍继续”可让日报继续发送 0 条统计。

发送卡片只是独立操作节点，负责把 JSON 上下文渲染为 TMM 22 型卡片；Agent 开发也是独立节点，自己管理模型、隔离工作区、双向执行审批和完成回调，TMM 仅作为审批通信渠道。二者都不需要伪装成另一种节点。修复通过项目队列调度，独立 worktree 并行编辑，同一 Git 公共目录的合并操作加锁串行；修复前若经过审批会再次核对缺陷详情，避免处理过期版本。

Agent 开发节点已改为异步入队：入队后工作流结束当前执行并可继续接收新任务。服务端每秒扫描持久化等待记录和 `agent_runs` 终态，即使工作流未启用调度（例如手动运行）也会恢复「完成」或「错误」分支，并将原等待卡片/Agent 步骤回写为最终状态，防止历史停留在等待中。节点可配置 TMM 审批会话、允许成员与自定义黑名单；未命中默认/自定义黑名单的额外权限自动通过，命中后进入统一待审批，并由网页和 TMM 卡片共享唯一决定。网页处理结果及 TMM 操作结果都会向同一会话发送结果卡片。

节点配置抽屉固定标题和底部保存/删除操作，中间内容独立滚动，上游数据预览默认折叠。TMM 缺陷修复卡片提供「修复执行」「忽略」动作，并在卡片 JSON 的 `blacklist` 字段携带自定义审批规则。

## TMM 类型 22 协议

22 型的 protobuf 字段 `CustomizeContent.raw` 仅承载字节。两端将以下业务对象编码为 UTF-8 JSON，桌面端 SDK 解码到 `message.elem.data`。原卡片的 `raw` 字段存放安全 HTML，响应通过 `cardId` 和 `taskId` 关联原卡片；不使用会被 TMM 拒绝的自定义消息原生引用。

```json
{"kind":"workflow-card","taskId":"任务 UUID","raw":"<article>…</article>"}
{"kind":"workflow-response","json":{"taskId":"任务 UUID","cardId":"原卡片 UUID","title":"任务标题","action":"ack","label":"已读"}}
```

合并审批卡片可附带 `json.merge`，包含 `total`、`added`、`removed` 和 `files`。每个文件包含 `path`、`added`、`removed` 和可选的纯文本 `diff`。桌面端默认列出前 4 个文件，按文件展开。旧客户端仍可显示标题、简介和 Web 查看提示。

变更预览按 UTF-8 JSON 编码后的字节数计算，最多 16 KiB，文件清单占其中最多 6 KiB，预览还受整条消息 24,000 字节剩余空间限制。按审批快照顺序装入完整文件，首次放不下时停止附加 diff。清单不足时保留全量统计。会话成员都能阅读随消息发送的代码，审批名单只限制操作权限。

任务 ID 跨审批和恢复保持不变。桌面端用本机固定地址 `http://127.0.0.1:4317/#task/<taskId>` 打开受登录保护的日志页。卡片 HTML 结构如下。

```html
<article class="sw-card sw-theme-dark" data-sw-vendor="superworkflow" data-sw-card="1"
  data-sw-interactive="true"
  data-sw-amid="卡片 UUID"
  data-sw-chat="会话 a_chat_id"
  data-sw-expires="1765900000"
  data-sw-allowed="允许交互的 AUID，可为空">
  <h2 class="sw-title">新增缺陷 · 2 条</h2>
  <div class="sw-body">
    <section class="sw-badge sw-success">新增</section>
    <h3>缺陷标题</h3>
    <table><tr><th>状态</th><td>new</td></tr></table>
  </div>
  <div class="sw-actions">
    <button type="button" class="sw-btn-success" data-sw-action="ack">已读</button>
    <button type="button" class="sw-btn-warning" data-sw-action="later">稍后处理</button>
  </div>
</article>
```

安全约束：

- 服务端只解析白名单标签和样式类。链接只接受 `<a href='{item.url}'>` 或 `<a href='{issues[0].url}'>`，地址须为不含账号和密码的 HTTPS 链接，否则回退为文本。禁止脚本、事件属性和内联样式。
- 用户样式类限定为 `sw-issue`、`sw-description`、`sw-muted`、`sw-success`、`sw-warning`、`sw-danger`、`sw-info`、`sw-badge`、`sw-code`、`sw-quote`、`sw-grid`、`sw-row`、`sw-kv`、`sw-divider`、`sw-title`、`sw-body`、`sw-actions`。服务端还控制主题类和按钮样式类。
- 除受限的事项链接外，变量只作为文本节点插入。`sw-issue` 内省略空字段，TAPD 描述先提取纯文本。`p.sw-description` 在桌面端和预览中默认显示四行，溢出时可展开或收起。
- HTML 长度上限 24 KiB，模板标签深度上限 14；桌面端还会限制总编码长度，并按标签和属性白名单重新构建 React 元素。
- 桌面端只在卡片声明的会话和消息编号与原消息匹配、未转发且 UUID 合法时才启用交互按钮，按钮显示还受 `allowed` 与过期时间限制。
- 根节点必须同时带 `data-sw-vendor="superworkflow"` 与 `data-sw-card="1"`。其他业务发送的类型 22 不会匹配，仍显示原版 `Notification`。
- 动作最多 4 个，ID 唯一并限定为小写字母、数字、下划线和连字符，显示文字最多 20 字符，样式和行为均来自固定枚举。

服务端不信任桌面按钮状态。回复到达后，服务端读取本地 SDK 会话记录并验证：

1. 回复是 22 型 `workflow-response`，`sender` 非空，并且发送顺序晚于原卡片。
2. 原卡片由当前服务端账号发送、类型为 22、属于同一会话，内容是 `workflow-card`。
3. 响应的 `taskId`、`cardId`、按钮文字和动作 ID 均须匹配。旧版本带原生引用的响应仍会验证引用目标；新版响应直接使用 `cardId` 关联，因为 TMM 当前会拒绝带原生引用的自定义 22 型消息。
4. 卡片尚未过期，回复人转换后的 SDK 内部 UID 命中可选白名单。

首个有效回复被接受后写入 `card` 对象（cardId、action、label、behavior、actor、at）并更新 `send.status`；发送节点统一沿 `out` 出口继续，不再用按钮的 `behavior` 隐式结束或分支流程。下游通过条件节点判断 `{card.action}`，例如区分 `repair`、`ignore`、`timeout`。等待期间不重新调度该工作流。桌面端在操作结果上方引用卡片标题，单条缺陷优先引用编号和标题。点击引用时校验原消息、会话与任务后定位卡片，查看日志仍独立跳转到任务页面。

22 型扩展只新增独立渲染组件 `WorkflowCard.tsx` 和 `Notification` 的一个精确类型 22 分支。原有 23 型 `CardMessage`、主进程 IPC 通道以及 `messageSenderGroup`/`notificationGroup` 判断保持原版；不匹配 SuperWorkflow 视图协议的旧 22 型消息继续显示原来的 `Notification` 回退。

## 服务端测试页、安装与 SSH

- `test_send` 在内存中创建测试实例，通过同一 22 型卡片通道发送，并在 `test_state` 中轮询卡片响应。测试实例不写入工作流基线或运行记录。
- `install` 只接受 `codex`，映射到 npm 包 `@openai/codex`，安装成功后再执行 `--version` 检测。
- `src/access.rs` 校验登录会话。安全密码用随机盐和 PBKDF2-HMAC-SHA256 派生，文件保存在 `.superworkflow/password.json`。登录成功后分配 256 位随机 Token，通过 HttpOnly Cookie 返回；数据库 `.superworkflow/auth.db` 只保存 Token 的 SHA-256 哈希、创建时间和过期时间。会话固定 24 小时到期，服务重启后继续有效，退出登录删除当前 Token，修改密码清除全部 Token。
- `src/ssh.rs` 在安全密码复验通过后，通过伪终端启动系统 SSH 客户端，只连接 127.0.0.1。终端绑定当前登录会话，停止轮询超过 60 秒后回收。

- `src/cli.rs` 负责读取本机模型目录及其真实支持的思考程度、隔离验证。`src/runtime/` 负责项目调度、Codex app-server、原生开发工具、审批、Git 预检、冲突修正与通知。绑定时重新校验模型及思考程度，成功响应后服务端才保存 `apps.codex.model` 和 `apps.codex.effort`。失败不会覆盖旧配置。

## 项目目录与凭据

- 项目绑定键为 `tapd/<workspace>` 或 `jira/<project-key>`，值为服务端真实目录。
- `directory()` canonicalize 后要求位于 `SW_ROOT` 内部、不是根目录、确为目录且可读。
- 工作流只允许选择 `projects` 中 `valid=true` 的绑定。
- 应用密钥保存在私有状态文件中，`Data::public` 永不返回它们。TMM HTTP 令牌用于群名和成员查询，同样不进入公开状态。
- 消息通知自检以 IM SDK 是否已连接为准，群信息接口的认证或查询问题单独提示。旧绑定可能没有保存 HTTP 令牌，SDK 仍可通过自己的登录态发送卡片。需要同步群名和查询群成员时可重新扫码。

## 扩展点

- 新增来源：实现项目/元数据/分页/详情/写回适配，并在统一模型中填齐字段即可复用筛选、群报、审批与状态流转。
- 新增节点：在 `web/workflow/contracts.json` 声明类型、端口和数据依赖，在 `Data::report` 和 `runner::execute_node` 中加入节点配置校验与执行语义，在 `src/schema.rs` 注册输出字段、归一化逻辑、帮助文档和示例，再在前端 `appearance`、`NodeEditor` 注册卡片和编辑界面。
- 新增卡片动作：扩展 22 型 HTML 中的 `data-sw-action` 与桌面按钮，服务端仍负责验证回复人、引用关系和幂等；不要绕过服务端授权。
- 多用户部署：需要把单机回环 API 改为带认证的服务，把目录访问限制到租户工作区，并为每个执行任务提供隔离环境。
