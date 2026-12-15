mod providers;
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
    collections::BTreeMap,
    env, fs,
    io::Write,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::sync::Mutex;

const DB: &str = ".superworkflow/state.json";
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
#[derive(Serialize, Deserialize, Clone, PartialEq)]
struct Flow {
    name: String,
    source: String,
    project: String,
    id: String,
    minutes: u64,
    filter: String,
    cli: String,
}
impl Default for Flow {
    fn default() -> Self {
        Self {
            name: "Bug 自动巡检".into(),
            source: "tapd".into(),
            project: "45336192".into(),
            id: "1145336192001011673".into(),
            minutes: 1,
            filter: String::new(),
            cli: String::new(),
        }
    }
}

mod graph;
mod qr;
mod runner;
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
    last: Value,
    runs: Vec<Value>,
    running: bool,
    pending: Option<runner::Job>,
    repaired: Value,
    revision: u64,
}
#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
struct Data {
    works: Vec<Work>,
    apps: BTreeMap<String, Binding>,
    projects: BTreeMap<String, String>,
    device: String,
}
struct Service {
    data: Data,
    root: PathBuf,
    im: Option<Mailbox>,
    ticket: Option<qr::Ticket>,
    busy: std::collections::HashSet<String>,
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
impl Data {
    fn persist(&self) -> Result<()> {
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
    fn public(&self, root: &Path, online: bool) -> Value {
        let apps=self.apps.iter().map(|(k,b)|(k,json!({"info":b.info,"account":b.account,"url":b.url,"ak":b.ak,"tn":b.tn,"dev":b.dev}))).collect::<BTreeMap<_,_>>();
        let projects = self
            .projects
            .iter()
            .map(
                |(k, p)| json!({"key":k,"path":p,"valid":directory(root,p).as_ref().ok()==Some(p)}),
            )
            .collect::<Vec<_>>();

        let works: Vec<_> = self
            .works
            .iter()
            .map(|w| {
                let mut value = json!(w);
                value["problem"] = json!(self.check(w, root).err().map(|e| e.to_string()));
                value["last"] = Value::Null;
                value["repaired"] = Value::Null;
                value["pending"] = w
                    .pending
                    .as_ref()
                    .map(|j| json!({"id":j.id,"text":j.message,"bug":j.bug,"at":j.at}))
                    .unwrap_or(Value::Null);
                value
            })
            .collect();
        json!({"apps":apps,"projects":projects,"root":root,"works":works,"online":online})
    }
    fn load(raw: Value) -> Result<Self> {
        let mut d: Data = serde_json::from_value(raw.clone())?;
        if d.device.is_empty() {
            d.device = uid();
        }
        if d.works.is_empty() {
            let mut w: Work = serde_json::from_value(raw.clone())?;
            w.uid = uid();
            w.graph = Graph::legacy(&raw["layout"]);
            if !w.flow.cli.is_empty() {
                w.graph.nodes[3].kind = "prompt".into();
            }
            d.works.push(w);
        }
        for w in &mut d.works {
            if w.running {
                w.running = false;
                w.pause();
                w.log(json!({"at":now(),"state":"error","msg":"服务重启，任务中断，请检查工作区后重试"}));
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
        if w.graph.has("issue") {
            let f = &w.flow;
            self.bound(f, root)?;
            ensure!(
                self.apps.contains_key(&f.source),
                "请先连接 {}",
                f.source.to_uppercase()
            );
            let digits = |x: &str| !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit());
            ensure!(
                f.id.len() <= 64
                    && if f.source == "tapd" {
                        digits(&f.id)
                    } else {
                        f.id.strip_prefix(&format!("{}-", f.project))
                            .is_some_and(digits)
                    },
                "请填写正确的缺陷编号"
            );
        }
        if w.graph.has("repair") {
            ensure!(self.apps.contains_key("codex"), "请先连接 Codex CLI");
        }
        if w.graph.has("prompt") {
            ensure!(
                matches!(w.flow.cli.as_str(), "codex" | "claude" | "opencode")
                    && self.apps.contains_key(&w.flow.cli),
                "请为提示词节点绑定编程工具"
            );
        }
        Ok(())
    }
}
impl Work {
    fn pause(&mut self) {
        self.enabled = false;
        self.next = 0
    }
    fn log(&mut self, v: Value) {
        self.runs.insert(0, v);
        self.runs.truncate(200);
    }
    fn due(&self, at: u64) -> bool {
        self.enabled && !self.running && self.pending.is_none() && self.next <= at
    }
    fn invalidate(&mut self) -> Result<()> {
        ensure!(
            !self.running && self.pending.is_none(),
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
                    || (k == "codex" && w.graph.has("repair"))
                    || w.flow.cli == k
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
            d.apps.remove(k);
        }
        "project" | "remove" => {
            let k = key(field(&v, "source")?, field(&v, "project")?)?;

            for w in &mut d.works {
                if k == format!("{}/{}", w.flow.source, w.flow.project) {
                    w.invalidate()?;
                }
            }
            if v["op"] == "remove" {
                d.projects.remove(&k);
            } else {
                d.projects
                    .insert(k, directory(&s.root, field(&v, "path")?)?);
            }
        }

        "save" => {
            let f: Flow = serde_json::from_value(v["flow"].clone())?;
            ensure!(
                !f.name.trim().is_empty()
                    && f.name.len() <= 180
                    && [0, 1, 5, 15, 30, 60].contains(&f.minutes),
                "工作流名称或周期无效"
            );
            let g: Graph = serde_json::from_value(v["graph"].clone())?;
            g.validate(false)?;
            let created = v["uid"].is_null();
            let i = if created {
                d.works.push(Work {
                    uid: uid(),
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
            let target = (&f.source, &f.project, &f.id)
                != (&old.flow.source, &old.flow.project, &old.flow.id);
            if target && !f.project.is_empty() {
                d.bound(&f, &s.root)?;
            }
            let w = &mut d.works[i];
            let shape = |g: &Graph| {
                g.nodes
                    .iter()
                    .map(|n| (&n.id, &n.kind, &n.text))
                    .map(|n| json!(n))
                    .collect::<Vec<_>>()
            };
            let changed = target
                || f.filter != w.flow.filter
                || f.cli != w.flow.cli
                || shape(&g) != shape(&w.graph)
                || g.edges != w.graph.edges;
            if changed || f.minutes != w.flow.minutes {
                ensure!(
                    !w.running && w.pending.is_none(),
                    "运行或待审批时无法更改执行逻辑"
                );
                w.pause();
                if changed {
                    w.last = Value::Null;
                }
                if target {
                    w.repaired = Value::Null;
                }
            }
            w.graph = g;
            w.flow = f;
            w.revision += 1;
        }
        "delete" => {
            let i = d.index(&v)?;
            ensure!(d.works.len() > 1, "请至少保留一条工作流");
            d.works[i].invalidate()?;
            d.works.remove(i);
        }
        "pause" => {
            let i = d.index(&v)?;
            d.works[i].pause();
        }
        _ => bail!("未知操作"),
    }
    d.persist()?;
    s.data = d;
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
async fn route(state: Shared, v: Value) -> Result<Value> {
    let mut s = state.lock().await;
    match field(&v, "op")? {
        "folders" => return folders(&s.root, &v),
        "qr" | "poll" => return qr::handle(&mut s, &v).await,
        "run" | "enable" | "approve" | "reject" => runner::start(&mut s, state.clone(), &v)?,
        _ => action(&mut s, v).await?,
    }
    #[allow(unused_mut)]
    let mut response = s.data.public(&s.root, s.im.is_some());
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
    Ok(response)
}
async fn api(
    State(state): State<Shared>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> impl IntoResponse {
    if headers.get("x-workflow").is_none_or(|v| v != "1")
        || headers
            .get("host")
            .and_then(|x| x.to_str().ok())
            .is_none_or(|h| !matches!(h, "localhost:4317" | "127.0.0.1:4317"))
    {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({"error":"请使用本地服务地址"})),
        );
    }

    match route(state, v).await {
        Ok(v) => (StatusCode::OK, Json(v)),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({"error":e.to_string()})),
        ),
    }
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
#[tokio::main]
async fn main() -> Result<()> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:4317").await?;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(".superworkflow")?;

    let data = Data::load(if Path::new(DB).exists() {
        serde_json::from_slice(&fs::read(DB)?)?
    } else {
        json!({})
    })?;
    data.persist()?;
    let root = PathBuf::from(env::var("SW_ROOT").unwrap_or_else(|_| "..".into())).canonicalize()?;
    let state = Arc::new(Mutex::new(Service {
        data,
        root,
        im: None,
        ticket: None,
        busy: Default::default(),
    }));
    let worker = state.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        loop {
            tick.tick().await;
            let mut s = worker.lock().await;

            let due: Vec<_> = s
                .data
                .works
                .iter()
                .filter(|w| w.due(now()))
                .map(|w| w.uid.clone())
                .collect();
            for uid in due {
                if let Err(e) =
                    runner::start(&mut s, worker.clone(), &json!({"op":"tick","uid":uid}))
                {
                    let w = s.data.works.iter_mut().find(|w| w.uid == uid).unwrap();
                    w.pause();
                    w.log(json!({"at":now(),"msg":e.to_string(),"state":"error"}));
                    let _ = s.data.persist();
                }
            }
        }
    });
    println!("SuperWorkflow http://127.0.0.1:4317");
    axum::serve(
        listener,
        Router::new()
            .route("/api", post(api))
            .fallback(asset)
            .with_state(state),
    )
    .await?;
    Ok(())
}
