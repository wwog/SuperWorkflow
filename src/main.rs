mod access;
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
    io::Write,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::sync::Mutex;

const DB: &str = ".superworkflow/state.json";
const ARCHIVES: &str = ".superworkflow/archives";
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
    pending: Option<runner::Job>,
    pending_agents: Vec<runner::AgentWait>,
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
struct Service {
    data: Data,
    root: PathBuf,
    store: store::Store,
    runtime: Arc<runtime::Runtime>,
    im: Option<Mailbox>,
    ticket: Option<qr::Ticket>,
    tests: Vec<TestRun>,
    cache_reset: bool,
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
        let tmp = ".superworkflow/state.tmp";
        let mut file = fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .mode(0o600)
            .open(tmp)?;
        file.write_all(&serde_json::to_vec(self)?)?;
        file.sync_all()?;
        fs::rename(tmp, DB)?;
        Ok(())
    }
    fn public(&self, root: &Path, online: bool, store: &store::Store) -> Value {
        let apps=self.apps.iter().map(|(k,b)|(k,json!({"info":b.info,"model":b.model,"account":b.account,"url":b.url,"ak":b.ak,"tn":b.tn,"dev":b.dev}))).collect::<BTreeMap<_,_>>();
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
                value["errors"] = json!(self.problems(w, root));
                value["problem"] = json!(self.check(w, root).err().map(|e| e.to_string()));
                if !online && w.graph.has("send"){
                    for n in w.graph.nodes.iter().filter(|n|n.kind=="send"){
                        value["errors"][&n.id]=json!([{"message":"请重新连接 TMM","to":"im"}]);
                    }
                    value["problem"]=json!("请重新连接 TMM");
                }
                value["last"] = Value::Null;
                value["repaired"] = Value::Null;
                value["pending"] = w
                    .pending
                    .as_ref()
                    .map(|j| json!({"id":j.id,"taskId":j.task_id,"card":j.card.is_some(),"message":j.message,"issue":j.issue,"bug":j.bug,"at":j.at}))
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
        if d.works.is_empty() {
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
    fn check(&self, w: &Work, root: &Path) -> Result<()> {
        w.graph.validate(true)?;
        if let Some(issue) = self.problems(w, root).values().next() {
            bail!(
                "{}",
                issue[0]["message"].as_str().unwrap_or("请检查工作流配置")
            )
        }
        Ok(())
    }
}
impl Work {
    fn pause(&mut self) {
        self.enabled = false;
        self.waiting_for_slot = false;
        self.next = 0
    }
    fn due(&self, at: u64) -> bool {
        self.enabled && !self.running && self.pending.is_none() && self.next <= at
    }
    fn invalidate(&mut self) -> Result<()> {
        ensure!(
            !self.running && self.pending.is_none() && self.pending_agents.is_empty(),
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
                    .filter(|w| w.flow.source == k && w.graph.has("issue"))
                {
                    w.invalidate()?;
                }
            }
            d.apps.insert(k.into(), b);
        }
        "unbind" => {
            let k = field(&v, "app")?;
            for w in &mut d.works {
                if (w.flow.source == k && w.graph.has("issue"))
                    || (k == "im" && w.graph.has("send"))
                    || (k == "codex" && (w.graph.has("repair") || w.graph.has("prompt")))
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
                if w.graph.has("issue") && k == format!("{}/{}", w.flow.source, w.flow.project) {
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
            let target = (&f.source, &f.project) != (&old.flow.source, &old.flow.project);
            if target && !f.project.is_empty() {
                d.bound(&f, &s.root)?;
            }
            let w = &mut d.works[i];
            let shape = |g: &Graph| {
                g.nodes
                    .iter()
                    .map(|n| (&n.id, &n.kind, &n.text, &n.policy))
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
                    !w.running && w.pending.is_none() && w.pending_agents.is_empty(),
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
                !work.running && work.pending.is_none() && work.pending_agents.is_empty(),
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
async fn route(state: Shared, mut v: Value) -> Result<Value> {
    if field(&v, "op")? == "runtime_repair" {
        let preferred = state
            .lock()
            .await
            .data
            .apps
            .get("codex")
            .map(|binding| binding.model.clone())
            .unwrap_or_default();
        v["model"] = json!(cli::resolve_model(&preferred).await?);
    }
    let mut s = state.lock().await;
    let op = field(&v, "op")?;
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
            let uid = field(&v, "uid")?;
            let limit = v["limit"].as_i64().unwrap_or(100);
            return s.store.workflow_history(uid, limit);
        }
        "task" => {
            let task_id = field(&v, "taskId")?.to_owned();
            let records = s.store.task_runs(&task_id)?;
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
                if s.im.is_none() && w.graph.has("send") {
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
                            "bug": j.bug,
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
                    "running": w.running,
                    "pending": pending,
                    "agent": agent,
                })
            });
            return Ok(json!({
                "taskId": task_id,
                "workflow": workflow,
                "records": records,
            }));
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
                    w.graph.has("issue") && w.flow.source == source && w.flow.project == project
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
            let result = store.sync_project(&source, &project, &rows, now())?;
            let s = state.lock().await;
            let mut response = s.data.public(&s.root, s.im.is_some(), &s.store);
            response["syncResult"] = json!(result);
            return Ok(response);
        }
        "issues" => {
            let source = field(&v, "source")?;
            let project = field(&v, "project")?;
            ensure!(
                s.data.projects.contains_key(&key(source, project)?),
                "请先绑定项目"
            );
            return s.store.list_issues(
                source,
                project,
                v["status"].as_str().unwrap_or(""),
                v["q"].as_str().unwrap_or(""),
                v["limit"].as_i64().unwrap_or(20),
                v["offset"].as_i64().unwrap_or(0),
            );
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
            return Ok(json!({"models":cli::models().await?}));
        }
        "bind" | "probe" if v["app"] == "codex" => {
            let kind = field(&v, "app")?;
            let old = s.data.apps.get(kind).map(|b| b.model.clone());
            let model = if v["op"] == "bind" {
                field(&v["binding"], "model")?.to_owned()
            } else {
                old.clone().context("未绑定工具")?
            };
            drop(s);
            let info = providers::probe(kind, &Binding::default(), "").await?;
            cli::verify(&model).await?;
            s = state.lock().await;
            ensure!(
                s.data.apps.get(kind).map(|b| b.model.clone()) == old,
                "工具配置已更改，请刷新后重试"
            );
            let mut next = s.data.clone();
            if old.as_ref() != Some(&model) {
                for w in &mut next.works {
                    if w.graph.has("repair") || w.graph.has("prompt") {
                        ensure!(
                            !w.running && w.pending.is_none() && w.pending_agents.is_empty(),
                            "请先结束运行或处理待审批任务"
                        );
                        w.pause();
                        w.revision += 1;
                    }
                }
            }
            next.apps.insert(
                kind.into(),
                Binding {
                    info,
                    model,
                    ..Default::default()
                },
            );
            next.persist()?;
            s.data = next;
        }
        "version" => {
            let kind = field(&v, "app")?;
            agent_kind(kind)?;
            drop(s);
            let (version, runnable) = providers::local_version(kind).await?;
            if v["latest"] == true {
                let latest = semver::Version::parse(&providers::latest(kind).await?)?;
                return Ok(json!({"version":latest.to_string(),"update": latest>version}));
            }
            let version = version.to_string();
            return Ok(json!({"version":version,"runnable":runnable}));
        }
        "install" => {
            let kind = field(&v, "app")?.to_owned();
            agent_kind(&kind)?;
            drop(s);
            let _log = providers::install(&kind).await?;
            let info = providers::probe(&kind, &Binding::default(), "").await?;
            s = state.lock().await;
            if let Some(binding) = s.data.apps.get_mut(&kind) {
                binding.info = info;
                s.data.persist()?;
            }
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
                "idle",
                "",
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
        "run" | "issue" | "enable" | "approve" | "reject" => {
            runner::start(&mut s, state.clone(), &v)?
        }
        _ => action(&mut s, v).await?,
    }
    #[allow(unused_mut)]
    let mut response = s.data.public(&s.root, s.im.is_some(), &s.store);
    #[cfg(feature = "mailbox")]
    if let Some(im) = &s.im {
        let unread = im
            .get_all_unread_count_map()
            .await
            .values()
            .map(|x| u64::from(*x))
            .sum::<u64>();
        response["apps"]["im"]["info"] = json!(format!("SDK 已初始化 · {unread} 条未读"));
    }
    if announce_cache_reset {
        s.cache_reset = false;
        response["cacheReset"] = json!(true);
    }
    Ok(response)
}
fn local_host(headers: &HeaderMap) -> bool {
    headers
        .get("host")
        .and_then(|x| x.to_str().ok())
        .is_some_and(|h| matches!(h, "localhost:4317" | "127.0.0.1:4317"))
}
async fn api(
    State(state): State<Shared>,
    axum::Extension(gate): axum::Extension<access::Gate>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> impl IntoResponse {
    if headers.get("x-workflow").is_none_or(|v| v != "1") || !local_host(&headers) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({"error":"请使用本地服务地址"})),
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
    let listener = tokio::net::TcpListener::bind("127.0.0.1:4317").await?;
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
    if let Ok(models) = cli::models().await
        && !models.is_empty()
        && let Some(binding) = data.apps.get_mut("codex")
        && !models.iter().any(|model| model == &binding.model)
    {
        binding.model = models[0].clone();
    }
    if env::args().any(|arg| arg == "--verify-agent")
        && data.apps.get("codex").is_none_or(|a| a.model.is_empty())
    {
        let info = providers::probe("codex", &Binding::default(), "").await?;
        let model = cli::resolve_model(cli::DEFAULT_MODEL).await?;
        cli::verify(&model).await?;
        data.apps.insert(
            "codex".into(),
            Binding {
                model,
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
    }));
    // Optional local startup intake follows the same validation as the Web queue.
    if let Some((project, prompt)) = env::args()
        .skip_while(|a| a != "--enqueue")
        .skip(1)
        .collect::<Vec<_>>()
        .split_first()
    {
        let path = state
            .lock()
            .await
            .data
            .projects
            .get(project)
            .cloned()
            .context("未绑定的项目")?;
        let result = route(
            state.clone(),
            json!({"op":"runtime_repair","project":project,
            "path":path,"token":uid(),"prompt":prompt.join(" "),"approveMerge":true}),
        )
        .await?;
        println!(
            "Agent http://127.0.0.1:4317/#agent/{}",
            field(&result, "id")?
        );
    }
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
            let mut changed = false;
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
                if let Ok(scan) = db.select_events(&work.flow, work.event_cursor, 1) {
                    if !scan.selected.is_empty() {
                        due.push(work.uid.clone());
                    } else if scan.next_cursor > work.event_cursor {
                        work.event_cursor = scan.next_cursor;
                        changed = true;
                    }
                }
            }
            if changed {
                let _ = s.data.persist();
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
        }
    });
    println!("SuperWorkflow http://127.0.0.1:4317");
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
            json!({"enabled":true,"next":60,"apps":{"tapd":{"secret":"test-only"}}}),
            None,
        )
        .unwrap();
        assert!(data.works[0].graph.validate(true).is_ok());
        assert!(!data.works[0].due(59));
        assert!(data.works[0].due(60));
        data.works.push(Work {
            uid: uid(),
            ..Default::default()
        });
        assert!(!data.works[1].due(60));
        let first_uid = data.works[0].uid.clone();
        let second_uid = data.works[1].uid.clone();
        assert!(
            !data
                .public(Path::new("."), false, &store)
                .to_string()
                .contains("test-only")
        );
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
        let mut data = Data::load(json!({"pending":{"id":"ticket"}}), None).unwrap();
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
        let mut d = Data::load(json!({}), None).unwrap();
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
    async fn cannot_select_unbound_project() {
        let mut s = Service {
            root: env::current_dir().unwrap(),
            data: Data::load(json!({}), None).unwrap(),
            store: store::Store::memory().unwrap(),
            ticket: None,
            im: None,
            tests: vec![],
            runtime: Arc::new(runtime::Runtime::memory()),
            cache_reset: false,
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
