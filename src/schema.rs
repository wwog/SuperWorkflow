use super::*;
use chrono::{Datelike, Local};
use std::collections::{BTreeMap, BTreeSet, HashSet};

pub const VERSION: &str = "superworkflow.node-data/1";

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
    })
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
    if before == after || path == "runtime.generatedAt" {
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
            {"id":"cli","name":"编程工具","hint":"Codex 可用","ok":true,"items":[{"id":"codex","kind":"codex","name":"Codex CLI","ok":true,"message":"模型已验证","to":"codex"}]}
        ])
    } else {
        json!([
            {"id":"im","name":"消息通知","hint":"TMM 可用","ok":false,"items":[{"id":"im","kind":"im","name":"TMM IM","ok":false,"message":"登录已过期，请重新连接","to":"im"}]},
            {"id":"cli","name":"编程工具","hint":"Codex 可用","ok":false,"items":[{"id":"codex","kind":"codex","name":"Codex CLI","ok":false,"message":"尚未验证模型","to":"codex"}]}
        ])
    };
    normalize_check(&json!({
        "ok": success,
        "checked": now(),
        "summary": if success {
            "看板、项目目录、TMM 和 Codex CLI 均已就绪"
        } else {
            "发现 2 项异常"
        },
        "errors": if success { json!([]) } else { json!(["消息通知 · TMM IM：登录已过期，请重新连接", "编程工具 · Codex CLI：尚未验证模型"]) },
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
                "body": "从 TAPD 或 Jira 读取匹配事件后，服务端会补齐固定字段：id、title、description、status、owner、assets 等。自动扫描只处理负责人为当前登录账户或未分配负责人的事项；下游不需要判断看板品牌，字段始终为同一结构。",
                "examples": [
                    doc_example("直接引用当前问题", "text", "{issue.id} · {issue.title}"),
                    doc_example("遍历全部问题", "html", "{{#each issues}}<h3>{issue.title}</h3><p>{issue.owner}</p>{{/each}}")
                ]
            }));
            "写入 issue（当前问题）与 issues（问题列表），并保留事件原因。"
        }
        "condition" => {
            sections.push(json!({
                "title": "只改变流程分支",
                "body": "条件命中走“是”，未命中走“否”。若在设置中填写目标状态，会把 issues 筛成匹配项；原有字段结构保持不变。",
                "examples": []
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
        "send" => {
            sections.push(json!({
                "title": "用变量编写 22 型卡片",
                "body": "可直接接在触发器、Bash 或任意有出口的节点后。模板正文使用 {字段路径} 插入变量。数组用 {{#each issues}}…{{/each}} 遍历，循环内用 {issue.title}。变量会按纯文本转义，不能注入脚本。",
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
                "body": "可在节点内独立选择 Agent、模型与思考程度；应用中的配置仅作为默认值。Agent 会消费上游修复提示词节点注入到 injectPrompt 的内容，在独立 Git worktree 中开发、测试并自动合并，不占用工作流扫描过程。成功后从「完成」分支继续，失败后从「错误」分支继续。非黑名单审批自动通过，命中默认或自定义黑名单时进入待审批；开启 TMM 后同步发送审批卡片。repair.status 为 running、completed 或 error，repair.output 保存执行摘要。",
                "examples": [
                    doc_example("修复记录 Markdown", "markdown", "## {issue.id} {issue.title}\n\n状态：{repair.status}\n\n{repair.output}")
                ]
            }));
            "更新 repair.status 与 repair.output。"
        }
        "transition" => {
            sections.push(json!({
                "title": "更新当前问题状态",
                "body": "状态流转成功后，服务端会同步更新 issue.status 与 issues 中对应项；配置处理人时同时更新 issue.owner 与 issues[].owner，后续节点读到的是流转后的状态和处理人。",
                "examples": []
            }));
            "更新 issue.status 与 issues 中对应项，配置处理人时同步更新 owner。"
        }
        "approval" => {
            sections.push(json!({
                "title": "通过后继续",
                "body": "审批节点暂停当前任务并保留上下文。通过后从“是”分支继续执行，原有数据保持不变。",
                "examples": []
            }));
            "保持上下文，不增加字段。"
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
    if matches!(kind, "send" | "record" | "prompt" | "repair" | "bash") {
        tips.push("点击「上游数据」可查看当前节点实际可用的字段、类型、说明与示例 JSON。");
    }
    if matches!(kind, "send" | "record") {
        tips.push("旧版 {bug.title}、{bugs[0].title} 与 bug/bugs 循环仍兼容；新模板建议使用 issue/issues。");
        tips.push("布尔字段在模板中显示为「是」或「否」，数组默认用顿号连接。");
    }
    if kind == "issue" {
        tips.push("自动扫描仅处理处理人为当前登录账户或处理人为空的事项；手动选择事项不受此限制。");
    }
    if kind == "bash" {
        tips.push("Bash 命令拥有服务端工作目录的进程权限，请只配置可信命令。");
        tips.push("命令超时范围为 1 到 600 秒，默认 60 秒；超时会终止整个进程组。");
        tips.push("命令不会替换 {字段} 模板；请使用 $SW_ISSUE_ID 等环境变量读取上下文。");
    }
    if kind == "prompt" {
        tips.push("提示词会沿当前执行分支传递给后续 Agent 开发节点，不会触发模型调用。");
    }
    if kind == "repair" {
        tips.push("节点内选择优先；未选择时回退到应用中的默认 Agent、模型与思考程度。");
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
    let mut output_data = input_data.clone();
    apply_sample(&work.flow, &mut output_data, target, success);
    let produces = !graph::CONTRACTS[&target.kind].provides.is_empty()
        || matches!(target.kind.as_str(), "timer" | "condition" | "transition");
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
        && matches!(target.kind.as_str(), "record" | "note")
    {
        ensure!(text.len() < 10000, "模板内容过长");
        template_result = match render_template(text, &input_data, None) {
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
            "fields": fields_for(&ctx.output),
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
        .map(normalize_bug)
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

pub fn interpolate(text: &str, data: &Value, current: Option<&Value>) -> Result<String> {
    let mut out = String::new();
    let mut rest = text;
    while let Some((prefix, body)) = rest.split_once('{') {
        out.push_str(prefix);
        let (expr, tail) = body.split_once('}').context("变量缺少右括号")?;
        ensure!(!expr.trim().is_empty(), "变量名不能为空");
        out.push_str(&value_text(&resolve_expr(expr.trim(), data, current)?));
        rest = tail;
    }
    out.push_str(rest);
    Ok(out)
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
                .map(normalize_bug)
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
    if let Some((start, close, name, body)) = find_each(text) {
        let mut out = interpolate(&text[..start], data, current)?;
        for item in array_items(data, &name)? {
            out.push_str(&render_template(&body, data, Some(&item))?);
        }
        out.push_str(&render_template(
            &text[close + "{{/each}}".len()..],
            data,
            current,
        )?);
        return Ok(out);
    }
    ensure!(
        !text.contains("{{#each ") && !text.contains("{{/each}}"),
        "each 循环缺少开始或结束标记"
    );
    interpolate(text, data, current)
}

#[cfg(test)]
mod tests {
    use super::*;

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
            "⚠️ 系统自检发现 2 项异常 消息通知 · TMM IM：登录已过期，请重新连接\n编程工具 · Codex CLI：尚未验证模型"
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
    fn docs_cover_all_node_kinds() {
        let catalog = catalog();
        for kind in [
            "timer",
            "issue",
            "condition",
            "check",
            "approval",
            "repair",
            "prompt",
            "note",
            "transition",
            "send",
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
}
