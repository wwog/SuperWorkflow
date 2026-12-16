use super::*;

const LEASE: i64 = 15;

pub(super) enum Outcome {
    Succeeded,
    Failed(&'static str),
    Cancelled,
}

pub(super) fn release(tx: &Transaction, id: &str, reason: &str, at: i64) -> Result<()> {
    tx.execute(
        "UPDATE run_attempts SET ended=?, reason=? WHERE run=? AND ended IS NULL",
        params![at, reason, id],
    )?;
    Ok(())
}

pub(super) fn finish(tx: &Transaction, id: &str, rev: i64, result: Outcome, at: i64) -> Result<()> {
    let (status, code) = match result {
        Outcome::Succeeded => ("succeeded", None),
        Outcome::Failed(code) => ("failed", Some(code)),
        Outcome::Cancelled => ("cancelled", None),
    };
    if matches!(result, Outcome::Cancelled) {
        ensure!(
            !tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM agent_jobs WHERE run=? AND intent=1)",
                [id],
                |r| r.get::<_, bool>(0)
            )?,
            "合并已开始，不可取消"
        );
    }
    let (stage, workflow, project, started, attempt): (String, String, String, i64, i64) = tx
        .query_row(
            "SELECT phase, workflow, project, coalesce(started,created), attempt FROM agent_runs
         WHERE id=? AND revision=? AND outcome IS NULL",
            params![id, rev],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .context("任务状态已变化")?;
    ensure!(
        tx.execute(
            "UPDATE agent_runs SET phase='finished', outcome=?,code=?,ended=?,revision=revision+1,
        lease_owner=NULL,lease_until=NULL,resume_at=NULL WHERE id=? AND revision=? AND phase=?",
            params![status, code, at, id, rev, stage]
        )? == 1,
        "任务状态已变化"
    );
    release(tx, id, status, at)?;
    if tx.execute(
        "UPDATE approvals SET action='cancel',actor='system',decided=?,revision=revision+1
        WHERE run=? AND action IS NULL",
        params![at, id],
    )? == 1
    {
        emit(
            tx,
            Some(id),
            "approval.resolved",
            json!({"action":"cancel","actor":"system"}),
            at,
        )?;
    }
    tx.execute(
        "UPDATE agent_approvals SET decision='cancel',actor='system',decided=?
         WHERE run=? AND decision IS NULL",
        params![at, id],
    )?;
    let event = emit(
        tx,
        Some(id),
        "run.outcome",
        json!({"status":status,"code":code,"stage":stage,
        "attempt":attempt,"startedAt":started,"durationMs":at.saturating_sub(started)*1000,
        "runId":id,"workflowId":workflow,"projectId":project}),
        at,
    )?;
    if status == "cancelled" {
        notify(tx, event, "任务已取消")?;
    } else {
        tx.execute(
            "INSERT INTO report_deliveries(run,event,next_at) VALUES(?,?,?)",
            params![id, event, at],
        )?;
    }
    Ok(())
}

// Local inbox delivery is transactional. A future remote sender must use event as its idempotency key.
fn deliver(tx: &Transaction, at: i64) -> Result<()> {
    let mut stmt = tx.prepare(
        "SELECT d.run,d.event,d.attempts,r.outcome,json_extract(r.plan,'$.scenario')
        FROM report_deliveries d JOIN agent_runs r ON r.id=d.run
        WHERE d.status='pending' AND d.next_at<=? ORDER BY event LIMIT 100",
    )?;
    let rows = stmt
        .query_map([at], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, u32>(2)? + 1,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, event, n, outcome, scenario) in rows {
        #[cfg(test)]
        let simulated_failure = scenario == "report_failure";
        #[cfg(not(test))]
        let simulated_failure = {
            let _ = scenario;
            false
        };
        let status = if !simulated_failure {
            "sent"
        } else if n >= 3 {
            "failed"
        } else {
            "pending"
        };
        let delivery = emit(
            tx,
            Some(&id),
            "report.delivery",
            json!({"status":status,"attempt":n}),
            at,
        )?;
        match status {
            "sent" => notify(
                tx,
                delivery,
                if outcome == "failed" {
                    "任务失败，查看报告"
                } else {
                    "任务成功，查看报告"
                },
            )?,
            "failed" => notify(tx, delivery, "本地报告投递失败，重试已用尽")?,
            _ => (),
        }
        tx.execute(
            "UPDATE report_deliveries SET status=?, attempts=?,next_at=? WHERE event=?",
            params![status, n, at + (1 << n), event],
        )?;
    }
    Ok(())
}

pub(super) fn request(
    tx: &Transaction,
    id: &str,
    rev: i64,
    at: i64,
    evidence: Option<String>,
) -> Result<()> {
    let plan: String =
        tx.query_row("SELECT plan FROM agent_runs WHERE id=?", [id], |r| r.get(0))?;
    let scope = ring::digest::digest(
        &ring::digest::SHA256,
        format!("{id}:{plan}:{}", evidence.as_deref().unwrap_or_default()).as_bytes(),
    );
    let digest = scope
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let expires = at + if evidence.is_some() { 86400 } else { 3600 };
    let approval = uid();
    tx.execute(
        "INSERT INTO approvals(id,run,nonce,scope,expires,evidence) VALUES(?,?,?,?,?,?)",
        params![approval, id, uid(), digest, expires, evidence],
    )?;
    ensure!(
        tx.execute(
            "UPDATE agent_runs SET phase='waiting_approval',revision=revision+1,
        lease_owner=NULL,lease_until=NULL WHERE id=? AND revision=? AND phase='running'",
            params![id, rev]
        )? == 1,
        "审批上下文已变化"
    );
    release(tx, id, "waiting_approval", at)?;
    let event = emit(
        tx,
        Some(id),
        "approval.requested",
        json!({"id":approval,"scopeDigest":digest,"expires":expires}),
        at,
    )?;
    notify(
        tx,
        event,
        if evidence.is_some() {
            "合并等待审批"
        } else {
            "等待审批"
        },
    )
}

pub(super) fn decide(tx: &Transaction, v: &Value, actor: &str, at: i64) -> Result<()> {
    let id = field(v, "id")?;
    let action = field(v, "action")?;
    ensure!(
        matches!(action, "accept" | "decline" | "cancel"),
        "不支持的审批动作"
    );
    let (run, rev): (String, i64) = tx
        .query_row(
            "SELECT a.run,r.revision FROM approvals a JOIN agent_runs r ON a.run=r.id
        WHERE a.id=? AND r.phase='waiting_approval'",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .context("审批已处理")?;
    ensure!(
        tx.execute(
            "UPDATE approvals SET action=?, actor=?, decided=?, revision=revision+1
        WHERE id=? AND revision=? AND nonce=? AND scope=? AND action IS NULL AND expires>?",
            params![
                action,
                actor,
                at,
                id,
                v["revision"].as_i64(),
                field(v, "nonce")?,
                field(v, "scope")?,
                at
            ]
        )? == 1,
        "审批已过期或范围已变化"
    );
    emit(
        tx,
        Some(&run),
        "approval.resolved",
        json!({"action":action,"actor":actor,"id":id}),
        at,
    )?;
    match action {
        "accept" => {
            ensure!(
                tx.execute(
                    "UPDATE agent_runs SET phase='queued_resume',revision=revision+1
                WHERE id=? AND revision=? AND phase='waiting_approval'",
                    params![run, rev]
                )? == 1,
                "任务已变化"
            );
            Ok(())
        }
        "decline" => finish(tx, &run, rev, Outcome::Failed("approval_rejected"), at),
        _ => finish(tx, &run, rev, Outcome::Cancelled, at),
    }
}

pub(super) fn decide_agent(tx: &Transaction, v: &Value, actor: &str, at: i64) -> Result<()> {
    let id = field(v, "id")?;
    let action = field(v, "action")?;
    ensure!(
        matches!(action, "accept" | "decline" | "cancel"),
        "不支持的审批动作"
    );
    let (run, rev): (String, i64) = tx
        .query_row(
            "SELECT a.run,r.revision FROM agent_approvals a JOIN agent_runs r ON r.id=a.run
             WHERE a.id=? AND a.decision IS NULL AND a.expires>?",
            params![id, at],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .context("审批已处理或已过期")?;
    ensure!(
        tx.execute(
            "UPDATE agent_approvals SET decision=?,actor=?,decided=?
             WHERE id=? AND decision IS NULL AND expires>?",
            params![action, actor, at, id, at],
        )? == 1,
        "审批已处理或已过期"
    );
    let event = emit(
        tx,
        Some(&run),
        "approval.resolved",
        json!({"action":action,"actor":actor,"id":id,"source":"agent"}),
        at,
    )?;
    if action == "cancel" {
        finish(tx, &run, rev, Outcome::Cancelled, at)?;
    } else {
        let _ = event;
    }
    Ok(())
}

pub(super) fn decide_any(tx: &Transaction, v: &Value, actor: &str, at: i64) -> Result<()> {
    let id = field(v, "id")?;
    if tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM agent_approvals WHERE id=?)",
        [id],
        |r| r.get::<_, bool>(0),
    )? {
        return decide_agent(tx, v, actor, at);
    }
    decide(tx, v, actor, at)
}

fn expire_agent(tx: &Transaction, at: i64) -> Result<()> {
    let mut stmt =
        tx.prepare("SELECT id,run FROM agent_approvals WHERE decision IS NULL AND expires<=?")?;
    let rows = stmt
        .query_map([at], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, run) in rows {
        if tx.execute(
            "UPDATE agent_approvals SET decision='decline',actor='system:expired',decided=?
             WHERE id=? AND decision IS NULL",
            params![at, id],
        )? == 1
        {
            emit(
                tx,
                Some(&run),
                "approval.expired",
                json!({"id":id,"source":"agent"}),
                at,
            )?;
        }
    }
    Ok(())
}

fn expire(tx: &Transaction, at: i64) -> Result<()> {
    let mut stmt = tx.prepare(
        "SELECT a.run,r.revision FROM approvals a JOIN agent_runs r ON r.id=a.run
        WHERE a.action IS NULL AND a.expires<=?",
    )?;
    let rows = stmt
        .query_map([at], |r| Ok((r.get::<_, String>(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, rev) in rows {
        tx.execute(
            "UPDATE approvals SET action='expired',actor='system',decided=?,revision=revision+1
            WHERE run=? AND action IS NULL",
            params![at, id],
        )?;
        emit(tx, Some(&id), "approval.expired", Value::Null, at)?;
        finish(tx, &id, rev, Outcome::Cancelled, at)?;
    }
    Ok(())
}

fn advance(tx: &Transaction, owner: &str, at: i64) -> Result<()> {
    let mut stmt = tx.prepare(
        "SELECT r.id,r.revision,r.provider,r.attempt,r.lease_until,a.started,r.plan
        FROM agent_runs r JOIN run_attempts a ON r.id=a.run AND a.ended IS NULL
        WHERE r.phase='running' AND (r.lease_owner=? OR r.lease_until<=?)",
    )?;
    let rows = stmt
        .query_map(params![owner, at], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, String>(6)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, rev, provider, attempt, until, started, plan) in rows {
        if until <= at {
            if tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM agent_jobs WHERE run=? AND intent=1)",
                [&id],
                |r| r.get::<_, bool>(0),
            )? {
                continue;
            }
            // Do not replay a lost turn. A real Worker will require session inspection.
            finish(tx, &id, rev, Outcome::Failed("worker_lost"), at)?;
            continue;
        }
        let plan: Value = serde_json::from_str(&plan)?;
        if plan["executor"] == "codex" {
            continue;
        }
        #[cfg(test)]
        advance_test(tx, owner, at, &id, rev, &provider, attempt, started, &plan)?;
        #[cfg(not(test))]
        {
            let _ = (owner, at, attempt, started, &provider, &plan);
            finish(
                tx,
                &id,
                rev,
                Outcome::Failed("unsupported_executor"),
                at,
            )?;
        }
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn advance_test(
    tx: &Transaction,
    owner: &str,
    at: i64,
    id: &str,
    rev: i64,
    provider: &str,
    attempt: i64,
    started: i64,
    plan: &Value,
) -> Result<()> {
    ensure!(plan["executor"] == "test", "未知的执行器");
    let scenario: Scenario = serde_json::from_value(plan["scenario"].clone())?;
    if at < started + 3 {
        tx.execute(
            "UPDATE agent_runs SET heartbeat=?,lease_until=? WHERE id=? AND lease_owner=? AND revision=?",
            params![at, at + LEASE, id, owner, rev],
        )?;
        return Ok(());
    }
    let response = match scenario {
        Scenario::Approval if attempt == 1 => "已生成模拟候选，等待审批。",
        Scenario::Cooldown if attempt == 1 => "模拟额度不足，等待共享额度恢复。",
        Scenario::Failure => "模拟验证未通过。",
        Scenario::Timeout => "模拟运行时限已耗尽。",
        Scenario::Codex => "Codex 任务由独立工作器执行。",
        _ => "模拟执行完成。",
    };
    tx.execute(
        "UPDATE agent_runs SET response=? WHERE id=? AND revision=? AND lease_owner=?",
        params![response, id, rev, owner],
    )?;
    emit(tx, Some(id), "agent.response", json!(response), at)?;
    match scenario {
        Scenario::Approval if attempt == 1 => request(tx, id, rev, at, None)?,
        Scenario::Cooldown if attempt == 1 => {
            tx.execute(
                "INSERT INTO provider_capacity VALUES(?,?) ON CONFLICT(provider)
                DO UPDATE SET retry_at=max(retry_at,excluded.retry_at)",
                params![provider, at + 30],
            )?;
            release(tx, id, "provider_usage_limit", at)?;
            tx.execute(
                "UPDATE agent_runs SET phase='queued_resume',lease_owner=NULL,lease_until=NULL,
                revision=revision+1 WHERE id=? AND revision=? AND phase='running'",
                params![id, rev],
            )?;
        }
        Scenario::Failure => finish(tx, id, rev, Outcome::Failed("verification_failed"), at)?,
        Scenario::Timeout => finish(tx, id, rev, Outcome::Failed("wall_time_limit"), at)?,
        _ => finish(tx, id, rev, Outcome::Succeeded, at)?,
    }
    Ok(())
}

fn capacity(tx: &Transaction, at: i64) -> Result<()> {
    let mut stmt = tx.prepare(
        "SELECT r.id,c.retry_at,r.revision FROM agent_runs r
        LEFT JOIN provider_capacity c ON r.provider=c.provider AND c.retry_at>?1
        WHERE (r.phase IN ('queued','queued_resume') AND r.turn_active=1 AND c.retry_at IS NOT NULL)
           OR (r.phase='deferred' AND c.retry_at IS NOT r.resume_at)",
    )?;
    let rows = stmt
        .query_map([at], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<i64>>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, retry, rev) in rows {
        tx.execute("UPDATE agent_runs SET resume_at=?1,phase=CASE WHEN ?1 IS NOT NULL THEN 'deferred'
            WHEN attempt>0 THEN 'queued_resume' ELSE 'queued' END,revision=revision+1 WHERE id=?2 AND revision=?3",
            params![retry,id,rev])?;
        emit(
            tx,
            Some(&id),
            if retry.is_some() {
                "provider.deferred"
            } else {
                "provider.ready"
            },
            json!({"retryAt":retry}),
            at,
        )?;
    }
    Ok(())
}

// Rotate projects and workflows by their last successful claim. A blocked head
// never prevents a different workflow from taking an available slot.
fn claim(tx: &Transaction, owner: &str, at: i64) -> Result<bool> {
    let row=tx.query_row("SELECT r.id,r.project,r.workflow,r.revision FROM agent_runs r
        JOIN project_queues p ON r.project=p.project
        WHERE p.paused=0 AND r.turn_active=1 AND r.phase IN ('queued','queued_resume')
        AND (SELECT count(*) FROM agent_runs x WHERE x.project=p.project AND x.phase='running' AND x.turn_active=1)<p.max_active
        AND NOT EXISTS(SELECT 1 FROM agent_runs x WHERE x.workflow=r.workflow AND x.phase='running' AND x.turn_active=1)
        AND NOT EXISTS(SELECT 1 FROM agent_runs x WHERE x.workflow=r.workflow AND x.subject=r.subject
            AND x.seq<r.seq AND x.outcome IS NULL)
        ORDER BY p.last_claim,coalesce((SELECT max(seq) FROM run_attempts WHERE workflow=r.workflow),0),r.seq
        LIMIT 1",[],|r| Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,i64>(3)?))).optional()?;
    let Some((id, project, workflow, rev)) = row else {
        return Ok(false);
    };
    ensure!(
        tx.execute(
            "UPDATE agent_runs SET phase='running',lease_owner=?1,lease_until=?2,heartbeat=?3,
        started=coalesce(started,?3),attempt=attempt+1,revision=revision+1
        WHERE id=?4 AND revision=?5 AND phase IN ('queued','queued_resume')",
            params![owner, at + LEASE, at, id, rev]
        )? == 1,
        "领取冲突"
    );
    tx.execute(
        "INSERT INTO run_attempts(run,workflow,owner,started) VALUES(?,?,?,?)",
        params![id, workflow, owner, at],
    )?;
    tx.execute(
        "UPDATE project_queues SET last_claim=? WHERE project=?",
        params![tx.last_insert_rowid(), project],
    )?;
    emit(tx, Some(&id), "run.running", Value::Null, at)?;
    Ok(true)
}

impl Runtime {
    pub fn tick(&self, at: i64, host_limit: i64) -> Result<()> {
        self.write(|tx| {
            expire(tx, at)?;
            expire_agent(tx, at)?;
            advance(tx, &self.owner, at)?;
            capacity(tx, at)?;
            live::resume(tx, &self.owner, at)?;
            let active: i64 = tx.query_row(
                "SELECT count(*) FROM agent_runs WHERE phase='running' AND turn_active=1",
                [],
                |r| r.get(0),
            )?;
            for _ in active..host_limit {
                if !claim(tx, &self.owner, at)? {
                    break;
                }
            }
            deliver(tx, at)
        })
    }
}
