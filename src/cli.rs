use super::*;
use std::process::Stdio;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::Command,
    time::timeout,
};

fn command(kind: &str) -> Result<Command> {
    agent_kind(kind)?;
    let mut cmd = Command::new(kind);
    if kind == "opencode" {
        // Keep workflow sessions independent of the user's OpenCode database.
        cmd.env(
            "OPENCODE_DB",
            env::current_dir()?.join(".superworkflow/opencode.db"),
        );
    }
    cmd.kill_on_drop(true);
    Ok(cmd)
}

fn catalog(kind: &str, text: &str) -> Result<Vec<String>> {
    let mut ids: Vec<String> = match kind {
        "codex" => {
            let data: Value = serde_json::from_str(text).context("无法解析 Codex 模型目录")?;
            data["models"]
                .as_array()
                .context("模型目录格式异常")?
                .iter()
                .filter(|m| m["visibility"] == "list")
                .filter_map(|m| m["slug"].as_str().map(str::to_owned))
                .collect()
        }
        "opencode" => text
            .lines()
            .map(str::trim)
            .filter(|l| {
                l.split_once('/')
                    .is_some_and(|(a, b)| !a.is_empty() && !b.is_empty())
            })
            .map(str::to_owned)
            .collect(),
        _ => bail!("不支持的编程工具"),
    };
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
pub async fn models(kind: &str) -> Result<Vec<String>> {
    let mut cmd = command(kind)?;
    if kind == "codex" {
        cmd.arg("debug");
    }
    let out = timeout(
        Duration::from_secs(30),
        cmd.arg("models").stdin(Stdio::null()).output(),
    )
    .await
    .context("读取模型列表超时")??;
    ensure!(
        out.status.success(),
        "无法读取 {kind} 模型列表，请检查工具版本及登录状态"
    );
    catalog(kind, &String::from_utf8(out.stdout)?)
}

fn opencode_text(output: &str) -> Result<String> {
    let mut texts = Vec::new();
    for line in output.lines() {
        let Ok(event) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        match event["type"].as_str() {
            Some("error") => bail!("OpenCode 模型请求失败，请检查服务商登录、额度或网络"),
            Some("text") => {
                if let Some(text) = event["part"]["text"].as_str() {
                    texts.push(text.to_owned())
                }
            }
            _ => {}
        }
    }
    Ok(texts.join("\n"))
}
pub async fn verify(kind: &str, model: &str) -> Result<()> {
    ensure!(
        models(kind).await?.iter().any(|m| m == model),
        "请选择当前工具提供的模型"
    );
    let dir = tempfile::tempdir()?;
    let result = execute(
        command(kind)?,
        kind,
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
pub async fn repair(kind: &str, model: &str, path: &str, input: &str) -> Result<String> {
    execute(command(kind)?, kind, model, Path::new(path), input, false).await
}
async fn execute(
    mut cmd: Command,
    kind: &str,
    model: &str,
    path: &Path,
    input: &str,
    testing: bool,
) -> Result<String> {
    ensure!(!model.is_empty(), "请先在应用中验证并保存模型");
    if kind == "codex" {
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
    } else {
        cmd.args([
            "run",
            "--format",
            "json",
            "--model",
            model,
            "--print-logs",
            "--log-level",
            "ERROR",
        ]);
        cmd.env(
            "OPENCODE_CONFIG_CONTENT",
            if testing {
                r#"{"permission":"deny"}"#
            } else {
                r#"{"permission":{"external_directory":"deny"}}"#
            },
        );
    }
    let mut child = cmd
        .current_dir(path)
        .stdin(Stdio::piped())
        .stderr(if kind == "opencode" {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .with_context(|| format!("无法启动 {kind}"))?;
    let mut stdin = child.stdin.take().context("无法打开工具输入")?;
    // OpenCode retries quota failures internally. Stop immediately without
    // sending raw provider logs (which may contain credentials) to the UI.
    let stderr = child.stderr.take();
    let output = timeout(
        Duration::from_secs(if testing { 60 } else { 1200 }),
        async move {
            stdin.write_all(input.as_bytes()).await?;
            drop(stdin);
            let monitor=async move {
                if let Some(stderr)=stderr{
                    let mut lines=BufReader::new(stderr).lines();
                    while let Some(line)=lines.next_line().await?{
                        if line.contains("Free usage limit reached"){
                            bail!("OpenCode 免费额度已用尽，请等待额度恢复或在本机配置其他服务商后刷新模型");
                        }
                    }
                }
                Ok::<_,anyhow::Error>(())
            };
            let (out,())=tokio::try_join!(async {Ok::<_,anyhow::Error>(child.wait_with_output().await?)},monitor)?;
            Ok::<_,anyhow::Error>(out)
        },
    )
    .await
    .context("模型调用超时，请检查网络或模型状态")??;
    ensure!(
        output.status.success(),
        "{kind} 执行失败，请检查登录、模型权限和工作目录"
    );
    let text = String::from_utf8_lossy(&output.stdout);
    let result = if kind == "opencode" {
        opencode_text(&text)?
    } else {
        text.into_owned()
    };
    ensure!(!result.trim().is_empty(), "{kind} 没有返回模型输出");
    Ok(result.chars().take(8000).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn models_and_errors() {
        assert_eq!(catalog("codex",r#"{"models":[{"slug":"yes","visibility":"list"},{"slug":"no","visibility":"hide"}]}"#).unwrap(),["yes"]);
        assert_eq!(
            catalog("opencode", "banner\np/a\n--bad/model\np/b\n").unwrap(),
            ["p/a", "p/b"]
        );
        assert!(opencode_text(r#"{"type":"error"}"#).is_err());
        assert_eq!(
            opencode_text(r#"{"type":"text","part":{"text":"ok"}}"#).unwrap(),
            "ok"
        );
        assert!(command("claude").is_err());
    }
    #[tokio::test]
    async fn quota_stops_retry_without_exposing_provider_output() {
        let mut command = Command::new("/bin/sh");
        command.args([
            "-c",
            "cat >/dev/null; echo 'Free usage limit reached. private-data' >&2; exec sleep 10",
        ]);
        let err = timeout(
            Duration::from_secs(2),
            execute(
                command,
                "opencode",
                "provider/model",
                Path::new("."),
                "test",
                true,
            ),
        )
        .await
        .unwrap()
        .unwrap_err()
        .to_string();
        assert!(err.contains("额度已用尽") && !err.contains("private-data"));
    }
    #[tokio::test]
    async fn both_tools_receive_model_and_input() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().canonicalize().unwrap();
        let cli = path.join("cli");
        for (kind, model) in [("codex", "model-a"), ("opencode", "provider/model-b")] {
            fs::write(
                &cli,
                r#"#!/bin/sh
printf '%s\n' "$PWD" "$@" > args
cat > input
if [ "$1" = run ]; then echo '{"type":"text","part":{"text":"ok"}}'; else echo ok; fi
"#,
            )
            .unwrap();
            fs::set_permissions(&cli, fs::Permissions::from_mode(0o700)).unwrap();
            let result = execute(
                Command::new(&cli),
                kind,
                model,
                &path,
                "test $(echo 42)",
                false,
            )
            .await
            .unwrap();
            assert_eq!(result.trim(), "ok");
            let args = fs::read_to_string(path.join("args")).unwrap();
            assert!(args.starts_with(path.to_str().unwrap()));
            assert!(args.contains(&format!("--model\n{model}\n")));
            assert!(args.contains(if kind == "codex" {
                "workspace-write"
            } else {
                "run\n--format\njson"
            }));
            assert_eq!(
                fs::read_to_string(path.join("input")).unwrap(),
                "test $(echo 42)"
            );
        }
    }
}
