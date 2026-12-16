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

fn catalog(text: &str) -> Result<Vec<String>> {
    let data: Value = serde_json::from_str(text).context("无法解析 Codex 模型目录")?;
    let mut ids: Vec<String> = data["models"]
        .as_array()
        .context("模型目录格式异常")?
        .iter()
        .filter(|m| m["visibility"] == "list")
        .filter_map(|m| m["slug"].as_str().map(str::to_owned))
        .collect();
    ids.retain(|id| {
        !id.is_empty()
            && !id.starts_with('-')
            && id.len() <= 256
            && !id.chars().any(|c| c.is_whitespace() || c.is_control())
    });
    ids.dedup();
    ensure!(!ids.is_empty(), "未发现可选模型，请检查工具登录和模型配置");
    Ok(ids)
}
pub async fn models() -> Result<Vec<String>> {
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

/// Follow the model currently exposed by the local Codex/cc-switch route.
/// Keep the saved choice when it is still available; otherwise use the first
/// routed model and report that fallback to the queue.
pub async fn resolve_model(preferred: &str) -> Result<String> {
    let available = models().await?;
    if !preferred.is_empty() && available.iter().any(|item| item == preferred) {
        return Ok(preferred.to_owned());
    }
    available
        .into_iter()
        .next()
        .context("当前 Codex 路由没有可用模型")
}

pub async fn verify(model: &str) -> Result<()> {
    ensure!(
        models().await?.iter().any(|m| m == model),
        "请选择当前工具提供的模型"
    );
    let dir = tempfile::tempdir()?;
    let result = execute(
        command()?,
        model,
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
async fn execute(mut cmd: Command, model: &str, path: &Path, input: &str) -> Result<String> {
    ensure!(!model.is_empty(), "请先在应用中验证并保存模型");
    cmd.args([
        "exec",
        "--ignore-user-config",
        "--ephemeral",
        "--sandbox",
        "read-only",
        "--skip-git-repo-check",
        "-c",
        "model_reasoning_effort=\"medium\"",
    ]);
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
        assert_eq!(catalog(r#"{"models":[{"slug":"yes","visibility":"list"},{"slug":"no","visibility":"hide"}]}"#).unwrap(),["yes"]);
        assert!(catalog("{}").is_err());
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
        let result = execute(Command::new(&cli), model, &path, "test $(echo 42)")
            .await
            .unwrap();
        assert_eq!(result.trim(), "ok");
        let args = fs::read_to_string(path.join("args")).unwrap();
        assert!(args.starts_with(path.to_str().unwrap()));
        assert!(args.contains(&format!("--model\n{model}\n")));
        assert!(args.contains("read-only"));
        assert!(args.contains("model_reasoning_effort=\"medium\""));
        assert_eq!(
            fs::read_to_string(path.join("input")).unwrap(),
            "test $(echo 42)"
        );
    }
}
