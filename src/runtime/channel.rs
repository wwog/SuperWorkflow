//! A transport receipt references one immutable decision, never a workflow cursor.
use super::*;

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
    let (run,evidence,expires):(String,String,i64)=db.db()?.query_row(
        "SELECT run,evidence,expires FROM approvals WHERE id=? AND action IS NULL AND evidence IS NOT NULL
         AND scope=? AND revision=? AND nonce=? AND expires>?",
        params![id,field(v,"scope")?,v["revision"].as_i64(),field(v,"nonce")?,now() as i64],
        |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).context("合并审批已失效")?;
    let m: workspace::Merge = serde_json::from_str(&evidence)?;
    let html = format!(
        "<p>仅批准本次提交 {}</p><p>目标版本 {}</p><p>任务 {run}</p><p>截止 {}</p><p>请在 Web 核对实际差异后决定。</p>",
        m.commit,
        m.expected,
        chrono::DateTime::from_timestamp(expires, 0)
            .context("时间错误")?
            .to_rfc3339()
    );
    let card = cards::model(
        &json!({"account":account,"chat":field(v,"chat")?,"allowed":allowed,"interactive":true,
        "title":"SuperWorkflow · 合并审批","html":html,
        "actions":[{"id":"approve","label":"批准合并","style":"primary","behavior":"continue"},
            {"id":"reject","label":"拒绝合并","style":"neutral","behavior":"stop"}]})
        .to_string(),
        &account,
    )?;
    db.write(|tx| {
        ensure!(
            tx.execute(
                "INSERT OR IGNORE INTO approval_cards(approval,account,state)
            SELECT id,?,'sending' FROM approvals WHERE id=? AND action IS NULL AND expires>?",
                params![account, id, now() as i64]
            )? == 1,
            "已投递或审批已失效，请在 Web 处理"
        );
        emit(tx, Some(&run), "card.sending", json!(id), now() as i64)?;
        Ok(())
    })?;
    let sent = cards::send(&im, card, &json!({}), id).await;
    let receipt = sent
        .as_ref()
        .ok()
        .and_then(|r| r.as_ref())
        .map(|r| json!(r).to_string());
    let status = if receipt.is_some() { "sent" } else { "unknown" };
    db.write(|tx| {
        tx.execute(
            "UPDATE approval_cards SET receipt=?,state=? WHERE approval=?",
            params![receipt, status, id],
        )?;
        emit(tx, Some(&run), "card.delivery", json!(status), now() as i64)?;
        Ok(())
    })?;
    sent?.context("审批卡片没有回执")?;
    Ok(json!({"ok":true}))
}

pub(crate) async fn listen(state: Shared) {
    loop {
        tokio::time::sleep(Duration::from_secs(5)).await;
        let (im, account, db) = {
            let s = state.lock().await;
            let Some(im) = s.im.clone() else { continue };
            let Some(binding) = s.data.apps.get("im") else {
                continue;
            };
            (im, binding.account.clone(), s.runtime.clone())
        };
        let Ok(rows) = waiting(&db, &account) else {
            continue;
        };
        for (wait, mut decision) in rows {
            let Some((action, actor)) = wait.poll(&im).await else {
                continue;
            };
            let s = state.lock().await;
            if !s.data.apps.get("im").is_some_and(|b| b.account == account) {
                break;
            }
            decision["action"] = json!(match action.id.as_str() {
                "approve" => "accept",
                "reject" => "decline",
                _ => continue,
            });
            let _ = db.write(|tx| {
                scheduler::decide(tx, &decision, &format!("tmm:{actor}"), now() as i64)
            });
        }
    }
}

fn waiting(db: &Runtime, account: &str) -> Result<Vec<(cards::Wait, Value)>> {
    let conn = db.db()?;
    let mut stmt=conn.prepare("SELECT c.receipt,a.id,a.nonce,a.revision,a.scope FROM approval_cards c
        JOIN approvals a ON a.id=c.approval WHERE c.account=? AND c.state='sent' AND a.action IS NULL AND a.expires>?")?;
    let mut rows = stmt.query(params![account, now() as i64])?;
    let mut result = vec![];
    while let Some(row) = rows.next()? {
        result.push((serde_json::from_str(&row.get::<_,String>(0)?)?,json!({"id":row.get::<_,String>(1)?,
            "nonce":row.get::<_,String>(2)?,"revision":row.get::<_,i64>(3)?,"scope":row.get::<_,String>(4)?})));
    }
    Ok(result)
}
