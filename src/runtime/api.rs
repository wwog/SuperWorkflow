use super::*;
use axum::response::sse::{Event, KeepAlive, Sse};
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
            ORDER BY ended DESC,seq DESC LIMIT 1)) FROM agent_runs r WHERE workflow NOT LIKE 'manual/%' GROUP BY workflow",[])?;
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
    'model',json_extract(plan,'$.input.model'),'report',d.status,'attempt',attempt)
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

fn detail(db: &Connection, id: &str) -> Result<Value> {
    let run = rows(db, &format!("{SELECT_RUN} WHERE r.id=?"), [id])?
        .pop()
        .context("找不到任务")?;
    let events = rows(
        db,
        "SELECT json_object('kind',kind,'at',at,'detail',json(detail))
        FROM outbox WHERE run=? ORDER BY seq",
        [id],
    )?;
    let plan: String =
        db.query_row("SELECT plan FROM agent_runs WHERE id=?", [id], |r| r.get(0))?;
    Ok(json!({"run":run,"events":events,"plan":serde_json::from_str::<Value>(&plan)?}))
}

fn intake(tx: &Transaction, s: &Service, v: &Value, at: i64) -> Result<Value> {
    let work = &s.data.works[s.data.index(v)?];
    let project = key(&work.flow.source, &work.flow.project)?;
    ensure!(s.data.projects.contains_key(&project), "请先绑定项目");
    ensure!(
        v["revision"] == work.revision && v["project"] == project,
        "工作流已经变化，请刷新"
    );
    let scenario = serde_json::from_value(v["scenario"].clone()).context("请选择演练场景")?;
    ensure!(scenario != Scenario::Codex, "请使用真实任务入口");
    if v["op"] == "runtime_scan" {
        let epoch = s.store.event_epoch()?;
        let cursor = tx
            .query_row(
                "SELECT cursor FROM scan_cursors WHERE workflow=? AND flow_revision=? AND epoch=?",
                params![work.uid, work.revision as i64, epoch],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(0);
        let scan = s.store.select_events(&work.flow, cursor, 100)?;
        let mut next = scan.next_cursor;
        let mut count = 0;
        let mut full = false;
        for hit in scan.selected {
            let e = hit.event;
            let version = format!(
                "{}:{}:{}:{}",
                e.modified_at, e.occurred_at, e.kind, e.to_status
            );
            if enqueue(
                tx,
                Input {
                    work,
                    project: &project,
                    subject_type: "issue",
                    subject: &e.issue_id,
                    version: &version,
                    snapshot: json!({"event":e,"reason":hit.reason}),
                    scenario,
                    provider: "simulation",
                },
                at,
            )?
            .is_none()
            {
                next = e.id - 1;
                full = true;
                break;
            }
            count += 1;
        }
        tx.execute(
            "INSERT INTO scan_cursors(workflow,flow_revision,epoch,cursor) VALUES(?,?,?,?) ON CONFLICT(workflow,flow_revision)
            DO UPDATE SET cursor=excluded.cursor,epoch=excluded.epoch",
            params![work.uid, work.revision as i64, epoch, next],
        )?;
        return Ok(json!({"count":count,"full":full}));
    }
    let token = uuid::Uuid::parse_str(field(v, "token")?)?.to_string();
    let id = enqueue(
        tx,
        Input {
            work,
            project: &project,
            subject_type: "manual",
            subject: &token,
            version: "1",
            snapshot: Value::Null,
            scenario,
            provider: "simulation",
        },
        at,
    )?
    .context("项目队列已满，请稍后重试")?;
    Ok(json!({"id":id}))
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

fn mark_read(tx: &Transaction, v: &Value, at: i64) -> Result<()> {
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

pub(crate) fn route(s: &Service, v: &Value, at: i64) -> Result<Value> {
    let runtime = &s.runtime;
    let op = field(v, "op")?;
    if matches!(op, "runtime_summary" | "runtime_list" | "runtime_detail") {
        let mut db = runtime.db()?;
        let tx = db.transaction()?;
        return match op {
            "runtime_summary" => summary(&tx, at),
            "runtime_list" => list(&tx, v),
            _ => detail(&tx, field(v, "id")?),
        };
    }
    let result = runtime.write(|tx| {
        match op {
            "runtime_repair" => return live::manual(tx, s, v, at),
            "runtime_enqueue" | "runtime_scan" => return intake(tx, s, v, at),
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
    if !local_host(&headers)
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
