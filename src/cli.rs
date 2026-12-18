use super::*;
use std::process::Stdio;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, Command},
    time::timeout,
};

pub const DEFAULT_MODEL: &str = "deepseek-flash";
const BUNDLED: &str =
    "/Applications/ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex";

#[derive(Clone, Debug)]
pub struct BinaryInfo {
    pub path: PathBuf,
    pub source: &'static str,
}
fn executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}
pub fn binary_info() -> Option<BinaryInfo> {
    let bundled = PathBuf::from(BUNDLED);
    if executable(&bundled) {
        return Some(BinaryInfo {
            path: bundled,
            source: "desktop",
        });
    }
    let path = env::var_os("PATH").unwrap_or_default();
    env::split_paths(&path)
        .filter(|path| path.is_absolute())
        .map(|path| path.join("codex"))
        .find(|path| executable(path))
        .map(|path| BinaryInfo {
            path,
            source: "cli",
        })
}
pub fn command() -> Result<Command> {
    let mut command = Command::new(binary_info().context(
        "未找到 Codex 接入点，请安装并登录 ChatGPT 桌面端，或安装 Codex CLI",
    )?.path);
    command.env_remove("SW_AI_KEY").env_remove("SW_HTTP_TOKENS");
    Ok(command)
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EffortOption {
    pub id: String,
    pub description: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelOption {
    pub id: String,
    pub default_effort: String,
    pub efforts: Vec<EffortOption>,
}

// Build identifiers are diagnostic metadata only. Some wrappers omit --version.
pub async fn version_label() -> Result<String> {
    let mut cmd = command()?;
    let label = timeout(Duration::from_secs(3), cmd.arg("--version").kill_on_drop(true).output())
        .await.ok().and_then(Result::ok)
        .filter(|out| out.status.success())
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .and_then(|text| text.lines().next().map(|s| s.trim().chars().take(90).collect::<String>()))
        .filter(|s| !s.is_empty());
    Ok(label.unwrap_or_else(|| "Codex app-server".into()))
}

pub async fn model_options() -> Result<Vec<ModelOption>> {
    model_options_with(command()?).await
}
pub fn select(
    options: &[ModelOption],
    preferred_model: &str,
    preferred_effort: &str,
) -> Result<(String, String)> {
    let model = options
        .iter()
        .find(|model| model.id == preferred_model)
        .or_else(|| options.first())
        .context("当前 Codex 路由没有可用模型")?;
    let effort = if model.efforts.is_empty() {
        String::new()
    } else if model
        .efforts
        .iter()
        .any(|effort| effort.id == preferred_effort)
    {
        preferred_effort.to_owned()
    } else {
        model.default_effort.clone()
    };
    Ok((model.id.clone(), effort))
}

pub fn validate(
    options: &[ModelOption],
    model: &str,
    effort: &str,
) -> Result<(String, String)> {
    let option = options
        .iter()
        .find(|option| option.id == model)
        .context("请选择当前工具提供的模型")?;
    let effort = if option.efforts.is_empty() {
        String::new()
    } else {
        ensure!(
            option.efforts.iter().any(|item| item.id == effort),
            "请选择当前模型支持的思考程度"
        );
        effort.to_owned()
    };
    Ok((option.id.clone(), effort))
}

pub fn resolve_node(
    options: &[ModelOption],
    node_model: &str,
    node_effort: &str,
    default_model: &str,
    default_effort: &str,
) -> Result<(String, String)> {
    let node_model = node_model.trim();
    let node_effort = node_effort.trim();
    let default_model = default_model.trim();
    let default_effort = default_effort.trim();
    let model = if node_model.is_empty() {
        options
            .iter()
            .find(|option| option.id == default_model)
            .or_else(|| options.first())
            .context("当前工具没有可用模型")?
    } else {
        options
            .iter()
            .find(|option| option.id == node_model)
            .context("节点选择的模型不在当前工具模型目录中")?
    };
    let effort = if model.efforts.is_empty() {
        String::new()
    } else if !node_effort.is_empty() {
        ensure!(
            model.efforts.iter().any(|item| item.id == node_effort),
            "所选思考程度不被当前模型支持"
        );
        node_effort.to_owned()
    } else if node_model.is_empty()
        && model.efforts.iter().any(|item| item.id == default_effort)
    {
        default_effort.to_owned()
    } else {
        model.default_effort.clone()
    };
    Ok((model.id.clone(), effort))
}

pub async fn resolve_config(
    preferred_model: &str,
    preferred_effort: &str,
) -> Result<(String, String)> {
    select(&model_options().await?, preferred_model, preferred_effort)
}
fn toml_string(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.starts_with('"') {
        serde_json::from_str::<String>(raw).ok()
    } else if let Some(body) = raw.strip_prefix('\'') {
        body.rfind('\'').map(|end| body[..end].to_owned())
    } else {
        Some(raw.split('#').next()?.trim().to_owned())
    }
}

// Reuse only the local model route configured by Codex/cc-switch. User
// plugins, MCP servers, hooks, notifications and skill directories are never
// copied into a disposable verification configuration.
fn route_config_inner(
    codex_home: &Path,
    model: Option<&str>,
) -> (String, Vec<(String, String)>) {
    let text = fs::read_to_string(codex_home.join("config.toml")).unwrap_or_default();
    let mut route = match model {
        Some(model) => format!("model = {}\n", json!(model)),
        None => String::new(),
    };
    let mut top = BTreeMap::new();
    let mut section = String::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            section = line.to_owned();
        } else if section.is_empty()
            && let Some((key, value)) = line.split_once('=')
        {
            top.insert(key.trim().to_owned(), value.trim().to_owned());
        }
    }
    if model.is_none()
        && let Some(value) = top.get("model")
    {
        route.push_str(&format!("model = {value}\n"));
    }
    for key in ["openai_base_url", "model_catalog_json"] {
        if let Some(value) = top.get(key) {
            route.push_str(&format!("{key} = {value}\n"));
        }
    }
    let provider = top
        .get("model_provider")
        .and_then(|value| toml_string(value));
    let mut env_vars = vec![];
    if let Some(provider) = provider {
        route.push_str(&format!("model_provider = {}\n", json!(provider)));
        let mut inside = false;
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with('[') {
                inside = trimmed
                    .strip_prefix("[model_providers.")
                    .and_then(|value| value.strip_suffix(']'))
                    .is_some_and(|id| id.trim_matches(['"', '\'']) == provider);
                if inside {
                    route.push_str(line);
                    route.push('\n');
                }
                continue;
            }
            if !inside {
                continue;
            }
            route.push_str(line);
            route.push('\n');
            if let Some((key, value)) = trimmed.split_once('=')
                && key.trim() == "env_key"
                && let Some(name) = toml_string(value)
                && let Some(secret) = env::var_os(&name)
                && let Some(secret) = secret.to_str()
            {
                env_vars.push((name, secret.to_owned()));
            }
        }
    }
    (route, env_vars)
}
pub fn route_config(codex_home: &Path, model: &str) -> (String, Vec<(String, String)>) {
    route_config_inner(codex_home, Some(model))
}

fn codex_home() -> PathBuf {
    env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".codex")
        })
}
fn prepare_codex_home_from(
    source: &Path,
    path: &Path,
    model: Option<&str>,
    effort: Option<&str>,
) -> Result<Vec<(String, String)>> {
    let target = path.join("codex-home");
    fs::create_dir(&target)?;
    let (route, route_env) = route_config_inner(source, model);
    let (mut profile, sections) = match route.find("\n[") {
        Some(index) => (route[..=index].to_owned(), route[index + 1..].to_owned()),
        None => (route, String::new()),
    };
    if let Some(effort) = effort.filter(|effort| !effort.trim().is_empty()) {
        profile.push_str(&format!(
            "model_reasoning_effort = {}\n",
            json!(effort.trim())
        ));
    }
    profile.push_str("check_for_update_on_startup = false\n");
    profile.push_str(&sections);
    let config = target.join("config.toml");
    fs::write(&config, profile)?;
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&config, fs::Permissions::from_mode(0o600))?;
    let auth = source.join("auth.json");
    if auth.is_file() {
        std::os::unix::fs::symlink(auth, target.join("auth.json"))?;
    }
    Ok(route_env)
}

pub async fn verify(model: &str, effort: &str) -> Result<()> {
    let options = model_options().await?;
    let (model, effort) = validate(&options, model, effort)?;
    verify_selected(&model, &effort, || {}).await.map(|_| ())
}

pub async fn verify_selected(
    model: &str,
    effort: &str,
    on_spawn: impl FnOnce(),
) -> Result<String> {
    let dir = tempfile::tempdir()?;
    verify_selected_with(command()?, dir.path(), model, effort, on_spawn).await
}

async fn verify_selected_with(
    cmd: Command,
    path: &Path,
    model: &str,
    effort: &str,
    on_spawn: impl FnOnce(),
) -> Result<String> {
    ensure!(!model.is_empty(), "请先在应用中验证并保存模型");
    let mut process = AppServer::spawn(cmd, path, Some(model), Some(effort))?;
    on_spawn();
    let result = match timeout(
        Duration::from_secs(90),
        verify_turn(&mut process, path, model, effort),
    )
    .await
    {
        Ok(result) => result,
        Err(_) => Err(anyhow::anyhow!(
            "app-server 验证超时，请检查网络或模型状态"
        )),
    };
    process.stop().await;
    result
}

fn accepted_response(text: &str) -> bool {
    let clean = |line: &str| {
        line.trim()
            .trim_matches(|c: char| matches!(c, '*' | '`' | '"' | '\'' | '。' | '.'))
            .trim()
            .eq_ignore_ascii_case("OK")
    };
    clean(text) || text.lines().rev().any(clean)
}

struct ProcessGroup(Option<i32>);
impl ProcessGroup {
    fn new(pid: u32) -> Self {
        let pid = i32::try_from(pid).ok().filter(|pid| *pid > 0);
        Self(pid)
    }
    fn kill(&mut self) {
        if let Some(pid) = self.0.take() {
            // app-server runs in its own process group, so cancellation also
            // stops helper processes that could otherwise keep pipes open.
            unsafe {
                libc::kill(-pid, libc::SIGKILL);
            }
        }
    }
}
impl Drop for ProcessGroup {
    fn drop(&mut self) {
        self.kill();
    }
}

struct AppServer {
    child: Child,
    group: ProcessGroup,
}
impl AppServer {
    fn spawn(
        mut cmd: Command,
        path: &Path,
        model: Option<&str>,
        effort: Option<&str>,
    ) -> Result<Self> {
        let route_env = prepare_codex_home_from(&codex_home(), path, model, effort)?;
        let config = path.join("codex-home");
        let home = path.join("home");
        let tmp = path.join("tmp");
        fs::create_dir(&home)?;
        fs::create_dir(&tmp)?;
        cmd.args(["app-server", "--stdio"])
            .current_dir(path)
            .env("HOME", home)
            .env("TMPDIR", tmp)
            .env("CODEX_HOME", config)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .process_group(0);
        for (key, value) in route_env {
            cmd.env(key, value);
        }
        let child = cmd.spawn().context("无法启动 Codex app-server")?;
        let group = ProcessGroup::new(
            child
                .id()
                .context("无法读取 Codex app-server 进程编号")?,
        );
        Ok(Self { child, group })
    }
    async fn stop(&mut self) {
        self.group.kill();
        let _ = self.child.kill().await;
        let _ = self.child.wait().await;
    }
}

async fn send_json(input: &mut ChildStdin, value: Value) -> Result<()> {
    let mut line = serde_json::to_string(&value)?;
    line.push('\n');
    input.write_all(line.as_bytes()).await?;
    input.flush().await?;
    Ok(())
}

type AppLines = tokio::io::Lines<BufReader<tokio::process::ChildStdout>>;
async fn app_server_io(
    process: &mut AppServer,
) -> Result<(ChildStdin, AppLines, tokio::task::JoinHandle<String>)> {
    let stderr = process
        .child
        .stderr
        .take()
        .context("无法读取 Codex app-server 日志")?;
    let logs = tokio::spawn(async move {
        let mut tail = String::new();
        let mut lines = BufReader::new(stderr).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            if tail.len() > 8192 {
                tail.clear();
            }
            tail.push_str(&line);
            tail.push('\n');
        }
        tail
    });
    let input = process
        .child
        .stdin
        .take()
        .context("无法打开 Codex app-server 输入")?;
    let stdout = process
        .child
        .stdout
        .take()
        .context("无法读取 Codex app-server 输出")?;
    Ok((input, BufReader::new(stdout).lines(), logs))
}

pub async fn protocol_error(detail: &str) -> anyhow::Error {
    let version = version_label().await.unwrap_or_default();
    let version = match version.as_str() {
        "" | "Codex app-server" => "版本未知",
        label => label,
    };
    let error = anyhow::anyhow!("Codex app-server 协议可能与当前版本不兼容（{version}）：{detail}");
    eprintln!("{error}");
    error
}

// Accept new fields and notifications. Only check the parts of replies we consume.
pub async fn decode_message(line: &str) -> Result<Value> {
    let message: Value = match serde_json::from_str(line) {
        Ok(value) => value,
        Err(_) => return Err(protocol_error("返回了无效 JSON").await),
    };
    if !message.is_object() {
        return Err(protocol_error("预期收到 JSON-RPC 对象").await);
    }
    if let Some(code @ (-32600 | -32601 | -32602)) = message["error"]["code"].as_i64() {
        let reason = match code {
            -32600 => "请求格式无效",
            -32601 => "方法不存在",
            _ => "请求参数无效",
        };
        return Err(protocol_error(&format!("JSON-RPC {code}，{reason}")).await);
    }
    Ok(message)
}

pub async fn check_reply(method: &str, result: &Value) -> Result<()> {
    let has_id = |key: &str| result[key]["id"].as_str().is_some_and(|id| !id.is_empty());
    let valid = match method {
        "initialize" => result.is_object(),
        "model/list" => result["data"].is_array(),
        "thread/start" => has_id("thread") && result["model"].is_string(),
        "turn/start" => has_id("turn"),
        _ => true,
    };
    if !valid {
        return Err(protocol_error(&format!("{method} 响应缺少有效的必需字段")).await);
    }
    Ok(())
}

fn app_failure(message: &Value) -> Option<String> {
    let raw = if message.get("error").is_some() {
        &message["error"]
    } else if message["method"] == "error" {
        &message["params"]
    } else {
        return None;
    };
    let detail = raw["message"].as_str().unwrap_or("").trim();
    Some(if detail.is_empty() {
        diagnostic(&raw.to_string()).to_owned()
    } else {
        let summary: String = detail.chars().take(240).collect();
        let known = diagnostic(&summary);
        if known.starts_with("Codex 调用失败") {
            format!("Codex app-server 错误：{summary}")
        } else {
            known.to_owned()
        }
    })
}

async fn app_message(
    lines: &mut AppLines,
    logs: &mut Option<tokio::task::JoinHandle<String>>,
) -> Result<Value> {
    match lines.next_line().await? {
        Some(line) => decode_message(&line).await,
        None => {
            let log = match logs.take() {
                Some(task) => task.await.unwrap_or_default(),
                None => String::new(),
            };
            bail!("Codex app-server 已断开：{}", diagnostic(&log))
        }
    }
}

async fn app_initialize(
    input: &mut ChildStdin,
    lines: &mut AppLines,
    logs: &mut Option<tokio::task::JoinHandle<String>>,
) -> Result<()> {
    send_json(
        input,
        json!({
            "id": 1,
            "method": "initialize",
            "params": {
                "clientInfo": {"name": "superworkflow", "version": "0.1.0"},
                "capabilities": {"experimentalApi": true}
            }
        }),
    )
    .await?;
    loop {
        let message = app_message(lines, logs).await?;
        if let Some(error) = app_failure(&message) {
            bail!(error);
        }
        if message.get("method").is_none() && message["id"] == 1 {
            check_reply("initialize", &message["result"]).await?;
            break;
        }
    }
    send_json(input, json!({"method": "initialized"})).await
}

async fn app_request(
    input: &mut ChildStdin,
    lines: &mut AppLines,
    logs: &mut Option<tokio::task::JoinHandle<String>>,
    id: u64,
    method: &str,
    params: Value,
) -> Result<Value> {
    send_json(
        input,
        json!({"id": id, "method": method, "params": params}),
    )
    .await?;
    loop {
        let message = app_message(lines, logs).await?;
        if let Some(error) = app_failure(&message) {
            bail!(error);
        }
        if message.get("method").is_none() && message["id"] == id {
            check_reply(method, &message["result"]).await?;
            return Ok(message["result"].clone());
        }
    }
}

fn is_model_id(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with('-')
        && id.len() <= 256
        && !id.chars().any(|c| c.is_whitespace() || c.is_control())
}
fn model_page(data: &Value) -> Result<Vec<ModelOption>> {
    let mut models = Vec::new();
    for model in data["data"]
        .as_array()
        .context("模型目录格式异常")?
        .iter()
        .filter(|model| model["hidden"] != true)
    {
        let id = model["id"]
            .as_str()
            .or_else(|| model["model"].as_str())
            .unwrap_or_default()
            .to_owned();
        if !is_model_id(&id) || models.iter().any(|known: &ModelOption| known.id == id) {
            continue;
        }
        let mut efforts = Vec::new();
        for level in model["supportedReasoningEfforts"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let effort = level["reasoningEffort"]
                .as_str()
                .unwrap_or_default()
                .to_owned();
            if effort.is_empty()
                || effort.len() > 32
                || !effort
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
                || efforts.iter().any(|known: &EffortOption| known.id == effort)
            {
                continue;
            }
            efforts.push(EffortOption {
                id: effort,
                description: level["description"]
                    .as_str()
                    .unwrap_or_default()
                    .trim()
                    .to_owned(),
            });
        }
        let mut default_effort = model["defaultReasoningEffort"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        if !efforts.iter().any(|effort| effort.id == default_effort) {
            default_effort = efforts.first().map(|effort| effort.id.clone()).unwrap_or_default();
        }
        models.push(ModelOption {
            id,
            default_effort,
            efforts,
        });
    }
    Ok(models)
}

async fn model_options_with(cmd: Command) -> Result<Vec<ModelOption>> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().canonicalize()?;
    let mut process = AppServer::spawn(cmd, &root, None, None)?;
    let result = match timeout(Duration::from_secs(30), async {
        let (mut input, mut lines, logs) = app_server_io(&mut process).await?;
        let mut logs = Some(logs);
        app_initialize(&mut input, &mut lines, &mut logs).await?;
        let mut cursor: Option<String> = None;
        let mut models = Vec::new();
        for page in 0..20 {
            let mut params = json!({"limit": 100, "includeHidden": false});
            if let Some(cursor) = &cursor {
                params["cursor"] = json!(cursor);
            }
            let result = app_request(
                &mut input,
                &mut lines,
                &mut logs,
                2 + page,
                "model/list",
                params,
            )
            .await?;
            models.extend(model_page(&result)?);
            match result["nextCursor"].as_str() {
                Some(next) if !next.is_empty() => cursor = Some(next.to_owned()),
                _ => {
                    cursor = None;
                    break;
                }
            }
        }
        ensure!(cursor.is_none(), "Codex 模型目录分页过多");
        ensure!(!models.is_empty(), "未发现可选模型，请检查 Codex 登录和模型配置");
        let mut unique = Vec::new();
        for model in models {
            if !unique.iter().any(|known: &ModelOption| known.id == model.id) {
                unique.push(model);
            }
        }
        Ok(unique)
    })
    .await
    {
        Ok(result) => result,
        Err(_) => Err(anyhow::anyhow!("读取 Codex 模型目录超时")),
    };
    process.stop().await;
    result
}

fn verification_item_is_allowed(kind: &str) -> bool {
    matches!(
        kind,
        "userMessage" | "agentMessage" | "reasoning" | "plan" | "contextCompaction"
    )
}

async fn start_read_only(
    process: &mut AppServer,
    path: &Path,
    model: &str,
) -> Result<(ChildStdin, AppLines, Option<tokio::task::JoinHandle<String>>, String)> {
    let (mut input, mut lines, logs) = app_server_io(process).await?;
    let mut logs = Some(logs);
    app_initialize(&mut input, &mut lines, &mut logs).await?;
    let thread = app_request(
        &mut input,
        &mut lines,
        &mut logs,
        2,
        "thread/start",
        json!({
            "model": model,
            "cwd": path,
            "ephemeral": true,
            "approvalPolicy": "never",
            "sandbox": "read-only",
            "serviceName": "superworkflow_verify",
            "developerInstructions": "Return only OK. Do not use any tools."
        }),
    )
    .await?;
    let thread_id = field(&thread["thread"], "id")?.to_owned();
    ensure!(thread["model"] == model, "Codex app-server 未使用指定模型");
    Ok((input, lines, logs, thread_id))
}

// Exercise the same protocol as verification, stopping before a billable turn.
pub async fn probe(model: &str, effort: &str) -> Result<()> {
    let models = model_options().await?;
    let (model, effort) = if model.trim().is_empty() {
        select(&models, "", "")?
    } else {
        validate(&models, model, effort)?
    };
    probe_thread(command()?, &model, &effort).await
}

async fn probe_thread(cmd: Command, model: &str, effort: &str) -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().canonicalize()?;
    let mut process = AppServer::spawn(cmd, &root, Some(model), Some(effort))?;
    let result = timeout(Duration::from_secs(20), start_read_only(&mut process, &root, model)).await;
    process.stop().await;
    drop(result.context("Codex 只读会话握手超时")??);
    Ok(())
}

async fn verify_turn(
    process: &mut AppServer,
    path: &Path,
    model: &str,
    effort: &str,
) -> Result<String> {
    let (mut input, mut lines, mut logs, thread_id) = start_read_only(process, path, model).await?;
    let mut params = json!({
        "threadId": thread_id,
        "model": model,
        "input": [{
            "type": "text",
            "text": "Return only OK. Do not use any tools.",
            "text_elements": []
        }]
    });
    if !effort.trim().is_empty() {
        params["effort"] = json!(effort.trim());
    }
    let turn = app_request(
        &mut input,
        &mut lines,
        &mut logs,
        3,
        "turn/start",
        params,
    )
    .await?;
    let turn_id = field(&turn["turn"], "id")?.to_owned();
    let mut response = String::new();
    loop {
        let message = app_message(&mut lines, &mut logs).await?;
        if let Some(error) = app_failure(&message) {
            bail!(error);
        }
        let method = message["method"].as_str();
        let params = &message["params"];
        match method {
            Some(event @ ("item/started" | "item/completed"))
                if params["threadId"] == thread_id && params["turnId"] == turn_id =>
            {
                let completed = event == "item/completed";
                let item = &params["item"];
                let kind = item["type"].as_str().unwrap_or_default();
                ensure!(
                    verification_item_is_allowed(kind),
                    "模型验证不应调用工具或访问其他资源（{kind}）"
                );
                if completed
                    && kind == "agentMessage"
                    && item["phase"] != "commentary"
                {
                    response = field(item, "text")?.to_owned();
                }
            }
            Some("turn/completed")
                if params["threadId"] == thread_id && params["turn"]["id"] == turn_id =>
            {
                let turn = &params["turn"];
                ensure!(
                    turn["status"] == "completed",
                    "{}",
                    diagnostic(&turn["error"].to_string())
                );
                ensure!(
                    accepted_response(&response),
                    "模型未按预期响应，请重新验证"
                );
                return Ok("OK".into());
            }
            Some(method) if message.get("id").is_some() => {
                send_json(
                    &mut input,
                    json!({
                        "id": message["id"],
                        "error": {
                            "code": -32601,
                            "message": format!("verification does not allow {method}")
                        }
                    }),
                )
                .await?;
                bail!("模型验证期间收到未允许的反向请求 {method}");
            }
            _ => {}
        }
    }
}

pub fn diagnostic(message: &str) -> &'static str {
    let t = message.to_lowercase();
    if [
        "unauthorized",
        "401",
        "not logged in",
        "sign in",
        "refresh_token",
        "authentication",
    ]
    .iter()
    .any(|x| t.contains(x))
    {
        "Codex 登录已失效，请重新登录 ChatGPT 桌面端或 Codex CLI"
    } else if ["usage limit", "usage_limit", "429", "rate limit"]
        .iter()
        .any(|x| t.contains(x))
    {
        "Codex 额度或频率受限，请等待恢复"
    } else if t.contains("not supported") || t.contains("model_not_found") {
        "当前 Codex 账号或接入点不支持所选模型"
    } else if t.contains("operation not permitted") || t.contains("permission denied") {
        "Codex 无权限启动 app-server，请检查服务账号和模型路由配置"
    } else if t.contains("routing discovery")
        || t.contains("connect")
        || t.contains("network")
        || t.contains("stream disconnected")
    {
        "Codex 无法连接模型服务，请检查网络或代理"
    } else {
        "Codex 调用失败，请检查登录状态、模型和网络"
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn test_models() -> Vec<ModelOption> {
        model_page(&json!({"data":[
            {"id":"a","model":"a","hidden":false,"defaultReasoningEffort":"high",
             "supportedReasoningEfforts":[
                {"reasoningEffort":"low","description":"lighter"},
                {"reasoningEffort":"high","description":"deeper"}
             ]},
            {"id":"b","model":"b","hidden":false,"defaultReasoningEffort":"medium",
             "supportedReasoningEfforts":[
                {"reasoningEffort":"medium","description":"balanced"},
                {"reasoningEffort":"max","description":"deepest"}
             ]},
            {"id":"hidden","model":"hidden","hidden":true,
             "supportedReasoningEfforts":[]}
        ]}))
        .unwrap()
    }
    #[test]
    fn models_and_errors() {
        let models = test_models();
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].id, "a");
        assert_eq!(models[0].default_effort, "high");
        assert_eq!(
            models[0]
                .efforts
                .iter()
                .map(|effort| effort.id.as_str())
                .collect::<Vec<_>>(),
            vec!["low", "high"]
        );
        assert_eq!(select(&models, "missing", "low").unwrap(), ("a".into(), "low".into()));
        assert_eq!(select(&models, "a", "unknown").unwrap(), ("a".into(), "high".into()));
        assert!(model_page(&json!({})).is_err());
    }

    #[test]
    fn accepts_only_bounded_model_reply() {
        assert!(accepted_response("OK"));
        assert!(accepted_response("`ok`"));
        assert!(accepted_response("Codex\nOK\ntokens used\n42"));
        assert!(!accepted_response("Return only OK. Do not use any tools."));
        assert!(!accepted_response("OK, I changed files"));
    }

    #[tokio::test]
    #[ignore = "Requires a locally installed Codex app-server; reads the model catalog without invoking a model"]
    async fn live_app_server_model_catalog() {
        let models = model_options().await.unwrap();
        assert!(!models.is_empty());
    }

    #[tokio::test]
    #[ignore = "Requires a locally installed Codex app-server; performs the handshake and creates an ephemeral read-only thread without a model turn"]
    async fn live_app_server_thread_handshake() {
        probe("", "").await.unwrap();
    }

    #[tokio::test]
    #[ignore = "Uses the locally bound model without sending a turn"]
    async fn live_bound_codex_probe() {
        let data: Data = serde_json::from_slice(&fs::read(DB).unwrap()).unwrap();
        let binding = &data.apps["codex"];
        let info = providers::probe("codex", binding, "").await.unwrap();
        println!("{} · {} · 只读握手通过", info, binding.model);
    }

    #[test]
    fn verification_home_keeps_only_model_route_config() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source");
        let run = dir.path().join("run");
        fs::create_dir_all(&source).unwrap();
        fs::create_dir(&run).unwrap();
        fs::write(source.join("auth.json"), "{}").unwrap();
        fs::write(
            source.join("config.toml"),
            r#"model = "old"
model_provider = "custom"
openai_base_url = "http://127.0.0.1:15721/v1"
model_catalog_json = "/tmp/catalog.json"
[model_providers.custom]
name = "custom"
base_url = "http://127.0.0.1:15721/v1"
wire_api = "responses"
experimental_bearer_token = "route-token"
[mcp_servers.node_repl]
command = "/should/not/copy"
[plugins."documents@openai-primary-runtime"]
enabled = true
"#,
        )
        .unwrap();
        prepare_codex_home_from(&source, &run, Some("deepseek-flash"), Some("high")).unwrap();
        let target = run.join("codex-home");
        let config = fs::read_to_string(target.join("config.toml")).unwrap();
        assert!(config.contains("model = \"deepseek-flash\""));
        assert!(config.contains("model_provider = \"custom\""));
        assert!(config.contains("model_reasoning_effort = \"high\""));
        assert!(config.contains("[model_providers.custom]"));
        assert!(config.contains("experimental_bearer_token = \"route-token\""));
        assert!(!config.contains("mcp_servers"));
        assert!(!config.contains("plugins"));
        assert_eq!(
            fs::read_link(target.join("auth.json")).unwrap(),
            source.join("auth.json")
        );
    }

    #[test]
    fn node_model_and_effort_override_app_defaults() {
        let models = test_models();
        assert_eq!(
            resolve_node(&models, "b", "max", "a", "high").unwrap(),
            ("b".into(), "max".into())
        );
        assert_eq!(
            resolve_node(&models, "", "", "a", "low").unwrap(),
            ("a".into(), "low".into())
        );
        assert_eq!(
            resolve_node(&models, "b", "", "a", "high").unwrap(),
            ("b".into(), "medium".into())
        );
        assert_eq!(
            resolve_node(&models, "", "low", "a", "high").unwrap(),
            ("a".into(), "low".into())
        );
        assert!(resolve_node(&models, "missing", "low", "a", "high").is_err());
        assert!(resolve_node(&models, "b", "low", "a", "high").is_err());
    }

    #[tokio::test]
    async fn protocol_diagnostics_preserve_ordinary_errors() {
        let message = decode_message(r#"{"id":1,"error":{"code":401,"message":"unauthorized"}}"#)
            .await.unwrap();
        assert!(app_failure(&message).unwrap().contains("登录"));
        decode_message(r#"{"method":"future/event","params":{}}"#).await.unwrap();
        check_reply("initialize", &json!({"future":true})).await.unwrap();
        let err = decode_message(r#"{"id":2,"error":{"code":-32601}}"#)
            .await.unwrap_err().to_string();
        assert!(err.contains("版本不兼容") && err.contains("-32601"));
        let err = check_reply("thread/start", &json!({"thread":{},"model":"a"}))
            .await.unwrap_err().to_string();
        assert!(err.contains("版本不兼容") && err.contains("thread/start"));
    }

    #[tokio::test]
    async fn app_server_verification_uses_json_rpc() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().canonicalize().unwrap();
        let cli = path.join("cli");
        let model = "model-a";
        fs::write(
            &cli,
            r#"#!/bin/sh
printf '%s\n' "$PWD" "$@" > args
cp "$CODEX_HOME/config.toml" route-config
while IFS= read -r line; do
  printf '%s\n' "$line" >> requests
  case "$line" in
    *'"method":"initialize"'*)
      printf '%s\n' '{"id":1,"result":{"userAgent":"test"}}'
      ;;
    *'"method":"initialized"'*) ;;
    *'"method":"thread/start"'*)
      printf '%s\n' '{"id":2,"result":{"thread":{"id":"thr_test"},"model":"model-a"}}'
      ;;
    *'"method":"turn/start"'*)
      printf '%s\n' '{"id":3,"result":{"turn":{"id":"turn_test"}}}'
      printf '%s\n' '{"method":"item/completed","params":{"threadId":"thr_test","turnId":"turn_test","item":{"type":"agentMessage","text":"OK"}}}'
      printf '%s\n' '{"method":"turn/completed","params":{"threadId":"thr_test","turn":{"id":"turn_test","status":"completed"}}}'
      ;;
  esac
done
"#,
        )
        .unwrap();
        fs::set_permissions(&cli, fs::Permissions::from_mode(0o700)).unwrap();
        // The fixture only understands stdio RPC and has no version command.
        probe_thread(Command::new(&cli), model, "max").await.unwrap();
        assert!(probe_thread(Command::new(&cli), "wrong-model", "max").await.is_err());
        let mut spawned = false;
        let result =
            verify_selected_with(Command::new(&cli), &path, model, "max", || spawned = true)
                .await
                .unwrap();
        assert!(spawned);
        assert_eq!(result, "OK");
        let args = fs::read_to_string(path.join("args")).unwrap();
        assert!(args.starts_with(path.to_str().unwrap()));
        assert!(args.contains("app-server\n--stdio"));
        assert!(!args.contains("exec"));
        let requests = fs::read_to_string(path.join("requests")).unwrap();
        assert!(requests.contains(r#""method":"initialize""#));
        assert!(requests.contains(r#""method":"initialized""#));
        assert!(requests.contains(r#""method":"thread/start""#));
        assert!(requests.contains(r#""model":"model-a""#));
        assert!(requests.contains(r#""sandbox":"read-only""#));
        assert!(requests.contains(r#""ephemeral":true"#));
        assert!(requests.contains(r#""approvalPolicy":"never""#));
        assert!(requests.contains(r#""method":"turn/start""#));
        assert!(requests.contains(r#""effort":"max""#));
        let route = fs::read_to_string(path.join("route-config")).unwrap();
        assert!(route.contains(&format!("model = \"{model}\"")));
        assert!(route.contains("model_reasoning_effort = \"max\""));
        assert!(route.contains("check_for_update_on_startup = false"));
    }
}
