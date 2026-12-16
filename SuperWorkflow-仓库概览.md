# SuperWorkflow 仓库概览

> 面向团队共同背景的首次通读结论。基于 `main` 分支（提交 `3c29dc0 feat: implement history mode in Canvas component`）实地读码整理，配套官方文档 [README.md](file:///workspace/SuperWorkflow-12logszg/README.md)、[docs/ARCHITECTURE.md](file:///workspace/SuperWorkflow-12logszg/docs/ARCHITECTURE.md)、[docs/AGENT_RUNTIME_ARCHITECTURE.md](file:///workspace/SuperWorkflow-12logszg/docs/AGENT_RUNTIME_ARCHITECTURE.md)。

## 1. 项目是做什么的

SuperWorkflow 是**跑在开发者本机上的单用户工作流控制台**（不是 SaaS，也没有多租户）。它把一条「缺陷从被发现到被自动修好」的链路可视化成一棵可拖拽的节点图：

```text
定时触发 → TAPD/Jira 缺陷扫描 → 条件判断/自检 → TMM IM 卡片群报或审批
        → Codex CLI 自动修复（独立 Git worktree） → 审批 → 合并 → 看板状态写回
```

具体能力：

- **事项来源**：TAPD、Jira 统一归一成 15 字段的缺陷模型；首次同步只做历史基线，之后按 SQLite 事件表增量判定「新增 / 重新进入待处理」，每条工作流各自持有事件游标，停机期间的新增会在下次同步补上。
- **通知与交互**：TMM（公司 IM）扫码绑定后发送「22 型自定义卡片」，支持安全富文本模板、1~4 个交互按钮，卡片回复走统一校验后驱动工作流继续或结束。
- **Agent 修复**：把缺陷加进项目级修复队列，Codex CLI 在隔离 worktree 里改代码、跑命令，宿主做黑名单检查、审批、Git 预检、冲突修正和 CAS 合并。
- **运维面板**：工作流画布、执行历史、项目事项浏览、应用绑定、自检、SSH 终端。

运行形态：单进程 Rust 服务监听 `127.0.0.1:4317`，同时托管前端静态资源和 `/api`；前端只允许通过 `POST /api` 的 JSON `op` 协议访问。**服务端调度不依赖浏览器是否打开。**

## 2. 技术栈与主要框架

| 层 | 选型 |
| --- | --- |
| 后端语言 | Rust，**edition 2024**（代码中使用了 let-chains） |
| HTTP / 异步 | `axum` 0.8 + `tokio` 1（full）+ `async-stream` |
| 序列化 | `serde` / `serde_json`，核心状态基本是 `serde_json::Value` |
| 存储 | `rusqlite` 0.39（bundled SQLite），**手写 SQL，无 ORM、无迁移框架**；另有 JSON 状态文件 |
| 外部 HTTP | `reqwest`（`rustls-tls`，禁用默认特性） |
| 其他 | `chrono`（本地时区日历）、`uuid`、`ring`（PBKDF2/SHA-256）、`base64`、`portable-pty`（SSH 伪终端）、`semver`、`tempfile` |
| IM SDK | `im-sdk-rust`，**path 依赖 `../imsdk-v3/rust`，默认 feature `mailbox` 开启** |
| 前端 | React 19 + Vite 8，纯 `.jsx`（devDep 有 typescript 但无 `tsc` 步骤） |
| 图编辑 | `@xyflow/react` 13（React Flow） |
| 其他前端 | `lucide-react` 图标、`@xterm/xterm` + `addon-fit` 终端、`qrcode.react` 扫码 |
| 组件浏览 | Storybook 11（`@storybook/react-vite`）+ 4 个 `*.stories.jsx` |
| 测试 | 仅 Rust 侧 `cargo test`；前端无单测、仓库无 CI 配置 |

前端状态管理是 `useState` + Context + 定时轮询：主界面每 2.5s `{op:"state"}`，运行时面板走 `GET /api/runtime/events` SSE 并在断线时 15s 兜底（见 [App.jsx](file:///workspace/SuperWorkflow-12logszg/web/app/App.jsx#L124)、[Runtime.jsx](file:///workspace/SuperWorkflow-12logszg/web/runtime/Runtime.jsx#L28-L39)）。

## 3. 目录结构

```text
SuperWorkflow/
├─ Cargo.toml / Cargo.lock          # 单个 bin crate，无 workspace
├─ package.json / package-lock.json # Vite + React 前端
├─ index.html / vite.config.js      # 入口 HTML；dev 时 /api 代理到 4317
├─ src/                             # 后端（约 1.4 万行 Rust）
│  ├─ main.rs                       # 状态模型 + API op 分发 + 调度循环 + 服务启动
│  ├─ runner.rs                     # 单工作流执行、节点语义、审批/Agent 恢复
│  ├─ graph.rs                      # 图校验、端口规则、红框问题清单
│  ├─ schema.rs                     # 节点数据包 superworkflow.node-data/1、字段帮助、模板变量
│  ├─ store.rs                      # boards.db：项目基线、事项、事件、运行记录、统计
│  ├─ boards.rs / providers.rs      # TAPD/Jira 适配、应用绑定、CLI/TMM 初始化
│  ├─ cards.rs / qr.rs              # 22 型卡片编译发送与回复校验；TMM 扫码
│  ├─ check.rs / schedule.rs        # 自检项；日历触发器计算
│  ├─ access.rs / ssh.rs / cli.rs   # 登录会话；SSH 终端；Codex 模型探测
│  └─ runtime/                      # Agent 队列与隔离合并
│     ├─ mod.rs                     # Runtime DB、黑名单、入队
│     ├─ scheduler.rs               # 租约、CAS、终态/报告
│     ├─ live.rs                    # 手动任务、扫描入队
│     ├─ codex.rs                   # codex app-server JSON-RPC
│     ├─ workspace.rs               # worktree、Git 预检、合并
│     ├─ channel.rs                 # Agent 审批卡片投递
│     ├─ api.rs                     # runtime_* op 与 SSE
│     └─ schema.sql                 # runtime.db 结构
├─ web/                             # 前端，按功能分包
│  ├─ main.jsx                      # React 挂载（Guard → App）
│  ├─ app/                          # 应用壳、hash 路由、侧栏、上下文
│  ├─ access/                       # 登录守卫、密码、SSH
│  ├─ applications/                 # TAPD/Jira/TMM/Codex 绑定、扫码、目录
│  ├─ cards/                        # 卡片编辑器、预览、测试发送、示例 JSON
│  ├─ projects/                     # 看板/项目/目录/项目事项分页
│  ├─ runs/                         # 执行历史、任务详情、归档、自检、数据流
│  ├─ runtime/                      # Agent 队列、待审批、通知（Runtime.jsx + css）
│  ├─ workflow/                     # 画布、节点卡片/编辑器/帮助、触发器、模型
│  ├─ shared/                       # request、分页、日期、UI 原子件
│  └─ style.css                     # 全局样式（4800+ 行，单一文件）
├─ docs/                            # 两份架构文档（设计意图 + 目标态）
├─ scripts/                         # 4 个手工验证脚本（Agent/Codex/Git，非 CI）
├─ .storybook/                      # Storybook 配置（禁用 /api 代理）
└─ debug-storybook.log              # 误提交的本机日志（可删）
```

体量提示：`main.rs`(1790)、`runner.rs`(1759)、`schema.rs`(1435)、`store.rs`(1252)、`cards.rs`(1102)、`runtime/live.rs`(830) 是主要巨型文件；前端最大是 `runtime/Runtime.jsx`(918)、`runs/History.jsx`(796)、`workflow/Canvas.jsx`(555)。

## 4. 核心模块与职责

### 4.1 后端数据模型

`main.rs` 里三个核心结构，也是 `state.json` 的形状：

```text
Flow    名称/来源/项目/周期/提醒模式/状态集合/标题筛选/issue_type/日历 schedule/merge_approval
Graph   nodes[] (id, kind, x, y, text, policy) + edges[] (source, target, port)
Work    revision, enabled, next, event_cursor, running, active_task, pending,
        pending_agents[], repaired, last
Data    chat_names, works[], apps{source→Binding}, projects{key→绝对路径}
```

`Data::public` 是对外快照，**永不返回密钥**（绑定 secret、TMM HTTP token 都不在公开状态里）。

### 4.2 节点体系（改代码最容易踩的地方）

`Graph::validate` 的白名单共 12 种 `kind`：`timer / issue / condition / check / approval / transition / repair / record / skip / note / prompt`（`send` 也在其中，见 [graph.rs](file:///workspace/SuperWorkflow-12logszg/src/graph.rs#L139-L160)）。约束：

- 触发器 `timer`、事项来源 `issue`、`repair`（页面上叫「Agent 开发」）各最多 1 个；总节点 ≤ 80、连线 ≤ 100。
- 端口：`condition`/`check` → `yes|no`；`repair` → `yes|no|out`；`approval` → 仅 `yes`（拒绝即结束）；`skip` 无输出；其余 `out`。每个输出端口只能连一次，`timer` 不接受输入。
- 运行态额外要求：唯一入口、无环、所有节点可达、依赖缺陷数据的节点必须有来源路径、`send` 需要已连 TMM。

### 4.3 执行链

`runner::execute` → `execute_node` 按 kind 分派（[runner.rs](file:///workspace/SuperWorkflow-12logszg/src/runner.rs#L703)），每步产出 `input / output / delta / branch / nextNodeId / status` 并写入运行记录。两类「挂起-恢复」：

1. **卡片交互**：`send` 节点停在等待，回复到达后回写终态再沿 `out` 继续。
2. **Agent 异步**：`repair` 节点把任务入队后**立即结束当前执行**，工作流继续扫描；服务每秒轮询 `workflow_waits` / `agent_runs`，由 `runner::resume_agent` 走「完成」或「错误」分支（不依赖调度开关，手动运行同样恢复）。

### 4.4 运行时（Agent 队列）

- 每个项目一条队列（`project_queues`），默认每项目 2 个并行 turn、每条自动工作流 1 个、整机 `SW_AGENT_HOST_LIMIT` 默认 8。
- 幂等键 `(workflow, flow_revision, subject_type, subject, version)` 写入 `dispatch_ledger`，**先记账再推进游标**，保证「至少发现一次、只入队一次」。
- 所有领取/完成/审批决策都是 `UPDATE ... WHERE revision=?` 的 CAS，写入使用 `TransactionBehavior::Immediate` + WAL。
- 每个任务独立 worktree + 独立 `CODEX_HOME`，只复用模型路由，不继承用户插件/MCP/技能；命令连网与写共享 Git 目录被限制；命中内置/自定义黑名单才进入审批，其余自动放行并记 `approval.auto`。

### 4.5 与外部系统的接口面

| 外部依赖 | 调用点 | 说明 |
| --- | --- | --- |
| TAPD Open API `api.tapd.cn` | [providers.rs](file:///workspace/SuperWorkflow-12logszg/src/providers.rs#L82)、[boards.rs](file:///workspace/SuperWorkflow-12logszg/src/boards.rs) | 单条读取、项目/状态元数据、分页扫描、附件、状态写回 |
| Jira Cloud REST | 同上（`/project/search`、`/issue/search` 等） | 只执行唯一可用转换，字段缺失即停止 |
| imsdk-v3 / TMM | [providers.rs](file:///workspace/SuperWorkflow-12logszg/src/providers.rs#L272) 的 `connect`、[cards.rs](file:///workspace/SuperWorkflow-12logszg/src/cards.rs) | 依赖同级 `../imsdk-v3/rust`；无该依赖时 `mailbox` 特性关闭，卡片/扫码能力被 stub 掉 |
| Codex CLI | [src/cli.rs](file:///workspace/SuperWorkflow-12logszg/src/cli.rs)、[src/runtime/codex.rs](file:///workspace/SuperWorkflow-12logszg/src/runtime/codex.rs) | `codex app-server` 双向 JSON-RPC，固定已验证版本（README 记 0.178.0-alpha.5） |
| 本机 SSH | [src/ssh.rs](file:///workspace/SuperWorkflow-12logszg/src/ssh.rs) | 仅 127.0.0.1，密码复验后开伪终端 |

### 4.6 前端分层

`main.jsx` → `Guard`（登录守卫）→ `App`（壳 + hash 路由）。页面由 [navigation.jsx](file:///workspace/SuperWorkflow-12logszg/web/app/navigation.jsx) 的 `routes/titles/parents` 定义：`agents / agent / approvals / apps / projects / check / ssh / settings / tapd / jira / im / codex`，另有 `history`（含 `#history/<uid>`、`#task/<taskId>` 深链）与工作流画布。所有请求统一走 [request.jsx](file:///workspace/SuperWorkflow-12logszg/web/shared/request.jsx)（带 `X-Workflow: 1`，401 触发 `session-ended` 锁屏）。

## 5. 关键入口与请求链路

```text
浏览器
  │ POST /api  {op:"..."}  headers: Host=127.0.0.1:4317, X-Workflow: 1, Cookie
  ▼
axum::api (main.rs)
  ├─ 校验 Host + X-Workflow（不满足直接 403）
  ├─ access::check      登录/会话/改密/登出/SSH 控制帧；其余 op 验证 Token
  └─ route()            op 字符串分发
       ├─ runtime_*           → runtime::api::route（队列/审批/SSE 摘要）
       ├─ node_docs/node_data → schema（数据契约与预览）
       ├─ runs/history/task   → store（运行记录）
       ├─ state(bind/save/delete/pause/run/issue/enable/approve/reject…) → 修改 Data 后 persist()
       ├─ issues/sync_project/analytics/selfcheck → store / boards / check
       ├─ preview/meta/folders/models/version/install/test_* → cards/providers/cli
       └─ qr|poll             → qr（TMM 扫码）

GET /api/runtime/events → SSE（已提交 outbox 序号）
GET /<asset>            → 直读 dist/（index.html、assets/*.js|*.css）
```

三条长期后台任务在 `main()` 里随服务启动：调度循环（定时/日历触发、扫描、事件消费）、Agent 回调恢复循环（每秒）、卡片回复监听（`cards::listen`）。

启动主流程（[main.rs](file:///workspace/SuperWorkflow-12logszg/src/main.rs#L1319)）：建 `.superworkflow/`（0700）→ 打开 `boards.db`/`runtime.db`（结构版本不符则删库重建）→ 载入 `state.json` → 读 `SW_AGENT_HOST_LIMIT` → 修正 Codex 模型绑定 → canonicalize `SW_ROOT`（默认启动目录的父目录）→ 尝试恢复 TMM 连接 → 后台增量同步已绑定项目 → 绑定 `127.0.0.1:4317`。

## 6. 本地构建 / 运行 / 测试

### 前置条件

- Node.js + npm（仓库用 Vite 8 / Storybook 11，建议 Node 20+）
- Rust **2024 edition** 工具链（stable 1.85+）
- 同级目录 `../imsdk-v3/rust`（提供 `im-sdk-rust`）。**没有它时必须加 `--no-default-features`，否则 Cargo 直接解析失败。**
- Codex CLI（仅 Agent 修复/提示词节点需要），Git（Agent 合并需要），macOS 上部分验证脚本还需 `sandbox-exec`

### 启动（生产式，单端口）

```sh
npm ci
npm start          # = npm run build && cargo run
# 打开 http://127.0.0.1:4317
```

- 初始安全密码 `123456`，登录后到「设置」修改；Token 24 小时、持久化在 `auth.db`。
- 可用环境变量：`SW_ROOT=/绝对路径`（允许选择的项目目录范围，默认 CWD 的父目录）、`SW_AGENT_HOST_LIMIT=8`（整机 Agent 并发）。
- 可选启动参数：`--verify-agent`（补齐缺失的模型绑定）、`--enqueue <项目键> <修复要求>`（投一条需审批的手动任务）。
- 未构建 `dist/` 时页面 404，但 API 与调度仍可用。

### 前端开发（双进程）

```sh
cargo run --no-default-features     # 或带 mailbox：cargo run
npm run dev                         # Vite，/api 代理到 127.0.0.1:4317
```

`vite.config.js` 还显式 deny 了 `.superworkflow/**`、`.env*`、`.git/**` 的访问；Storybook 会去掉该代理（只用 fixture）。

### Storybook

```sh
npm run storybook        # 127.0.0.1:6006
npm run build-storybook  # 静态站
```

### 测试与静态检查（README 给定门槛）

```sh
cargo test --offline
cargo test --offline --no-default-features     # 无 imsdk 时的基线
cargo clippy --offline --no-deps -- -D warnings
npm run build
```

按需的只读/实测用例（默认 `#[ignore]`）：

```sh
cargo test --offline boards::tests::read_only_check -- --ignored --nocapture
cargo test --offline runtime::                                  # 队列/审批/合并事务
cargo test --offline --no-default-features native_developer_profile -- --ignored
cargo test --offline --no-default-features real_codex_transport  -- --ignored
cargo test --offline --no-default-features real_queued_merge     -- --ignored
```

`scripts/` 下 4 个独立验证脚本（不调用模型、不发消息，部分要求 macOS/Codex）：

```sh
bash   scripts/validate-agent-runtime.sh      # codex app-server 协议 + 临时 Git 仓库
node   scripts/validate-codex-approvals.mjs   # 审批三条路径 + thread/resume
bash   scripts/validate-worker-isolation.sh   # macOS 沙箱与投影隔离
python3 scripts/validate-merge-recovery.py    # 合并崩溃恢复 11 种状态
```

> 本环境说明：本次通读所处的沙箱**没有安装 cargo**，也没有 `node_modules`、`dist` 和 `../imsdk-v3`，因此上述命令未实地跑过，均来自 README / Cargo.toml / package.json / docs 的声明。首次在团队机器上落地时，建议先跑 `cargo test --offline --no-default-features` + `npm run build` 建立基线。

## 7. 数据与状态文件

全部位于启动目录下的 `.superworkflow/`（目录 0700，文件 0600，已 gitignore）：

| 文件 | 内容 | 丢了会怎样 |
| --- | --- | --- |
| `state.json` | 工作流配置、待处理任务、项目目录绑定、应用凭据（加密前） | 工作流/绑定全丢 |
| `boards.db` | 项目基线、全量事项、新增/状态事件、修复记录、运行记录 | 重新同步，历史运行记录丢失（归档保留） |
| `runtime.db` | 项目队列、Agent 运行、dispatch ledger、审批、卡片、回调等待、outbox、通知 | 队列与审批现场丢失 |
| `password.json` / `auth.db` | PBKDF2 密码、Token 哈希 | 重新登录/设密码 |
| `archives/<uuid>.json` + `.meta.json` | 删除工作流时归档的运行记录 | 不可恢复 |
| `{dev,prod}/<auid>/` | imsdk-v3 实例数据 | 重新扫码 |

**没有数据库迁移**：`boards.db` 用 `PRAGMA user_version`、`runtime.db` 用常量 `SCHEMA_VERSION`（当前为 1，`Runtime::open` 发现版本不是 0 且不等于该常量时直接删库重建）。当前是「未发版」状态，这是有意为之的取舍。

## 8. 后续改代码前必须知道的约定

**环境与平台**
1. 默认特性依赖仓库外的 `../imsdk-v3/rust`。只改普通后端逻辑时用 `--no-default-features` 免得被 SDK 卡住；**不要**为了本地编译而删掉 `mailbox` 特性——`cards.rs`/`qr.rs` 的 stub 分支靠它切换。
2. 代码里大量 `std::os::unix`、`portable-pty`、macOS 沙箱与 Codex 应用包假设 → **只支持 macOS/Linux，不支持 Windows**；Agent 链路目前只在 macOS 实机验证过。
3. 默认路径是相对启动目录的硬编码（`DB`、`ARCHIVES`、`dist`、`.superworkflow/*`），端口 `127.0.0.1:4317` 写死在 `main()` 与 `local_host()`。要换端口必须同时改这两处。

**安全边界（改这里最容易出事）**
4. 所有 `/api` 请求都要求 `Host: localhost:4317 | 127.0.0.1:4317` 且 `X-Workflow: 1`，再叠一层 Cookie Token。**不要把监听地址放开到 0.0.0.0、不要放宽 Host 校验**；README 明确写了「面向多人部署前需要独立鉴权、密钥托管与执行隔离」。
5. `Data::public` 是唯一对外出口，新增字段前先确认是否含凭据；TMM HTTP token、TAPD/Jira secret 不得进入公开状态或日志。
6. 卡片链路的安全约束必须整体保持：模板只接受白名单标签/`sw-*` 类、外部缺陷文本一律按不可信文本转义、HTML ≤ 24 KiB、动作 ≤ 4 且 ID 限定字符集、回复要校验发送者/会话/`taskId`/`cardId`/顺序/过期/UID 白名单。**服务端不信任桌面端按钮状态。**
7. 黑名单匹配是「大小写不敏感的子串 + `*` 通配」，新增规则请沿用 `DEFAULT_BLACKLIST` 风格；它只是审批触发器，不是沙箱替代品。

**契约与一致性**
8. 节点数据包 `superworkflow.node-data/1`（`schema.rs::VERSION`）是前后端 + 历史记录 + 模板变量的共同契约。改 `issue` 的 15 字段、`check`/`prompt`/`repair` 结构会同时影响卡片模板、`node_data` 预览和已存历史。
9. **新增/修改节点类型要同步 4 层**：`graph.rs` 的 `validate`+端口规则、`graph.rs` 的红框问题清单、`runner.rs::execute_node` 的执行语义、`schema.rs` 的字段/归一化/帮助/示例；再补前端 `workflow/model.jsx` 的 `specs`、`NodeEditor`、`NodeCard`、`NodeHelp`。漏一层就是「能存不能跑」或「红框不提示」。
10. 写库一律走 `Runtime::write`（Immediate 事务）和 `UPDATE ... WHERE revision=?` 的 CAS；调度器对「项目槽位 / 工作流 / 事项 / Provider 冷却 / 仓库锁」是**一次性全拿或全不拿**，不要在别处单独加锁路径，否则会死锁。
11. 外部副作用要先持久化意图：群报是「先推进游标再发送」，Agent 是「先写 `dispatch_ledger` 再推进游标」。破坏这个顺序会导致重复群报／重复入队。
12. 看板写回与工作区修改**不在同一个事务里**，失败后只能人工核对实际状态——涉及这类改动时，错误信息要写清「可能已部分生效」。
13. 改表结构要提升 `store.rs` 的 `user_version` 或 `runtime/mod.rs` 的 `SCHEMA_VERSION`，并接受「旧缓存被删、重新同步」的后果；不要偷偷写一套半成品迁移。

**代码风格与仓库卫生**
14. 后端用户可见错误、注释、文档统一中文；`ensure!` 的文案会直接回显到前端 toast，改文案时注意前端是否有依赖字符串的判断。
15. `clippy -D warnings` 是硬门槛；Rust 侧用了 2024 let-chains，别按 2021 写法改回去。前端没有 ESLint/tsc 步骤，`npm run build` 通过即视作类型无关的语法门槛。
16. 巨型文件改动前先定位：`main.rs` 的 `route()` 是超长 match，按 op 名搜索最快；`style.css` 单文件 4800 行，新增样式建议就近追加并沿用现有类名前缀。
17. `debug-storybook.log` 是被误提交的本机日志（含 `/Users/user/projects/...` 路径、EADDRINUSE 记录），可以安全删除并加进 `.gitignore`。
18. 文档漂移：README 里仍提到「测试页」「记录页」等旧导航，实际页面以 `web/app/navigation.jsx` 为准；`docs/AGENT_RUNTIME_ARCHITECTURE.md` 同时包含「已实现」与「目标态」，读的时候注意每节开头的状态声明。
19. 不要在真实用户仓库里试 Agent 功能：任务会创建 worktree、修改文件、合并分支；所有实验用临时仓库，且 `SW_ROOT` 决定可选的目录范围。
