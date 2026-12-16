use super::*;
use std::process::Stdio;
use tokio::{io::AsyncWriteExt, process::Command, time::timeout};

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
    let mut cmd = Command::new("codex");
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

pub async fn verify(model: &str) -> Result<()> {
    ensure!(
        models().await?.iter().any(|m| m == model),
        "请选择当前工具提供的模型"
    );
    let dir = tempfile::tempdir()?;
    let result = execute(
        Command::new("codex"),
        model,
        dir.path(),
        "Return only OK. Do not use any tools.",
        true,
    )
    .await?;
    ensure!(
        result.trim().eq_ignore_ascii_case("OK"),
        "模型未按预期响应，请重新验证"
    );
    Ok(())
}
pub async fn repair(model: &str, path: &str, input: &str) -> Result<String> {
    execute(Command::new("codex"), model, Path::new(path), input, false).await
}
async fn execute(
    mut cmd: Command,
    model: &str,
    path: &Path,
    input: &str,
    testing: bool,
) -> Result<String> {
    ensure!(!model.is_empty(), "请先在应用中验证并保存模型");
    cmd.args([
        "exec",
        "--ephemeral",
        "--sandbox",
        if testing {
            "read-only"
        } else {
            "workspace-write"
        },
    ]);
    if testing {
        cmd.arg("--skip-git-repo-check");
    }
    cmd.args(["--model", model, "--cd"]).arg(path).arg("-");
    let mut child = cmd
        .current_dir(path)
        .stdin(Stdio::piped())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .with_context(|| format!("无法启动 Codex"))?;
    let mut stdin = child.stdin.take().context("无法打开工具输入")?;
    let output = timeout(
        Duration::from_secs(if testing { 60 } else { 1200 }),
        async move {
            stdin.write_all(input.as_bytes()).await?;
            drop(stdin);
            Ok::<_, anyhow::Error>(child.wait_with_output().await?)
        },
    )
    .await
    .context("模型调用超时，请检查网络或模型状态")??;
    ensure!(
        output.status.success(),
        "Codex 执行失败，请检查登录、模型权限和工作目录"
    );
    let text = String::from_utf8_lossy(&output.stdout);
    let result = text;
    ensure!(!result.trim().is_empty(), "Codex 没有返回模型输出");
    Ok(result.chars().take(8000).collect())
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
        let result = execute(Command::new(&cli), model, &path, "test $(echo 42)", false)
            .await
            .unwrap();
        assert_eq!(result.trim(), "ok");
        let args = fs::read_to_string(path.join("args")).unwrap();
        assert!(args.starts_with(path.to_str().unwrap()));
        assert!(args.contains(&format!("--model\n{model}\n")));
        assert!(args.contains("workspace-write"));
        assert_eq!(
            fs::read_to_string(path.join("input")).unwrap(),
            "test $(echo 42)"
        );
    }
}
