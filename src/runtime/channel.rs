//! TMM transport for durable runtime approvals. Every channel submits the
//! same decision to the database; cards are disposable views of that state.
use super::*;

async fn connections(state: &Shared) -> Option<(Mailbox, String, Arc<Runtime>)> {
    let s = state.lock().await;
    let im = s.im.clone()?;
    let account = s.data.apps.get("im")?.account.clone();
    Some((im, account, s.runtime.clone()))
}

fn excerpt(text: &str, limit: usize) -> String {
    let mut chars = text.trim().chars();
    let mut out: String = chars.by_ref().take(limit).collect();
    if chars.next().is_some() {
        out.push('…');
    }
    out
}

fn merge_card(
    db: &Runtime,
    run: &str,
    merge: workspace::Merge,
    expires: i64,
    account: &str,
    chat: &str,
    allowed: Vec<String>,
) -> Result<(cards::Model, Value)> {
    let (subject, plan): (String, String) = db.db()?.query_row(
        "SELECT subject,plan FROM agent_runs WHERE id=?",
        [run],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let plan: Value = serde_json::from_str(&plan)?;
    let bug = &plan["input"]["bug"];
    let title = bug["title"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&subject);
    let raw = bug["description"].as_str().unwrap_or_default();
    let description = if bug["source"] == "tapd" || plan["flow"]["source"] == "tapd" {
        cards::description_text(raw)
    } else {
        raw.to_owned()
    };
    let deadline = chrono::DateTime::from_timestamp(expires, 0)
        .context("时间错误")?
        .with_timezone(&chrono::Local)
        .format("%m-%d %H:%M %:z");
    let html = format!(
        "<p class='sw-description'>{{issues[0].description}}</p><small>仅批准 {} · 截止 {deadline}</small><footer class='sw-muted'>完整差异请在 Web 查看</footer>",
        excerpt(&merge.commit, 10)
    );
    let mut model = cards::model(
        &json!({"account":account,"chat":chat,"allowed":allowed,"interactive":true,
        "title":"合并审批 · {issues[0].title}","html":html,
        "actions":[{"id":"approve","label":"批准合并","style":"primary","behavior":"continue"},
            {"id":"reject","label":"拒绝合并","style":"neutral","behavior":"stop"}]})
        .to_string(),
        account,
    )?;
    model.merge = Some(cards::MergeAttachment {
        diff: merge.diff,
        expires: expires.try_into()?,
    });
    let data =
        json!({"issues":[{"title":excerpt(title,120),"description":excerpt(&description,600)}]});
    Ok((model, data))
}

pub(crate) async fn send(state: Shared, v: &Value) -> Result<Value> {
    let id = field(v, "id")?;
    let allowed: Vec<String> = serde_json::from_value(v["allowed"].clone())?;
    ensure!(!allowed.is_empty(), "请指定至少一名审批人");
    let (im, account, db) = {
        let s = state.lock().await;
        let account = s
            .data
            .apps
            .get("im")
            .context("请先连接 TMM")?
            .account
            .clone();
        ensure!(v["account"] == account, "TMM 账号已变化");
        (
            s.im.clone().context("TMM 未连接")?,
            account,
            s.runtime.clone(),
        )
    };
    let (run, evidence, expires): (String, String, i64) = db.db()?.query_row(
        "SELECT run,evidence,expires FROM approvals WHERE id=? AND action IS NULL AND evidence IS NOT NULL
         AND scope=? AND revision=? AND nonce=? AND expires>?",
        params![
            id,
            field(v, "scope")?,
            v["revision"].as_i64(),
            field(v, "nonce")?,
            now() as i64
        ],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    ).context("合并审批已失效")?;
    let m: workspace::Merge = serde_json::from_str(&evidence)?;
    let (card, data) = merge_card(
        &db,
        &run,
        m,
        expires,
        &account,
        field(v, "chat")?,
        allowed.clone(),
    )?;
    db.write(|tx| {
        ensure!(
            tx.execute(
                "INSERT OR IGNORE INTO approval_cards(approval,account,chat,allowed,state,updated)
            SELECT id,?,?,?,'sending',? FROM approvals WHERE id=? AND action IS NULL AND expires>?",
                params![
                    account,
                    field(v, "chat")?,
                    json!(allowed).to_string(),
                    now() as i64,
                    id,
                    now() as i64
                ]
            )? == 1,
            "已投递或审批已失效，请在 Web 处理"
        );
        emit(tx, Some(&run), "card.sending", json!(id), now() as i64)?;
        Ok(())
    })?;
    let sent = cards::send(&im, card, &data, id).await;
    let receipt = sent
        .as_ref()
        .ok()
        .and_then(|r| r.as_ref())
        .map(|r| json!(r).to_string());
    let status = if receipt.is_some() { "sent" } else { "unknown" };
    db.write(|tx| {
        tx.execute(
            "UPDATE approval_cards SET receipt=?,state=?,updated=? WHERE approval=?",
            params![receipt, status, now() as i64, id],
        )?;
        emit(tx, Some(&run), "card.delivery", json!(status), now() as i64)?;
        Ok(())
    })?;
    sent?.context("审批卡片没有回执")?;
    Ok(json!({"ok":true}))
}

fn decision_label(value: &str) -> &'static str {
    match value {
        "accept" => "已批准",
        "decline" => "已拒绝",
        "expired" => "已过期",
        _ => "已取消",
    }
}

#[allow(clippy::too_many_arguments)]
async fn send_result_card(
    im: &Mailbox,
    account: &str,
    chat: &str,
    title: &str,
    decision: &str,
    actor: &str,
    detail: &str,
    task_id: &str,
) -> Result<()> {
    let html = "<table><tr><th>结果</th><td>{issues[0].status}</td></tr><tr><th>操作人</th><td>{issues[0].owner}</td></tr><tr><th>内容</th><td><code>{issues[0].title}</code></td></tr></table><p class='sw-muted'>原审批入口已按最终结果生效，重复点击会被服务端拒绝。</p>";
    let model = cards::model(
        &json!({
            "account":account,"chat":chat,"allowed":[],"interactive":false,
            "title":title,"html":html,"theme":"light","center":false
        })
        .to_string(),
        account,
    )?;
    let data = json!({"issues":[{
        "status":decision_label(decision),
        "owner":actor,
        "title":detail
    }]});
    cards::send(im, model, &data, task_id).await?;
    Ok(())
}

async fn deliver_agent_cards(im: &Mailbox, account: &str, db: &Arc<Runtime>) -> Result<()> {
    let rows = {
        let conn = db.db()?;
        let mut stmt = conn.prepare(
            "SELECT c.approval,c.account,c.chat,c.allowed,a.kind,a.command,a.reason,a.matched,
                    r.id,r.project,r.subject
             FROM agent_approval_cards c
             JOIN agent_approvals a ON a.id=c.approval
             JOIN agent_runs r ON r.id=a.run
             WHERE c.state='pending' AND c.account=? AND a.decision IS NULL AND a.expires>?
             ORDER BY a.created LIMIT 20",
        )?;
        stmt.query_map(params![account, now() as i64], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, Option<String>>(5)?,
                r.get::<_, Option<String>>(6)?,
                r.get::<_, Option<String>>(7)?,
                r.get::<_, String>(8)?,
                r.get::<_, String>(9)?,
                r.get::<_, String>(10)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
    };
    for (
        approval,
        card_account,
        chat,
        allowed_json,
        kind,
        command,
        reason,
        matched,
        run,
        project,
        subject,
    ) in rows
    {
        let claimed = db.write(|tx| {
            let changed = tx.execute(
                "UPDATE agent_approval_cards SET state='sending',updated=?
                 WHERE approval=? AND state='pending'",
                params![now() as i64, approval],
            )?;
            if changed == 1 {
                emit(
                    tx,
                    Some(&run),
                    "card.sending",
                    json!({"id":approval,"source":"agent"}),
                    now() as i64,
                )?;
            }
            Ok(changed == 1)
        })?;
        if !claimed {
            continue;
        }
        let allowed: Vec<String> = serde_json::from_str(&allowed_json).unwrap_or_default();
        let detail = command
            .clone()
            .unwrap_or_else(|| reason.clone().unwrap_or_else(|| format!("{kind} 权限请求")));
        let html = "<table><tr><th>任务</th><td>{issues[0].id}</td></tr><tr><th>项目</th><td>{issues[0].project}</td></tr><tr><th>事项</th><td>{issues[0].status}</td></tr><tr><th>类型</th><td>{issues[0].priority}</td></tr><tr><th>指令 / 请求</th><td><code>{issues[0].title}</code></td></tr><tr><th>原因</th><td>{issues[0].description}</td></tr><tr><th>命中规则</th><td>{issues[0].severity}</td></tr></table><p>该操作不会自动通过，请确认后批准或拒绝。</p>";
        let model = cards::model(
            &json!({
                "account":card_account,"chat":chat,"allowed":allowed,"interactive":true,
                "title":"SuperWorkflow · Agent 审批","html":html,"theme":"light",
                "actions":[
                    {"id":"approve","label":"批准执行","style":"primary","behavior":"continue"},
                    {"id":"reject","label":"拒绝执行","style":"danger","behavior":"stop"}
                ]
            })
            .to_string(),
            account,
        )?;
        let data = json!({"issues":[{
            "id":run,"project":project,"status":subject,"priority":kind,
            "title":detail,"description":reason.clone().unwrap_or_default(),
            "severity":matched.clone().unwrap_or_else(|| "手动审批".into())
        }]});
        let sent = cards::send(im, model, &data, &approval).await;
        let receipt = sent
            .as_ref()
            .ok()
            .and_then(|r| r.as_ref())
            .map(|r| json!(r).to_string());
        let state = if receipt.is_some() { "sent" } else { "failed" };
        db.write(|tx| {
            tx.execute(
                "UPDATE agent_approval_cards SET receipt=?,state=?,updated=? WHERE approval=?",
                params![receipt, state, now() as i64, approval],
            )?;
            emit(
                tx,
                Some(&run),
                "card.delivery",
                json!({"id":approval,"status":state,"source":"agent"}),
                now() as i64,
            )?;
            Ok(())
        })?;
    }
    Ok(())
}

async fn deliver_merge_cards(im: &Mailbox, account: &str, db: &Arc<Runtime>) -> Result<()> {
    let rows = {
        let conn = db.db()?;
        let mut stmt = conn.prepare(
            "SELECT c.approval,c.account,c.chat,coalesce(c.allowed,'[]'),a.evidence,a.expires,a.run
             FROM approval_cards c JOIN approvals a ON a.id=c.approval
             WHERE c.state='pending' AND c.account=? AND c.chat IS NOT NULL
               AND a.action IS NULL AND a.expires>?
             ORDER BY c.updated LIMIT 20",
        )?;
        stmt.query_map(params![account, now() as i64], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, String>(6)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
    };
    for (id, card_account, chat, allowed_json, evidence, expires, run) in rows {
        let claimed = db.write(|tx| {
            let changed = tx.execute(
                "UPDATE approval_cards SET state='sending',updated=?
                 WHERE approval=? AND state='pending'",
                params![now() as i64, id],
            )?;
            if changed == 1 {
                emit(
                    tx,
                    Some(&run),
                    "card.sending",
                    json!({"id":id,"source":"merge"}),
                    now() as i64,
                )?;
            }
            Ok(changed == 1)
        })?;
        if !claimed {
            continue;
        }
        let merge: workspace::Merge = serde_json::from_str(&evidence)?;
        let allowed: Vec<String> = serde_json::from_str(&allowed_json).unwrap_or_default();
        let (model, data) = merge_card(db, &run, merge, expires, &card_account, &chat, allowed)?;
        let sent = cards::send(im, model, &data, &id).await;
        let receipt = sent
            .as_ref()
            .ok()
            .and_then(|r| r.as_ref())
            .map(|r| json!(r).to_string());
        let state = if receipt.is_some() { "sent" } else { "unknown" };
        db.write(|tx| {
            tx.execute(
                "UPDATE approval_cards SET receipt=?,state=?,updated=? WHERE approval=?",
                params![receipt, state, now() as i64, id],
            )?;
            emit(
                tx,
                Some(&run),
                "card.delivery",
                json!({"id":id,"status":state,"source":"merge"}),
                now() as i64,
            )?;
            Ok(())
        })?;
    }
    Ok(())
}

async fn poll_agent_replies(im: &Mailbox, account: &str, db: &Arc<Runtime>) -> Result<()> {
    let rows = {
        let conn = db.db()?;
        let mut stmt = conn.prepare(
            "SELECT c.approval,c.receipt FROM agent_approval_cards c
             JOIN agent_approvals a ON a.id=c.approval
             WHERE c.account=? AND c.state='sent' AND a.decision IS NULL AND a.expires>?",
        )?;
        stmt.query_map(params![account, now() as i64], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
    };
    for (approval, receipt) in rows {
        let Ok(wait) = serde_json::from_str::<cards::Wait>(&receipt) else {
            continue;
        };
        let Some((action, actor)) = wait.poll(im).await else {
            continue;
        };
        let decision = match action.id.as_str() {
            "approve" => "accept",
            "reject" => "decline",
            _ => continue,
        };
        let _ = db.write(|tx| {
            scheduler::decide_agent(
                tx,
                &json!({"id":approval,"action":decision}),
                &format!("tmm:{actor}"),
                now() as i64,
            )
        });
    }
    Ok(())
}

async fn sync_agent_results(im: &Mailbox, db: &Arc<Runtime>) -> Result<()> {
    let rows = {
        let conn = db.db()?;
        let mut stmt = conn.prepare(
            "SELECT a.id,c.account,c.chat,a.decision,coalesce(a.actor,''),a.kind,
                    coalesce(a.command,coalesce(a.reason,'')),a.run
             FROM agent_approvals a JOIN agent_approval_cards c ON c.approval=a.id
             WHERE a.decision IS NOT NULL AND c.sync_state IN ('none','pending')
             ORDER BY coalesce(a.decided,a.created) LIMIT 20",
        )?;
        stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, String>(7)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
    };
    for (approval, account, chat, decision, actor, kind, detail, run) in rows {
        let claimed = db.write(|tx| {
            Ok(tx.execute(
                "UPDATE agent_approval_cards SET sync_state='sending',updated=?
                 WHERE approval=? AND sync_state IN ('none','pending')",
                params![now() as i64, approval],
            )? == 1)
        })?;
        if !claimed {
            continue;
        }
        let sent = send_result_card(
            im,
            &account,
            &chat,
            "SuperWorkflow · Agent 审批结果",
            &decision,
            &actor,
            &format!("{kind} · {detail}"),
            &approval,
        )
        .await;
        let state = if sent.is_ok() { "sent" } else { "failed" };
        db.write(|tx| {
            tx.execute(
                "UPDATE agent_approval_cards SET sync_state=?,updated=? WHERE approval=?",
                params![state, now() as i64, approval],
            )?;
            emit(
                tx,
                Some(&run),
                "card.sync",
                json!({"id":approval,"status":state,"decision":decision,"actor":actor}),
                now() as i64,
            )?;
            Ok(())
        })?;
    }
    Ok(())
}

async fn poll_merge_replies(im: &Mailbox, account: &str, db: &Arc<Runtime>) -> Result<()> {
    let rows = {
        let conn = db.db()?;
        let mut stmt = conn.prepare(
            "SELECT c.receipt,a.id,a.nonce,a.revision,a.scope FROM approval_cards c
             JOIN approvals a ON a.id=c.approval
             WHERE c.account=? AND c.state='sent' AND a.action IS NULL AND a.expires>?",
        )?;
        stmt.query_map(params![account, now() as i64], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, String>(4)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
    };
    for (receipt, id, nonce, revision, scope) in rows {
        let Ok(wait) = serde_json::from_str::<cards::Wait>(&receipt) else {
            continue;
        };
        let Some((action, actor)) = wait.poll(im).await else {
            continue;
        };
        let decision = match action.id.as_str() {
            "approve" => "accept",
            "reject" => "decline",
            _ => continue,
        };
        let decision_v = json!({
            "id":id,"nonce":nonce,"revision":revision,"scope":scope,"action":decision
        });
        let _ = db
            .write(|tx| scheduler::decide(tx, &decision_v, &format!("tmm:{actor}"), now() as i64));
    }
    Ok(())
}

async fn sync_merge_results(im: &Mailbox, db: &Arc<Runtime>) -> Result<()> {
    let rows = {
        let conn = db.db()?;
        let mut stmt = conn.prepare(
            "SELECT a.id,c.account,c.chat,a.action,coalesce(a.actor,''),c.receipt,a.run
             FROM approvals a JOIN approval_cards c ON c.approval=a.id
             WHERE a.action IS NOT NULL AND c.state='sent' AND c.chat IS NOT NULL
               AND c.sync_state IN ('none','pending')
             ORDER BY coalesce(a.decided,0) LIMIT 20",
        )?;
        stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
    };
    for (id, account, chat, action, actor, receipt, run) in rows {
        let claimed = db.write(|tx| {
            Ok(tx.execute(
                "UPDATE approval_cards SET sync_state='sending',updated=?
                 WHERE approval=? AND sync_state IN ('none','pending')",
                params![now() as i64, id],
            )? == 1)
        })?;
        if !claimed {
            continue;
        }
        let detail = serde_json::from_str::<cards::Wait>(&receipt)
            .map(|wait| wait.amid().chars().take(16).collect::<String>())
            .unwrap_or_default();
        let sent = send_result_card(
            im,
            &account,
            &chat,
            "SuperWorkflow · 合并审批结果",
            &action,
            &actor,
            &format!("合并卡片 {detail}"),
            &id,
        )
        .await;
        let state = if sent.is_ok() { "sent" } else { "failed" };
        db.write(|tx| {
            tx.execute(
                "UPDATE approval_cards SET sync_state=?,updated=? WHERE approval=?",
                params![state, now() as i64, id],
            )?;
            emit(
                tx,
                Some(&run),
                "card.sync",
                json!({"id":id,"status":state,"decision":action,"actor":actor}),
                now() as i64,
            )?;
            Ok(())
        })?;
    }
    Ok(())
}

pub(crate) async fn sync_result(im: &Mailbox, db: &Arc<Runtime>, id: &str) {
    let is_agent = db
        .db()
        .ok()
        .and_then(|conn| {
            conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM agent_approvals WHERE id=?)",
                [id],
                |r| r.get::<_, bool>(0),
            )
            .ok()
        })
        .unwrap_or(false);
    let result = if is_agent {
        sync_agent_results(im, db).await
    } else {
        sync_merge_results(im, db).await
    };
    if let Err(error) = result {
        eprintln!("审批结果同步 TMM 失败: {error}");
    }
}

pub(crate) async fn listen(state: Shared) {
    loop {
        tokio::time::sleep(Duration::from_secs(2)).await;
        let Some((im, account, db)) = connections(&state).await else {
            continue;
        };
        if let Err(error) = deliver_agent_cards(&im, &account, &db).await {
            eprintln!("Agent 审批卡片投递失败: {error}");
        }
        if let Err(error) = deliver_merge_cards(&im, &account, &db).await {
            eprintln!("合并审批卡片投递失败: {error}");
        }
        if let Err(error) = poll_agent_replies(&im, &account, &db).await {
            eprintln!("Agent 审批回复读取失败: {error}");
        }
        if let Err(error) = poll_merge_replies(&im, &account, &db).await {
            eprintln!("合并审批回复读取失败: {error}");
        }
        if let Err(error) = sync_agent_results(&im, &db).await {
            eprintln!("Agent 审批结果同步失败: {error}");
        }
        if let Err(error) = sync_merge_results(&im, &db).await {
            eprintln!("合并审批结果同步失败: {error}");
        }
    }
}
