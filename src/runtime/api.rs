use super::*;
use axum::response::sse::{Event, KeepAlive, Sse};
use rusqlite::{params_from_iter, types::Value as SqlValue};
use scheduler::{Outcome, decide_any, finish};

fn rows(db: &Connection, sql: &str, p: impl rusqlite::Params) -> Result<Vec<Value>> {
    let mut stmt = db.prepare(sql)?;
    let mut result = vec![];
    let mut cursor = stmt.query(p)?;
    while let Some(row) = cursor.next()? {
        result.push(serde_json::from_str(&row.get::<_, String>(0)?)?);
    }
    Ok(result)
}

pub(super) fn summary(db: &Connection, at: i64) -> Result<Value> {
    let projects = rows(
        db,
        "SELECT json_object('project',p.project,'paused',json(iif(p.paused,'true','false')),
        'revision',p.revision,'limit',p.max_active,'maxPending',p.max_pending,
        'running',count(r.id) FILTER(WHERE r.phase='running'),'turns',count(r.id) FILTER(WHERE r.phase='running' AND r.turn_active=1),'total',count(r.id),
        'waiting',count(r.id) FILTER(WHERE r.phase='waiting_approval'),
        'deferred',count(r.id) FILTER(WHERE r.phase='deferred'))
        FROM project_queues p LEFT JOIN agent_runs r ON p.project=r.project AND r.outcome IS NULL
        GROUP BY p.project ORDER BY p.project",
        [],
    )?;
    let workflows=rows(db,"SELECT json_object('uid',workflow,'active',count(*) FILTER(WHERE outcome IS NULL),
        'latest',(SELECT outcome FROM agent_runs x WHERE x.workflow=r.workflow AND x.outcome IS NOT NULL
            ORDER BY ended DESC,seq DESC LIMIT 1)) FROM agent_runs r GROUP BY workflow",[])?;
    let mut approvals=rows(db,"SELECT json_object('id',a.id,'kind','merge','nonce',nonce,'scope',scope,'revision',a.revision,
        'expires',expires,'card',(SELECT state FROM approval_cards WHERE approval=a.id),'evidence',json(evidence),'run',r.id,'name',json_extract(plan,'$.flow.name'),'project',project,'subject',subject,'subjectType',json_extract(plan,'$.subjectType'),
        'response',response,'flowRevision',json_extract(plan,'$.revision'))
        FROM approvals a JOIN agent_runs r ON r.id=a.run WHERE a.action IS NULL AND a.expires>? ORDER BY expires",[at])?;
    approvals.extend(rows(db,"SELECT json_object('id',a.id,'kind','agent','nonce','','scope','','revision',0,
        'expires',a.expires,'card',coalesce(c.state,'none'),'cardSync',coalesce(c.sync_state,'none'),
        'evidence',NULL,'run',r.id,'name',json_extract(r.plan,'$.flow.name'),'project',r.project,
        'subject',r.subject,'subjectType',json_extract(r.plan,'$.subjectType'),
        'response',coalesce(a.reason,''),'flowRevision',json_extract(r.plan,'$.revision'),
        'approvalKind',a.kind,'command',a.command,'matched',a.matched,
        'tmmEnabled',json(iif(a.tmm_enabled,'true','false')),'tmmChat',a.tmm_chat,
        'cardChat',c.chat)
        FROM agent_approvals a JOIN agent_runs r ON r.id=a.run
        LEFT JOIN agent_approval_cards c ON c.approval=a.id
        WHERE a.decision IS NULL AND a.expires>? ORDER BY a.expires",[at])?);
    approvals.sort_by_key(|item| item["expires"].as_i64().unwrap_or(0));
    let read: i64 = db.query_row(
        "SELECT coalesce(max(event),0) FROM read_cursors WHERE recipient='local'",
        [],
        |r| r.get(0),
    )?;
    let unread: i64 = db.query_row(
        "SELECT count(*) FROM notifications WHERE event>?",
        [read],
        |r| r.get(0),
    )?;
    let notifications=rows(db,"SELECT json_object('event',n.event,'message',message,'run',o.run,'at',o.at,
        'project',r.project,'name',json_extract(r.plan,'$.flow.name'),'kind',o.kind)
        FROM notifications n JOIN outbox o ON o.seq=n.event JOIN agent_runs r ON r.id=o.run ORDER BY n.event DESC LIMIT 30",[])?;
    Ok(
        json!({"projects":projects,"workflows":workflows,"approvals":approvals,
        "read":read,"unread":unread,"notifications":notifications,
        "defaultBlacklist":default_blacklist()}),
    )
}

const SELECT_RUN:&str="SELECT json_object('id',r.id,'name',json_extract(plan,'$.flow.name'),'project',project,
    'subject',subject,'subjectType',json_extract(plan,'$.subjectType'),'phase',phase,'revision',revision,'outcome',outcome,'code',code,'created',created,
    'started',started,'ended',ended,'heartbeat',heartbeat,'resumeAt',resume_at,'response',response,
    'scenario',json_extract(plan,'$.scenario'),'stage',j.stage,'error',j.error,'merged',j.merged,'cleaned',j.cleaned,
    'model',json_extract(plan,'$.input.model'),'effort',json_extract(plan,'$.input.effort'),'report',d.status,'attempt',attempt)
    FROM agent_runs r LEFT JOIN report_deliveries d ON d.run=r.id LEFT JOIN agent_jobs j ON j.run=r.id";

fn list(db: &Connection, v: &Value) -> Result<Value> {
    let project = field(v, "project")?;
    let filter = match field(v, "filter")? {
        "active" => "phase='running'",
        "waiting" => "phase='waiting_approval'",
        "capacity" => "phase='deferred'",
        "queued" => "phase IN ('queued','queued_resume')",
        "finished" => "phase='finished'",
        "all" => "1",
        _ => bail!("未知筛选"),
    };
    let total: i64 = db.query_row(
        &format!("SELECT count(*) FROM agent_runs WHERE project=? AND {filter}"),
        [project],
        |r| r.get(0),
    )?;
    let page = v["page"]
        .as_i64()
        .unwrap_or(1)
        .clamp(1, ((total + 19) / 20).max(1));
    let items=rows(db,&format!("{SELECT_RUN} WHERE project=? AND {filter}
        ORDER BY CASE phase WHEN 'running' THEN 0 WHEN 'waiting_approval' THEN 1 WHEN 'finished' THEN 3 ELSE 2 END,
        CASE WHEN outcome IS NULL THEN seq ELSE -ended END,seq DESC LIMIT 20 OFFSET ?"),params![project,(page-1)*20])?;
    Ok(json!({"items":items,"total":total,"page":page}))
}

const WORK_NODES: &[(&str, &str)] = &[
    ("queue", "任务入队"),
    ("prepare", "准备执行环境"),
    ("agent", "Agent 执行"),
    ("candidate", "提交候选"),
    ("merge", "验证与合并"),
    ("cleanup", "清理工作区"),
    ("outcome", "结果与报告"),
    ("other", "其他事件"),
];

const AGENT_NODE_KINDS: &[&str] = &[
    "agent_turn",
    "agent.session",
    "agent.turn",
    "agent.response",
    "agent.tool",
    "agent.tool_result",
    "agent.error",
    "approval.requested",
    "approval.auto",
    "approval.resolved",
    "approval.expired",
    "policy.denied",
    "provider.deferred",
    "provider.ready",
    "card.sending",
    "card.delivery",
    "card.sync",
];
const MERGE_NODE_KINDS: &[&str] = &[
    "prepare_merge",
    "verify",
    "merge.intent",
    "merge",
    "merge.conflict",
    "merge.stale",
    "conflict_queued",
    "resolve_conflict",
    "merge.resolved",
    "no_changes",
];
const ALL_EVENT_KINDS: &[&str] = &[
    "run.queued",
    "run.running",
    "prepare_worktree",
    "dependencies.ready",
    "agent_turn",
    "agent.session",
    "agent.turn",
    "agent.response",
    "agent.tool",
    "agent.tool_result",
    "agent.error",
    "approval.requested",
    "approval.auto",
    "approval.resolved",
    "approval.expired",
    "policy.denied",
    "provider.deferred",
    "provider.ready",
    "card.sending",
    "card.delivery",
    "card.sync",
    "commit_candidate",
    "git.candidate",
    "prepare_merge",
    "verify",
    "merge.intent",
    "merge",
    "merge.conflict",
    "merge.stale",
    "conflict_queued",
    "resolve_conflict",
    "merge.resolved",
    "no_changes",
    "cleanup_worktree",
    "git.cleanup",
    "waiting_clean",
    "run.outcome",
    "report.delivery",
];

fn event_node(kind: &str) -> &'static str {
    match kind {
        "run.queued" => "queue",
        "run.running" | "prepare_worktree" | "dependencies.ready" => "prepare",
        "agent_turn"
        | "agent.session"
        | "agent.turn"
        | "agent.response"
        | "agent.tool"
        | "agent.tool_result"
        | "agent.error"
        | "approval.requested"
        | "approval.auto"
        | "approval.resolved"
        | "approval.expired"
        | "policy.denied"
        | "provider.deferred"
        | "provider.ready"
        | "card.sending"
        | "card.delivery"
        | "card.sync" => "agent",
        "commit_candidate" | "git.candidate" => "candidate",
        "prepare_merge"
        | "verify"
        | "merge.intent"
        | "merge"
        | "merge.conflict"
        | "merge.stale"
        | "conflict_queued"
        | "resolve_conflict"
        | "merge.resolved"
        | "no_changes" => "merge",
        "cleanup_worktree" | "git.cleanup" | "waiting_clean" => "cleanup",
        "run.outcome" | "report.delivery" => "outcome",
        _ => "other",
    }
}

fn node_label(id: &str) -> &'static str {
    WORK_NODES
        .iter()
        .find(|(key, _)| *key == id)
        .map(|(_, label)| *label)
        .unwrap_or("其他事件")
}

fn node_kinds(id: &str) -> Option<&'static [&'static str]> {
    Some(match id {
        "queue" => &["run.queued"],
        "prepare" => &["run.running", "prepare_worktree", "dependencies.ready"],
        "agent" => AGENT_NODE_KINDS,
        "candidate" => &["commit_candidate", "git.candidate"],
        "merge" => MERGE_NODE_KINDS,
        "cleanup" => &["cleanup_worktree", "git.cleanup", "waiting_clean"],
        "outcome" => &["run.outcome", "report.delivery"],
        _ => return None,
    })
}

fn parse_event_detail(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap_or_else(|_| Value::String(raw.to_owned()))
}

fn short_text(text: &str, max: usize) -> String {
    let mut out = text.chars().take(max).collect::<String>();
    if text.chars().count() > max {
        out.push('…');
    }
    out
}

fn short_ref(value: &Value) -> String {
    value
        .as_str()
        .unwrap_or_default()
        .chars()
        .take(10)
        .collect()
}

struct NodeAgg {
    count: i64,
    first_seq: i64,
    first_at: i64,
    last_at: i64,
    kinds: BTreeSet<String>,
}

fn node_summary(
    id: &str,
    kinds: &BTreeSet<String>,
    latest: &BTreeMap<String, Value>,
    counts: &BTreeMap<String, i64>,
) -> String {
    let count = |kind: &str| counts.get(kind).copied().unwrap_or(0);
    match id {
        "queue" => latest
            .get("run.queued")
            .map(|value| {
                format!(
                    "{} · {}",
                    value["project"].as_str().unwrap_or("项目"),
                    value["subject"].as_str().unwrap_or("任务")
                )
            })
            .unwrap_or_else(|| "等待调度".into()),
        "prepare" => latest
            .get("prepare_worktree")
            .map(|value| {
                let branch = value["branch"].as_str().unwrap_or("工作分支");
                let base = short_ref(&value["base"]);
                if base.is_empty() {
                    branch.to_owned()
                } else {
                    format!("{branch} · 基线 {base}")
                }
            })
            .unwrap_or_else(|| "准备工作区".into()),
        "agent" => {
            if let Some(response) = latest.get("agent.response").and_then(Value::as_str)
                && !response.trim().is_empty()
            {
                return short_text(response.trim(), 260);
            }
            if let Some(error) = latest.get("agent.error") {
                let text = error
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| error.to_string());
                return short_text(&text, 260);
            }
            if kinds.contains("approval.requested")
                && !kinds.contains("approval.auto")
                && !kinds.contains("approval.resolved")
                && !kinds.contains("approval.expired")
            {
                return "等待审批".into();
            }
            if kinds.contains("provider.deferred") && !kinds.contains("provider.ready") {
                return "等待模型额度恢复".into();
            }
            format!(
                "{} 条响应 · {} 次工具调用",
                count("agent.response"),
                count("agent.tool")
            )
        }
        "candidate" => latest
            .get("git.candidate")
            .map(short_ref)
            .filter(|value| !value.is_empty())
            .map(|commit| format!("候选提交 {commit}"))
            .unwrap_or_else(|| "已提交候选".into()),
        "merge" => {
            if let Some(merge) = latest.get("merge")
                && let Some(commit) = merge["commit"].as_str()
            {
                return format!("合并提交 {}", short_text(commit, 10));
            }
            if let Some(verify) = latest.get("verify") {
                if let Some(checks) = verify["checks"].as_array() {
                    return format!("已验证 {} 项检查", checks.len());
                }
            }
            if let Some(conflict) = latest.get("merge.conflict") {
                let conflicts = conflict["conflicts"]
                    .as_array()
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(Value::as_str)
                            .take(3)
                            .collect::<Vec<_>>()
                            .join("、")
                    })
                    .unwrap_or_default();
                if !conflicts.is_empty() {
                    return format!("检测到冲突：{conflicts}");
                }
            }
            "验证与合并".into()
        }
        "cleanup" => latest
            .get("git.cleanup")
            .map(|value| {
                if value["removed"] == true {
                    "工作区已清理".into()
                } else if let Some(error) = value["error"].as_str() {
                    short_text(error, 180)
                } else {
                    "清理完成".into()
                }
            })
            .unwrap_or_else(|| "清理工作区".into()),
        "outcome" => {
            let status = latest
                .get("run.outcome")
                .and_then(|value| value["status"].as_str())
                .unwrap_or("finished");
            let duration = latest
                .get("run.outcome")
                .and_then(|value| value["durationMs"].as_i64())
                .map(|ms| format!(" · {} 秒", (ms / 1000).max(0)))
                .unwrap_or_default();
            let label = match status {
                "succeeded" => "运行成功",
                "failed" => "运行失败",
                "cancelled" => "已取消",
                _ => "运行结束",
            };
            format!("{label}{duration}")
        }
        _ => format!("{} 条消息", counts.values().sum::<i64>()),
    }
}

fn node_metrics(id: &str, counts: &BTreeMap<String, i64>) -> Value {
    let count = |kind: &str| counts.get(kind).copied().unwrap_or(0);
    match id {
        "agent" => json!({
            "responses": count("agent.response"),
            "tools": count("agent.tool"),
            "approvals": count("approval.requested") + count("approval.resolved"),
        }),
        "merge" => json!({
            "checks": count("verify"),
            "conflicts": count("merge.conflict"),
        }),
        _ => json!({}),
    }
}

fn work_nodes(db: &Connection, id: &str, run: &Value) -> Result<(Vec<Value>, i64)> {
    let mut stmt = db.prepare(
        "SELECT kind,COUNT(*),MIN(seq),MAX(seq),MIN(at),MAX(at)
         FROM outbox WHERE run=? GROUP BY kind ORDER BY MIN(seq)",
    )?;
    let mut counts: BTreeMap<String, i64> = BTreeMap::new();
    let mut grouped: BTreeMap<&'static str, NodeAgg> = BTreeMap::new();
    let mut rows = stmt.query([id])?;
    while let Some(row) = rows.next()? {
        let kind: String = row.get(0)?;
        let count: i64 = row.get(1)?;
        let first_seq: i64 = row.get(2)?;
        let first_at: i64 = row.get(4)?;
        let last_at: i64 = row.get(5)?;
        counts.insert(kind.clone(), count);
        let node = event_node(&kind);
        let agg = grouped.entry(node).or_insert(NodeAgg {
            count: 0,
            first_seq,
            first_at,
            last_at,
            kinds: BTreeSet::new(),
        });
        agg.count += count;
        agg.first_seq = agg.first_seq.min(first_seq);
        agg.first_at = agg.first_at.min(first_at);
        agg.last_at = agg.last_at.max(last_at);
        agg.kinds.insert(kind);
    }
    let total: i64 = grouped.values().map(|agg| agg.count).sum();
    let mut latest: BTreeMap<String, Value> = BTreeMap::new();
    let mut detail_stmt = db.prepare(
        "SELECT kind,detail FROM outbox WHERE run=?1 AND seq IN (
            SELECT MAX(seq) FROM outbox WHERE run=?1
            AND kind NOT IN ('agent.tool','agent.tool_result') GROUP BY kind
         )",
    )?;
    let mut detail_rows = detail_stmt.query([id])?;
    while let Some(row) = detail_rows.next()? {
        let kind: String = row.get(0)?;
        let raw: String = row.get(1)?;
        latest.insert(kind, parse_event_detail(&raw));
    }
    let mut ordered: Vec<(&'static str, NodeAgg)> = grouped.into_iter().collect();
    ordered.sort_by_key(|(_, agg)| agg.first_seq);
    let last_node = ordered.last().map(|(node, _)| *node);
    let outcome = run["outcome"].as_str().unwrap_or_default();
    let phase = run["phase"].as_str().unwrap_or_default();
    let active = outcome.is_empty();
    let nodes = ordered
        .into_iter()
        .map(|(node, agg)| {
            let is_last = last_node == Some(node);
            let failed = (node == "agent" && agg.kinds.contains("agent.error"))
                || (node == "merge"
                    && agg.kinds.contains("merge.conflict")
                    && !agg.kinds.contains("merge.resolved")
                    && !agg.kinds.contains("merge"));
            let waiting = node == "agent"
                && active
                && (phase == "waiting_approval"
                    || phase == "deferred"
                    || (agg.kinds.contains("approval.requested")
                        && !agg.kinds.contains("approval.auto")
                        && !agg.kinds.contains("approval.resolved")
                        && !agg.kinds.contains("approval.expired"))
                    || (agg.kinds.contains("provider.deferred")
                        && !agg.kinds.contains("provider.ready")));
            let status = if is_last {
                if outcome == "failed" {
                    "failed"
                } else if outcome == "cancelled" {
                    "cancelled"
                } else if active {
                    if waiting {
                        "waiting"
                    } else {
                        "running"
                    }
                } else if failed {
                    "failed"
                } else {
                    "succeeded"
                }
            } else {
                "succeeded"
            };
            json!({
                "id": node,
                "label": node_label(node),
                "status": status,
                "startedAt": agg.first_at,
                "finishedAt": if is_last && active { Value::Null } else { json!(agg.last_at) },
                "eventCount": agg.count,
                "summary": node_summary(node, &agg.kinds, &latest, &counts),
                "metrics": node_metrics(node, &counts),
            })
        })
        .collect::<Vec<_>>();
    Ok((nodes, total))
}

fn event_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    let seq: i64 = row.get(0)?;
    let kind: String = row.get(1)?;
    let at: i64 = row.get(2)?;
    let raw: String = row.get(3)?;
    Ok(json!({
        "seq": seq,
        "kind": kind,
        "at": at,
        "detail": parse_event_detail(&raw),
    }))
}

pub(super) fn events_page(db: &Connection, v: &Value) -> Result<Value> {
    let id = field(v, "id")?;
    let node = v["node"].as_str().unwrap_or("all");
    let limit = v["limit"].as_i64().unwrap_or(50).clamp(1, 100);
    let (filter, filter_params): (String, Vec<SqlValue>) = match node {
        "all" => (String::new(), vec![]),
        "other" => {
            let placeholders = vec!["?"; ALL_EVENT_KINDS.len()].join(",");
            (
                format!(" AND kind NOT IN ({placeholders})"),
                ALL_EVENT_KINDS
                    .iter()
                    .map(|kind| SqlValue::Text((*kind).to_owned()))
                    .collect(),
            )
        }
        _ => {
            let kinds = node_kinds(node).context("未知工作节点")?;
            let placeholders = vec!["?"; kinds.len()].join(",");
            (
                format!(" AND kind IN ({placeholders})"),
                kinds
                    .iter()
                    .map(|kind| SqlValue::Text((*kind).to_owned()))
                    .collect(),
            )
        }
    };
    let mut count_params = vec![SqlValue::Text(id.to_owned())];
    count_params.extend(filter_params);
    let total: i64 = db.query_row(
        &format!("SELECT COUNT(*) FROM outbox WHERE run=?{filter}"),
        params_from_iter(count_params.iter()),
        |row| row.get(0),
    )?;
    let pages = ((total + limit - 1) / limit).max(1);
    let page = v["page"].as_i64().unwrap_or(1).clamp(1, pages);
    let offset = (page - 1) * limit;
    let mut page_params = count_params;
    page_params.push(SqlValue::Integer(limit));
    page_params.push(SqlValue::Integer(offset));
    let mut stmt = db.prepare(&format!(
        "SELECT seq,kind,at,detail FROM outbox WHERE run=?{filter} ORDER BY seq ASC LIMIT ? OFFSET ?"
    ))?;
    let items = stmt
        .query_map(params_from_iter(page_params.iter()), event_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(json!({
        "items": items,
        "total": total,
        "page": page,
        "pages": pages,
        "limit": limit,
        "node": node,
    }))
}

pub(super) fn detail(db: &Connection, id: &str) -> Result<Value> {
    let run = rows(db, &format!("{SELECT_RUN} WHERE r.id=?"), [id])?
        .pop()
        .context("找不到任务")?;
    let (nodes, event_count) = work_nodes(db, id, &run)?;
    let plan: String =
        db.query_row("SELECT plan FROM agent_runs WHERE id=?", [id], |r| r.get(0))?;
    Ok(json!({
        "run": run,
        "plan": serde_json::from_str::<Value>(&plan)?,
        "nodes": nodes,
        "eventCount": event_count,
    }))
}

fn configure(tx: &Transaction, s: &Service, v: &Value, at: i64) -> Result<()> {
    let project = field(v, "project")?;
    if !s.data.projects.contains_key(project) {
        let known: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM project_queues WHERE project=?)",
            [project],
            |r| r.get(0),
        )?;
        ensure!(known, "未绑定的项目");
    }
    let limit = v["limit"]
        .as_i64()
        .filter(|x| (1..=32).contains(x))
        .context("并发限额应为 1 到 32")?;
    let paused = v["paused"].as_bool().context("暂停状态无效")?;
    tx.execute(
        "INSERT OR IGNORE INTO project_queues(project) VALUES(?)",
        [project],
    )?;
    let changed = tx.execute(
        "UPDATE project_queues SET paused=?,max_active=?,revision=revision+1
        WHERE project=? AND revision=?",
        params![paused, limit, project, v["revision"].as_i64()],
    )?;
    ensure!(changed == 1, "项目配置已变化");
    emit(
        tx,
        None,
        "queue.config",
        json!({"project":project,"paused":paused,"limit":limit,"actor":"web:local"}),
        at,
    )?;
    Ok(())
}

pub(super) fn mark_read(tx: &Transaction, v: &Value, at: i64) -> Result<()> {
    let event = v["event"].as_i64().context("缺少通知编号")?;
    let changed = tx.execute(
        "INSERT INTO read_cursors SELECT 'local',event FROM notifications WHERE event=?
         ON CONFLICT(recipient) DO UPDATE SET event=max(event,excluded.event)",
        [event],
    )?;
    ensure!(changed == 1, "无效通知");
    emit(tx, None, "inbox.read", json!(event), at)?;
    Ok(())
}

pub(super) fn clear_notifications(tx: &Transaction, v: &Value, at: i64) -> Result<()> {
    let event = match v.get("event") {
        None | Some(Value::Null) => None,
        Some(value) => Some(value.as_i64().context("无效通知")?),
    };
    let changed = match event {
        Some(event) => tx.execute("DELETE FROM notifications WHERE event=?", [event])?,
        None => tx.execute("DELETE FROM notifications", [])?,
    };
    if changed > 0 {
        emit(
            tx,
            None,
            "inbox.clear",
            json!({"event":event,"count":changed}),
            at,
        )?;
    }
    Ok(())
}

pub(crate) fn route(s: &Service, v: &Value, at: i64) -> Result<Value> {
    let runtime = &s.runtime;
    let op = field(v, "op")?;
    if matches!(
        op,
        "runtime_summary" | "runtime_list" | "runtime_detail" | "runtime_events"
    ) {
        let mut db = runtime.db()?;
        let tx = db.transaction()?;
        return match op {
            "runtime_summary" => summary(&tx, at),
            "runtime_list" => list(&tx, v),
            "runtime_detail" => detail(&tx, field(v, "id")?),
            _ => events_page(&tx, v),
        };
    }
    let result = runtime.write(|tx| {
        match op {
            "runtime_decide" => decide_any(tx, v, "web:local", at)?,
            "runtime_cancel" => finish(
                tx,
                field(v, "id")?,
                v["revision"].as_i64().context("缺少任务版本")?,
                Outcome::Cancelled,
                at,
            )?,
            "runtime_config" => configure(tx, s, v, at)?,
            "runtime_read" => mark_read(tx, v, at)?,
            "runtime_clear" => clear_notifications(tx, v, at)?,
            _ => bail!("未知运行时操作"),
        }
        Ok(json!({"ok":true}))
    })?;
    if op == "runtime_decide"
        && let Some(im) = s.im.clone()
        && let Some(id) = v["id"].as_str()
    {
        let im = im.clone();
        let db = runtime.clone();
        let id = id.to_owned();
        tokio::spawn(async move {
            channel::sync_result(&im, &db, &id).await;
        });
    }
    Ok(result)
}

// Only send a committed sequence. All content is fetched through the authenticated POST API.
pub(crate) async fn events(
    State(state): State<Shared>,
    axum::Extension(gate): axum::Extension<access::Gate>,
    headers: HeaderMap,
) -> axum::response::Response {
    if !allowed_host(&headers)
        || headers
            .get("sec-fetch-site")
            .is_some_and(|v| v != "same-origin")
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let check = json!({"op":"runtime_summary"});
    if !matches!(
        access::check(gate.clone(), &headers, &check).await,
        Ok(None)
    ) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let runtime = state.lock().await.runtime.clone();
    let stream = async_stream::stream! {
        let mut last=-1;
        let mut timer=tokio::time::interval(Duration::from_secs(1));
        loop {
            timer.tick().await;
            if !matches!(access::check(gate.clone(),&headers,&check).await,Ok(None)) {break}
            let Ok(next)=runtime.version() else {break};
            if next!=last {
                last=next;
                yield Ok::<_,std::convert::Infallible>(Event::default().id(next.to_string()).data(next.to_string()));
            }
        }
    };
    let mut reply = Sse::new(stream)
        .keep_alive(KeepAlive::default())
        .into_response();
    reply
        .headers_mut()
        .insert("cache-control", "no-store".parse().unwrap());
    reply
}
