use super::*;
use std::process::Stdio;
use tokio::{io::AsyncWriteExt, process::Command, time::timeout};

pub const DEFAULT_MODEL: &str = "deepseek-flash";
const BUNDLED: &str =
    "/Applications/ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex";

pub fn binary() -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let path = env::var_os("PATH").unwrap_or_default();
    let mut paths = env::split_paths(&path)
        .filter(|p| p.is_absolute())
        .map(|p| p.join("codex"))
        .collect::<Vec<_>>();
    paths.push(PathBuf::from(BUNDLED));
    paths.into_iter().find(|path| {
        path.metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    })
}
pub fn command() -> Result<Command> {
    Ok(Command::new(binary().context(
        "未找到 Codex CLI，请检查 PATH 或安装 ChatGPT 桌面应用",
    )?))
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

fn catalog(text: &str) -> Result<Vec<ModelOption>> {
    let data: Value = serde_json::from_str(text).context("无法解析 Codex 模型目录")?;
    let mut models = Vec::new();
    for model in data["models"]
        .as_array()
        .context("模型目录格式异常")?
        .iter()
        .filter(|model| model["visibility"] == "list")
    {
        let id = model["slug"].as_str().unwrap_or_default().to_owned();
        if id.is_empty()
            || id.starts_with('-')
            || id.len() > 256
            || id.chars().any(|c| c.is_whitespace() || c.is_control())
            || models.iter().any(|known: &ModelOption| known.id == id)
        {
            continue;
        }
        let mut efforts = Vec::new();
        for level in model["supported_reasoning_levels"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let effort = level["effort"].as_str().unwrap_or_default().to_owned();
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
        let mut default_effort = model["default_reasoning_level"]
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
    ensure!(!models.is_empty(), "未发现可选模型，请检查工具登录和模型配置");
    Ok(models)
}
pub async fn model_options() -> Result<Vec<ModelOption>> {
    let mut cmd = command()?;
    cmd.kill_on_drop(true).arg("debug");
    let out = timeout(
        Duration::from_secs(30),
        cmd.arg("models").stdin(Stdio::null()).output(),
    )
    .await
    .context("读取模型列表超时")??;
    ensure!(
        out.status.success(),
        "无法读取 Codex 模型列表，请检查工具版本及登录状态"
    );
    catalog(&String::from_utf8(out.stdout)?)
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

pub async fn verify(model: &str, effort: &str) -> Result<()> {
    let options = model_options().await?;
    let option = options
        .iter()
        .find(|option| option.id == model)
        .context("请选择当前工具提供的模型")?;
    ensure!(
        option.efforts.is_empty()
            || option.efforts.iter().any(|item| item.id == effort),
        "请选择当前模型支持的思考程度"
    );
    let dir = tempfile::tempdir()?;
    let result = execute(
        command()?,
        model,
        effort,
        dir.path(),
        "Return only OK. Do not use any tools.",
    )
    .await?;
    ensure!(
        result.trim().eq_ignore_ascii_case("OK"),
        "模型未按预期响应，请重新验证"
    );
    Ok(())
}
async fn execute(
    mut cmd: Command,
    model: &str,
    effort: &str,
    path: &Path,
    input: &str,
) -> Result<String> {
    ensure!(!model.is_empty(), "请先在应用中验证并保存模型");
    cmd.args([
        "exec",
        "--ignore-user-config",
        "--ephemeral",
        "--sandbox",
        "read-only",
        "--skip-git-repo-check",
    ]);
    if !effort.is_empty() {
        cmd.arg("-c")
            .arg(format!("model_reasoning_effort={}", json!(effort)));
    }
    cmd.args(["--model", model, "--cd"]).arg(path).arg("-");
    let mut child = cmd
        .current_dir(path)
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .context("无法启动 Codex")?;
    let mut stdin = child.stdin.take().context("无法打开工具输入")?;
    let output = timeout(Duration::from_secs(90), async move {
        stdin.write_all(input.as_bytes()).await?;
        drop(stdin);
        Ok::<_, anyhow::Error>(child.wait_with_output().await?)
    })
    .await
    .context("模型调用超时，请检查网络或模型状态")??;
    if !output.status.success() {
        bail!("{}", diagnostic(&String::from_utf8_lossy(&output.stderr)));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let result = text;
    ensure!(!result.trim().is_empty(), "Codex 没有返回模型输出");
    Ok(result.chars().take(8000).collect())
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
        "Codex 登录已失效，请用启动服务的账号执行 codex login"
    } else if ["usage limit", "usage_limit", "429", "rate limit"]
        .iter()
        .any(|x| t.contains(x))
    {
        "Codex 额度或频率受限，请等待恢复"
    } else if t.contains("not supported") || t.contains("model_not_found") {
        "当前账号或 CLI 不支持所选模型"
    } else if t.contains("operation not permitted") || t.contains("permission denied") {
        "Codex 无权限初始化，请检查服务账号的目录权限"
    } else if t.contains("routing discovery")
        || t.contains("connect")
        || t.contains("network")
        || t.contains("stream disconnected")
    {
        "Codex 无法连接模型服务，请检查网络或代理"
    } else {
        "Codex 调用失败，请检查 CLI 登录状态、模型和网络"
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn models_and_errors() {
        let models = catalog(
            r#"{"models":[
                {"slug":"yes","visibility":"list","default_reasoning_level":"high",
                 "supported_reasoning_levels":[
                   {"effort":"low","description":"lighter"},
                   {"effort":"high","description":"deeper"}
                 ]},
                {"slug":"no","visibility":"hide"}
            ]}"#,
        )
        .unwrap();
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].id, "yes");
        assert_eq!(models[0].default_effort, "high");
        assert_eq!(
            models[0]
                .efforts
                .iter()
                .map(|effort| effort.id.as_str())
                .collect::<Vec<_>>(),
            vec!["low", "high"]
        );
        assert_eq!(select(&models, "missing", "low").unwrap(), ("yes".into(), "low".into()));
        assert_eq!(select(&models, "yes", "unknown").unwrap(), ("yes".into(), "high".into()));
        assert!(catalog("{}").is_err());
    }

    #[test]
    fn node_model_and_effort_override_app_defaults() {
        let models = catalog(
            r#"{"models":[
                {"slug":"a","visibility":"list","default_reasoning_level":"high",
                 "supported_reasoning_levels":[
                   {"effort":"low","description":"lighter"},
                   {"effort":"high","description":"deeper"}
                 ]},
                {"slug":"b","visibility":"list","default_reasoning_level":"medium",
                 "supported_reasoning_levels":[
                   {"effort":"medium","description":"balanced"},
                   {"effort":"max","description":"deepest"}
                 ]}
            ]}"#,
        )
        .unwrap();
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
    async fn codex_receives_model_and_input() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().canonicalize().unwrap();
        let cli = path.join("cli");
        let model = "model-a";
        fs::write(
            &cli,
            r#"#!/bin/sh
printf '%s\n' "$PWD" "$@" > args
cat > input
echo ok
"#,
        )
        .unwrap();
        fs::set_permissions(&cli, fs::Permissions::from_mode(0o700)).unwrap();
        let result = execute(
            Command::new(&cli),
            model,
            "max",
            &path,
            "test $(echo 42)",
        )
            .await
            .unwrap();
        assert_eq!(result.trim(), "ok");
        let args = fs::read_to_string(path.join("args")).unwrap();
        assert!(args.starts_with(path.to_str().unwrap()));
        assert!(args.contains(&format!("--model\n{model}\n")));
        assert!(args.contains("read-only"));
        assert!(args.contains("model_reasoning_effort=\"max\""));
        assert_eq!(
            fs::read_to_string(path.join("input")).unwrap(),
            "test $(echo 42)"
        );
    }
}
