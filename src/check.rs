use super::*;

fn item(id: &str, name: &str, ok: bool, message: &str, to: &str) -> Value {
    json!({"id":id,"name":name,"ok":ok,"message":message,"to":to})
}

fn missing(id: &str, name: &str, message: &str, to: &str) -> Value {
    json!({"id":id,"kind":"missing","name":name,"ok":false,"message":message,"to":to})
}

fn group(id: &str, name: &str, hint: &str, items: Vec<Value>) -> Value {
    let ok = !items.is_empty() && items.iter().all(|x| x["ok"] == true);
    json!({"id":id,"name":name,"hint":hint,"ok":ok,"items":items})
}

fn tapd_workspace(data: &Data, binding: &Binding) -> String {
    data.projects
        .keys()
        .find_map(|k| k.strip_prefix("tapd/").map(str::to_owned))
        .or_else(|| {
            binding
                .info
                .split_whitespace()
                .find(|x| !x.is_empty() && x.bytes().all(|c| c.is_ascii_digit()))
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "45336192".to_owned())
}

async fn issue_items(data: &Data) -> Vec<Value> {
    let tapd = async {
        let binding = data.apps.get("tapd")?;
        let project = tapd_workspace(data, binding);
        Some(match providers::probe("tapd", binding, &project).await {
            Ok(message) => item("tapd", "TAPD", true, &message, "tapd"),
            Err(error) => item("tapd", "TAPD", false, &error.to_string(), "tapd"),
        })
    };
    let jira = async {
        let binding = data.apps.get("jira")?;
        Some(match providers::probe("jira", binding, "").await {
            Ok(account) => item(
                "jira",
                "Jira",
                true,
                &format!("账号 {account} 可访问"),
                "jira",
            ),
            Err(error) => item("jira", "Jira", false, &error.to_string(), "jira"),
        })
    };
    let (tapd, jira) = tokio::join!(tapd, jira);
    let mut items = Vec::new();
    if let Some(value) = tapd {
        items.push(value);
    }
    if let Some(value) = jira {
        items.push(value);
    }
    if items.is_empty() {
        items.push(missing(
            "missing",
            "未绑定事项来源",
            "请连接 TAPD 或 Jira（任选其一）",
            "apps",
        ));
    }
    items
}

fn project_items(data: &Data, root: &Path) -> Vec<Value> {
    let mut items: Vec<_> = data
        .projects
        .iter()
        .map(|(key, path)| {
            let check = directory(root, path);
            match check {
                Ok(real) => json!({
                    "id":format!("project:{key}"),
                    "kind":"project",
                    "key":key,
                    "name":key,
                    "ok":true,
                    "message":real,
                    "to":"projects"
                }),
                Err(error) => json!({
                    "id":format!("project:{key}"),
                    "kind":"project",
                    "key":key,
                    "name":key,
                    "ok":false,
                    "message":format!("{}：{path}", error),
                    "to":"projects"
                }),
            }
        })
        .collect();
    if items.is_empty() {
        items.push(missing(
            "missing",
            "未绑定项目目录",
            "请在「项目」页绑定看板项目和服务端目录",
            "projects",
        ));
    }
    items
}

async fn im_items(data: &Data, online: bool) -> Vec<Value> {
    let Some(binding) = data.apps.get("im") else {
        return vec![missing(
            "missing",
            "未连接 TMM IM",
            "请扫码连接 TMM，用于发送通知卡片",
            "im",
        )];
    };
    if !online {
        return vec![item(
            "im",
            "TMM IM",
            false,
            "SDK 未连接，请检查 IM 连接",
            "im",
        )];
    }
    // The SDK restores its own session. The HTTP token only enables group lookups.
    let groups = if binding.api_token.trim().is_empty() {
        "未保存 HTTP 令牌，如需查询群名和成员可重新扫码".to_owned()
    } else {
        match cards::probe_tmm_token(binding).await {
            Ok(()) => "群信息接口可用".to_owned(),
            Err(error) => format!("群信息查询受限，{error}"),
        }
    };
    vec![item(
        "im",
        "TMM IM",
        true,
        &format!("SDK 已连接，{groups}"),
        "im",
    )]
}

async fn agent_items(data: &Data) -> Vec<Value> {
    let (kind, name) = ("codex", "Codex");
    let Some(binding) = data.apps.get(kind) else {
        return vec![missing(
            "missing",
            "未绑定编程工具",
            "请接入 Codex（桌面端或 CLI）并验证模型",
            "codex",
        )];
    };
    let value = match providers::probe(kind, binding, "").await {
        Ok(info) if !binding.model.trim().is_empty() => item(
            kind,
            name,
            true,
            &format!("{info} · 模型 {}", binding.model),
            kind,
        ),
        Ok(_) => item(kind, name, false, "未验证模型，请重新验证并保存", kind),
        Err(error) => item(kind, name, false, &error.to_string(), kind),
    };
    vec![value]
}

/// Check whether the bound application suite is complete enough to run and
/// whether every bound provider is still usable. Missing members of a
/// category are collapsed to one requirement per category.
pub async fn suite(data: &Data, root: &Path, online: bool) -> Value {
    let (issue, project, im, agent) = tokio::join!(
        issue_items(data),
        async { project_items(data, root) },
        im_items(data, online),
        agent_items(data),
    );
    let groups = vec![
        group(
            "issue",
            "事项来源（看板）",
            "TAPD、Jira 至少绑定并验证一个",
            issue,
        ),
        group(
            "project",
            "项目目录",
            "至少绑定一个有效的服务端项目目录",
            project,
        ),
        group("im", "消息通知", "TMM IM 用于发送消息和卡片", im),
        group("cli", "编程工具", "接入 Codex（桌面端或 CLI）并验证模型", agent),
    ];
    let mut errors = Vec::new();
    for group in &groups {
        let group_name = group["name"].as_str().unwrap_or("检查项");
        for item in group["items"].as_array().into_iter().flatten() {
            if item["ok"] != true {
                let name = item["name"].as_str().unwrap_or("未知项");
                let message = item["message"].as_str().unwrap_or("检查失败");
                errors.push(format!("{group_name} · {name}：{message}"));
            }
        }
    }
    let ok = errors.is_empty();
    let ready = groups.iter().filter(|g| g["ok"] == true).count();
    let summary = if ok {
        format!("应用套件就绪（{ready}/{} 类已通过）", groups.len())
    } else {
        format!(
            "发现 {} 项异常（{ready}/{} 类已通过）",
            errors.len(),
            groups.len()
        )
    };
    json!({
        "ok": ok,
        "checked": now(),
        "summary": summary,
        "errors": errors,
        "groups": groups,
    })
}

/// Test helper retained to verify the legacy self-check card migration.
#[cfg(test)]
pub fn bug(report: &Value) -> Value {
    let ok = report["ok"] == true;
    let errors: Vec<_> = report["errors"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    let title = if ok {
        "应用自检通过".to_owned()
    } else if errors.is_empty() {
        "应用自检发现异常".to_owned()
    } else {
        format!("应用自检发现 {} 项异常", errors.len())
    };
    let description = if ok {
        report["summary"]
            .as_str()
            .unwrap_or("应用套件就绪")
            .to_owned()
    } else {
        errors.join("\n")
    };
    json!({
        "id": "selfcheck",
        "source": "workflow",
        "project": "SuperWorkflow",
        "title": title,
        "status": if ok { "ok" } else { "error" },
        "owner": "",
        "reporter": "SuperWorkflow",
        "priority": if ok { "normal" } else { "high" },
        "severity": if ok { "normal" } else { "serious" },
        "created": now().to_string(),
        "modified": now().to_string(),
        "assets": [],
        "url": "",
        "description": description,
        "event": "自检"
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn legacy_im_session_does_not_need_group_api_token() {
        let mut data = Data::default();
        data.apps.insert("im".into(), Binding::default());
        let online = im_items(&data, true).await;
        assert_eq!(online[0]["ok"], true);
        assert!(
            online[0]["message"]
                .as_str()
                .unwrap()
                .contains("未保存 HTTP 令牌")
        );
        assert_eq!(im_items(&data, false).await[0]["ok"], false);
    }

    #[tokio::test]
    async fn missing_suite_reports_every_required_category() {
        let data = Data::default();
        let report = suite(&data, Path::new("."), false).await;
        assert_eq!(report["ok"], false);
        let groups = report["groups"].as_array().unwrap();
        assert_eq!(groups.len(), 4);
        for group in groups {
            assert_eq!(group["ok"], false);
            assert_eq!(group["items"][0]["kind"], "missing");
        }
        assert_eq!(report["errors"].as_array().unwrap().len(), 4);
        let notice = bug(&report);
        assert!(notice["title"].as_str().unwrap().contains("4 项异常"));
        assert!(notice["description"].as_str().unwrap().contains("项目目录"));
    }

    #[tokio::test]
    #[ignore = "requires local bindings and network access"]
    async fn live_suite_check() {
        let data = Data::load(
            serde_json::from_slice(&fs::read(DB).unwrap()).unwrap(),
            None,
        )
        .unwrap();
        let root = Path::new("..").canonicalize().unwrap();
        let report = suite(&data, &root, true).await;
        println!("{}", serde_json::to_string_pretty(&report).unwrap());
        assert_eq!(report["groups"].as_array().unwrap().len(), 4);
    }
}
