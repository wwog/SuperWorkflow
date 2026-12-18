mod access;
mod stats;
mod actions;
mod bash;
mod providers;
mod ssh;
use anyhow::{Context, Result, bail, ensure};
use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::post,
};
use providers::{Binding, Mailbox};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    future::Future,
    io::Write,
    net::{Ipv4Addr, Ipv6Addr, UdpSocket},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::sync::{Mutex, mpsc, watch};

const DB: &str = ".superworkflow/state.json";
const ARCHIVES: &str = ".superworkflow/archives";
const PORT: u16 = 4317;
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
struct Flow {
    title: String,
    statuses: Vec<String>,
    merge_approval: bool,
    mode: String,
    actionable: Vec<String>,
    issue_type: String,
    name: String,
    source: String,
    project: String,
    #[serde(skip)]
    id: String,
    minutes: u64,
    filter: String,
    schedule: Option<schedule::Calendar>,
}
impl Default for Flow {
    fn default() -> Self {
        Self {
            name: "Bug 自动巡检".into(),
            title: String::new(),
            statuses: vec![],
            merge_approval: true,
            mode: "new".into(),
            actionable: vec!["new".into(), "reopened".into()],
            issue_type: String::new(),
            source: "tapd".into(),
            project: "45336192".into(),
            id: String::new(),
            minutes: 5,
            filter: String::new(),
            schedule: None,
        }
    }
}
impl Flow {
    pub fn matches(&self, title: &str, status: &str) -> bool {
        (self.statuses.is_empty() || self.statuses.iter().any(|item| item == status))
            && title
                .to_lowercase()
                .contains(&self.title.trim().to_lowercase())
    }
}

mod boards;
mod cards;
mod messages;
mod check;
mod cli;
mod graph;
mod schedule;
mod store;
static START: std::sync::LazyLock<u64> = std::sync::LazyLock::new(now);
mod qr;
mod runner;
mod runtime;
mod schema;
use graph::Graph;
fn uid() -> String {
    uuid::Uuid::new_v4().to_string()
}
fn has_board_data(graph: &Graph) -> bool {
    graph.has("stats") || graph.has("pull") || graph.has("query") || graph.has("issue")
}
fn migrate_issue_nodes(work: &mut Work) {
    let issues: Vec<(String, f64, f64)> = work
        .graph
        .nodes
        .iter()
        .filter(|node| node.kind == "issue")
        .map(|node| (node.id.clone(), node.x, node.y))
        .collect();
    for (id, x, y) in issues {
        let Some(node) = work.graph.nodes.iter_mut().find(|node| node.id == id) else {
            continue;
        };
        node.kind = "pull".into();
        node.x = x - 140.;
        node.text.clear();
        let query_id = uid();
        let statuses = if work.flow.mode == "new" {
            Vec::new()
        } else if !work.flow.actionable.is_empty() {
            work.flow.actionable.clone()
        } else {
            work.flow.statuses.clone()
        };
        let config = json!({
            "scope": if work.flow.mode == "new" { "pulled_new" } else { "all" },
            "statuses": statuses,
            "ownerMode": "current",
            "owner": "",
            "title": work.flow.title,
            "issueType": work.flow.issue_type,
            "limit": 50,
            "order": "modified_desc",
            "skipRepaired": false,
            "emptyContinue": false,
        });
        work.graph.nodes.push(graph::Node {
            id: query_id.clone(),
            kind: "query".into(),
            x: x + 140.,
            y,
            text: config.to_string(),
            owner: String::new(),
            agent: String::new(),
            model: String::new(),
            effort: String::new(),
            policy: graph::NodePolicy::default(),
            timeout: None,
            parallel: false,
            cwd: String::new(),
        });
        for edge in &mut work.graph.edges {
            if edge.source == id {
                edge.source = query_id.clone();
            }
        }
        work.graph.edges.push(graph::Edge {
            source: id,
            target: query_id,
            port: "out".into(),
        });
    }
}
#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
struct Work {
    uid: String,
    flow: Flow,
    graph: Graph,
    enabled: bool,
    next: u64,
    waiting_for_slot: bool,
    event_cursor: i64,
    last: Value,
    running: bool,
    active_task: Option<String>,
    #[serde(skip)]
    live_steps: Option<watch::Sender<Vec<Value>>>,
    #[serde(skip)]
    stop_signal: Option<watch::Sender<runner::StopStatus>>,
    pending: Option<runner::Job>,
    pending_agents: Vec<runner::AgentWait>,
    subflow_wait: Option<runner::SubflowWait>,
    repaired: Value,
    revision: u64,
}
#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
struct Data {
    chat_names: BTreeMap<String, String>,
    works: Vec<Work>,
    apps: BTreeMap<String, Binding>,
    projects: BTreeMap<String, String>,
    device: String,
}
#[derive(Clone, Serialize)]
struct TestRun {
    id: String,
    chat: String,
    name: String,
    amid: String,
    expires: u64,
    created: u64,
    status: String,
    decision: Option<String>,
    action: Option<String>,
    behavior: Option<String>,
    actor: Option<String>,
    replied_at: Option<u64>,
    #[serde(skip)]
    wait: Option<cards::Wait>,
}
struct TestUpdate {
    id: String,
    status: String,
    decision: Option<String>,
    action: Option<String>,
    behavior: Option<String>,
    actor: Option<String>,
    at: Option<u64>,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct VerifyStep {
    id: &'static str,
    label: &'static str,
    status: &'static str,
    detail: String,
    started_at: Option<u64>,
    finished_at: Option<u64>,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Verification {
    id: String,
    app: String,
    model: String,
    effort: String,
    status: &'static str,
    message: String,
    error: Option<String>,
    started_at: u64,
    updated_at: u64,
    finished_at: Option<u64>,
    steps: Vec<VerifyStep>,
}
const VERIFY_STEPS: [(&str, &str); 6] = [
    ("cli", "检查 Codex 接入点"),
    ("catalog", "读取 app-server 模型目录"),
    ("validate", "校验所选模型与思考程度"),
    ("process", "启动 app-server 会话"),
    ("response", "完成握手并等待模型响应"),
    ("save", "保存配置到服务端"),
];
const VERIFY_CANCELLED: &str = "验证已取消";
impl Verification {
    fn new(id: String, app: String, model: String, effort: String) -> Self {
        let at = now();
        Self {
            id,
            app,
            model,
            effort,
            status: "running",
            message: "准备验证模型".into(),
            error: None,
            started_at: at,
            updated_at: at,
            finished_at: None,
            steps: VERIFY_STEPS
                .into_iter()
                .map(|(id, label)| VerifyStep {
                    id,
                    label,
                    status: "pending",
                    detail: String::new(),
                    started_at: None,
                    finished_at: None,
                })
                .collect(),
        }
    }
    fn begin_step(&mut self, id: &str, detail: impl Into<String>) {
        let at = now();
        if let Some(step) = self.steps.iter_mut().find(|step| step.id == id) {
            step.status = "running";
            step.detail = detail.into();
            step.started_at.get_or_insert(at);
            step.finished_at = None;
            self.message = step.label.to_owned();
        }
        self.updated_at = at;
    }
    fn finish_step(&mut self, id: &str, detail: impl Into<String>) {
        let at = now();
        if let Some(step) = self.steps.iter_mut().find(|step| step.id == id) {
            step.status = "done";
            step.detail = detail.into();
            step.finished_at = Some(at);
        }
        self.updated_at = at;
    }
    fn finish(&mut self, status: &'static str, message: impl Into<String>, error: Option<String>) {
        let at = now();
        if status == "succeeded" {
            for step in &mut self.steps {
                if step.status == "running" {
                    step.status = "done";
                    step.finished_at = Some(at);
                }
            }
        } else if let Some(step) = self
            .steps
            .iter_mut()
            .rev()
            .find(|step| step.status == "running")
        {
            step.status = if status == "cancelled" {
                "cancelled"
            } else {
                "failed"
            };
            step.detail = if status == "cancelled" {
                "已停止".into()
            } else {
                "执行失败".into()
            };
            step.finished_at = Some(at);
        }
        self.status = status;
        self.message = message.into();
        self.error = error;
        self.updated_at = at;
        self.finished_at = Some(at);
    }
}
struct Service {
    data: Data,
    root: PathBuf,
    store: store::Store,
    runtime: Arc<runtime::Runtime>,
    im: Option<Mailbox>,
    ticket: Option<qr::Ticket>,
    tests: Vec<TestRun>,
    cache_reset: bool,
    verification: Option<Verification>,
    verify_cancel: Option<watch::Sender<bool>>,
}
type Shared = Arc<Mutex<Service>>;
fn key(source: &str, p: &str) -> Result<String> {
    let valid = match source {
        "tapd" => p.bytes().all(|x| x.is_ascii_digit()),
        "jira" => {
            p.starts_with(|x: char| x.is_ascii_uppercase())
                && p.bytes()
                    .all(|x| x.is_ascii_uppercase() || x.is_ascii_digit() || x == b'_')
        }
        _ => false,
    };
    ensure!(
        valid && !p.is_empty() && p.len() < 64,
        "无效的项目编号或项目 Key"
    );
    Ok(format!("{source}/{p}"))
}
fn directory(root: &Path, path: &str) -> Result<String> {
    let dir = Path::new(path);
    ensure!(dir.is_absolute(), "请填写服务端绝对路径");
    let real = dir.canonicalize().context("目录不存在或无权访问")?;
    ensure!(
        real.starts_with(root) && real != root && real.is_dir(),
        "目录必须位于 {} 下",
        root.display()
    );
    fs::read_dir(&real).context("服务端无法读取此目录")?;
    Ok(real.to_string_lossy().into())
}
fn archive_file(dir: &Path, id: &str, suffix: &str) -> Result<PathBuf> {
    ensure!(
        id.len() == 36 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-'),
        "无效的归档编号"
    );
    Ok(dir.join(format!("{id}{suffix}")))
}
fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_extension("tmp");
    let result = (|| -> Result<()> {
        let mut file = fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .mode(0o600)
            .open(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&tmp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}
fn archive_summary(record: &Value) -> Value {
    json!({
        "id": record["id"],
        "workflowUid": record["workflowUid"],
        "workflowName": record["workflowName"],
        "archivedAt": record["archivedAt"],
        "runCount": record["runCount"],
        "lastAt": record["lastAt"],
    })
}
fn archive_record(work: &Work, runs: Vec<Value>, id: String, archived_at: u64) -> Value {
    let last_at = runs
        .iter()
        .filter_map(|run| run["at"].as_u64())
        .max()
        .unwrap_or(0);
    json!({
        "schema": "superworkflow.archive/1",
        "id": id,
        "workflowUid": work.uid,
        "workflowName": work.flow.name,
        "archivedAt": archived_at,
        "runCount": runs.len(),
        "lastAt": last_at,
        "flow": work.flow,
        "graph": work.graph,
        "runs": runs,
    })
}
fn write_archive(dir: &Path, record: &Value) -> Result<(PathBuf, PathBuf)> {
    let id = field(record, "id")?;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    let full = archive_file(dir, id, ".json")?;
    let meta = archive_file(dir, id, ".meta.json")?;
    write_private(&full, &serde_json::to_vec_pretty(record)?)?;
    if let Err(error) = write_private(&meta, &serde_json::to_vec_pretty(&archive_summary(record))?)
    {
        let _ = fs::remove_file(&full);
        return Err(error);
    }
    Ok((full, meta))
}
fn remove_archive_files(files: &(PathBuf, PathBuf)) {
    let _ = fs::remove_file(&files.0);
    let _ = fs::remove_file(&files.1);
}
fn list_archives_in(dir: &Path) -> Vec<Value> {
    let Ok(entries) = fs::read_dir(dir) else {
        return vec![];
    };
    let mut archives: Vec<Value> = entries
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().ends_with(".meta.json"))
        .filter_map(|entry| fs::read(entry.path()).ok())
        .filter_map(|raw| serde_json::from_slice::<Value>(&raw).ok())
        .filter(|record| record["id"].is_string())
        .collect();
    archives.sort_by_key(|record| std::cmp::Reverse(record["archivedAt"].as_u64().unwrap_or(0)));
    archives
}
fn read_archive_in(dir: &Path, id: &str) -> Result<Value> {
    let path = archive_file(dir, id, ".json")?;
    let raw = fs::read(path).context("归档记录不存在")?;
    serde_json::from_slice(&raw).context("归档记录格式异常")
}
impl Data {
    fn persist(&self) -> Result<()> {
        if cfg!(test) {
            return Ok(());
        }
        self.persist_to(Path::new(DB))
    }
    fn persist_to(&self, path: &Path) -> Result<()> {
        write_private(path, &serde_json::to_vec(self)?)
    }
    fn public(&self, root: &Path, online: bool, store: &store::Store) -> Value {
        let apps = self
            .apps
            .iter()
            .map(|(k, b)| {
                let mut app = json!({
                    "info": b.info,
                    "model": b.model,
                    "effort": b.effort,
                    "account": providers::mask(&b.account),
                    "secret": providers::mask(&b.secret),
                    "url": b.url,
                    "ak": b.ak,
                    "tn": b.tn,
                    "dev": b.dev
                });
                if k == "im" {
                    app["hasApiToken"] = json!(!b.api_token.trim().is_empty());
                }
                (k, app)
            })
            .collect::<BTreeMap<_, _>>();
        let projects = self
            .projects
            .iter()
            .map(|(k, p)| {
                let (source, project) = k.split_once('/').unwrap_or(("", ""));
                let sync = store.sync_state(source, project).unwrap_or_default();
                json!({
                    "key": k,
                    "path": p,
                    "valid": directory(root,p).as_ref().ok()==Some(p),
                    "issueCount": sync.total_issues,
                    "syncedAt": sync.synced_at,
                    "initialSyncAt": sync.initial_sync_at,
                    "syncError": sync.last_error,
                })
            })
            .collect::<Vec<_>>();

        let works: Vec<_> = self
            .works
            .iter()
            .map(|w| {
                let sync = if w.flow.project.is_empty() {
                    store::SyncState::default()
                } else {
                    store
                        .sync_state(&w.flow.source, &w.flow.project)
                        .unwrap_or_default()
                };
                let runs = store.run_overview(&w.uid).unwrap_or_default();
                let mut value=json!({"uid":w.uid,"revision":w.revision,"flow":w.flow,"graph":w.graph,"enabled":w.enabled,"running":w.running,"activeTask":w.active_task,"next":w.next,"latestRun":runs.latest_run,"latestEvent":runs.latest_event,"runCount":runs.run_count,"sync":{"issues":sync.total_issues,"syncedAt":sync.synced_at,"lastError":sync.last_error}});
                let mut report = self.report(w, root);
                if !online {
                    for n in w.graph.nodes.iter().filter(|n| matches!(n.kind.as_str(), "send" | "sendMessage")) {
                        let errors = report.errors.entry(n.id.clone()).or_default();
                        if !errors.iter().any(|item| item["to"] == "im") {
                            errors.push(json!({"message":"请重新连接 TMM","to":"im"}));
                        }
                        if report.ready.is_ok() {
                            report.ready = Err(anyhow::anyhow!("请重新连接 TMM"));
                        }
                    }
                }
                value["contexts"] = json!(report.contexts);
                value["errors"] = json!(report.errors);
                value["problem"] = json!(report.ready.err().map(|e| e.to_string()));
                value["last"] = Value::Null;
                value["repaired"] = Value::Null;
                value["stopping"] = json!(w.stop_signal.as_ref().is_some_and(|tx| matches!(*tx.borrow(), runner::StopStatus::Requested)));
                value["pending"] = w
                    .pending
                    .as_ref()
                    .map(|j| json!({"id":j.id,"taskId":j.task_id,"card":j.card.is_some(),"message":j.message,"issue":j.issue,"bug":j.data["issue"],"iteration":j.data.get("iteration"),"at":j.at}))
                    .unwrap_or(Value::Null);
                value["pendingAgents"] = json!(w
                    .pending_agents
                    .iter()
                    .map(|wait| json!({
                        "runId": wait.run_id,
                        "taskId": wait.job.task_id,
                        "nodeId": wait.node_id,
                        "at": wait.at
                    }))
                    .collect::<Vec<_>>());
                value["subflowWait"] = w
                    .subflow_wait
                    .as_ref()
                    .map(|wait| {
                        json!({
                            "nodeId": wait.node_id,
                            "workflowUid": wait.workflow_uid,
                            "workflowName": self
                                .works
                                .iter()
                                .find(|item| item.uid == wait.workflow_uid)
                                .map(|item| item.flow.name.clone())
                                .unwrap_or_default(),
                            "taskId": wait.child_task_id,
                            "at": wait.at,
                        })
                    })
                    .unwrap_or(Value::Null);
                value
            })
            .collect();
        let installed = json!({"codex":providers::installed("codex")});
        json!({"started":*START,"apps":apps,"projects":projects,"root":root,"works":works,"archives":list_archives_in(Path::new(ARCHIVES)),"online":online,"installed":installed})
    }
    fn load(raw: Value, db: Option<&store::Store>) -> Result<Self> {
        let mut d: Data = serde_json::from_value(raw.clone())?;
        d.apps.remove("claude");
        d.apps.remove("opencode");
        if d.device.is_empty() {
            d.device = uid();
        }
        let legacy = raw.get("works").is_none()
            && (raw.get("flow").is_some_and(Value::is_object)
                || raw.get("layout").is_some_and(Value::is_array));
        if d.works.is_empty() && legacy {
            let mut w: Work = serde_json::from_value(raw.clone())?;
            w.uid = uid();
            w.graph = Graph::legacy(&raw["layout"]);
            w.graph.nodes[2].text = std::mem::take(&mut w.flow.filter);
            if raw["flow"]["cli"].as_str().is_some_and(|k| !k.is_empty()) {
                w.graph.nodes[3].kind = "prompt".into();
            }
            d.works.push(w);
        }
        for (i, w) in d.works.iter_mut().enumerate() {
            migrate_issue_nodes(w);
            for node in w.graph.nodes.iter_mut().filter(|node| node.kind == "send") {
                cards::upgrade_repair(&mut node.text);
            }
            let old = if raw["works"][i].is_null() {
                &raw["flow"]
            } else {
                &raw["works"][i]["flow"]
            };
            if [("repair_cli", "repair"), ("cli", "prompt")]
                .iter()
                .any(|(key, node)| {
                    w.graph.has(node) && matches!(old[*key].as_str(), Some("claude" | "opencode"))
                })
            {
                w.pause();
                w.revision += 1;
            }
            if let Some(job) = &mut w.pending
                && job.task_id.is_empty()
            {
                job.task_id = uid();
            }
            if raw["works"][i]["flow"]["all"] == false {
                w.pause();
            }
            if w.running {
                w.running = false;
                w.subflow_wait = None;
                w.pause();
                let task_id = w.active_task.take().unwrap_or_else(uid);
                if let Some(db) = db {
                    let run = json!({
                        "workflowUid": w.uid,
                        "taskId": task_id,
                        "at": now(),
                        "kind": "恢复",
                        "state": "error",
                        "msg": "服务重启，任务中断，请检查工作区后重试",
                        "trace": [],
                        "steps": [],
                    });
                    let _ = db.add_run(&w.uid, &run);
                }
            }
        }
        Ok(d)
    }
    fn index(&self, v: &Value) -> Result<usize> {
        self.works
            .iter()
            .position(|w| v["uid"] == w.uid)
            .context("请选择工作流")
    }
    fn bound(&self, f: &Flow, root: &Path) -> Result<String> {
        let path = self
            .projects
            .get(&key(&f.source, &f.project)?)
            .context("请为看板项目选择服务端目录")?;
        ensure!(directory(root, path)? == *path, "目录已变化，请重新选择");
        Ok(path.clone())
    }
    fn command_directory(&self, f: &Flow, root: &Path, cwd: &str) -> Result<PathBuf> {
        let path = if !cwd.is_empty() {
            cwd
        } else if let Ok(project_key) = key(&f.source, &f.project)
            && let Some(bound) = self.projects.get(&project_key)
        {
            bound
        } else {
            ensure!(root.is_dir(), "服务端工作目录不存在");
            return Ok(root.to_path_buf());
        };
        let real = directory(root, path)?;
        ensure!(real == path, "工作目录已变化，请重新选择");
        Ok(PathBuf::from(real))
    }
    fn check(&self, w: &Work, root: &Path) -> Result<()> {
        self.report(w, root).ready
    }
}
impl Work {
    fn uses_board(&self, source: &str, project: Option<&str>) -> bool {
        (has_board_data(&self.graph) && self.flow.source == source
            && project.is_none_or(|p| self.flow.project == p))
            || self.graph.nodes.iter().any(|node| {
                node.sync_source() == Some(source) && project.is_none_or(|p| node.text == p)
            })
    }

    fn pause(&mut self) {
        self.enabled = false;
        self.waiting_for_slot = false;
        self.next = 0
    }
    fn due(&self, at: u64) -> bool {
        self.enabled
            && !self.running
            && self.pending.is_none()
            && self.subflow_wait.is_none()
            && self.next <= at
    }
    fn invalidate(&mut self) -> Result<()> {
        ensure!(
            !self.running
                && self.pending.is_none()
                && self.pending_agents.is_empty()
                && self.subflow_wait.is_none(),
            "请先结束任务或处理待审批事项"
        );
        self.pause();
        self.last = Value::Null;
        self.revision += 1;
        Ok(())
    }
}
fn field<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str().context("缺少字段")
}
async fn action(s: &mut Service, v: Value) -> Result<()> {
    let mut d = s.data.clone();
    let mut archived_files = None;
    let mut deleted_uid = None;
    match field(&v, "op")? {
        "state" => return Ok(()),
        "bind" | "probe" => {
            let k = field(&v, "app")?;
            let mut b: Binding = if v["op"] == "probe" {
                d.apps.get(k).context("尚未绑定")?.clone()
            } else {
                serde_json::from_value(v["binding"].clone())?
            };
            if v["op"] == "bind"
                && let Some(old) = d.apps.get(k)
            {
                providers::keep_masked(old, &mut b);
            }
            let p = v["project"].as_str().unwrap_or("45336192");
            if k == "tapd" {
                key(k, p)?;
            }
            if k == "im" {
                ensure!(v["op"] == "probe", "请使用扫码绑定");
                #[cfg(feature = "mailbox")]
                if let Some(im) = s.im.take() {
                    im.destroy().await;
                }
                s.im = Some(providers::connect(&b).await?);
                b.secret.clear();
                b.info = "IM SDK 已初始化".into();
            } else {
                b.info = providers::probe(k, &b, p).await?;
            }

            if v["op"] == "bind" && matches!(k, "tapd" | "jira") {
                for w in d
                    .works
                    .iter_mut()
                    .filter(|w| w.uses_board(k, None))
                {
                    w.invalidate()?;
                }
            }
            d.apps.insert(k.into(), b);
        }
        "unbind" => {
            let k = field(&v, "app")?;
            for w in &mut d.works {
                if w.uses_board(k, None)
                    || (k == "im" && w.graph.sends_to_im())
                    || (k == "codex" && w.graph.uses_agent_defaults())
                {
                    w.invalidate()?;
                }
            }
            #[cfg(feature = "mailbox")]
            if k == "im"
                && let Some(im) = s.im.take()
            {
                im.clear_last_login_info().await.ok();
                im.destroy().await;
            }
            if k == "im" {
                d.chat_names.clear();
            }
            d.apps.remove(k);
        }
        "project" | "remove" => {
            let source = field(&v, "source")?.to_owned();
            let project = field(&v, "project")?.to_owned();
            let k = key(&source, &project)?;

            for w in &mut d.works {
                if w.uses_board(&source, Some(&project)) {
                    w.invalidate()?;
                    w.repaired = Value::Null;
                }
            }
            if v["op"] == "remove" {
                d.projects.remove(&k);
            } else {
                let path = directory(&s.root, field(&v, "path")?)?;
                let binding = d
                    .apps
                    .get(&source)
                    .cloned()
                    .context("请先连接事项来源后再绑定项目")?;
                let flow = Flow {
                    source: source.clone(),
                    project: project.clone(),
                    ..Default::default()
                };
                let rows = boards::list(&flow, &binding).await?;
                s.store.sync_project(&source, &project, &rows, now())?;
                d.projects.insert(k, path);
            }
        }

        "save" => {
            let f: Flow = serde_json::from_value(v["flow"].clone())?;
            if let Some(calendar) = &f.schedule {
                ensure!(f.minutes == 0, "日历定时不能同时设置间隔");
                calendar.next(now())?;
            }
            ensure!(
                !f.name.trim().is_empty() && f.name.len() <= 180 && f.minutes <= 1440,
                "工作流名称或周期无效"
            );
            ensure!(
                matches!(f.mode.as_str(), "new" | "return" | "both")
                    && matches!(f.source.as_str(), "jira" | "tapd"),
                "不支持的扫描规则"
            );
            if !f.project.is_empty() {
                key(&f.source, &f.project)?;
            }
            let g: Graph = serde_json::from_value(v["graph"].clone())?;
            g.validate(false)?;
            let created = v["uid"].is_null();
            let i = if created {
                d.works.push(Work {
                    uid: uid(),
                    event_cursor: if f.project.is_empty() {
                        0
                    } else {
                        s.store.latest_event_id(&f.source, &f.project)?
                    },
                    ..Default::default()
                });
                d.works.len() - 1
            } else {
                d.index(&v)?
            };
            let old = &d.works[i];
            ensure!(
                created || v["revision"] == old.revision,
                "配置已更新，请重新加载后再编辑"
            );
            for node in &g.nodes {
                if !node.cwd.is_empty()
                    && !old.graph.node(&node.id).is_ok_and(|n| n.cwd == node.cwd)
                {
                    d.command_directory(&f, &s.root, &node.cwd)?;
                }
            }
            let target = (&f.source, &f.project) != (&old.flow.source, &old.flow.project);
            if target && !f.project.is_empty() {
                d.bound(&f, &s.root)?;
            }
            let w = &mut d.works[i];
            let shape = |g: &Graph| {
                g.nodes
                    .iter()
                    .map(|n| {
                        (
                            &n.id,
                            &n.kind,
                            &n.text,
                            &n.owner,
                            &n.agent,
                            &n.model,
                            &n.effort,
                            &n.policy,
                            n.timeout,
                            &n.cwd,
                        )
                    })
                    .map(|n| json!(n))
                    .collect::<Vec<_>>()
            };
            let reset = target || f.issue_type != w.flow.issue_type;
            let changed = reset
                || f.merge_approval != w.flow.merge_approval
                || f.title != w.flow.title
                || f.statuses != w.flow.statuses
                || f.mode != w.flow.mode
                || f.actionable != w.flow.actionable
                || f.filter != w.flow.filter
                || shape(&g) != shape(&w.graph)
                || g.edges != w.graph.edges;
            if changed || f.minutes != w.flow.minutes || f.schedule != w.flow.schedule {
                ensure!(
                    !w.running
                        && w.pending.is_none()
                        && w.pending_agents.is_empty()
                        && w.subflow_wait.is_none(),
                    "运行或待审批时无法更改执行逻辑"
                );
                w.pause();
                if changed {
                    w.last = Value::Null;
                }
                if reset {
                    w.repaired = Value::Null;
                    w.event_cursor = s.store.latest_event_id(&f.source, &f.project)?;
                }
            }
            w.graph = g;
            w.flow = f;
            w.revision += 1;
        }
        "delete" => {
            let i = d.index(&v)?;
            let work = &d.works[i];
            ensure!(
                !work.running
                    && work.pending.is_none()
                    && work.pending_agents.is_empty()
                    && work.subflow_wait.is_none(),
                "请先结束任务或处理待审批事项"
            );
            let runs = s.store.all_runs(&work.uid)?;
            let workflow_uid = work.uid.clone();
            let archive = archive_record(work, runs, uid(), now());
            archived_files = Some(write_archive(Path::new(ARCHIVES), &archive)?);
            d.works.remove(i);
            deleted_uid = Some(workflow_uid);
        }
        "pause" => {
            let i = d.index(&v)?;
            d.works[i].pause();
        }
        _ => bail!("未知操作"),
    }
    if let Err(error) = d.persist() {
        if let Some(files) = &archived_files {
            remove_archive_files(files);
        }
        return Err(error);
    }
    s.data = d;
    if let Some(workflow_uid) = deleted_uid {
        s.store.delete_runs(&workflow_uid)?;
    }
    Ok(())
}
fn folders(root: &Path, v: &Value) -> Result<Value> {
    let path = v["path"].as_str().unwrap_or_default();
    let dir = if path.is_empty() || Path::new(path) == root {
        root.to_owned()
    } else {
        PathBuf::from(directory(root, path)?)
    };
    let mut dirs: Vec<_> = fs::read_dir(&dir)?
        .flatten()
        .filter(|e| {
            e.file_type().is_ok_and(|t| t.is_dir())
                && !e.file_name().to_string_lossy().starts_with('.')
        })
        .map(|e| e.path())
        .collect();
    dirs.sort();
    Ok(json!({"path":dir,"dirs":dirs,"parent":if dir!=root{dir.parent()}else{None}}))
}
fn agent_kind(kind: &str) -> Result<()> {
    ensure!(kind == "codex", "不支持的编程工具");
    Ok(())
}
fn test_bug() -> Value {
    json!({
        "id": "TEST-001",
        "source": "workflow",
        "project": "SuperWorkflow",
        "title": "TMM 双向通信测试",
        "status": "测试中",
        "owner": "服务端",
        "reporter": "SuperWorkflow",
        "priority": "normal",
        "severity": "normal",
        "created": "now",
        "modified": "now",
        "assets": ["示例附件.txt"],
        "url": "http://127.0.0.1:4317/#test",
        "description": "这是由服务端生成的测试视图。",
        "event": "测试"
    })
}
fn test_json(run: &TestRun) -> Value {
    json!({
        "id": run.id,
        "chat": run.chat,
        "name": run.name,
        "amid": run.amid,
        "expires": run.expires,
        "created": run.created,
        "status": run.status,
        "decision": run.decision,
        "action": run.action,
        "behavior": run.behavior,
        "actor": run.actor,
        "replied_at": run.replied_at
    })
}

fn task_without_diff(task: Option<Value>) -> Value {
    let Some(mut task) = task else {
        return Value::Null;
    };
    if let Some(integration) = task.get_mut("integration").and_then(Value::as_object_mut) {
        integration.remove("diff");
    }
    task
}

fn workflow_ref(s: &Service, uid: &str) -> Value {
    s.data
        .works
        .iter()
        .find(|work| work.uid == uid)
        .map(|work| {
            json!({
                "uid": work.uid,
                "name": work.flow.name,
                "available": true,
                "running": work.running,
                "enabled": work.enabled,
            })
        })
        .unwrap_or_else(|| {
            json!({
                "uid": uid,
                "name": "已归档或已删除工作流",
                "available": false,
                "running": false,
                "enabled": false,
            })
        })
}

fn issue_task_view(
    s: &Service,
    source: &str,
    project: &str,
    issue_id: &str,
) -> Result<Value> {
    let issue = s
        .store
        .get_issue(source, project, issue_id)?
        .context("项目中没有找到该事项")?;
    let repairs = s.store.repairs_for_issue(source, project, issue_id)?;
    let mut history = s.store.issue_history(source, project, issue_id)?;
    if let Some(items) = history["items"].as_array_mut() {
        for item in items {
            let reference = workflow_ref(s, item["workflowUid"].as_str().unwrap_or_default());
            item["workflowName"] = reference["name"].clone();
            item["workflowAvailable"] = reference["available"].clone();
        }
    }
    let mut raw_tasks = Vec::with_capacity(repairs.len());
    for repair in &repairs {
        raw_tasks.push(s.runtime.task_snapshot(&repair.task_id)?);
    }
    let latest_task = raw_tasks.first().cloned().flatten();
    let latest_ui = task_without_diff(latest_task.clone());
    let repair_views = repairs
        .iter()
        .enumerate()
        .map(|(index, repair)| {
            let related = history["items"]
                .as_array()
                .and_then(|items| {
                    items.iter().find(|item| {
                        item["agentRunId"].as_str() == Some(repair.task_id.as_str())
                    })
                })
                .cloned()
                .unwrap_or(Value::Null);
            json!({
                "repair": repair,
                "task": task_without_diff(raw_tasks[index].clone()),
                "relatedTask": related,
            })
        })
        .collect::<Vec<_>>();
    let mut rollbacks = s.runtime.rollback_tasks(source, project, issue_id)?;
    for rollback in &mut rollbacks {
        if let Some(integration) = rollback.get_mut("integration").and_then(Value::as_object_mut) {
            integration.remove("diff");
        }
    }
    let latest_repair = repairs.first();
    let latest_workflow = latest_repair
        .map(|repair| workflow_ref(s, &repair.workflow_uid))
        .unwrap_or(Value::Null);
    let latest_original = latest_repair
        .map(|repair| repair.task_id.as_str())
        .unwrap_or_default();
    let active_rollback = rollbacks.iter().any(|task| task["outcome"].is_null());
    let succeeded_rollback = !latest_original.is_empty()
        && rollbacks.iter().any(|task| {
            task.pointer("/rollback/originalRunId")
                .and_then(Value::as_str)
                == Some(latest_original)
                && task["outcome"] == "succeeded"
        });
    let resolved = issue.status.eq_ignore_ascii_case("resolved");
    let merged = latest_task.as_ref().is_some_and(|task| {
        task["merged"] == true
            && task
                .pointer("/merge/commit")
                .and_then(Value::as_str)
                .is_some_and(|value| !value.is_empty())
    });
    let has_workspace = latest_task.as_ref().is_some_and(|task| {
        ["/workspace/path", "/workspace/base"]
            .iter()
            .all(|pointer| {
                task.pointer(pointer)
                    .and_then(Value::as_str)
                    .is_some_and(|value| !value.is_empty())
            })
    });
    let (can_rollback, rollback_reason) = if !resolved {
        (false, "仅 resolved 事项支持 Agent 撤回")
    } else if latest_repair.is_none() {
        (false, "该事项没有本系统修复记录")
    } else if latest_task.is_none() {
        (false, "找不到原修复任务记录")
    } else if !merged {
        (false, "原修复任务尚未合并，无法撤回")
    } else if !has_workspace {
        (false, "缺少原 worktree 或切出提交信息，无法安全撤回")
    } else if active_rollback {
        (false, "该事项已有进行中的 Agent 撤回任务")
    } else if succeeded_rollback {
        (false, "该修复已完成 Agent 撤回")
    } else {
        (true, "")
    };
    Ok(json!({
        "issue": issue,
        "systemModified": !repairs.is_empty(),
        "repair": latest_repair,
        "task": latest_ui,
        "repairs": repair_views,
        "history": history,
        "workflow": latest_workflow,
        "rollbacks": rollbacks,
        "canRollback": can_rollback,
        "rollbackReason": rollback_reason,
    }))
}

#[allow(clippy::too_many_arguments)]
fn rollback_prompt(
    issue: &store::IssueRecord,
    repair: &store::RepairRecord,
    workspace: &Value,
    merge: &Value,
    candidate: &str,
    diff: &str,
) -> String {
    let mut patch: String = diff.chars().take(80_000).collect();
    if diff.chars().count() > 80_000 {
        patch.push_str("\n…（原差异过长，已截断；请以当前工作目录和可用的只读 Git 历史为准）");
    }
    let patch = if patch.trim().is_empty() {
        "（未记录原差异；请通过当前工作目录和可用的只读 Git 历史判断）".to_owned()
    } else {
        patch
    };
    format!(
        "你正在执行 SuperWorkflow 的 Agent 撤回任务。目标不是简单回退版本，而是只撤销下面这次修复任务引入的代码变更，同时保留之后其他人的提交和后续修复。\n\n\
## 事项\n\
- 缺陷编号：{}\n\
- 缺陷标题：{}\n\
- 原工作流：{}\n\
- 原 Agent 运行：{}\n\n\
## 原始 Git 上下文\n\
- 仓库：{}\n\
- 原目标分支：{}\n\
- 原 worktree（历史记录，可能已清理，不要直接修改）：{}\n\
- 原 worktree 切出提交 base：{}\n\
- 原候选分支：{}\n\
- 原候选提交 candidate：{}\n\
- 原合并前目标提交 expected：{}\n\
- 原合并提交 commit：{}\n\n\
当前工作目录是宿主从最新目标分支为你切出的全新隔离 worktree，请只修改当前工作目录中的文件，并以实际 HEAD 为准。\n\n\
## 执行要求\n\
1. 先只读检查当前工作区、当前 HEAD、文件内容；若本机 Git 只读历史可用，检查 candidate、expected 到 commit 的差异以及之后追加的提交。\n\
2. 识别原修复真正引入的改动。如果后续提交修改或扩展了同一处代码，只能撤回原修复语义，保留后续提交中新增或修复的行为，不能直接覆盖整段文件或回滚包含他人提交的区间。\n\
3. 直接编辑当前工作目录中的源码，必要时补充或调整测试。不要执行任何 Git 写操作（不要 add、commit、checkout、reset、merge、rebase、cherry-pick、revert、push）；提交、校验和合并由宿主完成。\n\
4. 如果原修复已不存在、无需改动，或无法在不破坏后续提交的前提下安全拆分，请不要随意修改，并明确报告原因。\n\
5. 完成后运行相关测试或语法检查，用中文简要报告撤回内容、保留的后续变更和测试结果。\n\n\
## 原合并差异（expected 到 commit，仅作定位参考）\n{}",
        issue.id,
        issue.title,
        repair.workflow_uid,
        repair.task_id,
        workspace["repo"].as_str().unwrap_or("—"),
        workspace["branch"].as_str().unwrap_or("—"),
        workspace["path"].as_str().unwrap_or("—"),
        workspace["base"].as_str().unwrap_or("—"),
        workspace["candidate"].as_str().unwrap_or("—"),
        candidate,
        merge["expected"].as_str().unwrap_or("—"),
        merge["commit"].as_str().unwrap_or("—"),
        patch
    )
}

async fn wait_verify_cancel(cancel: &mut watch::Receiver<bool>) {
    if *cancel.borrow() {
        return;
    }
    loop {
        if cancel.changed().await.is_ok() && *cancel.borrow() {
            return;
        }
        if cancel.has_changed().is_err() {
            std::future::pending::<()>().await;
        }
    }
}
async fn verify_guarded<T>(
    cancel: &mut watch::Receiver<bool>,
    future: impl Future<Output = Result<T>>,
) -> Result<T> {
    tokio::select! {
        biased;
        _ = wait_verify_cancel(cancel) => bail!(VERIFY_CANCELLED),
        result = future => result,
    }
}
async fn patch_verification(
    state: &Shared,
    id: &str,
    update: impl FnOnce(&mut Verification),
) {
    let mut s = state.lock().await;
    if let Some(job) = s.verification.as_mut().filter(|job| job.id == id) {
        update(job);
    }
}
fn save_codex_binding(
    s: &mut Service,
    kind: &str,
    old: &Option<(String, String)>,
    info: String,
    model: String,
    effort: String,
) -> Result<()> {
    ensure!(
        s.data
            .apps
            .get(kind)
            .map(|binding| (binding.model.clone(), binding.effort.clone()))
            == *old,
        "工具配置已更改，请刷新后重试"
    );
    let mut next = s.data.clone();
    next.apps.insert(
        kind.into(),
        Binding {
            info,
            model,
            effort,
            ..Default::default()
        },
    );
    next.persist()?;
    s.data = next;
    Ok(())
}
fn requested_effort_or_default(effort: &str) -> &str {
    if effort.is_empty() {
        "默认思考程度"
    } else {
        effort
    }
}
async fn verify_codex_steps(
    state: Shared,
    id: &str,
    kind: &str,
    requested_model: &str,
    requested_effort: &str,
    old: &Option<(String, String)>,
    cancel: &mut watch::Receiver<bool>,
) -> Result<()> {
    patch_verification(&state, id, |job| {
        job.begin_step("cli", "正在定位本机 Codex 接入点")
    })
    .await;
    let info = verify_guarded(
        cancel,
        cli::version_label(),
    )
    .await?;
    patch_verification(&state, id, |job| {
        job.finish_step("cli", info.clone())
    })
    .await;

    patch_verification(&state, id, |job| {
        job.begin_step("catalog", "正在通过 app-server 读取模型目录")
    })
    .await;
    let options = verify_guarded(cancel, cli::model_options()).await?;
    patch_verification(&state, id, |job| {
        job.finish_step("catalog", format!("发现 {} 个可用模型", options.len()))
    })
    .await;

    patch_verification(&state, id, |job| {
        job.begin_step(
            "validate",
            format!(
                "正在检查 {requested_model} · {}",
                requested_effort_or_default(requested_effort)
            ),
        )
    })
    .await;
    let (model, effort) = cli::validate(&options, requested_model, requested_effort)?;
    patch_verification(&state, id, |job| {
        job.finish_step(
            "validate",
            format!("{model} · {}", requested_effort_or_default(&effort)),
        )
    })
    .await;

    patch_verification(&state, id, |job| {
        job.begin_step(
            "process",
            "正在启动 codex app-server --stdio（临时配置、只读沙箱）",
        )
    })
    .await;
    let reply = {
        let (spawned_tx, mut spawned_rx) = mpsc::unbounded_channel();
        let verify = cli::verify_selected(&model, &effort, move || {
            let _ = spawned_tx.send(());
        });
        tokio::pin!(verify);
        let mut spawned = false;
        loop {
            tokio::select! {
                biased;
                _ = wait_verify_cancel(cancel) => bail!(VERIFY_CANCELLED),
                event = spawned_rx.recv(), if !spawned => {
                    spawned = true;
                    if event.is_some() {
                        patch_verification(&state, id, |job| {
                            job.finish_step("process", "app-server 进程已启动");
                            job.begin_step(
                                "response",
                                "已建立 JSON-RPC 通道，正在初始化并等待模型响应",
                            );
                        }).await;
                    }
                }
                result = &mut verify => break result,
            }
        }?
    };
    patch_verification(&state, id, |job| {
        job.finish_step("process", "app-server 会话已正常结束");
        job.begin_step("response", "正在检查 app-server 返回内容");
        job.finish_step("response", format!("app-server 已返回有效响应：{}", reply.trim()));
    })
    .await;

    if *cancel.borrow() {
        bail!(VERIFY_CANCELLED);
    }
    patch_verification(&state, id, |job| {
        job.begin_step("save", "正在保存默认模型与思考程度")
    })
    .await;
    let mut s = state.lock().await;
    if *cancel.borrow() {
        bail!(VERIFY_CANCELLED);
    }
    save_codex_binding(&mut s, kind, old, info, model, effort)?;
    if let Some(job) = s.verification.as_mut().filter(|job| job.id == id) {
        job.finish_step("save", "模型与思考程度已保存到服务端");
    }
    Ok(())
}
async fn run_codex_verification(
    state: Shared,
    id: String,
    kind: String,
    requested_model: String,
    requested_effort: String,
    old: Option<(String, String)>,
    mut cancel: watch::Receiver<bool>,
) {
    let result = verify_codex_steps(
        state.clone(),
        &id,
        &kind,
        &requested_model,
        &requested_effort,
        &old,
        &mut cancel,
    )
    .await;
    let cancelled =
        *cancel.borrow() || result.as_ref().is_err_and(|e| e.to_string() == VERIFY_CANCELLED);
    let mut s = state.lock().await;
    if let Some(job) = s.verification.as_mut().filter(|job| job.id == id) {
        match result {
            Ok(()) => job.finish("succeeded", "模型已验证并保存", None),
            Err(_) if cancelled => job.finish("cancelled", "已取消验证", None),
            Err(error) => {
                let message = error.to_string();
                job.finish("failed", "模型验证失败", Some(message));
            }
        }
    }
    s.verify_cancel.take();
}

async fn route(state: Shared, v: Value) -> Result<Value> {
    let op = field(&v, "op")?;
    if op == "node_test" {
        return runner::test_upstream(state, &v).await;
    }
    if op == "bash_test" {
        return runner::test_bash(state, &v).await;
    }
    let mut s = state.lock().await;
    let announce_cache_reset = op == "state" && s.cache_reset;
    match op {
        "runtime_card" => {
            drop(s);
            return runtime::channel::send(state, &v).await;
        }
        op if op.starts_with("runtime_") => return runtime::api::route(&s, &v, now() as i64),
        "node_docs" => return Ok(schema::catalog()),
        "node_data" => {
            let i = s.data.index(&v)?;
            return schema::preview(
                &s.data.works[i],
                v["nodeId"].as_str(),
                v["sourceId"].as_str(),
                v["template"].as_str(),
                v["scenario"].as_str(),
            );
        }
        "runs" => {
            let uid = field(&v, "uid")?;
            let page = v["page"].as_i64().unwrap_or(1);
            let limit = v["limit"].as_i64().unwrap_or(20);
            return s.store.list_runs(uid, page, limit);
        }
        "history" => {
            let uid = field(&v, "uid")?.to_owned();
            let before = v["before"].as_i64();
            let limit = v["limit"].as_i64().unwrap_or(20);
            let filter = v["filter"].as_str().unwrap_or_default().to_owned();
            let store = s.store.clone();
            drop(s);
            return tokio::task::spawn_blocking(move || {
                store
                    .reader()?
                    .workflow_history(&uid, before, limit, &filter)
            })
            .await?;
        }
        "task" => {
            let task_id = field(&v, "taskId")?.to_owned();
            let latest_only = v["latestOnly"] == true;
            let store = s.store.clone();
            drop(s);
            let id = task_id.clone();
            let records = tokio::task::spawn_blocking(move || {
                let reader = store.reader()?;
                if latest_only {
                    Ok(reader.latest_task_run(&id)?.into_iter().collect::<Vec<_>>())
                } else {
                    reader.task_runs(&id)
                }
            })
            .await??;
            let s = state.lock().await;
            let index = s
                .data
                .works
                .iter()
                .position(|w| {
                    w.active_task.as_deref() == Some(task_id.as_str())
                        || w.pending.as_ref().is_some_and(|job| job.task_id == task_id)
                        || w.pending_agents
                            .iter()
                            .any(|wait| wait.job.task_id == task_id)
                })
                .or_else(|| {
                    let uid = records
                        .first()
                        .and_then(|run| run["workflowUid"].as_str())
                        .unwrap_or_default();
                    s.data.works.iter().position(|w| w.uid == uid)
                });
            let workflow = index.map(|i| {
                let w = &s.data.works[i];
                let mut problem = s.data.check(w, &s.root).err().map(|e| e.to_string());
                if s.im.is_none() && w.graph.sends_to_im() {
                    problem = Some("请重新连接 TMM".into());
                }
                let pending = w
                    .pending
                    .as_ref()
                    .filter(|job| job.task_id == task_id)
                    .map(|j| {
                        json!({
                            "id": j.id,
                            "taskId": j.task_id,
                            "card": j.card.is_some(),
                            "message": j.message,
                            "issue": j.issue,
                            "bug": j.data["issue"],
                            "iteration": j.data.get("iteration"),
                            "at": j.at,
                        })
                    })
                    .unwrap_or(Value::Null);
                let agent = w
                    .pending_agents
                    .iter()
                    .find(|wait| wait.job.task_id == task_id)
                    .map(|wait| {
                        json!({
                            "runId": wait.run_id,
                            "nodeId": wait.node_id,
                            "at": wait.at,
                        })
                    })
                    .unwrap_or(Value::Null);
                json!({
                    "uid": w.uid,
                    "name": w.flow.name,
                    "problem": problem,
                    "active": w.active_task.as_deref() == Some(task_id.as_str()),
                    "liveSteps": w.live_steps.as_ref()
                        .filter(|_| w.active_task.as_deref() == Some(task_id.as_str()))
                        .map(|steps| steps.borrow().clone()),
                    "running": w.running,
                    "pending": pending,
                    "agent": agent,
                })
            });
            drop(s);
            let mut response = json!({"taskId": task_id});
            response["workflow"] = workflow.unwrap_or(Value::Null);
            response["records"] = Value::Array(records);
            return Ok(response);
        }
        "archive" => return read_archive_in(Path::new(ARCHIVES), field(&v, "id")?),
        "analytics" => {
            let source = field(&v, "source")?;
            let project = field(&v, "project")?;
            let k = key(source, project)?;
            ensure!(s.data.projects.contains_key(&k), "请先绑定项目");
            let from = v["from"].as_i64().unwrap_or(0);
            let to = v["to"].as_i64().unwrap_or_else(|| now() as i64 + 1);
            let actionable: Vec<String> = s
                .data
                .works
                .iter()
                .filter(|w| {
                    has_board_data(&w.graph) && w.flow.source == source && w.flow.project == project
                })
                .flat_map(|w| w.flow.actionable.iter().cloned())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
            return s.store.daily_stats(source, project, from, to, &actionable);
        }
        "sync_project" => {
            let source = field(&v, "source")?.to_owned();
            let project = field(&v, "project")?.to_owned();
            ensure!(
                s.data.projects.contains_key(&key(&source, &project)?),
                "请先绑定项目"
            );
            let binding = s
                .data
                .apps
                .get(&source)
                .cloned()
                .context("请先连接事项来源")?;
            let store = s.store.clone();
            drop(s);
            let flow = Flow {
                source: source.clone(),
                project: project.clone(),
                ..Default::default()
            };
            let rows = boards::list(&flow, &binding).await?;
            let mut result = store.sync_project(&source, &project, &rows, now())?;
            let mut removed = 0;
            let mut cleanup_failed = false;
            if source == "tapd" {
                let missing = store.missing_tapd_issues(&project, &rows)?;
                match boards::clean_missing(&store, &binding, &project, &missing).await {
                    Ok(count) => removed = count,
                    Err(_) => cleanup_failed = true,
                }
                result.total = store.sync_state(&source, &project)?.total_issues as usize;
            }
            let s = state.lock().await;
            let mut response = s.data.public(&s.root, s.im.is_some(), &s.store);
            response["syncResult"] = json!(result);
            response["syncResult"]["removed"] = json!(removed);
            response["syncResult"]["cleanupFailed"] = json!(cleanup_failed);
            return Ok(response);
        }
        "issues" => {
            let source = field(&v, "source")?;
            let project = field(&v, "project")?;
            ensure!(
                s.data.projects.contains_key(&key(source, project)?),
                "请先绑定项目"
            );
            let mut result = s.store.list_issues(
                source,
                project,
                v["status"].as_str().unwrap_or(""),
                v["q"].as_str().unwrap_or(""),
                v["limit"].as_i64().unwrap_or(20),
                v["offset"].as_i64().unwrap_or(0),
            )?;
            if let Some(items) = result["items"].as_array_mut() {
                let task_ids = items
                    .iter()
                    .filter_map(|item| {
                        item["repaired_task_id"]
                            .as_str()
                            .filter(|value| !value.is_empty())
                            .map(str::to_owned)
                    })
                    .collect::<Vec<_>>();
                let mut rollback_states = s.runtime.rollback_states(&task_ids)?;
                for item in items {
                    let task_id = item["repaired_task_id"]
                        .as_str()
                        .filter(|value| !value.is_empty())
                        .unwrap_or_default();
                    item["rollback"] = rollback_states
                        .remove(task_id)
                        .unwrap_or_else(|| json!({"status":"none"}));
                }
            }
            return Ok(result);
        }
        "issue_detail" => {
            let source = field(&v, "source")?.to_owned();
            let project = field(&v, "project")?.to_owned();
            let issue_id = field(&v, "issue")?.to_owned();
            ensure!(
                s.data.projects.contains_key(&key(&source, &project)?),
                "请先绑定项目"
            );
            let Some(local) = s.store.get_issue(&source, &project, &issue_id)? else {
                return Ok(json!({"missing":true}));
            };
            let binding = s
                .data
                .apps
                .get(&source)
                .cloned()
                .context("请先连接事项来源")?;
            let store = s.store.clone();
            drop(s);
            let Some(bug) =
                boards::lookup_issue(&store, &source, &binding, &project, &issue_id).await?
            else {
                return Ok(json!({"deleted":true}));
            };
            return Ok(json!({"issue": bug, "local": local}));
        }
        "issue_task" => {
            let source = field(&v, "source")?;
            let project = field(&v, "project")?;
            let issue_id = field(&v, "issue")?;
            ensure!(
                s.data.projects.contains_key(&key(source, project)?),
                "请先绑定项目"
            );
            return issue_task_view(&s, source, project, issue_id);
        }
        "issue_rollback" => {
            let source = field(&v, "source")?.to_owned();
            let project = field(&v, "project")?.to_owned();
            let issue_id = field(&v, "issue")?.to_owned();
            let project_key = key(&source, &project)?;
            let bound_repo = s
                .data
                .projects
                .get(&project_key)
                .cloned()
                .context("请先绑定项目")?;
            let issue = s
                .store
                .get_issue(&source, &project, &issue_id)?
                .context("项目中没有找到该事项，请先同步项目")?;
            ensure!(
                issue.status.eq_ignore_ascii_case("resolved"),
                "仅 resolved 事项支持 Agent 撤回"
            );
            let repair = s
                .store
                .latest_repair(&source, &project, &issue_id)?
                .context("该事项没有本系统修复记录")?;
            let task = s
                .runtime
                .task_snapshot(&repair.task_id)?
                .context("找不到原修复任务记录")?;
            ensure!(task["outcome"] == "succeeded", "原修复任务尚未成功完成");
            ensure!(task["merged"] == true, "原修复任务尚未合并，无法撤回");
            let workspace = task
                .get("workspace")
                .filter(|value| value.is_object())
                .cloned()
                .context("缺少原 worktree 信息，无法安全撤回")?;
            let merge = task
                .get("merge")
                .filter(|value| value.is_object())
                .cloned()
                .context("缺少合并记录，无法安全撤回")?;
            let repo = workspace["repo"]
                .as_str()
                .filter(|value| !value.is_empty())
                .unwrap_or(&bound_repo)
                .to_owned();
            ensure!(
                repo == bound_repo,
                "原修复仓库与当前绑定目录不一致，无法安全撤回"
            );
            let expected = merge["expected"]
                .as_str()
                .filter(|value| !value.is_empty())
                .context("缺少合并前目标提交，无法安全撤回")?
                .to_owned();
            let commit = merge["commit"]
                .as_str()
                .filter(|value| !value.is_empty())
                .context("缺少合并提交，无法安全撤回")?
                .to_owned();
            let candidate = task["candidate"]
                .as_str()
                .filter(|value| !value.is_empty())
                .or_else(|| merge["candidate"].as_str())
                .unwrap_or_default()
                .to_owned();
            ensure!(!expected.is_empty() && !commit.is_empty(), "合并记录不完整");
            let original_run_id = repair.task_id.clone();
            let rollbacks = s.runtime.rollback_tasks(&source, &project, &issue_id)?;
            ensure!(
                !rollbacks.iter().any(|task| task["outcome"].is_null()),
                "该事项已有进行中的 Agent 撤回任务"
            );
            ensure!(
                !rollbacks.iter().any(|task| {
                    task.pointer("/rollback/originalRunId")
                        .and_then(Value::as_str)
                        == Some(original_run_id.as_str())
                        && task["outcome"] == "succeeded"
                }),
                "该修复已完成 Agent 撤回"
            );
            let diff = task
                .pointer("/integration/diff")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let prompt = rollback_prompt(&issue, &repair, &workspace, &merge, &candidate, &diff);
            let (preferred, preferred_effort) = s
                .data
                .apps
                .get("codex")
                .map(|binding| (binding.model.as_str(), binding.effort.as_str()))
                .unwrap_or((cli::DEFAULT_MODEL, ""));
            let preferred = preferred.to_owned();
            let preferred_effort = preferred_effort.to_owned();
            let rollback = json!({
                "source": source.clone(),
                "project": project.clone(),
                "issueId": issue_id.clone(),
                "title": issue.title.clone(),
                "originalWorkflowUid": repair.workflow_uid.clone(),
                "originalRunId": original_run_id.clone(),
                "repo": repo.clone(),
                "branch": workspace["branch"],
                "worktree": workspace["path"],
                "base": workspace["base"],
                "candidateBranch": workspace["candidate"],
                "candidate": candidate.clone(),
                "expected": expected.clone(),
                "commit": commit.clone(),
            });
            drop(s);
            let (model, effort) = cli::resolve_config(&preferred, &preferred_effort).await?;
            s = state.lock().await;
            let current = s
                .store
                .get_issue(&source, &project, &issue_id)?
                .context("事项已变化，请刷新后重试")?;
            ensure!(
                current.status.eq_ignore_ascii_case("resolved"),
                "事项状态已变化，请刷新后重试"
            );
            let current_repair = s
                .store
                .latest_repair(&source, &project, &issue_id)?
                .context("修复记录已变化，请刷新后重试")?;
            ensure!(
                current_repair.task_id == original_run_id,
                "修复记录已变化，请刷新后重试"
            );
            ensure!(
                s.data
                    .projects
                    .get(&project_key)
                    .is_some_and(|path| path == &repo),
                "项目目录绑定已变化，请刷新后重试"
            );
            let run_id = s.runtime.rollback_with_policy(
                &source,
                &project,
                &repo,
                &issue_id,
                &issue.title,
                &prompt,
                runtime::AgentPolicy::default(),
                &model,
                &effort,
                rollback,
            )?;
            return Ok(json!({
                "ok": true,
                "runId": run_id,
                "taskId": run_id,
                "model": model,
                "effort": effort,
            }));
        }
        "selfcheck" => {
            let data = s.data.clone();
            let root = s.root.clone();
            let online = s.im.is_some();
            drop(s);
            return Ok(check::suite(&data, &root, online).await);
        }
        "ssh_status" => {
            drop(s);
            return Ok(ssh::status().await);
        }
        "chat_members" => {
            let binding = s.data.apps.get("im").cloned().context("请先连接 TMM")?;
            drop(s);
            return cards::members(&binding, field(&v, "chat")?).await;
        }
        "chats" => {
            let im = s.im.clone().context("请先连接 TMM")?;
            let binding = s.data.apps["im"].clone();
            drop(s);
            let _ = tokio::time::timeout(
                Duration::from_secs(10),
                cards::refresh_chat_names(&state, &im, &binding),
            )
            .await;
            let mut result = cards::chats(&im, &binding.account).await?;
            let names = state.lock().await.data.chat_names.clone();
            for c in result["chats"].as_array_mut().unwrap() {
                if let Some(name) = c["id"].as_str().and_then(|id| names.get(id)) {
                    c["name"] = json!(name);
                }
            }
            return Ok(result);
        }
        "schedule_preview" => {
            let calendar: schedule::Calendar = serde_json::from_value(v["schedule"].clone())?;
            let next = calendar.next(now())?;
            let local = chrono::DateTime::from_timestamp(next as i64, 0)
                .context("时间无效")?
                .with_timezone(&chrono::Local);
            return Ok(
                json!({"next":next,"local":local.format("%Y-%m-%d %H:%M UTC%:z").to_string()}),
            );
        }
        "preview" => return cards::preview(field(&v, "text")?, v["scenario"].as_str()),
        "meta" => {
            let k = field(&v, "source")?;
            ensure!(matches!(k, "tapd" | "jira"), "未知来源");
            let b = s.data.apps.get(k).context("请先连接应用")?.clone();
            drop(s);
            if k == "tapd" && v["project"] == "" {
                return boards::projects(&b).await;
            }
            return boards::meta(k, &b, field(&v, "project")?).await;
        }
        "folders" => return folders(&s.root, &v),
        "models" => {
            let kind = field(&v, "app")?;
            agent_kind(kind)?;
            drop(s);
            return Ok(json!({"models":cli::model_options().await?}));
        }
        "verify_status" => {
            let job = s.verification.as_ref().filter(|job| {
                v["app"]
                    .as_str()
                    .is_none_or(|app| job.app == app)
            });
            return Ok(json!({"verification": job}));
        }
        "verify_start" if v["app"] == "codex" => {
            let kind = field(&v, "app")?.to_owned();
            agent_kind(&kind)?;
            if let Some(job) = s
                .verification
                .as_ref()
                .filter(|job| job.status == "running")
            {
                return Ok(json!({"verification": job}));
            }
            let requested_model = field(&v["binding"], "model")?.to_owned();
            let requested_effort = v["binding"]["effort"]
                .as_str()
                .unwrap_or_default()
                .to_owned();
            let old = s
                .data
                .apps
                .get(&kind)
                .map(|binding| (binding.model.clone(), binding.effort.clone()));
            let id = uid();
            let job = Verification::new(
                id.clone(),
                kind.clone(),
                requested_model.clone(),
                requested_effort.clone(),
            );
            let (cancel_tx, cancel_rx) = watch::channel(false);
            s.verification = Some(job.clone());
            s.verify_cancel = Some(cancel_tx);
            drop(s);
            tokio::spawn(run_codex_verification(
                state.clone(),
                id,
                kind,
                requested_model,
                requested_effort,
                old,
                cancel_rx,
            ));
            return Ok(json!({"verification": job}));
        }
        "verify_cancel" if v["app"] == "codex" => {
            let kind = field(&v, "app")?;
            let control = s.verify_cancel.clone();
            if let Some(job) = s.verification.as_mut().filter(|job| job.app == kind) {
                let same =
                    v["id"].as_str().is_none_or(|id| id == job.id);
                if same && job.status == "running" {
                    if let Some(control) = control {
                        control.send_replace(true);
                    }
                    job.message = "正在取消验证…".into();
                    job.updated_at = now();
                }
            }
            let job = s.verification.as_ref().filter(|job| job.app == kind);
            return Ok(json!({"verification": job}));
        }
        "bind" | "probe" if v["app"] == "codex" => {
            let kind = field(&v, "app")?;
            let old = s
                .data
                .apps
                .get(kind)
                .map(|b| (b.model.clone(), b.effort.clone()));
            let (requested_model, requested_effort) = if v["op"] == "bind" {
                (
                    field(&v["binding"], "model")?.to_owned(),
                    v["binding"]["effort"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned(),
                )
            } else {
                old.clone().context("未绑定工具")?
            };
            drop(s);
            let info = cli::version_label().await?;
            let options = cli::model_options().await?;
            let (model, effort) =
                cli::validate(&options, &requested_model, &requested_effort)?;
            cli::verify_selected(&model, &effort, || {}).await?;
            s = state.lock().await;
            save_codex_binding(&mut s, kind, &old, info, model, effort)?;
        }
        "version" => {
            let kind = field(&v, "app")?;
            agent_kind(kind)?;
            drop(s);
            return Ok(providers::codex_status().await);
        }
        "test_send" => {
            let binding = s.data.apps.get("im").cloned().context("请先连接 TMM")?;
            let account = binding.account.clone();
            let chat = field(&v, "chat")?.to_owned();
            let allowed = match &v["allowed"] {
                Value::Null => json!([]),
                Value::String(id) if id.trim().is_empty() => json!([]),
                Value::String(id) => json!([id.trim()]),
                Value::Array(ids) => json!(ids),
                _ => bail!("交互 UID 格式无效"),
            };
            let title = v["title"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("SuperWorkflow · 双向通信测试");
            let html = v["html"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(r#"{{#each bugs}}<h2 class="sw-title">SuperWorkflow · 双向通信测试</h2><p><span class="sw-badge sw-success">22 型</span> <span class="sw-badge sw-info">纯 HTML</span></p><div class="sw-quote">这张视图由服务端预先生成，支持主题、徽标、表格和安全按钮。</div><div class="sw-grid"><span>项目：{bug.project}</span><span>编号：{bug.id}</span><span>状态：{bug.status}</span><span>来源：{bug.source}</span></div><p class="sw-muted">点击按钮后，服务端将接收 22 型卡片响应。</p>{{/each}}"#);
            let theme = v["theme"].as_str().unwrap_or("light");
            let actions = match &v["actions"] {
                Value::Null => Vec::new(),
                Value::Array(actions) => actions.clone(),
                _ => bail!("actions 必须是数组"),
            };
            let model_text = json!({
                "chat": chat,
                "account": account,
                "title": title,
                "html": html,
                "theme": theme,
                "interactive": true,
                "allowed": allowed,
                "actions": actions
            })
            .to_string();
            let model = cards::model(&model_text, &account)?;
            let im = s.im.clone().context("TMM 在线实例不可用")?;
            let name = s
                .data
                .chat_names
                .get(&chat)
                .cloned()
                .unwrap_or_else(|| chat.clone());
            drop(s);
            let bugs = vec![test_bug()];
            let id = uid();
            let flow = Flow {
                name: "通信测试".into(),
                source: "tapd".into(),
                project: "test".into(),
                ..Default::default()
            };
            let data = schema::normalize(
                &flow,
                &id,
                now(),
                "",
                &bugs[0],
                &bugs,
                &Value::Null,
                "",
                &[],
                "idle",
                "",
                &Value::Null,
            );
            let wait = cards::send(&im, model, &data, &id)
                .await?
                .context("测试卡片未进入交互等待状态")?;
            let run = TestRun {
                id,
                chat,
                name,
                amid: wait.amid().to_owned(),
                expires: wait.expires(),
                created: now(),
                status: "waiting".into(),
                decision: None,
                action: None,
                behavior: None,
                actor: None,
                replied_at: None,
                wait: Some(wait),
            };
            s = state.lock().await;
            let result = test_json(&run);
            s.tests.insert(0, run);
            s.tests.truncate(20);
            return Ok(json!({"test": result}));
        }
        "test_state" => {
            let snapshot: Vec<_> = s
                .tests
                .iter()
                .filter(|run| v["id"].as_str().is_none_or(|id| run.id == id))
                .cloned()
                .collect();
            let im = s.im.clone();
            drop(s);
            let mut updates: Vec<TestUpdate> = vec![];
            for run in &snapshot {
                if run.status != "waiting" {
                    continue;
                }
                if run.expires <= now() {
                    updates.push(TestUpdate {
                        id: run.id.clone(),
                        status: "expired".into(),
                        decision: None,
                        action: None,
                        behavior: None,
                        actor: None,
                        at: None,
                    });
                    continue;
                }
                let (Some(im), Some(wait)) = (&im, &run.wait) else {
                    continue;
                };
                if let Some((action, actor)) = wait.poll(im).await {
                    updates.push(TestUpdate {
                        id: run.id.clone(),
                        status: if action.behavior == "continue" {
                            "confirmed"
                        } else {
                            "rejected"
                        }
                        .into(),
                        decision: Some(action.label),
                        action: Some(action.id),
                        behavior: Some(action.behavior),
                        actor: Some(actor),
                        at: Some(now()),
                    });
                }
            }
            s = state.lock().await;
            for update in updates {
                if let Some(run) = s.tests.iter_mut().find(|run| run.id == update.id)
                    && run.status == "waiting"
                {
                    run.status = update.status;
                    run.decision = update.decision;
                    run.action = update.action;
                    run.behavior = update.behavior;
                    run.actor = update.actor;
                    run.replied_at = update.at;
                    run.wait = None;
                }
            }
            return Ok(json!({
                "tests": s.tests.iter().map(test_json).collect::<Vec<_>>(),
                "online": s.im.is_some()
            }));
        }
        "test_cancel" => {
            let id = field(&v, "id")?;
            s.tests.retain(|run| run.id != id);
            return Ok(json!({"tests": s.tests.iter().map(test_json).collect::<Vec<_>>()}));
        }
        "qr" | "poll" => return qr::handle(&mut s, &v, state.clone()).await,
        "stop" => {
            let index = s.data.index(&v)?;
            let task_id = field(&v, "taskId")?;
            if let Some(rx) = runner::stop(&mut s, index, task_id)? {
                drop(s);
                runner::await_stop(rx).await?;
                s = state.lock().await;
                // Finish the caller chain before reporting success. A scheduler
                // tick may already have done so while the lock was released.
                let index = s.data.index(&v)?;
                let caller = &s.data.works[index];
                if caller.active_task.as_deref() == Some(task_id) && caller.subflow_wait.is_some() {
                    runner::stop(&mut s, index, task_id)?;
                }
            }
        }
        "run" | "issue" | "enable" | "approve" | "reject" => {
            runner::start(&mut s, state.clone(), &v)?
        }
        _ => action(&mut s, v).await?,
    }
    #[allow(unused_mut)]
    let mut response = s.data.public(&s.root, s.im.is_some(), &s.store);
    #[cfg(feature = "mailbox")]
    if s.im.is_some() {
        response["apps"]["im"]["info"] = json!("SDK 已初始化");
    }
    if announce_cache_reset {
        s.cache_reset = false;
        response["cacheReset"] = json!(true);
    }
    Ok(response)
}
fn allowed_host(headers: &HeaderMap) -> bool {
    let Some(host) = headers.get("host").and_then(|value| value.to_str().ok()) else {
        return false;
    };
    let Some((name, port)) = host.rsplit_once(':') else {
        return false;
    };
    if port.parse::<u16>().ok() != Some(PORT) {
        return false;
    }
    let name = name.trim_end_matches('.');
    if name.eq_ignore_ascii_case("localhost") || name.parse::<Ipv4Addr>().is_ok() {
        return true;
    }
    if let Some(ip) = name.strip_prefix('[').and_then(|value| value.strip_suffix(']')) {
        return ip.parse::<Ipv6Addr>().is_ok();
    }
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".local")
        || (!lower.contains('.')
            && lower
                .bytes()
                .all(|value| value.is_ascii_alphanumeric() || value == b'-'))
}

fn parse_interface_ipv4(output: &str) -> Vec<Ipv4Addr> {
    let mut addresses = BTreeSet::new();
    for line in output.lines() {
        let mut words = line.split_whitespace();
        if words.next() != Some("inet") {
            continue;
        }
        let Some(address) = words.next().and_then(|value| value.parse::<Ipv4Addr>().ok()) else {
            continue;
        };
        if address.is_loopback() || address.is_unspecified() || address.is_link_local() {
            continue;
        }
        addresses.insert(address);
    }
    addresses.into_iter().collect()
}

fn lan_ipv4_addresses() -> Vec<Ipv4Addr> {
    for program in ["/sbin/ifconfig", "/usr/sbin/ifconfig", "ifconfig"] {
        if let Ok(output) = Command::new(program).arg("-a").output()
            && output.status.success()
        {
            let addresses = parse_interface_ipv4(&String::from_utf8_lossy(&output.stdout));
            if !addresses.is_empty() {
                return addresses;
            }
        }
    }
    let Ok(socket) = UdpSocket::bind("0.0.0.0:0") else {
        return Vec::new();
    };
    for target in ["192.0.2.1:80", "8.8.8.8:80"] {
        if socket.connect(target).is_ok()
            && let Ok(local) = socket.local_addr()
            && let std::net::IpAddr::V4(address) = local.ip()
            && !address.is_loopback()
            && !address.is_unspecified()
            && !address.is_link_local()
        {
            return vec![address];
        }
    }
    Vec::new()
}
async fn api(
    State(state): State<Shared>,
    axum::Extension(gate): axum::Extension<access::Gate>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> impl IntoResponse {
    if headers.get("x-workflow").is_none_or(|v| v != "1") || !allowed_host(&headers) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({"error":"请使用本机或局域网服务地址"})),
        )
            .into_response();
    }

    let result: Result<axum::response::Response> = async {
        if let Some(reply) = access::check(gate, &headers, &v).await? {
            return Ok(reply);
        }
        Ok(Json(route(state, v).await?).into_response())
    }
    .await;
    let mut reply = result.unwrap_or_else(|e| {
        (
            StatusCode::BAD_REQUEST,
            Json(json!({"error":e.to_string()})),
        )
            .into_response()
    });
    reply
        .headers_mut()
        .insert("cache-control", "no-store".parse().unwrap());
    reply
}
async fn asset(uri: axum::http::Uri) -> impl IntoResponse {
    let name = uri.path().trim_start_matches('/');
    let (path, mime) = match name {
        "" | "index.html" => ("index.html", "text/html; charset=utf-8"),
        s if s.starts_with("assets/") && !s.contains("..") && s.ends_with(".js") => {
            (s, "text/javascript")
        }
        s if s.starts_with("assets/") && !s.contains("..") && s.ends_with(".css") => {
            (s, "text/css")
        }
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    match tokio::fs::read(Path::new("dist").join(path)).await {
        Ok(bytes) => ([("content-type", mime)], bytes).into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}
async fn sync_bound_projects(state: Shared) {
    let jobs = {
        let guard = state.lock().await;
        guard
            .data
            .projects
            .keys()
            .filter_map(|key| {
                let (source, project) = key.split_once('/')?;
                let binding = guard.data.apps.get(source)?.clone();
                Some((
                    source.to_owned(),
                    project.to_owned(),
                    binding,
                    guard.store.clone(),
                ))
            })
            .collect::<Vec<_>>()
    };
    for (source, project, binding, db) in jobs {
        let flow = Flow {
            source: source.clone(),
            project: project.clone(),
            ..Default::default()
        };
        match boards::list(&flow, &binding).await {
            Ok(rows) => {
                if let Err(error) = db.sync_project(&source, &project, &rows, now()) {
                    let _ = db.record_sync_error(&source, &project, &error.to_string(), now());
                }
            }
            Err(error) => {
                let _ = db.record_sync_error(&source, &project, &error.to_string(), now());
            }
        }
    }
}
#[tokio::main]
async fn main() -> Result<()> {
    let listener = tokio::net::TcpListener::bind(format!("0.0.0.0:{PORT}")).await?;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(".superworkflow")?;
    let (store, cache_reset) = store::Store::open(Path::new(".superworkflow/boards.db"))?;

    let runtime = Arc::new(runtime::Runtime::open(Path::new(
        ".superworkflow/runtime.db",
    ))?);
    let host_limit = env::var("SW_AGENT_HOST_LIMIT")
        .unwrap_or_else(|_| "8".into())
        .parse::<i64>()?;
    ensure!(host_limit > 0, "SW_AGENT_HOST_LIMIT 必须大于零");
    let gate = Arc::new(Mutex::new(access::Access::load()?));
    let cleanup = gate.clone();
    let _ = *START;
    let mut data = Data::load(
        if Path::new(DB).exists() {
            serde_json::from_slice(&fs::read(DB)?)?
        } else {
            json!({})
        },
        Some(&store),
    )?;
    if cache_reset {
        for work in &mut data.works {
            work.event_cursor = store
                .latest_event_id(&work.flow.source, &work.flow.project)
                .unwrap_or(0);
        }
    }
    for work in &mut data.works {
        work.pending_agents
            .retain(|wait| runtime.has_run(&wait.run_id));
    }
    if let Ok(options) = cli::model_options().await
        && let Some(binding) = data.apps.get_mut("codex")
        && let Ok((model, effort)) =
            cli::select(&options, &binding.model, &binding.effort)
    {
        binding.model = model;
        binding.effort = effort;
    }
    if env::args().any(|arg| arg == "--verify-agent")
        && data.apps.get("codex").is_none_or(|a| a.model.is_empty())
    {
        let info = cli::version_label().await?;
        let (model, effort) = cli::resolve_config(cli::DEFAULT_MODEL, "").await?;
        cli::verify(&model, &effort).await?;
        data.apps.insert(
            "codex".into(),
            Binding {
                model,
                effort,
                info,
                ..Default::default()
            },
        );
    }
    data.persist()?;
    let root = PathBuf::from(env::var("SW_ROOT").unwrap_or_else(|_| "..".into())).canonicalize()?;
    let im = if let Some(b) = data.apps.get("im") {
        providers::connect(b).await.ok()
    } else {
        None
    };
    let state = Arc::new(Mutex::new(Service {
        data,
        root,
        store,
        runtime: runtime.clone(),
        im,
        ticket: None,
        tests: vec![],
        cache_reset,
        verification: None,
        verify_cancel: None,
    }));
    let agent_state = state.clone();
    tokio::spawn(async move {
        let mut timer = tokio::time::interval(Duration::from_secs(1));
        loop {
            timer.tick().await;
            let db = runtime.clone();
            match tokio::task::spawn_blocking(move || db.tick(now() as i64, host_limit)).await {
                Ok(Ok(())) => {
                    if let Err(e) = runtime.dispatch(&agent_state) {
                        eprintln!("Agent 领取失败 {e}")
                    }
                }
                Ok(Err(e)) => eprintln!("Agent 队列调度失败: {e}"),
                Err(e) => eprintln!("Agent 调度任务异常: {e}"),
            }
        }
    });
    let startup = {
        let guard = state.lock().await;
        guard.im.clone().zip(guard.data.apps.get("im").cloned())
    };
    if let Some((im, binding)) = startup {
        let names_state = state.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(2)).await;
            cards::refresh_chat_names(&names_state, &im, &binding).await;
        });
    }
    tokio::spawn(sync_bound_projects(state.clone()));
    tokio::spawn(cards::listen(state.clone()));
    tokio::spawn(runtime::channel::listen(state.clone()));
    let worker = state.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        loop {
            tick.tick().await;
            if let Ok(mut access) = cleanup.try_lock() {
                let _ = access.prune();
            }
            let mut s = worker.lock().await;
            let at = now();
            let db = s.store.clone();
            let mut due = Vec::new();
            for work in &mut s.data.works {
                if !work.enabled || work.running || work.pending.is_some() {
                    continue;
                }
                if work.due(at) {
                    due.push(work.uid.clone());
                    continue;
                }
                if work.waiting_for_slot {
                    continue;
                }
            }
            for workflow_uid in due {
                if let Err(e) = runner::start(
                    &mut s,
                    worker.clone(),
                    &json!({"op":"tick","uid":workflow_uid}),
                ) {
                    let w = s
                        .data
                        .works
                        .iter_mut()
                        .find(|w| w.uid == workflow_uid)
                        .unwrap();
                    w.pause();
                    let run = json!({
                        "workflowUid": workflow_uid,
                        "taskId": uid(),
                        "at": now(),
                        "kind": "定时",
                        "state": "error",
                        "msg": e.to_string(),
                        "trace": [],
                        "steps": [],
                    });
                    let _ = db.add_run(&workflow_uid, &run);
                    let _ = s.data.persist();
                }
            }
            let mut finished = BTreeMap::new();
            if let Ok(rows) = s.runtime.finished_workflow_waits() {
                for row in rows {
                    finished.insert(row.0.clone(), row);
                }
            }
            for work in &s.data.works {
                for wait in &work.pending_agents {
                    if finished.contains_key(&wait.run_id) {
                        continue;
                    }
                    if let Ok(Some(row)) = s.runtime.finished_run(&wait.run_id) {
                        finished.insert(row.0.clone(), row);
                    }
                }
            }
            for (run_id, workflow_uid, outcome, code, response) in finished.into_values() {
                let Some(index) = s.data.works.iter().position(|w| w.uid == workflow_uid) else {
                    let _ = s.runtime.ack_workflow_wait(&run_id);
                    continue;
                };
                let work = &s.data.works[index];
                if work.running || work.pending.is_some() {
                    continue;
                }
                if !work.pending_agents.iter().any(|wait| wait.run_id == run_id) {
                    let _ = s.runtime.ack_workflow_wait(&run_id);
                    continue;
                }
                match runner::resume_agent(
                    &mut s,
                    worker.clone(),
                    &workflow_uid,
                    &run_id,
                    &outcome,
                    &code,
                    &response,
                ) {
                    Ok(()) => {
                        let _ = s.runtime.ack_workflow_wait(&run_id);
                    }
                    Err(error) => eprintln!("恢复 Agent 后续分支失败: {error}"),
                }
            }
            let waiting: Vec<(String, String)> = s
                .data
                .works
                .iter()
                .filter_map(|work| {
                    work.subflow_wait
                        .as_ref()
                        .map(|wait| (work.uid.clone(), wait.workflow_uid.clone()))
                })
                .collect();
            for (parent_uid, target_uid) in waiting {
                let child_done = s
                    .data
                    .works
                    .iter()
                    .find(|work| work.uid == target_uid)
                    .is_none_or(|work| {
                        !work.running
                            && work.pending.is_none()
                            && work.pending_agents.is_empty()
                            && work.subflow_wait.is_none()
                    });
                if !child_done {
                    continue;
                }
                if let Err(error) =
                    runner::resume_subflow(&mut s, worker.clone(), &parent_uid)
                {
                    eprintln!("恢复子工作流后续分支失败: {error}");
                }
            }
        }
    });
    println!("SuperWorkflow 本机访问 http://127.0.0.1:{PORT}");
    let lan = lan_ipv4_addresses();
    if lan.is_empty() {
        println!("SuperWorkflow 未检测到可用的局域网 IPv4 地址");
    } else {
        for address in lan {
            println!("SuperWorkflow 局域网访问 http://{address}:{PORT}");
        }
    }
    axum::serve(
        listener,
        Router::new()
            .route("/api", post(api))
            .route(
                "/api/runtime/events",
                axum::routing::get(runtime::api::events),
            )
            .layer(axum::Extension(gate))
            .fallback(asset)
            .with_state(state),
    )
    .await?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;

    fn legacy_state(mut raw: Value) -> Value {
        if raw.get("flow").is_none() {
            raw["flow"] = json!({
                "name": "旧版工作流",
                "source": "tapd",
                "project": "45336192",
                "minutes": 5,
            });
        }
        if raw.get("layout").is_none() {
            raw["layout"] = json!([[0, 40], [333, 8], [715, 40], [1050, 0], [1050, 184]]);
        }
        raw
    }

    #[test]
    fn fresh_and_cleared_state_do_not_create_default_workflow() {
        for raw in [
            json!({}),
            json!({"works": [], "apps": {}, "projects": {}, "device": "device-1"}),
        ] {
            let data = Data::load(raw, None).unwrap();
            assert!(data.works.is_empty());
            let reloaded = Data::load(serde_json::to_value(&data).unwrap(), None).unwrap();
            assert!(reloaded.works.is_empty());
        }
    }

    #[test]
    fn verification_tracks_each_step_and_failed_phase() {
        let mut job = Verification::new(
            "verify-1".into(),
            "codex".into(),
            "deepseek-flash".into(),
            "high".into(),
        );
        assert_eq!(job.steps.len(), 6);
        assert!(job.steps.iter().all(|step| step.status == "pending"));
        job.begin_step("cli", "读取版本");
        job.finish_step("cli", "codex-cli 0.178.0");
        job.begin_step("catalog", "读取目录");
        job.finish("failed", "模型验证失败", Some("读取超时".into()));
        assert_eq!(job.status, "failed");
        assert_eq!(job.steps[0].status, "done");
        assert_eq!(job.steps[1].status, "failed");
        assert_eq!(job.error.as_deref(), Some("读取超时"));
        assert!(job.finished_at.is_some());
    }

    #[tokio::test]
    async fn verification_cancel_interrupts_pending_work() {
        let (tx, mut rx) = watch::channel(false);
        let task = tokio::spawn(async move {
            verify_guarded(&mut rx, async {
                std::future::pending::<Result<()>>().await
            })
            .await
        });
        tokio::task::yield_now().await;
        tx.send_replace(true);
        let error = task.await.unwrap().unwrap_err();
        assert_eq!(error.to_string(), VERIFY_CANCELLED);
    }

    #[tokio::test]
    async fn saving_codex_defaults_does_not_pause_following_workflows() {
        let graph: Graph = serde_json::from_value(json!({
            "nodes": [{"id":"r","kind":"repair","x":0,"y":0,"text":""}],
            "edges": []
        }))
        .unwrap();
        let mut s = Service {
            root: env::current_dir().unwrap(),
            data: Data {
                works: vec![Work {
                    uid: "flow-1".into(),
                    enabled: true,
                    running: true,
                    revision: 7,
                    graph,
                    ..Default::default()
                }],
                ..Default::default()
            },
            store: store::Store::memory().unwrap(),
            ticket: None,
            im: None,
            tests: vec![],
            runtime: Arc::new(runtime::Runtime::memory()),
            cache_reset: false,
            verification: None,
            verify_cancel: None,
        };
        save_codex_binding(
            &mut s,
            "codex",
            &None,
            "codex-cli 0.178.0-alpha.5".into(),
            "deepseek-flash".into(),
            "high".into(),
        )
        .unwrap();
        let work = &s.data.works[0];
        assert!(work.enabled);
        assert!(work.running);
        assert_eq!(work.revision, 7);
        assert_eq!(s.data.apps["codex"].model, "deepseek-flash");
        assert_eq!(s.data.apps["codex"].effort, "high");
    }

    #[test]
    fn host_validation_allows_local_and_lan_addresses() {
        for (host, allowed) in [
            ("localhost:4317", true),
            ("127.0.0.1:4317", true),
            ("192.168.1.20:4317", true),
            ("10.0.0.8:4317", true),
            ("[::1]:4317", true),
            ("workstation.local:4317", true),
            ("workstation:4317", true),
            ("evil.example:4317", false),
            ("192.168.1.20:80", false),
            ("192.168.1.20", false),
        ] {
            let mut headers = HeaderMap::new();
            headers.insert("host", host.parse().unwrap());
            assert_eq!(allowed_host(&headers), allowed, "{host}");
        }
    }

    #[test]
    fn interface_addresses_skip_loopback_and_link_local() {
        let output = "\
lo0: flags=8049
\tinet 127.0.0.1 netmask 0xff000000
en0: flags=8863
\tinet 192.168.1.20 netmask 0xffffff00 broadcast 192.168.1.255
\tinet 169.254.10.2 netmask 0xffff0000
utun4: flags=8051
\tinet 10.8.0.2 --> 10.8.0.1 netmask 0xffffffff
";
        assert_eq!(
            parse_interface_ipv4(output),
            vec![
                Ipv4Addr::new(10, 8, 0, 2),
                Ipv4Addr::new(192, 168, 1, 20)
            ]
        );
    }

    #[test]
    fn deleted_workflow_archives_runs_privately() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let mut work = Work {
            uid: uid(),
            ..Default::default()
        };
        work.flow.name = "归档测试".into();
        let runs = vec![json!({"state":"hit","at":123,"msg":"执行完成","taskId":"task-1"})];
        let record = archive_record(&work, runs, uid(), 456);
        let files = write_archive(dir.path(), &record).unwrap();
        let archives = list_archives_in(dir.path());
        assert_eq!(archives.len(), 1);
        assert_eq!(archives[0]["workflowName"], "归档测试");
        assert_eq!(archives[0]["runCount"], 1);
        assert_eq!(archives[0]["lastAt"], 123);
        let full = read_archive_in(dir.path(), record["id"].as_str().unwrap()).unwrap();
        assert_eq!(full["runs"][0]["msg"], "执行完成");
        assert!(read_archive_in(dir.path(), "../state").is_err());
        assert_eq!(
            fs::metadata(&files.0).unwrap().permissions().mode() & 0o777,
            0o600
        );
        remove_archive_files(&files);
        assert!(list_archives_in(dir.path()).is_empty());
    }
    #[test]
    fn legacy_migration_and_schedule_isolation() {
        let store = store::Store::memory().unwrap();
        let mut data = Data::load(
            legacy_state(json!({
                "enabled": true,
                "next": 60,
                "apps": {"tapd": {"secret": "test-only"}},
            })),
            None,
        )
        .unwrap();
        assert!(data.works[0].graph.validate(true).is_ok());
        let kinds: Vec<&str> = data.works[0]
            .graph
            .nodes
            .iter()
            .map(|node| node.kind.as_str())
            .collect();
        assert!(kinds.contains(&"pull"));
        assert!(kinds.contains(&"query"));
        assert!(!kinds.contains(&"issue"));
        assert!(!data.works[0].due(59));
        assert!(data.works[0].due(60));
        data.works.push(Work {
            uid: uid(),
            ..Default::default()
        });
        assert!(!data.works[1].due(60));
        let first_uid = data.works[0].uid.clone();
        let second_uid = data.works[1].uid.clone();
        let public = data.public(Path::new("."), false, &store);
        assert!(!public.to_string().contains("test-only"));
        assert_eq!(public["apps"]["tapd"]["secret"], "tes***nly");
        data.works[0].running = true;
        let d = Data::load(json!(data), Some(&store)).unwrap();
        assert!(!d.works[0].enabled && !d.works[0].running);
        let first = store.run_overview(&first_uid).unwrap();
        assert_eq!(first.run_count, 1);
        assert_eq!(first.latest_run.unwrap()["state"], "error");
        assert_eq!(store.run_overview(&second_uid).unwrap().run_count, 0);
    }
    #[test]
    fn tasks_link_pending_and_interrupted_runs() {
        let store = store::Store::memory().unwrap();
        let mut data =
            Data::load(legacy_state(json!({"pending": {"id": "ticket"}})), None).unwrap();
        let work = &mut data.works[0];
        let task = work.pending.take().unwrap().task_id;
        assert!(!task.is_empty());
        store
            .add_run(
                &work.uid,
                &json!({"workflowUid":work.uid,"taskId":task,"at":100,"state":"pending","kind":"审批"}),
            )
            .unwrap();
        work.running = true;
        work.active_task = Some(task.clone());
        let reloaded = Data::load(json!(data), Some(&store)).unwrap();
        let work = &reloaded.works[0];
        assert!(work.active_task.is_none());
        let runs = store.task_runs(&task).unwrap();
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0]["state"], "pending");
        assert_eq!(runs[1]["state"], "error");
        assert_eq!(runs[1]["taskId"], task);
    }
    #[test]
    fn per_node_issues_clear_after_binding() {
        let mut d = Data::load(legacy_state(json!({})), None).unwrap();
        let here = env::current_dir().unwrap();
        let root = here.parent().unwrap();
        let w = &d.works[0];
        assert_eq!(d.problems(w, root)["issue"].len(), 2);
        d.apps.insert("tapd".into(), Binding::default());
        assert_eq!(d.problems(w, root)["issue"].len(), 1);
        d.projects
            .insert("tapd/45336192".into(), here.to_string_lossy().into());
        assert!(d.check(w, root).is_ok());
        assert!(d.problems(w, root).is_empty());
        assert!(directory(root, "/").is_err());
        assert!(folders(root, &json!({"path":"/"})).is_err());
        let mut draft = w.clone();
        draft.graph.edges.remove(1);
        assert!(draft.graph.validate(false).is_ok());
        assert!(d.problems(&draft, root).contains_key("condition"));
        assert!(d.check(&draft, root).is_err());
    }
    #[test]
    fn invalid_edges_and_unscanned_repair() {
        let mut g = Graph::legacy(&Value::Null);
        g.edges.push(graph::Edge {
            source: "record".into(),
            port: "out".into(),
            target: "issue".into(),
        });
        assert!(g.validate(false).is_err());
        g.edges.pop();
        g.nodes[1].kind = "repair".into();
        assert!(g.validate(true).is_err());
        g.edges[0].target = "missing".into();
        assert!(g.validate(false).is_err());
    }
    #[tokio::test]
    async fn node_test_reads_real_input_and_stops_before_actions() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        let work = Work {
            running: true,
            active_task: Some("real".into()),
            live_steps: Some(
                watch::channel(vec![
                    json!({"status":"success"}),
                    json!({"status":"running"}),
                ])
                .0,
            ),
            uid: uid(),
            flow: Flow {
                source: "tapd".into(),
                project: "1".into(),
                ..Default::default()
            },
            graph: serde_json::from_value(json!({
                "nodes": [
                    {"id":"t","kind":"timer","x":0,"y":0},
                    {"id":"q","kind":"query","x":100,"y":0},
                    {"id":"c","kind":"condition","text":"{count} > 0","x":200,"y":0},
                    {"id":"sh","kind":"bash","text":"exit 1","x":300,"y":0},
                    {"id":"end","kind":"note","x":400,"y":0}
                ],
                "edges": [
                    {"source":"t","target":"q","port":"out"},
                    {"source":"q","target":"c","port":"out"},
                    {"source":"c","target":"sh","port":"yes"},
                    {"source":"sh","target":"end","port":"yes"}
                ]
            }))?,
            ..Default::default()
        };
        let state = Arc::new(Mutex::new(Service {
            root: root.clone(),
            data: Data {
                works: vec![work.clone()],
                ..Default::default()
            },
            store: store::Store::memory()?,
            ticket: None,
            im: None,
            tests: vec![],
            runtime: Arc::new(runtime::Runtime::memory()),
            cache_reset: false,
            verification: None,
            verify_cancel: None,
        }));
        let store = state.lock().await.store.clone();
        let mut req = json!({"op":"node_test","uid":work.uid,"revision":work.revision,"nodeId":"c","text":"{count} > 1"});
        assert!(
            route(state.clone(), req.clone())
                .await
                .unwrap_err()
                .to_string()
                .contains("未到达")
        );
        let mut row = boards::Row {
            id: "B1".into(),
            title: "真实标题".into(),
            issue_type: "bug".into(),
            status: "new".into(),
            owner: String::new(),
            priority: String::new(),
            severity: String::new(),
            reporter: String::new(),
            description: String::new(),
            url: String::new(),
            created: 1,
            modified: 2,
        };
        store.sync_project("tapd", "1", &[row.clone()], now())?;
        row.id = "B2".into();
        store
            .test_snapshot("tapd", "1")?
            .sync_project("tapd", "1", &[row], now())?;
        let result = route(state.clone(), req.clone()).await?;
        assert_eq!(result["input"]["issues"][0]["title"], "真实标题");
        assert_eq!(result["input"]["query"]["count"], 1);
        assert_eq!(result["preview"], "否");
        assert_eq!(result["steps"], 2);
        let live = work.live_steps.as_ref().unwrap();
        assert_eq!(live.borrow().len(), 2);
        assert_eq!(live.borrow()[1]["status"], "running");
        req["text"] = json!("{issues.length} > 0");
        let invalid = route(state.clone(), req.clone()).await?;
        assert!(invalid["previewError"].is_string());
        assert_eq!(invalid["input"]["query"]["count"], 1);
        req["nodeId"] = json!("sh");
        assert_eq!(route(state.clone(), req.clone()).await?["steps"], 3);
        req["nodeId"] = json!("end");
        assert!(
            route(state.clone(), req.clone())
                .await
                .unwrap_err()
                .to_string()
                .contains("测试模式")
        );
        req["revision"] = json!(work.revision + 1);
        assert!(route(state.clone(), req).await.is_err());
        assert_eq!(
            state.lock().await.data.works[0].graph.node("c")?.text,
            "{count} > 0"
        );
        Ok(())
    }

    #[tokio::test]
    async fn bash_test_runs_the_draft_without_saving_or_advancing_the_workflow() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        let dir = root.join("draft dir");
        fs::create_dir(&dir)?;
        let graph = serde_json::from_value(json!({
            "nodes": [
                {"id":"sh","kind":"bash","text":"exit 1","x":0,"y":0},
                {"id":"next","kind":"record","x":200,"y":0}
            ],
            "edges": [{"source":"sh","port":"yes","target":"next"}]
        }))?;
        let work = Work {
            uid: uid(),
            graph,
            ..Default::default()
        };
        let mut request = json!({
            "op":"bash_test", "uid":work.uid, "revision":work.revision, "nodeId":"sh",
            "command":r#"printf '%s|%s|%s' "$PWD" "$SW_EVENT" "$SW_BASH_NODE_ID"; printf oops >&2; exit 7"#,
            "cwd":dir, "timeout":3
        });
        let state = Arc::new(Mutex::new(Service {
            root: root.clone(),
            data: Data {
                works: vec![work.clone()],
                ..Default::default()
            },
            store: store::Store::memory()?,
            ticket: None,
            im: None,
            tests: vec![],
            runtime: Arc::new(runtime::Runtime::memory()),
            cache_reset: false,
            verification: None,
            verify_cancel: None,
        }));
        let result = route(state.clone(), request.clone()).await?;
        assert_eq!(result["stdout"], format!("{}|测试运行|sh", dir.display()));
        assert_eq!(result["stderr"], "oops");
        assert_eq!(result["exitCode"], 7);
        assert_eq!(result["status"], "error");
        request["cwd"] = json!("");
        request["command"] = json!("pwd");
        let result = route(state.clone(), request.clone()).await?;
        assert_eq!(result["status"], "success");
        assert_eq!(result["cwd"], json!(root));
        for (key, bad) in [
            ("cwd", json!(root.parent().unwrap())),
            ("cwd", json!(root.join("missing"))),
            ("timeout", json!(0)),
            ("timeout", json!(601)),
            ("command", json!("  ")),
            ("nodeId", json!("next")),
            ("revision", json!(work.revision + 1)),
        ] {
            let mut invalid = request.clone();
            invalid[key] = bad;
            assert!(route(state.clone(), invalid).await.is_err(), "{key}");
        }
        let s = state.lock().await;
        assert_eq!(serde_json::to_value(&s.data.works[0])?, json!(work));
        assert_eq!(s.store.run_overview(&work.uid)?.run_count, 0);
        Ok(())
    }

    #[tokio::test]
    async fn bash_working_directory_is_validated_and_changes_execution() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        let dir = root.join("custom dir");
        fs::create_dir(&dir)?;
        let mut s = Service {
            root: root.clone(),
            data: Data::default(),
            store: store::Store::memory()?,
            ticket: None,
            im: None,
            tests: vec![],
            runtime: Arc::new(runtime::Runtime::memory()),
            cache_reset: false,
            verification: None,
            verify_cancel: None,
        };
        let mut save = json!({
            "op": "save",
            "flow": {"project": ""},
            "graph": {
                "nodes": [{"id":"sh","kind":"bash","text":"pwd","x":0,"y":0}],
                "edges": []
            }
        });
        action(&mut s, save.clone()).await?;
        let w = &mut s.data.works[0];
        w.enabled = true;
        save["uid"] = json!(w.uid);
        save["revision"] = json!(w.revision);
        save["graph"]["nodes"][0]["cwd"] = json!(root.parent().unwrap());
        assert!(action(&mut s, save.clone()).await.is_err());
        save["graph"]["nodes"][0]["cwd"] = json!(dir);
        action(&mut s, save.clone()).await?;
        let w = &s.data.works[0];
        assert!(!w.enabled);
        assert_eq!(
            serde_json::to_value(&w.graph)?["nodes"][0]["cwd"],
            json!(dir)
        );
        fs::remove_dir(&dir)?;
        let errors = s.data.problems(w, &root);
        assert!(errors["sh"].iter().any(|e| e["to"] == "edit"));
        save["revision"] = json!(w.revision);
        save["graph"]["nodes"][0]["cwd"] = json!("");
        action(&mut s, save).await?;
        let w = &s.data.works[0];
        assert_eq!(
            s.data.command_directory(&w.flow, &root, &w.graph.nodes[0].cwd)?,
            root
        );
        Ok(())
    }

    #[tokio::test]
    async fn cannot_select_unbound_project() {
        let mut s = Service {
            root: env::current_dir().unwrap(),
            data: Data::load(legacy_state(json!({})), None).unwrap(),
            store: store::Store::memory().unwrap(),
            ticket: None,
            im: None,
            tests: vec![],
            runtime: Arc::new(runtime::Runtime::memory()),
            cache_reset: false,
            verification: None,
            verify_cancel: None,
        };
        let w = &s.data.works[0];
        let mut v =
            json!({"op":"save","uid":w.uid,"revision":w.revision,"flow":w.flow,"graph":w.graph});
        v["flow"]["project"] = json!("123");
        assert!(action(&mut s, v).await.is_err());
        assert_eq!(s.data.works[0].flow.project, "45336192");
    }

    #[tokio::test]
    async fn run_endpoints_page_summaries_and_load_task_steps() {
        let store = store::Store::memory().unwrap();
        store
            .add_run(
                "workflow-1",
                &json!({
                    "workflowUid": "workflow-1",
                    "taskId": "task-1",
                    "at": 123,
                    "state": "hit",
                    "kind": "手动",
                    "msg": "执行完成",
                    "steps": [{"nodeId":"issue","kind":"issue","name":"缺陷扫描","status":"success","message":"读取缺陷","input":{"issue":null},"output":{"issue":{"id":"BUG-1"}}}],
                    "data": {"large":"not in list"},
                }),
            )
            .unwrap();
        let state = Arc::new(Mutex::new(Service {
            data: Data {
                works: vec![Work {
                    uid: "workflow-1".into(),
                    ..Default::default()
                }],
                ..Default::default()
            },
            root: env::current_dir().unwrap(),
            store,
            im: None,
            ticket: None,
            tests: vec![],
            runtime: Arc::new(runtime::Runtime::memory()),
            cache_reset: true,
            verification: None,
            verify_cancel: None,
        }));
        let first = route(state.clone(), json!({"op":"state"})).await.unwrap();
        assert_eq!(first["cacheReset"], true);
        assert_eq!(first["works"][0]["runCount"], 1);
        assert!(first["works"][0].get("runs").is_none());
        let second = route(state.clone(), json!({"op":"state"})).await.unwrap();
        assert!(second.get("cacheReset").is_none());

        let page = route(
            state.clone(),
            json!({"op":"runs","uid":"workflow-1","page":1,"limit":20}),
        )
        .await
        .unwrap();
        assert_eq!(page["total"], 1);
        assert_eq!(page["items"][0]["taskId"], "task-1");
        assert!(page["items"][0].get("steps").is_none());

        let history = route(
            state.clone(),
            json!({"op":"history","uid":"workflow-1","limit":10}),
        )
        .await
        .unwrap();
        assert_eq!(history["total"], 1);
        assert_eq!(history["items"][0]["taskId"], "task-1");
        assert_eq!(history["items"][0]["state"], "hit");
        assert_eq!(history["items"][0]["steps"][0]["nodeId"], "issue");
        assert_eq!(history["items"][0]["steps"][0]["status"], "success");

        let filtered = route(
            state.clone(),
            json!({"op":"history","uid":"workflow-1","filter":"missing"}),
        )
        .await
        .unwrap();
        assert_eq!(filtered["total"], 0);
        assert!(filtered["items"].as_array().unwrap().is_empty());

        let task = route(state, json!({"op":"task","taskId":"task-1"}))
            .await
            .unwrap();
        assert_eq!(task["workflow"]["uid"], "workflow-1");
        assert_eq!(
            task["records"][0]["steps"][0]["output"]["issue"]["id"],
            "BUG-1"
        );
    }
}
