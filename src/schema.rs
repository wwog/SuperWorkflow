use super::*;
use chrono::{Datelike, Local};
use std::collections::{BTreeMap, BTreeSet, HashSet};

pub const VERSION: &str = "superworkflow.node-data/3";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct QueryConfig {
    pub statuses: Vec<String>,
    pub scope: String,
    pub owner_mode: String,
    pub owner: String,
    pub title: String,
    pub issue_type: String,
    pub limit: u32,
    pub order: String,
    pub skip_repaired: bool,
    pub empty_continue: bool,
}

impl Default for QueryConfig {
    fn default() -> Self {
        Self {
            statuses: Vec::new(),
            scope: "all".into(),
            owner_mode: "all".into(),
            owner: String::new(),
            title: String::new(),
            issue_type: String::new(),
            limit: 50,
            order: "modified_desc".into(),
            skip_repaired: false,
            empty_continue: false,
        }
    }
}

pub fn parse_query_config(text: &str) -> Result<QueryConfig> {
    let config: QueryConfig = if text.trim().is_empty() {
        QueryConfig::default()
    } else {
        serde_json::from_str(text).context("查库筛选配置必须是 JSON 对象")?
    };
    ensure!(
        matches!(
            config.scope.as_str(),
            "all"
                | "pulled_new"
                | "pulled_changed"
                | "today_new"
                | "today_status"
                | "today_repaired"
        ),
        "不支持的查库范围"
    );
    ensure!(
        matches!(
            config.owner_mode.as_str(),
            "all" | "current" | "unassigned" | "name"
        ),
        "不支持的处理人筛选方式"
    );
    ensure!(
        config.owner_mode != "name" || !config.owner.trim().is_empty(),
        "指定处理人筛选需要填写处理人"
    );
    ensure!(
        (1..=200).contains(&config.limit),
        "查库数量上限需为 1 到 200"
    );
    ensure!(
        matches!(
            config.order.as_str(),
            "modified_desc" | "created_desc" | "first_seen_desc"
        ),
        "不支持的排序方式"
    );
    ensure!(
        config.statuses.len() <= 50
            && config
                .statuses
                .iter()
                .all(|status| !status.trim().is_empty() && status.len() <= 128),
        "状态筛选格式无效"
    );
    ensure!(
        config.title.len() <= 200 && config.issue_type.len() <= 64,
        "标题或事项类型筛选过长"
    );
    Ok(config)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowCallConfig {
    pub workflow_uid: String,
}

pub fn parse_workflow_call(text: &str) -> Result<WorkflowCallConfig> {
    let trimmed = text.trim();
    let config: WorkflowCallConfig = if trimmed.is_empty() {
        WorkflowCallConfig::default()
    } else if trimmed.starts_with('{') {
        serde_json::from_str(trimmed).context("工作流调用配置必须是 JSON 对象")?
    } else {
        WorkflowCallConfig {
            workflow_uid: trimmed.to_owned(),
        }
    };
    ensure!(
        !config.workflow_uid.trim().is_empty() && config.workflow_uid.len() <= 128,
        "请选择要调用的工作流"
    );
    Ok(config)
}

const BUG_FIELDS: [&str; 15] = [
    "id",
    "title",
    "description",
    "status",
    "priority",
    "severity",
    "owner",
    "reporter",
    "source",
    "project",
    "url",
    "assets",
    "created",
    "modified",
    "event",
];

fn text(value: &Value) -> String {
    match value {
        Value::String(value) => value.clone(),
        Value::Number(value) => value.to_string(),
        Value::Bool(value) => value.to_string(),
        _ => String::new(),
    }
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .map(text)
        .filter(|value| !value.is_empty())
        .collect()
}

fn clock(at: &chrono::DateTime<Local>) -> Value {
    let weekday = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"]
        [at.weekday().num_days_from_monday() as usize];
    json!({
        "taskId": "",
        "startedAt": 0,
        "generatedAt": at.timestamp(),
        "date": at.format("%Y-%m-%d").to_string(),
        "time": at.format("%H:%M:%S").to_string(),
        "datetime": at.format("%Y-%m-%d %H:%M:%S").to_string(),
        "weekday": weekday,
    })
}

fn base(flow: &Flow, task_id: &str, started: u64, at: &chrono::DateTime<Local>) -> Value {
    let mut runtime = clock(at);
    runtime["taskId"] = json!(task_id);
    runtime["startedAt"] = json!(if started == 0 {
        at.timestamp() as u64
    } else {
        started
    });
    json!({
        "schema": VERSION,
        "pipeline": {
            "taskId": task_id,
            "startedAt": if started == 0 { at.timestamp() as u64 } else { started },
            "status": "running",
            "current": Value::Null,
            "lastStep": Value::Null,
        },
        "pull": {
            "source": flow.source,
            "project": flow.project,
            "syncedAt": 0,
            "total": 0,
            "inserted": 0,
            "updated": 0,
            "events": 0,
            "baseline": false,
            "insertedIds": [],
            "changedIds": [],
            "insertedItems": [],
            "changedItems": [],
        },
        "query": {
            "scope": "all",
            "source": flow.source,
            "project": flow.project,
            "total": 0,
            "count": 0,
            "limit": 0,
            "generatedAt": 0,
            "statuses": {},
            "owners": {},
        },
        "workflowCall": Value::Null,
        "workflow": {
            "name": flow.name,
            "source": flow.source,
            "project": flow.project,
            "issueKey": flow.id,
            "event": "",
        },
        "runtime": runtime,
        "issue": Value::Null,
        "issues": [],
        "stats": Value::Null,
        "check": Value::Null,
        "prompt": "",
        "injectPrompt": [],
        "repair": {"status": "idle", "output": ""},
        "bash": {
            "command": "",
            "cwd": "",
            "status": "idle",
            "exitCode": null,
            "stdout": "",
            "stderr": "",
            "durationMs": 0,
            "timedOut": false,
            "truncated": false,
        },
        "card": Value::Null,
        "send": {
            "interactive": false,
            "status": "idle",
            "cardId": "",
            "action": "",
            "label": "",
            "behavior": "",
            "actor": "",
            "respondedAt": 0,
        },
    })
}

pub fn initial_context(flow: &Flow, task_id: &str, started: u64, event: &str) -> Value {
    let at = Local::now();
    let mut data = base(flow, task_id, started, &at);
    if !event.is_empty() {
        data["workflow"]["event"] = json!(event);
    }
    data
}

// The runtime context is intentionally an open JSON object. Nodes may add any
// keys they need; refreshing execution metadata must never discard them.
pub fn refresh_context(data: &mut Value, flow: &Flow, task_id: &str, started: u64, event: &str) {
    if !data.is_object() {
        *data = initial_context(flow, task_id, started, event);
    }
    let at = Local::now();
    let fresh = base(flow, task_id, started, &at);
    let obj = data.as_object_mut().expect("context object");
    obj.insert("schema".into(), json!(VERSION));
    for key in ["runtime", "workflow", "pipeline", "repair", "send"] {
        if !obj.get(key).is_some_and(Value::is_object) {
            obj.insert(key.into(), fresh[key].clone());
        }
    }
    for key in [
        "issue",
        "issues",
        "check",
        "prompt",
        "injectPrompt",
        "repair",
        "bash",
        "pipeline",
        "pull",
        "query",
        "workflowCall",
        "card",
        "send",
    ] {
        obj.entry(key).or_insert_with(|| fresh[key].clone());
    }
    for (key, value) in fresh["runtime"]
        .as_object()
        .into_iter()
        .flatten()
    {
        obj.entry("runtime")
            .or_insert_with(|| json!({}))
            .as_object_mut()
            .expect("runtime object")
            .insert(key.clone(), value.clone());
    }
    let issue_key = obj
        .get("issue")
        .and_then(|issue| issue.get("id"))
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .unwrap_or(flow.id.as_str())
        .to_owned();
    let workflow = obj
        .entry("workflow")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .expect("workflow object");
    for key in ["name", "source", "project"] {
        workflow.insert(key.into(), fresh["workflow"][key].clone());
    }
    if !event.is_empty() {
        workflow.insert("event".into(), json!(event));
    }
    workflow.insert("issueKey".into(), json!(issue_key));
    let pipeline = obj
        .entry("pipeline")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .expect("pipeline object");
    pipeline
        .entry("taskId")
        .or_insert_with(|| json!(task_id));
    pipeline.entry("startedAt").or_insert_with(|| {
        json!(if started == 0 {
            at.timestamp() as u64
        } else {
            started
        })
    });
    pipeline.entry("status").or_insert_with(|| json!("running"));
    pipeline.entry("current").or_insert(Value::Null);
    // Also flatten checkpoints saved by older versions on resume.
    if let Some(last) = pipeline.entry("lastStep").or_insert(Value::Null).as_object_mut() {
        last.retain(|key, _| matches!(key.as_str(), "nodeId" | "kind" | "name" | "status" | "branch" | "message"));
    }
}

pub fn normalize_bug(raw: &Value) -> Value {
    let mut out = serde_json::Map::new();
    for key in BUG_FIELDS {
        out.insert(
            key.to_owned(),
            if key == "assets" {
                json!(strings(&raw["assets"]))
            } else {
                json!(text(&raw[key]))
            },
        );
    }
    Value::Object(out)
}

fn normalized_item(raw: &Value) -> Value {
    let mut out = normalize_bug(raw);
    if let (Some(target), Some(source)) = (out.as_object_mut(), raw.as_object()) {
        for (key, value) in source {
            target.entry(key.clone()).or_insert_with(|| value.clone());
        }
    }
    out
}

pub fn normalize_check(raw: &Value) -> Value {
    if !raw.is_object() {
        return Value::Null;
    }
    let ok = raw["ok"] == true;
    let errors: Vec<String> = strings(&raw["errors"]);
    let summary = {
        let value = text(&raw["summary"]);
        if value.is_empty() {
            if ok {
                "应用套件就绪".to_owned()
            } else {
                format!("发现 {} 项异常", errors.len())
            }
        } else {
            value
        }
    };
    let groups: Vec<Value> = raw["groups"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|group| {
            let items: Vec<Value> = group["items"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|item| {
                    json!({
                        "id": text(&item["id"]),
                        "kind": text(&item["kind"]),
                        "name": text(&item["name"]),
                        "ok": item["ok"] == true,
                        "message": text(&item["message"]),
                        "to": text(&item["to"]),
                    })
                })
                .collect();
            json!({
                "id": text(&group["id"]),
                "name": text(&group["name"]),
                "hint": text(&group["hint"]),
                "ok": group["ok"] == true,
                "items": items,
            })
        })
        .collect();
    let headline = if ok {
        "系统自检通过".to_owned()
    } else if errors.is_empty() {
        "系统自检异常".to_owned()
    } else {
        format!("系统自检发现 {} 项异常", errors.len())
    };
    let detail = if ok || errors.is_empty() {
        summary.clone()
    } else {
        errors.join("\n")
    };
    json!({
        "ok": ok,
        "checked": raw["checked"].as_u64().unwrap_or(0),
        "summary": summary,
        "headline": headline,
        "detail": detail,
        "icon": if ok { "✅" } else { "⚠️" },
        "errors": errors,
        "groups": groups,
    })
}

pub fn normalize_bash(raw: &Value) -> Value {
    if !raw.is_object() {
        return json!({
            "command": "",
            "cwd": "",
            "status": "idle",
            "exitCode": null,
            "stdout": "",
            "stderr": "",
            "durationMs": 0,
            "timedOut": false,
            "truncated": false,
        });
    }
    let status = match text(&raw["status"]).as_str() {
        "success" => "success",
        "error" => "error",
        _ => "idle",
    };
    json!({
        "command": text(&raw["command"]),
        "cwd": text(&raw["cwd"]),
        "status": status,
        "exitCode": raw["exitCode"].as_i64().map(Value::from).unwrap_or(Value::Null),
        "stdout": text(&raw["stdout"]),
        "stderr": text(&raw["stderr"]),
        "durationMs": raw["durationMs"].as_u64().unwrap_or(0),
        "timedOut": raw["timedOut"].as_bool().unwrap_or(false),
        "truncated": raw["truncated"].as_bool().unwrap_or(false),
    })
}

fn normalize_inject_prompt(raw: &[Value]) -> Vec<Value> {
    raw.iter()
        .filter_map(|item| {
            if !item.is_object() {
                return None;
            }
            let prompt = text(&item["prompt"]);
            if prompt.is_empty() {
                return None;
            }
            Some(json!({
                "node": text(&item["node"]),
                "id": text(&item["id"]),
                "prompt": prompt,
            }))
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
pub fn normalize(
    flow: &Flow,
    task_id: &str,
    started: u64,
    event: &str,
    issue: &Value,
    issues: &[Value],
    check: &Value,
    prompt: &str,
    inject_prompt: &[Value],
    repair_status: &str,
    output: &str,
    bash: &Value,
) -> Value {
    let at = Local::now();
    let mut data = base(flow, task_id, started, &at);
    data["workflow"]["event"] = json!(event);
    if !event.is_empty() || !flow.id.is_empty() {
        data["workflow"]["issueKey"] = json!(flow.id);
    }
    let normalized_issues: Vec<Value> = issues
        .iter()
        .map(|raw| {
            let mut value = normalize_bug(raw);
            if value["event"].as_str().is_none_or(str::is_empty) {
                value["event"] = json!(event);
            }
            value
        })
        .collect();
    data["issues"] = json!(normalized_issues);
    if issue.is_object() {
        let mut value = normalize_bug(issue);
        if value["event"].as_str().is_none_or(str::is_empty) {
            value["event"] = json!(event);
        }
        data["issue"] = value;
    } else if let Some(first) = normalized_issues.first() {
        data["issue"] = first.clone();
    }
    if check.is_object() {
        data["check"] = normalize_check(check);
    }
    let inject_prompt = normalize_inject_prompt(inject_prompt);
    let prompt = if prompt.is_empty() {
        inject_prompt
            .last()
            .and_then(|item| item["prompt"].as_str())
            .unwrap_or_default()
            .to_owned()
    } else {
        prompt.to_owned()
    };
    data["prompt"] = json!(prompt);
    data["injectPrompt"] = json!(inject_prompt);
    data["repair"] = json!({"status": repair_status, "output": output});
    data["bash"] = normalize_bash(bash);
    data
}

pub fn diff(before: &Value, after: &Value) -> Value {
    let mut added = BTreeSet::new();
    let mut changed = BTreeSet::new();
    let mut removed = BTreeSet::new();
    diff_value("", before, after, &mut added, &mut changed, &mut removed);
    json!({
        "added": added,
        "changed": changed,
        "removed": removed,
    })
}

fn diff_value(
    path: &str,
    before: &Value,
    after: &Value,
    added: &mut BTreeSet<String>,
    changed: &mut BTreeSet<String>,
    removed: &mut BTreeSet<String>,
) {
    if before == after
        || path == "runtime.generatedAt"
        || path == "pipeline"
        || path.starts_with("pipeline.")
    {
        return;
    }
    if before.is_null() {
        added.insert(path.to_owned());
        return;
    }
    if after.is_null() {
        removed.insert(path.to_owned());
        return;
    }
    if let (Value::Object(left), Value::Object(right)) = (before, after) {
        for (key, value) in right {
            let next = if path.is_empty() {
                key.clone()
            } else {
                format!("{path}.{key}")
            };
            match left.get(key) {
                Some(old) => diff_value(&next, old, value, added, changed, removed),
                None => {
                    added.insert(next);
                }
            }
        }
        for key in left.keys().filter(|key| !right.contains_key(*key)) {
            let next = if path.is_empty() {
                key.clone()
            } else {
                format!("{path}.{key}")
            };
            removed.insert(next);
        }
        return;
    }
    changed.insert(path.to_owned());
}

fn sample_issue(source: &str, project: &str) -> Value {
    normalize_bug(&json!({
        "id": "DEMO-1",
        "title": "会话列表没有刷新",
        "description": "切换标签后，列表仍停留在上一次加载的数据。",
        "status": "new",
        "priority": "高",
        "severity": "一般",
        "owner": "小林",
        "reporter": "小周",
        "source": source,
        "project": if project.is_empty() { "示例项目" } else { project },
        "url": "https://example.com/DEMO-1",
        "assets": ["截图.png"],
        "created": "2026-12-16 10:30:00",
        "modified": "2026-12-16 10:32:00",
        "event": "新增",
    }))
}

fn sample_check(success: bool) -> Value {
    let groups = if success {
        json!([
            {"id":"issue","name":"事项来源","hint":"TAPD、Jira 至少绑定一个","ok":true,"items":[{"id":"tapd","kind":"issue","name":"TAPD","ok":true,"message":"凭据有效","to":"tapd"}]},
            {"id":"project","name":"项目目录","hint":"目录可读取","ok":true,"items":[{"id":"project","kind":"project","name":"示例项目","ok":true,"message":"目录有效","to":"projects"}]},
            {"id":"im","name":"消息通知","hint":"TMM 可用","ok":true,"items":[{"id":"im","kind":"im","name":"TMM IM","ok":true,"message":"在线","to":"im"}]},
            {"id":"cli","name":"编程工具","hint":"Codex 可用","ok":true,"items":[{"id":"codex","kind":"codex","name":"Codex","ok":true,"message":"模型已验证","to":"codex"}]}
        ])
    } else {
        json!([
            {"id":"im","name":"消息通知","hint":"TMM 可用","ok":false,"items":[{"id":"im","kind":"im","name":"TMM IM","ok":false,"message":"登录已过期，请重新连接","to":"im"}]},
            {"id":"cli","name":"编程工具","hint":"Codex 可用","ok":false,"items":[{"id":"codex","kind":"codex","name":"Codex","ok":false,"message":"尚未验证模型","to":"codex"}]}
        ])
    };
    normalize_check(&json!({
        "ok": success,
        "checked": now(),
        "summary": if success {
            "看板、项目目录、TMM 和 Codex 均已就绪"
        } else {
            "发现 2 项异常"
        },
        "errors": if success { json!([]) } else { json!(["消息通知 · TMM IM：登录已过期，请重新连接", "编程工具 · Codex：尚未验证模型"]) },
        "groups": groups,
    }))
}

fn apply_sample(flow: &Flow, data: &mut Value, node: &graph::Node, success: bool) {
    match node.kind.as_str() {
        "issue" => {
            let bug = sample_issue(&flow.source, &flow.project);
            data["issue"] = bug.clone();
            data["issues"] = json!([bug]);
            data["workflow"]["event"] = json!("新增");
            data["workflow"]["issueKey"] = json!("DEMO-1");
        }
        "pull" | "tapdSync" | "jiraSync" => {
            let source = node.sync_source().unwrap_or(&flow.source);
            let project = if node.sync_source().is_some() { &node.text } else { &flow.project };
            let first = sample_issue(source, project);
            let mut second = first.clone();
            second["id"] = json!("DEMO-2");
            second["title"] = json!("保存后列表没有更新");
            data["pull"] = json!({
                "source": source,
                "project": project,
                "syncedAt": now(),
                "total": 120,
                "inserted": 2,
                "updated": 1,
                "events": 3,
                "baseline": false,
                "insertedIds": ["DEMO-1", "DEMO-2"],
                "changedIds": ["DEMO-1", "DEMO-2", "DEMO-3"],
                "insertedItems": [first.clone(), second.clone()],
                "changedItems": [first, second],
            });
            if node.sync_source().is_some() {
                data[&node.kind] = data["pull"].clone();
            }
        }
        "query" => {
            let first = sample_issue(&flow.source, &flow.project);
            let mut second = first.clone();
            second["id"] = json!("DEMO-2");
            second["title"] = json!("保存后列表没有更新");
            second["owner"] = json!("未分配");
            let issues = json!([first, second]);
            data["issue"] = issues[0].clone();
            data["issues"] = issues.clone();
            data["workflow"]["issueKey"] = issues[0]["id"].clone();
            data["query"] = json!({
                "scope": "all",
                "source": flow.source,
                "project": flow.project,
                "total": 2,
                "count": 2,
                "limit": 50,
                "generatedAt": now(),
                "statuses": {"new": 2},
                "owners": {"小林": 1, "未分配": 1},
            });
        }
        "iterator" => {
            let source = node.text.trim().trim_matches(|c| c == '{' || c == '}');
            let source = if source.is_empty() { "issues" } else { source };
            if let Ok(items) = iterable(data, source)
                && let Some(item) = items.first()
            {
                data["item"] = item.clone();
                data["current"] = item.clone();
                data["iteration"] = json!({
                    "index": 0,
                    "number": 1,
                    "count": items.len(),
                    "first": true,
                    "last": items.len() == 1,
                    "source": source,
                });
                if item.get("id").is_some() && item.get("title").is_some() {
                    data["issue"] = item.clone();
                    data["issues"] = json!([item]);
                    data["workflow"]["issueKey"] = item["id"].clone();
                }
            }
        }
        "set" => {
            if let Ok(assignments) = parse_assignments(&node.text) {
                let _ = apply_assignments(data, &assignments);
            }
        }
        "workflow" => {
            data["workflowCall"] = json!({
                "workflowUid": "DEMO-WORKFLOW",
                "workflowName": "示例子工作流",
                "taskId": "CHILD-TASK",
                "state": "hit",
                "message": "子工作流完成",
                "at": now(),
                "output": {
                    "repair": data["repair"],
                    "issue": data["issue"],
                },
            });
        }
        "send" => {
            let interactive = serde_json::from_str::<Value>(&node.text)
                .ok()
                .and_then(|value| value["interactive"].as_bool())
                .unwrap_or(false);
            if interactive {
                let card = json!({
                    "cardId": "DEMO-CARD",
                    "taskId": "PREVIEW-TASK",
                    "action": "confirm",
                    "label": "确认",
                    "behavior": "continue",
                    "actor": "示例操作人",
                    "at": now(),
                });
                data["card"] = card.clone();
                data["send"] = json!({
                    "interactive": true,
                    "status": "responded",
                    "cardId": "DEMO-CARD",
                    "action": "confirm",
                    "label": "确认",
                    "behavior": "continue",
                    "actor": "示例操作人",
                    "respondedAt": now(),
                });
            } else {
                data["card"] = Value::Null;
                data["send"] = json!({
                    "interactive": false,
                    "status": "sent",
                    "cardId": "",
                    "action": "",
                    "label": "",
                    "behavior": "",
                    "actor": "",
                    "respondedAt": 0,
                });
            }
        }
        "check" => data["check"] = sample_check(success),
        "transition" if !node.text.trim().is_empty() => {
            let target = node.text.trim();
            let owner = node.owner.trim();
            if data["issue"].is_object() {
                data["issue"]["status"] = json!(target);
                if !owner.is_empty() {
                    data["issue"]["owner"] = json!(owner);
                }
            }
            if let Some(items) = data["issues"].as_array_mut() {
                for issue in items {
                    issue["status"] = json!(target);
                    if !owner.is_empty() {
                        issue["owner"] = json!(owner);
                    }
                }
            }
        }
        "prompt" => {
            let value = if node.text.trim().is_empty() {
                "请在当前项目修复 DEMO-1 缺陷，执行相关测试并报告结果。"
            } else {
                node.text.trim()
            };
            data["prompt"] = json!(value);
            if let Some(items) = data["injectPrompt"].as_array_mut() {
                items.push(json!({
                    "node": "prompt",
                    "id": node.id,
                    "prompt": value,
                }));
            }
        }
        "repair" => {
            data["repair"] = json!({
                "status": "completed",
                "output": "已完成修复并通过相关测试（示例）",
            });
        }
        "stats" => {
            data["stats"] = json!({"period":"2026-12-17","newBugs":5,"reopenedBugs":1,"repairedBugs":3,"totalIssues":32,"open":8,"priority":3,"urgent":1,"unassigned":2,"stale":1,"priorityIds":"DEMO-1、DEMO-2、DEMO-3"});
        }
        "ai" | "http" => {
            data[&node.kind] = if success {
                json!({"ok":true,"status":200,"error":"","text":r#"{"category":"UI"}"#,"data":{"category":"UI"}})
            } else {
                json!({"ok":false,"status":503,"error":"HTTP 503","text":"","data":null})
            };
        }
        "bash" => {
            let command = node.text.trim();
            data["bash"] = normalize_bash(&json!({
                "command": command,
                "cwd": if node.cwd.is_empty() { "/workspace/demo" } else { &node.cwd },
                "status": if success { "success" } else { "error" },
                "exitCode": if success { 0 } else { 1 },
                "stdout": if success { "检查通过，共 12 项测试" } else { "" },
                "stderr": if success { "" } else { "命令执行失败：退出码 1" },
                "durationMs": 842,
                "timedOut": false,
                "truncated": false,
            }));
        }
        _ => {}
    }
}

fn ordered_nodes<'a>(
    graph: &'a Graph,
    contexts: &graph::Contexts,
    target: &str,
    source: Option<&str>,
) -> (Vec<&'a graph::Node>, Vec<&'a graph::Node>) {
    let mut selected = HashSet::new();
    let mut stack = vec![if let Some(source) = source {
        source
    } else {
        target
    }];
    while let Some(id) = stack.pop() {
        if !selected.insert(id) {
            continue;
        }
        for edge in graph.edges.iter().filter(|edge| edge.target == id) {
            stack.push(&edge.source);
        }
    }
    selected.remove(target);
    let upstream: Vec<&graph::Node> = graph
        .nodes
        .iter()
        .filter(|node| selected.contains(node.id.as_str()))
        .collect();
    let mut ordered = upstream.clone();
    ordered.sort_by_key(|node| contexts[node.id.as_str()].order);
    let immediate: Vec<&graph::Node> = upstream
        .iter()
        .copied()
        .filter(|node| {
            graph
                .edges
                .iter()
                .any(|edge| edge.target == target && edge.source == node.id)
        })
        .collect();
    (ordered, immediate)
}

fn node_produces(kind: &str, text: &str) -> bool {
    matches!(
        kind,
        "timer"
            | "pull" | "tapdSync" | "jiraSync"
            | "query"
            | "issue"
            | "iterator"
            | "check"
            | "stats"
            | "ai" | "http"
            | "bash"
            | "repair"
            | "prompt"
            | "transition"
            | "workflow"
            | "send"
            | "set"
    ) || (kind == "condition" && !text.trim().is_empty())
}

fn produced_snapshot(kind: &str, text: &str, before: &Value, after: &Value) -> Value {
    if !node_produces(kind, text) {
        return json!({});
    }
    if kind == "timer" {
        return json!({
            "workflow": after["workflow"],
            "runtime": after["runtime"],
        });
    }
    let delta = diff(before, after);
    let mut keys = BTreeSet::new();
    for group in ["added", "changed", "removed"] {
        for path in delta[group].as_array().into_iter().flatten() {
            if let Some(path) = path.as_str()
                && let Some(key) = path.split('.').next()
            {
                keys.insert(key.to_owned());
            }
        }
    }
    let mut out = serde_json::Map::new();
    for key in keys {
        out.insert(key.clone(), after.get(&key).cloned().unwrap_or(Value::Null));
    }
    Value::Object(out)
}

fn field(path: &str, kind: &str, description: &str, example: &str, availability: &str) -> Value {
    json!({
        "path": path,
        "type": kind,
        "description": description,
        "example": example,
        "availability": availability,
    })
}

fn fields() -> Vec<Value> {
    let mut fields = vec![
        field("stats.period", "string", "统计区间", "2026-12-17", "stats"),
        field("stats.newBugs", "number", "新建事项", "5", "stats"),
        field("stats.reopenedBugs", "number", "重新进入待处理", "1", "stats"),
        field("stats.repairedBugs", "number", "系统修复", "3", "stats"),
        field("stats.totalIssues", "number", "当前总数", "32", "stats"),
        field("stats.open", "number", "当前待处理", "8", "stats"),
        field("stats.priority", "number", "紧急及高优先级待办", "3", "stats"),
        field("stats.urgent", "number", "紧急待办", "1", "stats"),
        field("stats.unassigned", "number", "未分配待办", "2", "stats"),
        field("stats.stale", "number", "七天未更新待办", "1", "stats"),
        field("stats.priorityIds", "string", "优先待办编号，最多八条", "DEMO-1", "stats"),

        field("ai.ok", "boolean", "请求成功", "true", "ai"),
        field("ai.status", "number", "响应状态码", "200", "ai"),
        field("ai.error", "string", "错误信息", "", "ai"),
        field("ai.text", "string", "响应文本", "示例", "ai"),
        field("ai.data", "object", "解析后的 JSON", "{}", "ai"),
        field("http.ok", "boolean", "请求成功", "true", "http"),
        field("http.status", "number", "响应状态码", "200", "http"),
        field("http.error", "string", "错误信息", "", "http"),
        field("http.text", "string", "响应文本", "示例", "http"),
        field("http.data", "object", "解析后的 JSON", "{}", "http"),

        field(
            "workflow.name",
            "string",
            "当前工作流名称",
            "Bug 自动巡检",
            "base",
        ),
        field(
            "workflow.source",
            "string",
            "看板来源，如 tapd 或 jira",
            "tapd",
            "base",
        ),
        field(
            "workflow.project",
            "string",
            "当前工作流绑定的项目编号",
            "45336192",
            "base",
        ),
        field(
            "workflow.issueKey",
            "string",
            "当前处理的事项编号",
            "DEMO-1",
            "base",
        ),
        field(
            "workflow.event",
            "string",
            "触发本次执行的事件原因",
            "新增",
            "base",
        ),
        field(
            "runtime.taskId",
            "string",
            "本次运行的稳定任务标识，可用于日志与文件命名",
            "任务 UUID",
            "base",
        ),
        field(
            "runtime.startedAt",
            "number",
            "任务开始时间（Unix 秒）",
            "1765854600",
            "base",
        ),
        field(
            "runtime.generatedAt",
            "number",
            "本次数据生成时间（Unix 秒）",
            "1765854600",
            "base",
        ),
        field(
            "runtime.date",
            "string",
            "服务器本地日期",
            "2026-12-16",
            "base",
        ),
        field(
            "runtime.time",
            "string",
            "服务器本地时间",
            "11:10:24",
            "base",
        ),
        field(
            "runtime.datetime",
            "string",
            "服务器本地日期与时间",
            "2026-12-16 11:10:24",
            "base",
        ),
        field(
            "runtime.weekday",
            "string",
            "服务器本地星期",
            "周三",
            "base",
        ),
        field(
            "pipeline.status",
            "string",
            "管线执行状态：running、pending、pending_agent、completed 或 error",
            "running",
            "base",
        ),
        field(
            "pipeline.current",
            "object | null",
            "当前正在执行的节点与迭代上下文",
            "对象",
            "base",
        ),
        field(
            "pipeline.lastStep",
            "object | null",
            "上一节点的标识、状态、分支和消息，不包含上下文快照",
            "对象",
            "base",
        ),
        field(
            "pull.syncedAt",
            "number",
            "本次增量拉取完成时间（Unix 秒）",
            "1765854600",
            "pull",
        ),
        field(
            "pull.total",
            "number",
            "项目当前在数据库中的事项总数",
            "120",
            "pull",
        ),
        field(
            "pull.inserted",
            "number",
            "本次拉取新写入数据库的事项数量，即数据库口径的新增",
            "2",
            "pull",
        ),
        field(
            "pull.updated",
            "number",
            "本次拉取状态发生变化的事项数量",
            "1",
            "pull",
        ),
        field(
            "pull.baseline",
            "boolean",
            "是否为本项目首次建立数据库基线",
            "false",
            "pull",
        ),
        field(
            "pull.insertedIds",
            "string[]",
            "本次新写入数据库的事项编号",
            r#"["BUG-1","BUG-2"]"#,
            "pull",
        ),
        field(
            "pull.changedIds",
            "string[]",
            "本次新增或状态发生变化的事项编号",
            r#"["BUG-1","BUG-2"]"#,
            "pull",
        ),
        field(
            "pull.insertedItems",
            "Issue[]",
            "本次新写入数据库的事项详情（最多 50 条）",
            "数组",
            "pull",
        ),
        field(
            "pull.changedItems",
            "Issue[]",
            "本次新增或状态变化的事项详情（最多 50 条）",
            "数组",
            "pull",
        ),
        field(
            "query.scope",
            "string",
            "本次查库范围：all、pulled_new、pulled_changed、today_new、today_status 或 today_repaired",
            "pulled_new",
            "query",
        ),
        field(
            "query.total",
            "number",
            "筛选命中数量（截断前）",
            "8",
            "query",
        ),
        field(
            "query.count",
            "number",
            "实际输出到 issues 的事项数量",
            "5",
            "query",
        ),
        field(
            "query.statuses",
            "object",
            "命中事项按状态统计的数量",
            r#"{"new":3,"resolved":2}"#,
            "query",
        ),
        field(
            "query.owners",
            "object",
            "命中事项按处理人统计的数量",
            r#"{"小林":2,"未分配":1}"#,
            "query",
        ),
        field(
            "query.generatedAt",
            "number",
            "本次查库时间（Unix 秒）",
            "1765854600",
            "query",
        ),
        field(
            "workflowCall.workflowUid",
            "string",
            "被调用工作流的编号",
            "工作流 UUID",
            "workflowCall",
        ),
        field(
            "workflowCall.workflowName",
            "string",
            "被调用工作流名称",
            "自动修复子流程",
            "workflowCall",
        ),
        field(
            "workflowCall.taskId",
            "string",
            "子工作流本次运行的任务编号",
            "任务 UUID",
            "workflowCall",
        ),
        field(
            "workflowCall.state",
            "string",
            "子工作流最终状态：hit、skip 或 error",
            "hit",
            "workflowCall",
        ),
        field(
            "workflowCall.message",
            "string",
            "子工作流最终消息",
            "运行完成",
            "workflowCall",
        ),
        field(
            "workflowCall.at",
            "number",
            "子工作流结束时间（Unix 秒）",
            "1765854600",
            "workflowCall",
        ),
        field(
            "workflowCall.output",
            "object",
            "子流程返回并通过合并写回父上下文的字段",
            "对象",
            "workflowCall",
        ),
        field(
            "send.interactive",
            "boolean",
            "本次发送是否为等待按钮响应的交互卡片",
            "true",
            "send",
        ),
        field(
            "send.status",
            "string",
            "发送状态：sent、waiting 或 responded",
            "responded",
            "send",
        ),
        field(
            "send.cardId",
            "string",
            "交互卡片的消息标识",
            "卡片 UUID",
            "send",
        ),
        field(
            "card.action",
            "string",
            "用户点击按钮的动作标识，供后续条件节点分支，例如 confirm、reject、timeout",
            "confirm",
            "card",
        ),
        field(
            "card.label",
            "string",
            "用户点击按钮的显示文字",
            "确认",
            "card",
        ),
        field(
            "card.actor",
            "string",
            "响应卡片操作的用户标识",
            "操作人",
            "card",
        ),
        field(
            "card.behavior",
            "string",
            "按钮配置的原始行为元数据；发送节点不会据此自动结束流程",
            "continue",
            "card",
        ),
        field(
            "card.at",
            "number",
            "卡片响应时间（Unix 秒）",
            "1765854600",
            "card",
        ),
        field(
            "count",
            "number",
            "当前问题列表数量，等同 issues 的长度",
            "1",
            "issue",
        ),
        field(
            "issue",
            "Issue",
            "当前首条问题；在 each 循环内指向当前项",
            "对象",
            "issue",
        ),
        field(
            "issues",
            "Issue[]",
            "规范化的问题列表，可配合 each 循环",
            "数组",
            "issue",
        ),
        field(
            "item",
            "any",
            "迭代器当前项；迭代 issues 时同时更新 issue 与 issues",
            "对象或基础值",
            "iteration",
        ),
        field(
            "current",
            "any",
            "当前迭代项的通用别名",
            "对象或基础值",
            "iteration",
        ),
        field("iterationSummary.total", "number", "本轮迭代总项数", "16", "iterationSummary"),
        field("iterationSummary.errorCount", "number", "本轮有错误的项数，同一项只计一次", "2", "iterationSummary"),
        field(
            "iteration.index",
            "number",
            "从 0 开始的迭代下标",
            "0",
            "iteration",
        ),
        field(
            "iteration.number",
            "number",
            "从 1 开始的迭代序号",
            "1",
            "iteration",
        ),
        field(
            "iteration.count",
            "number",
            "本次迭代的总项数",
            "2",
            "iteration",
        ),
        field(
            "iteration.first",
            "boolean",
            "是否为首项",
            "true",
            "iteration",
        ),
        field(
            "iteration.last",
            "boolean",
            "是否为末项",
            "false",
            "iteration",
        ),
        field(
            "iteration.source",
            "string",
            "迭代器读取的数组表达式",
            "issues",
            "iteration",
        ),
    ];
    for key in BUG_FIELDS {
        let description = match key {
            "id" => "问题编号",
            "title" => "问题标题",
            "description" => "问题详细描述",
            "status" => "当前状态",
            "priority" => "优先级",
            "severity" => "严重程度",
            "owner" => "负责人",
            "reporter" => "报告人",
            "source" => "事项来源",
            "project" => "项目编号",
            "url" => "事项详情链接",
            "assets" => "附件名称数组",
            "created" => "创建时间",
            "modified" => "更新时间",
            "event" => "本次事件原因",
            _ => key,
        };
        fields.push(field(
            &format!("issue.{key}"),
            if key == "assets" {
                "string[]"
            } else {
                "string"
            },
            description,
            if key == "assets" {
                "截图.png、日志.txt"
            } else {
                "示例值"
            },
            "issue",
        ));
    }
    fields.extend([
        field(
            "issue.firstSeenAt",
            "number",
            "该事项首次写入本地数据库的时间（Unix 秒），即数据库口径的新增时间",
            "1765854600",
            "issue",
        ),
        field(
            "issue.lastSeenAt",
            "number",
            "最近一次拉取看到该事项的时间（Unix 秒）",
            "1765854600",
            "issue",
        ),
        field(
            "issue.repairedAt",
            "number",
            "本系统最近一次成功修复该事项的时间；未修复时为 0",
            "0",
            "issue",
        ),
        field(
            "issue.lastStatusEventAt",
            "number",
            "本地数据库最近一次观察到状态变化的时间（Unix 秒）",
            "1765854600",
            "issue",
        ),
    ]);
    fields.extend([
        field(
            "check.ok",
            "boolean",
            "自检是否全部通过，模板中渲染为 是 或 否",
            "true",
            "check",
        ),
        field(
            "check.summary",
            "string",
            "自检摘要，适合放在卡片正文",
            "应用套件就绪",
            "check",
        ),
        field(
            "check.headline",
            "string",
            "自检结果标题",
            "系统自检通过",
            "check",
        ),
        field(
            "check.detail",
            "string",
            "失败时为逐项错误文本",
            "登录已过期",
            "check",
        ),
        field(
            "check.icon",
            "string",
            "自检状态图标：✅ 或 ⚠️",
            "✅",
            "check",
        ),
        field(
            "check.errors",
            "string[]",
            "逐项错误信息数组",
            "数组",
            "check",
        ),
        field(
            "check.groups",
            "CheckGroup[]",
            "分类自检明细，包含 items",
            "数组",
            "check",
        ),
        field(
            "prompt",
            "string",
            "最近一次注入的提示词，或 Agent 最终使用的提示词",
            "请修复 DEMO-1…",
            "prompt",
        ),
        field(
            "injectPrompt",
            "PromptInjection[]",
            "修复提示词节点注入执行链路的提示词列表，后续 Agent 节点会按顺序消费",
            r#"[{"node":"prompt","id":"节点 ID","prompt":"请修复 DEMO-1…"}]"#,
            "prompt",
        ),
        field(
            "repair.status",
            "string",
            "修复状态：idle、running、completed 或 error",
            "completed",
            "repair",
        ),
        field(
            "repair.output",
            "string",
            "Codex 执行输出摘要",
            "已完成修复…",
            "repair",
        ),
        field(
            "bash.command",
            "string",
            "最近一次 Bash 节点执行的原始命令",
            "npm test",
            "bash",
        ),
        field(
            "bash.cwd",
            "string",
            "Bash 命令的实际工作目录",
            "/workspace/demo",
            "bash",
        ),
        field(
            "bash.status",
            "string",
            "Bash 执行状态：idle、success 或 error",
            "success",
            "bash",
        ),
        field(
            "bash.exitCode",
            "number | null",
            "命令退出码；超时或被信号终止时为空",
            "0",
            "bash",
        ),
        field(
            "bash.stdout",
            "string",
            "标准输出，最多保留 32 KiB",
            "12 tests passed",
            "bash",
        ),
        field(
            "bash.stderr",
            "string",
            "标准错误输出，最多保留 32 KiB",
            "",
            "bash",
        ),
        field(
            "bash.durationMs",
            "number",
            "命令执行耗时（毫秒）",
            "842",
            "bash",
        ),
        field(
            "bash.timedOut",
            "boolean",
            "命令是否因节点超时设置被终止",
            "false",
            "bash",
        ),
        field(
            "bash.truncated",
            "boolean",
            "标准输出或标准错误是否因长度上限被截断",
            "false",
            "bash",
        ),
    ]);
    fields
}

fn fields_for(kinds: &BTreeSet<String>) -> Vec<Value> {
    fields()
        .into_iter()
        .filter(|item| {
            item["availability"]
                .as_str()
                .is_some_and(|key| key == "base" || kinds.contains(key))
        })
        .collect()
}

pub fn node_name(kind: &str) -> &'static str {
    graph::CONTRACTS
        .get(kind)
        .map_or("未知节点", |c| c.name.as_str())
}

fn doc_example(label: &str, language: &str, code: &str) -> Value {
    json!({"label": label, "language": language, "code": code})
}

pub fn node_doc(kind: &str) -> Value {
    let name = node_name(kind);
    let mut sections = vec![];
    let mut tips: Vec<&str> = vec![];
    let output = match kind {
        "stats" => {
            sections.push(json!({"title":"统计区间与快照","body":"按服务器本地日期统计今日或昨日，也可回看 168 小时。高优先级编号先列紧急，再按创建时间从早到晚排列。","examples":[]}));
            "使用 {stats.newBugs}、{stats.open} 等字段制作统计卡片。"
        }
        "timer" => {
            sections.push(json!({
                "title": "开始一次运行",
                "body": "触发器初始化本次运行的数据包。每次执行都会生成独立的 taskId 和运行时间，后续节点共享同一份上下文。",
                "examples": []
            }));
            "初始化版本化数据包，提供 workflow 与 runtime 基础字段。"
        }
        "issue" => {
            sections.push(json!({
                "title": "读取并归一化问题",
                "body": "每次扫描会一次取回最多 50 条匹配事件，全部写入 issues，并把首条同步到 issue。自动扫描只处理负责人为当前登录账户或未分配负责人的事项。后续可以直接用 {{#each issues}} 渲染整批卡片，也可以用迭代器逐项处理；不需要按下游节点类型切换批量或单条模式。",
                "examples": [
                    doc_example("直接引用当前问题", "text", "{issue.id} · {issue.title}"),
                    doc_example("一次卡片遍历全部问题", "html", "{{#each issues}}<h3>{issue.title}</h3><p>{issue.owner}</p>{{/each}}"),
                    doc_example("接入迭代器后逐项发送", "text", "{iteration.number}/{iteration.count} · {issue.id} {issue.title}")
                ]
            }));
            "写入 issue（当前项）与 issues（完整批次），并保留事件原因。"
        }
        "pull" | "tapdSync" | "jiraSync" => {
            sections.push(json!({
                "title": "把看板增量同步到本地数据库",
                "body": "拉取节点读取当前绑定项目的看板列表，与本地 SQLite 实际数据逐条比对：本地不存在的记录写入并记为新增，已有记录更新标题、处理人、状态等字段，状态变化写入事件表。它不筛选、不消费游标，也不修改 issues 上下文，只输出清晰的拉取摘要 pull。",
                "examples": [
                    doc_example("查看本次新增数量", "text", "本次新增 {pull.inserted} 条，状态变化 {pull.updated} 条"),
                    doc_example("数据库当前总量", "text", "当前库内 {pull.total} 条事项")
                ]
            }));
            "写入 pull 对象：syncedAt、total、inserted、updated、baseline、insertedIds、changedIds、insertedItems、changedItems。"
        }
        "query" => {
            sections.push(json!({
                "title": "只查询本地数据库并按条件筛选",
                "body": "查询节点的数据内容只读取本地数据库，因此范围、状态和处理人统计稳定可复现；只有选择“当前账号”处理人模式时会读取一次登录账号别名用于身份匹配。范围支持数据库全部、本次拉取新增、本次拉取变化、今天首次入库、今天状态变化、今天已修复；还可按状态、处理人、标题、事项类型和数量上限筛选。输出写入 issues 与 issue，并生成按状态和处理人聚合的 query 摘要，适合全员日报和定期修复存量事项。",
                "examples": [
                    doc_example("今天新增了多少 bug", "html", "<h3>今日新增 · {query.count} 条</h3><p>{query.statuses.new} 条待处理</p>"),
                    doc_example("接入迭代器", "text", "查询范围=本次拉取新增 → 迭代器（issues）→ 修复/通知"),
                    doc_example("按处理人统计", "html", "{{#each issues}}<p>{issue.owner} · {issue.status} · {issue.title}</p>{{/each}}")
                ]
            }));
            "写入 issue、issues 与 query 摘要（total、count、statuses、owners、generatedAt）。"
        }
        "ai" | "http" => {
            sections.push(json!({"title":"外部调用","body":"仅正式执行时发送请求。成功走成功分支，失败走失败分支，未连接失败分支则停止。响应会保存在运行记录中。","examples":[]}));
            "读取 ai 或 http 下的 ok、status、text、data 和 error。"
        }
        "condition" => {
            sections.push(json!({
                "title": "按全部或任一规则分支，支持嵌套条件组",
                "body": "条件命中走“是”，未命中走“否”。设置普通状态名（如 resolved）时保留批量筛选语义；填写 {字段}、字段路径或比较表达式时直接基于任意 JSON 上下文判断，例如 {check.ok}、{issue.status} == resolved、{iteration.number} < 2。原有字段结构保持不变，仅可能过滤 issues。",
                "examples": [
                    doc_example("布尔字段", "text", "{check.ok}"),
                    doc_example("字符串比较", "text", "{issue.status} != resolved"),
                    doc_example("迭代边界", "text", "{iteration.number} < 2"),
                    doc_example("卡片动作分支", "text", "{card.action} == repair")
                ]
            }));
            "保持数据结构，可能过滤 issues。"
        }
        "check" => {
            sections.push(json!({
                "title": "生成稳定的自检报告",
                "body": "无论成功或失败，都输出同一组 check 字段：ok、summary、headline、detail、icon、errors、groups。卡片模板可以直接使用 check.headline 与 check.detail，不必自己拼接错误。",
                "examples": [
                    doc_example("自检卡片正文", "html", "<p><span class='sw-icon'>{check.icon}</span></p><h2>{check.headline}</h2><p>{check.detail}</p>"),
                    doc_example("失败明细 Mermaid/文本", "markdown", "## {check.headline}\n\n{check.detail}\n\n生成时间：{runtime.datetime}")
                ]
            }));
            "写入 check 对象，包含状态、摘要、图标、错误与分组明细。"
        }
        "iterator" => {
            sections.push(json!({
                "title": "逐项执行后续子流程",
                "body": "迭代器读取上下文中的任意数组（默认 issues），沿「每项处理」出口执行后续流程。默认串行，上一项结束后再处理下一项。并行模式每批最多同时处理 4 项，各项从相同的初始上下文开始。遇到审批、交互卡片、Agent、子工作流或嵌套迭代时，按输入顺序继续。全部完成后从「迭代完成」出口继续。迭代时 item/current 指向当前项，iteration.index、number、count、first、last 描述进度；迭代 issues 时 issue 与 issues 会收窄为当前缺陷。流程可以嵌套，也可以在迭代中暂停审批或等待 Agent，恢复后继续当前项。",
                "examples": [
                    doc_example("遍历缺陷", "text", "issues"),
                    doc_example("遍历自检错误", "text", "check.errors"),
                    doc_example("遍历自定义集合", "text", "report.items")
                ]
            }));
            "提供 item、current 与 iteration 上下文；默认串行，可切换为并行。"
        }
        "set" => {
            sections.push(json!({
                "title": "向 JSON 上下文写入任意变量",
                "body": "使用 JSON 对象定义赋值，键支持点分路径，字符串值支持 {字段} 模板。例如 {\"report.title\":\"{issue.id} {issue.title}\",\"retry\":2}。写入后的字段会直接出现在后续节点的 JSON 上下文与模板中。",
                "examples": [
                    doc_example("构造自定义结果", "json", "{\n  \"report.title\": \"{issue.id} {issue.title}\",\n  \"report.owner\": \"{issue.owner}\",\n  \"retry\": 2\n}"),
                    doc_example("记录迭代位置", "json", "{\n  \"progress\": \"{iteration.number}/{iteration.count}\"\n}")
                ]
            }));
            "把配置的 JSON 变量写入开放上下文，返回被修改的字段路径。"
        }
        "workflow" => {
            sections.push(json!({
                "title": "调用并等待另一个工作流",
                "body": "工作流节点把当前完整 JSON 上下文作为输入，启动目标工作流的独立运行，并等待它完成；目标工作流可以正常包含审批、TMM 卡片、拉取、查库、迭代和 Agent 开发。目标工作流结束后，其业务上下文字段会合并回父流程，并写入 workflowCall 摘要（workflowUid、workflowName、taskId、state、message、output、at）。成功或跳过后走「完成」出口，失败走「失败」出口。被调用工作流及其子流程在运行期间不能被其他调用占用，且不能形成循环调用。",
                "examples": [
                    doc_example("读取子流程状态", "text", "子流程 {workflowCall.workflowName} · {workflowCall.state}"),
                    doc_example("读取子流程输出", "text", "{workflowCall.output.repair.output}")
                ]
            }));
            "调用子工作流；完成后合并其业务上下文，并写入 workflowCall 摘要。"
        }
        "sendMessage" => {
            sections.push(json!({
                "title": "发送 TMM 消息",
                "body": "选择会话后发送文本、图片或 @ 消息。文本和 @ 正文支持工作流变量。@ 消息至少选择一位成员，正文可留空。图片需填写执行机器上的 PNG 或 JPEG 文件绝对路径。",
                "examples": [doc_example("文本通知", "text", "{workflow.name} 已运行，时间为 {runtime.datetime}")]
            }));
            "收到发送成功回执后继续下一步，保留上游数据。"
        }
        "send" => {
            sections.push(json!({
                "title": "用变量编写 22 型卡片",
                "body": "发送卡片是独立操作节点，TMM 只是投递渠道。模板正文使用 {字段路径} 插入变量，数组用 {{#each issues}}…{{/each}} 遍历。交互卡片等待回复后只把动作写入 card 对象（action、label、actor、behavior、cardId、at）和 send 摘要，然后统一沿 out 出口继续；发送节点本身不再根据按钮行为结束流程，后续用条件节点按 {card.action} 定义分支，例如 {card.action} == repair 或 {card.action} == timeout。",
                "examples": [
                    doc_example("通用通知 HTML", "html", "<h3>{workflow.name}</h3><p>{runtime.datetime}</p>"),
                    doc_example("命令结果 HTML", "html", "<p>{bash.status} · {bash.exitCode}</p><blockquote>{bash.stdout}</blockquote>"),
                    doc_example("缺陷日报 HTML", "html", "{{#each issues}}<h3>{issue.title}</h3><p>{issue.id} · {issue.status} · {issue.owner}</p><hr>{{/each}}"),
                    doc_example("自检卡片 HTML", "html", "<p><span class='sw-icon'>{check.icon}</span></p><h2>{check.headline}</h2><p>{check.detail}</p><small>{runtime.datetime}</small>")
                ]
            }));
            "不修改业务数据，把上下文渲染为 TMM 卡片并发送。"
        }
        "record" => {
            sections.push(json!({
                "title": "准备 Markdown 记录",
                "body": "记录文本与卡片使用同一套变量。编辑时可实时查看 Markdown 预览；后续接入文件写入时可以直接复用这段模板与数据包。",
                "examples": [
                    doc_example("缺陷记录 Markdown", "markdown", "# {workflow.name} · {runtime.date}\n\n{{#each issues}}## {issue.id} {issue.title}\n\n- 状态：{issue.status}\n- 负责人：{issue.owner}\n- 来源：{issue.url}\n\n{issue.description}\n\n{{/each}}"),
                    doc_example("自检记录 Markdown", "markdown", "# {check.headline}\n\n- 结果：{check.ok}\n- 时间：{runtime.datetime}\n- 任务：{runtime.taskId}\n\n{check.detail}\n")
                ]
            }));
            "不改变业务数据，把渲染后的文本写入本次运行摘要。"
        }
        "prompt" => {
            sections.push(json!({
                "title": "向执行链路注入提示词",
                "body": "提示词节点不调用模型，也不需要选择 Agent 工具。它会结合当前问题生成修复提示词，并追加到 injectPrompt 数组；每项包含 node（节点类型）、id（节点标识）和 prompt（提示词内容）。后续 Agent 开发节点会按顺序消费这些提示词，也会同步更新 prompt 字段供记录与发送节点使用。",
                "examples": []
            }));
            "向 injectPrompt 追加一条提示词记录，并更新 prompt 字符串。"
        }
        "repair" => {
            sections.push(json!({
                "title": "异步开发并在完成后自动续跑",
                "body": "Agent 开发是独立的自成节点，包含自己的模型配置、隔离工作区、双向执行审批与完成回调；TMM 只是审批通信渠道之一，不依赖发送卡片节点。配合迭代器时可以为每一条缺陷依次执行修复并继续后续通知。成功后从「完成」分支继续，失败后从「错误」分支继续。repair.status 为 running、completed 或 error，repair.output 保存执行摘要。",
                "examples": [
                    doc_example("修复记录 Markdown", "markdown", "## {issue.id} {issue.title}\n\n状态：{repair.status}\n\n{repair.output}")
                ]
            }));
            "更新 repair.status 与 repair.output。"
        }
        "transition" => {
            sections.push(json!({
                "title": "更新当前问题状态",
                "body": "迭代中更新当前缺陷；迭代器外且存在多条事项时依次流转整批 issues，适合在一次统一批准后批量执行。成功后同步更新 issue、issues 中的对应项，配置处理人时同时更新 owner。",
                "examples": []
            }));
            "更新 issue.status 与 issues 中对应项，配置处理人时同步更新 owner。"
        }
        "approval" => {
            sections.push(json!({
                "title": "等待人工决定",
                "body": "审批节点暂停当前任务并保留完整 JSON 上下文及迭代位置。通过后走「审批通过」分支，拒绝后走「拒绝」分支；如果拒绝出口没有连线且位于迭代器中，则跳过当前项并继续下一项。审批说明支持 {字段} 模板。",
                "examples": []
            }));
            "保持上下文与迭代栈，不增加字段。"
        }
        "note" => {
            sections.push(json!({
                "title": "写入可读的步骤备注",
                "body": "备注会进入运行轨迹，支持与模板相同的变量写法，便于解释分支或标注处理依据。",
                "examples": [doc_example("备注示例", "text", "处理 {issue.id}，当前状态 {issue.status}")]
            }));
            "不增加数据字段，可把变量渲染成步骤备注。"
        }
        "bash" => {
            sections.push(json!({
                "title": "选择工作目录并执行 Bash 命令",
                "body": "可为每个 Bash 节点选择工作目录。恢复默认后，优先使用绑定项目的目录，未绑定时使用服务端工作目录。命令由服务端 /bin/bash 原样执行，不做 {字段} 模板替换，因此 ${变量}、命令替换和管道等 Bash 语法都可以直接使用。",
                "examples": [
                    doc_example("运行测试并保存输出", "bash", "npm test 2>&1 | tee test.log"),
                    doc_example("按当前事项查询数据", "bash", "printf 'issue=%s\\n' \"$SW_ISSUE_ID\"\ncurl -fsS \"$SW_ISSUE_URL\""),
                ]
            }));
            sections.push(json!({
                "title": "环境变量与分支",
                "body": "可使用 SW_WORKFLOW_NAME、SW_WORKFLOW_SOURCE、SW_WORKFLOW_PROJECT、SW_TASK_ID、SW_EVENT、SW_ISSUE_ID、SW_ISSUE_TITLE、SW_ISSUE_STATUS、SW_ISSUE_URL。退出码为 0 时走「成功」分支；非零退出、启动失败或超时走「失败」分支。结果保存在 bash 对象中，标准输出和标准错误分别最多保留 32 KiB。",
                "examples": [
                    doc_example("在下游记录结果", "markdown", "退出码：{bash.exitCode}\n\n```\n{bash.stdout}\n```")
                ]
            }));
            "写入 bash 对象，包含命令、工作目录、状态、退出码、stdout、stderr、耗时、超时与截断标记。"
        }
        "skip" => {
            sections.push(json!({
                "title": "结束当前分支",
                "body": "跳过节点到此结束，不再执行后续节点。已有数据仍会保留在运行记录中。",
                "examples": []
            }));
            "不增加字段，结束当前分支。"
        }
        _ => "未知节点。",
    };
    if matches!(kind, "send" | "sendMessage" | "record" | "prompt" | "repair" | "bash") {
        tips.push("点击「上游数据」可查看当前节点实际可用的字段、类型、说明与示例 JSON。");
    }
    if matches!(kind, "send" | "sendMessage" | "record") {
        tips.push("旧版 {bug.title}、{bugs[0].title} 与 bug/bugs 循环仍兼容；新模板建议使用 issue/issues。");
        tips.push("布尔字段在模板中显示为「是」或「否」，数组默认用顿号连接。");
    }
    if kind == "issue" {
        tips.push("自动扫描仅处理处理人为当前登录账户或处理人为空的事项；手动选择事项不受此限制。");
        tips.push("迭代器外可直接用 {{#each issues}} 在卡片中展示整批事项，并用一次操作统一批准后续流程。");
    }
    if matches!(kind, "tapdSync" | "jiraSync") {
        tips.push("此节点独立选择已绑定的项目，不改工作流默认项目。同步摘要同时保存在 pull 和对应的 tapdSync 或 jiraSync 中。");
    }
    if matches!(kind, "pull" | "tapdSync" | "jiraSync") {
        tips.push("拉取只更新本地数据库并输出 pull 摘要；要得到 issues，请继续连接查库筛选节点。");
        tips.push("本地不存在的记录记为新增；已存在记录只更新快照并记录状态变化。");
    }
    if kind == "query" {
        tips.push("事项内容和统计只取决于当前本地数据库与筛选配置；“当前账号”模式只额外解析登录账号别名。");
        tips.push("“本次拉取新增”读取上游 pull.insertedIds；“今天状态变化”按数据库观察到变化的时间统计。");
    }
    if kind == "bash" {
        tips.push("Bash 命令拥有服务端工作目录的进程权限，请只配置可信命令。");
        tips.push("命令超时范围为 1 到 600 秒，默认 60 秒；超时会终止整个进程组。");
        tips.push("命令不会替换 {字段} 模板；请使用 $SW_ISSUE_ID、$SW_ITEM 或 $SW_CONTEXT 读取完整 JSON 上下文。");
    }
    if kind == "prompt" {
        tips.push("提示词会沿当前执行分支传递给后续 Agent 开发节点，不会触发模型调用。");
    }
    if kind == "repair" {
        tips.push("节点内选择优先；未选择时回退到应用中的默认 Agent、模型与思考程度。");
    }
    if kind == "iterator" {
        tips.push("路径没有后续连线时，当前项结束。并行时，完成分支保留数组最后一项的普通变量。");
        tips.push("每项失败时优先走该节点的错误出口，未连线则继续下一项。完成后用 {iterationSummary.errorCount} 读取错误项数。");
        tips.push("迭代器内暂停审批或等待 Agent 不会丢失进度，恢复后继续当前项。");
    }
    if kind == "set" {
        tips.push("字符串值会渲染 {字段} 模板，非字符串值按 JSON 原样写入。");
    }
    json!({
        "kind": kind,
        "name": name,
        "summary": format!("{name}的字段、工作方式与模板示例"),
        "output": output,
        "sections": sections,
        "tips": tips,
    })
}

pub fn catalog() -> Value {
    let nodes: BTreeMap<_, _> = graph::CONTRACTS
        .keys()
        .map(|kind| (kind.to_owned(), node_doc(kind)))
        .collect();
    let at = Local::now();
    let mut issue_data = example("issues");
    let mut check_data = example("success");
    issue_data["runtime"]["generatedAt"] = json!(at.timestamp());
    check_data["runtime"]["generatedAt"] = json!(at.timestamp());
    json!({
        "schema": VERSION,
        "nodes": nodes,
        "fields": fields(),
        "examples": {
            "issues": issue_data,
            "check": check_data,
        }
    })
}

pub fn example(scenario: &str) -> Value {
    let flow = Flow {
        name: "Bug 自动巡检".into(),
        source: "tapd".into(),
        project: "示例项目".into(),
        ..Default::default()
    };
    let mut data = base(&flow, "DEMO-TASK", 0, &chrono::Local::now());
    match scenario {
        "success" | "failure" => data["check"] = sample_check(scenario == "success"),
        _ => {
            data["workflow"]["event"] = json!("新增");
            data["workflow"]["issueKey"] = json!("DEMO-1");
            data["issue"] = sample_issue("tapd", "示例项目");
            data["issues"] = json!([sample_issue("tapd", "示例项目")]);
        }
    }
    data
}

pub fn preview(
    work: &Work,
    node_id: Option<&str>,
    source_id: Option<&str>,
    template: Option<&str>,
    scenario: Option<&str>,
) -> Result<Value> {
    let target = if let Some(id) = node_id {
        work.graph.node(id)?
    } else if let Some(id) = source_id {
        work.graph.node(id)?
    } else {
        bail!("请选择要预览的节点");
    };
    let contexts = work.graph.contexts()?;
    let ctx = &contexts[target.id.as_str()];
    let (ordered, immediate) = ordered_nodes(&work.graph, &contexts, &target.id, source_id);
    let at = Local::now();
    let mut input_data = base(&work.flow, "PREVIEW-TASK", 0, &at);
    let success = scenario != Some("failure");
    for node in &ordered {
        if graph::CONTRACTS[&node.kind].provides.is_subset(&ctx.input) {
            apply_sample(&work.flow, &mut input_data, node, success);
        }
    }
    if ctx.input.contains("iterationSummary") {
        let total = input_data["issues"].as_array().map_or(0, Vec::len);
        input_data["iterationSummary"] = json!({"total":total, "errorCount":usize::from(!success && total > 0)});
    }
    let mut output_data = input_data.clone();
    apply_sample(&work.flow, &mut output_data, target, success);
    let produced = if target.kind == "condition" && target.text.trim().is_empty() {
        json!({})
    } else {
        produced_snapshot(&target.kind, &target.text, &input_data, &output_data)
    };
    let produces = node_produces(&target.kind, &target.text)
        && (target.kind == "timer"
            || produced
                .as_object()
                .is_some_and(|value| !value.is_empty()));
    let output_fields = fields_for(&ctx.output);
    let produced_fields: Vec<Value> = if produces {
        let keys: BTreeSet<&str> = produced
            .as_object()
            .into_iter()
            .flat_map(|value| value.keys().map(String::as_str))
            .collect();
        output_fields
            .iter()
            .filter(|field| {
                field["path"]
                    .as_str()
                    .and_then(|path| path.split('.').next())
                    .is_some_and(|key| keys.contains(key))
            })
            .cloned()
            .collect()
    } else {
        Vec::new()
    };
    let mut card = Value::Null;
    if let Some(text) = template
        && target.kind == "send"
    {
        ensure!(text.len() < 8000, "卡片配置过长");
        card = cards::preview_with_data(text, &input_data)
            .unwrap_or_else(|error| json!({"error": error.to_string()}));
    }
    let mut template_result = Value::Null;
    if let Some(text) = template
        && matches!(target.kind.as_str(), "record" | "note" | "sendMessage")
    {
        ensure!(text.len() < 10000, "模板内容过长");
        let rendered = if target.kind == "sendMessage" {
            messages::preview(text, &input_data)
        } else {
            render_template(text, &input_data, None)
        };
        template_result = match rendered {
            Ok(rendered) => json!({"text": text, "rendered": rendered}),
            Err(error) => json!({"text": text, "rendered": "", "error": error.to_string()}),
        };
    }
    Ok(json!({
        "schema": VERSION,
        "node": {"id": target.id, "kind": target.kind, "name": node_name(&target.kind)},
        "connectedFrom": source_id,
        "inputs": {
            "nodes": immediate.iter().map(|node| json!({
                "id": node.id,
                "kind": node.kind,
                "name": node_name(&node.kind),
            })).collect::<Vec<_>>(),
            "chain": ordered.iter().map(|node| node.kind.clone()).collect::<Vec<_>>(),
            "fields": fields_for(&ctx.input),
            "data": input_data,
        },
        "outputs": {
            "produces": produces,
            "fields": produced_fields,
            "data": if produces { produced } else { json!({}) },
        },
        "context": {
            "fields": output_fields,
            "data": output_data,
        },
        "card": card,
        "template": template_result,
        "docs": node_doc(&target.kind),
    }))
}

fn path_parts(path: &str) -> Result<Vec<String>> {
    let mut parts: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut chars = path.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '.' => {
                if current.is_empty() {
                    ensure!(
                        parts
                            .last()
                            .is_some_and(|part| part.chars().all(|c| c.is_ascii_digit())),
                        "变量路径格式错误：{path}"
                    );
                } else {
                    parts.push(std::mem::take(&mut current));
                }
            }
            '[' => {
                if !current.is_empty() {
                    parts.push(std::mem::take(&mut current));
                }
                let mut index = String::new();
                for next in chars.by_ref() {
                    if next == ']' {
                        break;
                    }
                    index.push(next);
                }
                ensure!(
                    !index.is_empty() && index.chars().all(|c| c.is_ascii_digit()),
                    "数组下标必须是数字：{path}"
                );
                parts.push(index);
            }
            ']' => bail!("变量路径格式错误：{path}"),
            _ if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' => current.push(ch),
            _ => bail!("变量路径包含不支持的字符：{path}"),
        }
    }
    if !current.is_empty() {
        parts.push(current);
    }
    ensure!(!parts.is_empty(), "变量名不能为空");
    Ok(parts)
}

fn legacy_check_bug(check: &Value) -> Value {
    let ok = check["ok"] == true;
    let errors = strings(&check["errors"]);
    let summary = text(&check["summary"]);
    let description = if ok { summary } else { errors.join("\n") };
    normalize_bug(&json!({
        "id": "selfcheck",
        "source": "workflow",
        "project": "SuperWorkflow",
        "title": if ok { "应用自检通过" } else { "应用自检发现异常" },
        "description": description,
        "status": if ok { "ok" } else { "error" },
        "owner": "",
        "reporter": "SuperWorkflow",
        "priority": if ok { "normal" } else { "high" },
        "severity": if ok { "normal" } else { "serious" },
        "assets": [],
        "url": "",
        "event": "自检",
    }))
}

fn legacy_issues(data: &Value) -> Vec<Value> {
    let issues: Vec<Value> = data["issues"]
        .as_array()
        .into_iter()
        .flatten()
        .map(normalized_item)
        .collect();
    if issues.is_empty() && data["check"].is_object() {
        vec![legacy_check_bug(&data["check"])]
    } else {
        issues
    }
}

fn lookup(mut value: &Value, parts: &[String]) -> Result<Value> {
    for part in parts {
        if value.is_null() {
            return Ok(Value::Null);
        }
        if let Ok(index) = part.parse::<usize>() {
            value = value
                .as_array()
                .context("变量下标只能用于数组")?
                .get(index)
                .unwrap_or(&Value::Null);
        } else {
            value = value
                .as_object()
                .with_context(|| format!("{} 不是对象", part))?
                .get(part)
                .with_context(|| format!("未知变量字段 {part}"))?;
        }
    }
    Ok(value.clone())
}

fn value_text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(value) => value.clone(),
        Value::Number(value) => value.to_string(),
        Value::Bool(value) => {
            if *value {
                "是".to_owned()
            } else {
                "否".to_owned()
            }
        }
        Value::Array(values) => values
            .iter()
            .map(value_text)
            .filter(|value| !value.is_empty())
            .collect::<Vec<_>>()
            .join("、"),
        Value::Object(_) => serde_json::to_string(value).unwrap_or_default(),
    }
}

pub fn resolve_expr(expr: &str, data: &Value, current: Option<&Value>) -> Result<Value> {
    if matches!(expr, "date" | "time" | "datetime" | "weekday") {
        return Ok(data["runtime"][expr].clone());
    }
    if expr == "count" {
        return Ok(json!(data["issues"].as_array().map_or(0, Vec::len)));
    }
    if let Some(current) = current
        && (expr == "bug"
            || expr == "issue"
            || expr.starts_with("bug.")
            || expr.starts_with("issue."))
    {
        if expr == "bug" || expr == "issue" {
            return Ok(current.clone());
        }
        let key = expr.split_once('.').map(|(_, key)| key).unwrap_or_default();
        return lookup(current, &path_parts(key)?);
    }
    if expr == "bug" {
        if data["issue"].is_object() {
            return Ok(data["issue"].clone());
        }
        if data["check"].is_object() {
            return Ok(legacy_check_bug(&data["check"]));
        }
        return Ok(Value::Null);
    }
    if expr.starts_with("bug.") {
        let key = expr.split_once('.').map(|(_, key)| key).unwrap_or_default();
        let root = if data["issue"].is_object() {
            data["issue"].clone()
        } else if data["check"].is_object() {
            legacy_check_bug(&data["check"])
        } else {
            Value::Null
        };
        return lookup(&root, &path_parts(key)?);
    }
    if expr == "bugs" || expr.starts_with("bugs[") {
        let mut parts = path_parts(expr)?;
        let items = legacy_issues(data);
        if parts.len() == 1 {
            return Ok(json!(items));
        }
        ensure!(parts[0] == "bugs", "变量路径格式错误");
        parts[0] = "issues".into();
        let root = json!({"issues": items});
        return lookup(&root, &parts);
    }
    lookup(data, &path_parts(expr)?)
}

pub fn validate_expr(expr: &str) -> Result<()> {
    let expr = expr.trim().trim_matches(|c| c == '{' || c == '}');
    ensure!(!expr.is_empty(), "表达式不能为空");
    ensure!(expr.len() <= 256, "表达式过长");
    path_parts(expr)?;
    Ok(())
}

pub fn iterable(data: &Value, expr: &str) -> Result<Vec<Value>> {
    let expr = expr.trim().trim_matches(|c| c == '{' || c == '}');
    if expr.is_empty() || expr == "issues" {
        let items = data["issues"].as_array().cloned().unwrap_or_default();
        return Ok(items.into_iter().map(|item| normalized_item(&item)).collect());
    }
    if expr == "bugs" {
        return Ok(legacy_issues(data));
    }
    let value = resolve_expr(expr, data, None)?;
    value
        .as_array()
        .cloned()
        .with_context(|| format!("{expr} 不是可遍历的数组"))
}

pub fn parse_assignments(text: &str) -> Result<Value> {
    if text.trim().is_empty() {
        return Ok(json!({}));
    }
    let value: Value = serde_json::from_str(text).context("变量配置必须是 JSON 对象")?;
    let map = value.as_object().context("变量配置必须是 JSON 对象")?;
    for key in map.keys() {
        let parts = path_parts(key)?;
        ensure!(
            parts.iter().all(|part| part.parse::<usize>().is_err()),
            "赋值路径不能使用数组下标：{key}"
        );
    }
    Ok(value)
}

pub fn render_value(value: &Value, data: &Value, remaining: &mut usize) -> Result<Value> {
    match value {
        Value::String(text) => {
            let result = render_template(text, data, None)?;
            *remaining = remaining
                .checked_sub(result.len())
                .context("变量展开超过 8 MiB")?;
            Ok(Value::String(result))
        }
        Value::Array(items) => Ok(Value::Array(
            items
                .iter()
                .map(|item| render_value(item, data, remaining))
                .collect::<Result<Vec<_>>>()?,
        )),
        Value::Object(map) => {
            let mut out = serde_json::Map::new();
            for (key, value) in map {
                out.insert(key.clone(), render_value(value, data, remaining)?);
            }
            Ok(Value::Object(out))
        }
        _ => Ok(value.clone()),
    }
}

fn assign_path(data: &mut Value, parts: &[String], value: Value) -> Result<()> {
    let Some((head, tail)) = parts.split_first() else {
        bail!("赋值路径不能为空");
    };
    let object = data.as_object_mut().context("上下文不是 JSON 对象")?;
    if tail.is_empty() {
        object.insert(head.clone(), value);
        return Ok(());
    }
    let next = object
        .entry(head.clone())
        .or_insert_with(|| json!({}));
    if !next.is_object() {
        *next = json!({});
    }
    assign_path(next, tail, value)
}

pub fn apply_assignments(data: &mut Value, assignments: &Value) -> Result<Vec<String>> {
    let map = assignments
        .as_object()
        .context("变量配置必须是 JSON 对象")?;
    let mut changed = Vec::new();
    let mut remaining = 8 * 1024 * 1024;
    for (path, value) in map {
        let rendered = render_value(value, data, &mut remaining)?;
        assign_path(data, &path_parts(path)?, rendered)?;
        changed.push(path.clone());
    }
    Ok(changed)
}

const TEMPLATE_LIMIT: usize = 256 * 1024;

fn append_text(out: &mut String, text: &str) -> Result<()> {
    ensure!(
        out.len() + text.len() <= TEMPLATE_LIMIT,
        "模板展开超过 256 KiB"
    );
    out.push_str(text);
    Ok(())
}

fn interpolate_into(
    out: &mut String,
    text: &str,
    data: &Value,
    current: Option<&Value>,
) -> Result<()> {
    let mut rest = text;
    while let Some((prefix, body)) = rest.split_once('{') {
        append_text(out, prefix)?;
        let (expr, tail) = body.split_once('}').context("变量缺少右括号")?;
        ensure!(!expr.trim().is_empty(), "变量名不能为空");
        append_text(out, &value_text(&resolve_expr(expr.trim(), data, current)?))?;
        rest = tail;
    }
    append_text(out, rest)
}

pub fn interpolate(text: &str, data: &Value, current: Option<&Value>) -> Result<String> {
    let mut out = String::new();
    interpolate_into(&mut out, text, data, current)?;
    Ok(out)
}

fn operand(raw: &str, data: &Value, left: bool) -> Result<Value> {
    let text = raw.trim();
    if text.starts_with('{') && text.ends_with('}') {
        let expr = &text[1..text.len() - 1];
        return resolve_expr(expr.trim(), data, None);
    }
    if left && (text.contains('.') || text.contains('[')) {
        return resolve_expr(text, data, None);
    }
    let unquoted = if text.len() >= 2 && (text.starts_with('"') && text.ends_with('"'))
        || text.len() >= 2 && (text.starts_with('\'') && text.ends_with('\''))
    {
        &text[1..text.len() - 1]
    } else {
        text
    };
    match unquoted {
        "true" => Ok(json!(true)),
        "false" => Ok(json!(false)),
        "null" => Ok(Value::Null),
        _ => {
            if let Ok(number) = unquoted.parse::<i64>() {
                Ok(json!(number))
            } else if let Ok(number) = unquoted.parse::<f64>() {
                Ok(json!(number))
            } else {
                Ok(json!(unquoted))
            }
        }
    }
}

fn numeric(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(value) => value.as_f64().is_some_and(|value| value != 0.0),
        Value::String(value) => !value.is_empty() && value != "false" && value != "0",
        Value::Array(value) => !value.is_empty(),
        Value::Object(value) => !value.is_empty(),
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Rule {
    Group {
        join: String,
        rules: Vec<Rule>,
    },
    Test {
        path: String,
        op: String,
        value: String,
    },
}
impl Rule {
    fn check(&self, data: Option<&Value>, depth: usize) -> Result<bool> {
        ensure!(depth <= 8, "条件嵌套超过 8 层");
        match self {
            Self::Group { join, rules } => {
                ensure!(
                    matches!(join.as_str(), "all" | "any") && !rules.is_empty(),
                    "请配置条件组"
                );
                let all = join == "all";
                for rule in rules {
                    if rule.check(data, depth + 1)? != all && data.is_some() {
                        return Ok(!all);
                    }
                }
                Ok(all)
            }
            Self::Test { path, op, value } => {
                let path = path.trim();
                let path = path.strip_prefix('{').and_then(|p| p.strip_suffix('}')).unwrap_or(path).trim();
                validate_expr(path)?;
                path_parts(path)?;
                let pattern = if op == "regex" {
                    Some(
                        regex::RegexBuilder::new(value)
                            .size_limit(1048576)
                            .build()
                            .context("正则表达式无效或过大")?,
                    )
                } else {
                    None
                };
                ensure!(
                    matches!(
                        op.as_str(),
                        "empty"
                            | "filled"
                            | "contains"
                            | "regex"
                            | "=="
                            | "!="
                            | ">"
                            | "<"
                            | ">="
                            | "<="
                    ),
                    "未知比较方式"
                );
                let Some(data) = data else { return Ok(false) };
                let left = resolve_expr(path, data, None)?;
                let empty = left.is_null()
                    || left.as_str().is_some_and(str::is_empty)
                    || left.as_array().is_some_and(Vec::is_empty)
                    || left.as_object().is_some_and(serde_json::Map::is_empty);
                if let Some(regex) = pattern {
                    return Ok(regex.is_match(&value_text(&left)));
                }
                if op == "empty" {
                    return Ok(empty);
                }
                if op == "filled" {
                    return Ok(!empty);
                }
                let right = operand(value, data, false)?;
                let equal = |x: &Value| *x == right || value_text(x) == value_text(&right);
                Ok(match op.as_str() {
                    "contains" => left.as_array().map_or_else(
                        || value_text(&left).contains(&value_text(&right)),
                        |a| a.iter().any(equal),
                    ),
                    "==" => equal(&left),
                    "!=" => !equal(&left),
                    _ => {
                        let (Some(a), Some(b)) = (numeric(&left), numeric(&right)) else {
                            return Ok(false);
                        };
                        match op.as_str() {
                            ">" => a > b,
                            "<" => a < b,
                            ">=" => a >= b,
                            _ => a <= b,
                        }
                    }
                })
            }
        }
    }
}
pub fn validate_rules(text: &str) -> Result<()> {
    if let Some(raw) = text.trim().strip_prefix("rules:") {
        serde_json::from_str::<Rule>(raw)?.check(None, 0)?;
    }
    Ok(())
}

#[test]
fn grouped_rules() {
    let data = json!({"x":3,"tags":["bug"],"title":"UI-12"});
    let text = r#"rules:{"join":"all","rules":[{"path":"x","op":">=","value":"3"},{"join":"any","rules":[{"path":"tags","op":"contains","value":"x"},{"path":"title","op":"regex","value":"^UI-[0-9]+$"}]}]}"#;
    validate_rules(text).unwrap();
    assert_eq!(evaluate_condition(&text.replace(r#""x""#,r#""{x}""#), &data).unwrap(), Some(true));
    assert_eq!(evaluate_condition(text, &data).unwrap(), Some(true));
    assert_eq!(
        evaluate_condition(&text.replace("^UI", "^API"), &data).unwrap(),
        Some(false)
    );
    assert!(validate_rules(&text.replace("^UI", "[")).is_err());
}

pub fn evaluate_condition(text: &str, data: &Value) -> Result<Option<bool>> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    if let Some(raw) = text.strip_prefix("rules:") {
        return Ok(Some(serde_json::from_str::<Rule>(raw)?.check(Some(data), 0)?));
    }
    for operator in ["==", "!=", ">=", "<=", ">", "<"] {
        if let Some((left, right)) = text.split_once(operator) {
            let left = operand(left, data, true)?;
            let right = operand(right, data, false)?;
            let result = match operator {
                "==" => left == right || value_text(&left) == value_text(&right),
                "!=" => left != right && value_text(&left) != value_text(&right),
                ">" | ">=" | "<" | "<=" => {
                    let (Some(a), Some(b)) = (numeric(&left), numeric(&right)) else {
                        return Ok(Some(false));
                    };
                    match operator {
                        ">" => a > b,
                        ">=" => a >= b,
                        "<" => a < b,
                        "<=" => a <= b,
                        _ => false,
                    }
                }
                _ => false,
            };
            return Ok(Some(result));
        }
    }
    if (text.starts_with('{') && text.ends_with('}'))
        || text.contains('.')
        || text.contains('[')
    {
        let value = operand(text, data, true)?;
        return Ok(Some(truthy(&value)));
    }
    Ok(None)
}

pub fn find_each(text: &str) -> Option<(usize, usize, String, String)> {
    let start = text.find("{{#each ")?;
    let after_name = start + "{{#each ".len();
    let end_name = text[after_name..].find("}}")? + after_name;
    let name = text[after_name..end_name].trim().to_owned();
    let mut depth = 1usize;
    let mut cursor = end_name + 2;
    while cursor < text.len() {
        let next_open = text[cursor..].find("{{#each ").map(|i| cursor + i);
        let next_close = text[cursor..].find("{{/each}}").map(|i| cursor + i);
        match (next_open, next_close) {
            (Some(open), Some(close)) if open < close => {
                depth += 1;
                cursor = open + "{{#each ".len();
            }
            (_, Some(close)) => {
                depth -= 1;
                if depth == 0 {
                    return Some((start, close, name, text[end_name + 2..close].to_owned()));
                }
                cursor = close + "{{/each}}".len();
            }
            _ => return None,
        }
    }
    None
}

pub fn array_items(data: &Value, name: &str) -> Result<Vec<Value>> {
    let value = if name == "bugs" {
        json!(legacy_issues(data))
    } else if name == "issues" {
        json!(
            data["issues"]
                .as_array()
                .into_iter()
                .flatten()
                .map(normalized_item)
                .collect::<Vec<_>>()
        )
    } else {
        resolve_expr(name, data, None)?
    };
    value
        .as_array()
        .cloned()
        .with_context(|| format!("{name} 不是可遍历的数组"))
}

pub fn render_template(text: &str, data: &Value, current: Option<&Value>) -> Result<String> {
    fn render(
        out: &mut String,
        mut text: &str,
        data: &Value,
        current: Option<&Value>,
        depth: usize,
        remaining: &mut usize,
    ) -> Result<()> {
        ensure!(depth <= 16, "模板循环嵌套过深");
        while let Some((start, close, name, body)) = find_each(text) {
            interpolate_into(out, &text[..start], data, current)?;
            let items = array_items(data, &name)?;
            *remaining = remaining
                .checked_sub(items.len())
                .context("模板循环超过 4096 次")?;
            for item in &items {
                render(out, &body, data, Some(item), depth + 1, remaining)?;
            }
            text = &text[close + "{{/each}}".len()..];
        }
        ensure!(
            !text.contains("{{#each ") && !text.contains("{{/each}}"),
            "each 循环缺少开始或结束标记"
        );
        interpolate_into(out, text, data, current)
    }
    let mut out = String::new();
    render(&mut out, text, data, current, 0, &mut 4096)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_limits_are_shared_across_iterations() {
        let data = json!({"values":[1,2,3], "long":"x".repeat(TEMPLATE_LIMIT / 2)});
        assert!(render_template("{{#each values}}{long}{{/each}}", &data, None).is_err());
        assert!(interpolate("{long}{long}x", &data, None).is_err());
        assert!(interpolate("{long}{long}", &data, None).is_ok());
    }

    #[test]
    fn issue_shape_is_stable_across_sources() {
        let tapd = normalize_bug(
            &json!({"id": 12, "title": "标题", "assets": ["a.png"], "extra": "drop"}),
        );
        let jira = normalize_bug(&json!({"id": "J-1", "title": "标题", "description": null}));
        let keys = |value: &Value| {
            value
                .as_object()
                .unwrap()
                .keys()
                .cloned()
                .collect::<Vec<_>>()
        };
        assert_eq!(keys(&tapd), keys(&jira));
        assert_eq!(tapd["id"], "12");
        assert_eq!(tapd["assets"], json!(["a.png"]));
        assert!(jira["description"].as_str().unwrap().is_empty());
        assert!(tapd.get("extra").is_none());
    }

    #[test]
    fn canonical_and_legacy_variables_render() {
        let flow = Flow {
            name: "巡检".into(),
            source: "tapd".into(),
            project: "P1".into(),
            ..Default::default()
        };
        let bug =
            json!({"id":"B-1","title":"刷新失败","status":"new","owner":"小林","assets":["a.png"]});
        let check = json!({"ok":false,"summary":"发现异常","errors":["TMM 未连接"]});
        let data = normalize(
            &flow,
            "task-1",
            0,
            "新增",
            &bug,
            &[bug.clone()],
            &check,
            "修复它",
            &[],
            "completed",
            "ok",
            &Value::Null,
        );
        assert_eq!(
            render_template(
                "{{#each issues}}{issue.id}:{issue.title};{{/each}}",
                &data,
                None
            )
            .unwrap(),
            "B-1:刷新失败;"
        );
        assert_eq!(
            render_template("{{#each bugs}}{bug.id}:{bug.owner};{{/each}}", &data, None).unwrap(),
            "B-1:小林;"
        );
        assert_eq!(
            render_template("{issues[0].title} / {workflow.source}", &data, None).unwrap(),
            "刷新失败 / tapd"
        );
        assert_eq!(
            interpolate("{workflow.name} / {issue.status}", &data, None).unwrap(),
            "巡检 / new"
        );
        assert!(interpolate("{issue.missing}", &data, None).is_err());
    }

    #[test]
    fn normalize_exposes_injected_prompts_with_node_metadata() {
        let flow = Flow::default();
        let inject = vec![json!({
            "node": "prompt",
            "id": "prompt-1",
            "prompt": "先补充回归测试"
        })];
        let data = normalize(
            &flow,
            "task-1",
            0,
            "",
            &Value::Null,
            &[],
            &Value::Null,
            "",
            &inject,
            "idle",
            "",
            &Value::Null,
        );
        assert_eq!(data["injectPrompt"][0]["node"], "prompt");
        assert_eq!(data["injectPrompt"][0]["id"], "prompt-1");
        assert_eq!(data["injectPrompt"][0]["prompt"], "先补充回归测试");
        assert_eq!(data["prompt"], "先补充回归测试");
    }

    #[test]
    fn check_template_uses_normalized_report() {
        let flow = Flow::default();
        let mut data = base(&flow, "t", 0, &chrono::Local::now());
        data["check"] = sample_check(false);
        assert_eq!(
            render_template("{check.icon} {check.headline} {check.detail}", &data, None).unwrap(),
            "⚠️ 系统自检发现 2 项异常 消息通知 · TMM IM：登录已过期，请重新连接\n编程工具 · Codex：尚未验证模型"
        );
        assert_eq!(
            render_template("{{#each bugs}}{bug.status}{{/each}}", &data, None).unwrap(),
            "error"
        );
        assert_eq!(array_items(&data, "issues").unwrap().len(), 0);
    }

    #[test]
    fn preview_exposes_producer_fields_and_markdown() {
        let flow = Flow {
            name: "日报".into(),
            source: "tapd".into(),
            project: "P1".into(),
            ..Default::default()
        };
        let graph = Graph {
            nodes: vec![
                graph::Node {
                    id: "i".into(),
                    kind: "issue".into(),
                    x: 0.,
                    y: 0.,
                    text: String::new(),
                    owner: String::new(),
                    agent: String::new(),
                    model: String::new(),
                    effort: String::new(),
                    policy: graph::NodePolicy::default(),
                    timeout: None,
                    parallel: false,
                    cwd: String::new(),
                },
                graph::Node {
                    id: "r".into(),
                    kind: "record".into(),
                    x: 0.,
                    y: 0.,
                    text: String::new(),
                    owner: String::new(),
                    agent: String::new(),
                    model: String::new(),
                    effort: String::new(),
                    policy: graph::NodePolicy::default(),
                    timeout: None,
                    parallel: false,
                    cwd: String::new(),
                },
            ],
            edges: vec![graph::Edge {
                source: "i".into(),
                target: "r".into(),
                port: "out".into(),
            }],
        };
        let work = Work {
            uid: "w".into(),
            flow,
            graph,
            ..Default::default()
        };
        let result = preview(
            &work,
            Some("r"),
            None,
            Some("# {issue.title}\n{{#each issues}}{issue.status}{{/each}}"),
            None,
        )
        .unwrap();
        assert_eq!(result["inputs"]["data"]["issue"]["id"], "DEMO-1");
        assert_eq!(
            result["inputs"]["fields"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f["path"] == "issue.title"),
            true
        );
        assert_eq!(result["template"]["rendered"], "# 会话列表没有刷新\nnew");
    }

    #[test]
    fn transition_preview_updates_status_and_owner() {
        let flow = Flow {
            source: "tapd".into(),
            project: "P1".into(),
            ..Default::default()
        };
        let graph = Graph {
            nodes: vec![
                serde_json::from_value(json!({
                    "id":"i","kind":"issue","x":0,"y":0,"text":""
                }))
                .unwrap(),
                serde_json::from_value(json!({
                    "id":"t","kind":"transition","x":0,"y":0,
                    "text":"resolved","owner":"郭俊宏"
                }))
                .unwrap(),
            ],
            edges: vec![graph::Edge {
                source: "i".into(),
                target: "t".into(),
                port: "out".into(),
            }],
        };
        let work = Work {
            uid: "w".into(),
            flow,
            graph,
            ..Default::default()
        };
        let result = preview(&work, Some("t"), None, None, None).unwrap();
        assert_eq!(result["outputs"]["data"]["issue"]["status"], "resolved");
        assert_eq!(result["outputs"]["data"]["issue"]["owner"], "郭俊宏");
        assert_eq!(result["outputs"]["data"]["issues"][0]["status"], "resolved");
        assert_eq!(result["outputs"]["data"]["issues"][0]["owner"], "郭俊宏");
    }

    #[test]
    fn preview_exposes_input_output_and_context_for_every_node() {
        let flow = Flow {
            source: "tapd".into(),
            project: "P1".into(),
            ..Default::default()
        };
        let graph: Graph = serde_json::from_value(json!({
            "nodes": [
                {"id":"q","kind":"query","x":0,"y":0,"text":"{}"},
                {"id":"n","kind":"note","x":260,"y":0,"text":""}
            ],
            "edges": [{"source":"q","target":"n","port":"out"}]
        }))
        .unwrap();
        let work = Work {
            uid: "w".into(),
            flow,
            graph,
            ..Default::default()
        };
        let query = preview(&work, Some("q"), None, None, None).unwrap();
        assert_eq!(query["outputs"]["produces"], true);
        assert_eq!(query["outputs"]["data"]["query"]["count"], 2);
        assert_eq!(query["outputs"]["data"]["issues"].as_array().unwrap().len(), 2);
        assert_eq!(query["context"]["data"]["issue"]["id"], "DEMO-1");
        assert!(
            query["outputs"]["fields"]
                .as_array()
                .unwrap()
                .iter()
                .any(|field| field["path"] == "query.count")
        );

        let note = preview(&work, Some("n"), None, None, None).unwrap();
        assert_eq!(note["outputs"]["produces"], false);
        assert_eq!(note["outputs"]["data"], json!({}));
        assert_eq!(note["outputs"]["fields"], json!([]));
        assert_eq!(note["inputs"]["data"]["issues"].as_array().unwrap().len(), 2);
        assert_eq!(note["context"]["data"]["issues"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn docs_cover_all_node_kinds() {
        let catalog = catalog();
        for kind in [
            "timer",
            "issue",
            "pull",
            "tapdSync",
            "jiraSync",
            "query",
            "condition",
            "check",
            "iterator",
            "approval",
            "repair",
            "prompt",
            "set",
            "workflow",
            "note",
            "transition",
            "send",
            "sendMessage",
            "record",
            "skip",
            "bash",
        ] {
            assert_eq!(catalog["nodes"][kind]["kind"], kind);
            assert!(catalog["nodes"][kind]["sections"].as_array().unwrap().len() > 0);
        }
    }

    #[test]
    fn bash_preview_exposes_execution_output() {
        let graph: Graph = serde_json::from_value(json!({
            "nodes": [
                {"id":"t","kind":"timer","x":0,"y":0},
                {"id":"sh","kind":"bash","x":200,"y":0,"text":"npm test","timeout":30}
            ],
            "edges": [
                {"source":"t","target":"sh","port":"out"}
            ]
        }))
        .unwrap();
        let work = Work {
            graph,
            ..Default::default()
        };
        let success = preview(&work, Some("sh"), None, None, None).unwrap();
        assert_eq!(success["outputs"]["data"]["bash"]["status"], "success");
        assert_eq!(success["outputs"]["data"]["bash"]["exitCode"], 0);
        assert!(
            success["outputs"]["fields"]
                .as_array()
                .unwrap()
                .iter()
                .any(|field| field["path"] == "bash.stdout")
        );
        let failure = preview(&work, Some("sh"), None, None, Some("failure")).unwrap();
        assert_eq!(failure["outputs"]["data"]["bash"]["status"], "error");
        assert_eq!(failure["outputs"]["data"]["bash"]["exitCode"], 1);
    }

    #[test]
    fn data_diff_tracks_changed_fields_without_timestamp_noise() {
        let before = json!({
            "workflow": {"event": "", "project": "P1"},
            "runtime": {"generatedAt": 100},
            "issue": null,
            "issues": [],
        });
        let after = json!({
            "workflow": {"event": "新增", "project": "P1"},
            "runtime": {"generatedAt": 101},
            "issue": {"id": "BUG-1", "status": "new"},
            "issues": [{"id": "BUG-1", "status": "new"}],
        });
        let delta = diff(&before, &after);
        assert_eq!(delta["added"], json!(["issue"]));
        assert_eq!(delta["changed"], json!(["issues", "workflow.event"]));
        assert_eq!(delta["removed"], json!([]));
    }

    #[test]
    fn open_context_preserves_custom_json_and_assigns_nested_paths() {
        let flow = Flow {
            name: "开放上下文".into(),
            ..Default::default()
        };
        let mut data = json!({
            "issue": {"id":"BUG-1","title":"原始标题"},
            "issues": [{"id":"BUG-1","title":"原始标题"}],
            "custom": {"keep": true, "count": 7}
        });
        refresh_context(&mut data, &flow, "task-open", 10, "新增");
        assert_eq!(data["custom"], json!({"keep": true, "count": 7}));
        assert_eq!(data["schema"], VERSION);
        assert_eq!(data["pipeline"]["status"], "running");
        let assignments = parse_assignments(
            r#"{"report.title":"{issue.id} {issue.title}","report.meta.owner":"{custom.count}"}"#,
        )
        .unwrap();
        apply_assignments(&mut data, &assignments).unwrap();
        assert_eq!(data["report"]["title"], "BUG-1 原始标题");
        assert_eq!(data["report"]["meta"]["owner"], "7");
        refresh_context(&mut data, &flow, "task-open", 10, "");
        assert_eq!(data["report"]["title"], "BUG-1 原始标题");
        assert_eq!(data["custom"]["keep"], true);
        assert_eq!(evaluate_condition("BUG-1", &data).unwrap(), None);
        assert_eq!(
            evaluate_condition("{issue.id} == BUG-1", &data).unwrap(),
            Some(true)
        );
        assert_eq!(
            evaluate_condition("{custom.count} >= 7", &data).unwrap(),
            Some(true)
        );
        assert_eq!(
            evaluate_condition("{custom.keep}", &data).unwrap(),
            Some(true)
        );
    }
}
