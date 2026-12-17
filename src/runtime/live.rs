use super::*;
use rusqlite::{OptionalExtension, params_from_iter};
use scheduler::{Outcome, finish};
use workspace::{Merge, Workspace};

fn time() -> i64 {
    now() as i64
}

fn rollback_status(id: String, phase: String, outcome: Option<String>) -> Value {
    let status = match outcome.as_deref() {
        Some("succeeded") => "succeeded",
        Some("failed") => "failed",
        Some("cancelled") => "cancelled",
        _ if phase == "finished" => "finished",
        _ => "running",
    };
    json!({
        "runId": id,
        "phase": phase,
        "outcome": outcome,
        "status": status,
    })
}

#[allow(clippy::too_many_arguments)]
fn submit(
    tx: &Transaction,
    w: &Work,
    path: &str,
    subject: &str,
    version: &str,
    prompt: &str,
    approval: bool,
    bug: Value,
    policy: AgentPolicy,
    model: &str,
    effort: &str,
    at: i64,
) -> Result<String> {
    let project = key(&w.flow.source, &w.flow.project)?;
    let branch = workspace::target(Path::new(path))?;
    let input = json!({"repo":path,"branch":branch,"prompt":prompt,"model":model,
        "effort":effort,"approval":approval,"bug":bug,"agentPolicy":policy});
    enqueue(
        tx,
        Input {
            work: w,
            project: &project,
            subject_type: "issue",
            subject,
            version,
            snapshot: input,
            scenario: Scenario::Codex,
            provider: "codex:local",
        },
        at,
    )?
    .context("队列已满，保留事件等待下次扫描")
}

impl Runtime {
    #[allow(clippy::too_many_arguments)]
    pub fn repair_with_policy(
        &self,
        w: &Work,
        path: &str,
        bug: &Value,
        prompt: &str,
        approval: bool,
        policy: AgentPolicy,
        model: &str,
        effort: &str,
    ) -> Result<String> {
        let subject = field(bug, "id")?;
        let version = bug["modified"]
            .as_str()
            .filter(|x| !x.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| {
                format!(
                    "{:?}",
                    ring::digest::digest(&ring::digest::SHA256, bug.to_string().as_bytes())
                )
            });
        self.write(|tx| {
            submit(
                tx,
                w,
                path,
                subject,
                &version,
                prompt,
                approval,
                bug.clone(),
                policy,
                model,
                effort,
                time(),
            )
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn rollback_with_policy(
        &self,
        source: &str,
        project: &str,
        repo: &str,
        subject: &str,
        title: &str,
        prompt: &str,
        policy: AgentPolicy,
        model: &str,
        effort: &str,
        rollback: Value,
    ) -> Result<String> {
        let project_key = key(source, project)?;
        let branch = workspace::target(Path::new(repo))?;
        let mut work = Work {
            uid: format!("manual/rollback/{}/{}", project_key, uid()),
            revision: 1,
            ..Default::default()
        };
        work.flow.name = format!("Agent 撤回 · {title}");
        work.flow.source = source.to_owned();
        work.flow.project = project.to_owned();
        let version = rollback["originalRunId"]
            .as_str()
            .filter(|value| !value.is_empty())
            .unwrap_or(subject)
            .to_owned();
        let input = json!({
            "repo": repo,
            "branch": branch,
            "prompt": prompt,
            "model": model,
            "effort": effort,
            "approval": false,
            "bug": Value::Null,
            "agentPolicy": policy,
            "rollback": rollback,
        });
        self.write(|tx| {
            let original_run_id = rollback["originalRunId"].as_str().unwrap_or_default();
            let active: i64 = tx.query_row(
                "SELECT count(*) FROM agent_runs WHERE outcome IS NULL
                 AND json_extract(plan,'$.input.rollback.issueId')=?1
                 AND json_extract(plan,'$.input.rollback.source')=?2
                 AND json_extract(plan,'$.input.rollback.project')=?3",
                params![subject, source, project],
                |row| row.get(0),
            )?;
            ensure!(active == 0, "该事项已有进行中的 Agent 撤回任务");
            let succeeded: i64 = tx.query_row(
                "SELECT count(*) FROM agent_runs WHERE outcome='succeeded'
                 AND json_extract(plan,'$.input.rollback.issueId')=?1
                 AND json_extract(plan,'$.input.rollback.originalRunId')=?2",
                params![subject, original_run_id],
                |row| row.get(0),
            )?;
            ensure!(succeeded == 0, "该修复已完成 Agent 撤回");
            enqueue(
                tx,
                Input {
                    work: &work,
                    project: &project_key,
                    subject_type: "rollback",
                    subject,
                    version: &version,
                    snapshot: input,
                    scenario: Scenario::Codex,
                    provider: "codex:local",
                },
                time(),
            )?
            .context("队列已满，保留事项稍后重试")
        })
    }

    pub fn task_snapshot(&self, run_id: &str) -> Result<Option<Value>> {
        let db = self.db()?;
        let row = db
            .query_row(
                "SELECT r.id,r.project,r.workflow,r.subject,r.plan,r.phase,r.outcome,coalesce(r.code,''),
                        r.created,r.started,r.ended,coalesce(r.response,''),
                        coalesce(j.stage,''),j.workspace,j.candidate,j.integration,
                        coalesce(j.merged,0),coalesce(j.cleaned,0),coalesce(j.error,'')
                 FROM agent_runs r LEFT JOIN agent_jobs j ON j.run=r.id WHERE r.id=?1",
                [run_id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, String>(5)?,
                        row.get::<_, Option<String>>(6)?,
                        row.get::<_, String>(7)?,
                        row.get::<_, i64>(8)?,
                        row.get::<_, Option<i64>>(9)?,
                        row.get::<_, Option<i64>>(10)?,
                        row.get::<_, String>(11)?,
                        row.get::<_, String>(12)?,
                        row.get::<_, Option<String>>(13)?,
                        row.get::<_, Option<String>>(14)?,
                        row.get::<_, Option<String>>(15)?,
                        row.get::<_, i64>(16)?,
                        row.get::<_, i64>(17)?,
                        row.get::<_, String>(18)?,
                    ))
                },
            )
            .optional()?;
        let Some((
            id,
            project,
            workflow,
            subject,
            plan_raw,
            phase,
            outcome,
            code,
            created,
            started,
            ended,
            response,
            stage,
            workspace_raw,
            candidate_raw,
            integration_raw,
            merged_raw,
            cleaned_raw,
            error,
        )) = row
        else {
            return Ok(None);
        };
        let mut latest_outbox = BTreeMap::new();
        let mut stmt = db.prepare(
            "SELECT kind,detail FROM outbox WHERE run=?1 AND seq IN (
                SELECT MAX(seq) FROM outbox WHERE run=?1 AND kind IN (
                    'prepare_worktree','git.candidate','merge.intent','merge','verify','git.cleanup'
                ) GROUP BY kind
             )",
        )?;
        let mut rows = stmt.query([&id])?;
        while let Some(row) = rows.next()? {
            let kind: String = row.get(0)?;
            let detail: String = row.get(1)?;
            latest_outbox.insert(
                kind,
                serde_json::from_str::<Value>(&detail)
                    .unwrap_or_else(|_| Value::String(detail.clone())),
            );
        }
        drop(rows);
        drop(stmt);
        drop(db);

        let plan: Value = serde_json::from_str(&plan_raw)?;
        let mut workspace: Option<Value> = workspace_raw
            .as_deref()
            .and_then(|raw| serde_json::from_str(raw).ok());
        if workspace.is_none() {
            workspace = latest_outbox.get("prepare_worktree").cloned();
        }
        let candidate = candidate_raw
            .or_else(|| {
                latest_outbox
                    .get("git.candidate")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
            .unwrap_or_default();
        let mut integration: Option<Value> = integration_raw
            .as_deref()
            .and_then(|raw| serde_json::from_str(raw).ok());
        if integration.is_none()
            && let Some(merge) = latest_outbox.get("merge")
        {
            let intent = latest_outbox
                .get("merge.intent")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let verify = latest_outbox
                .get("verify")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let parents = merge["parents"].as_array();
            let expected = intent["expected"]
                .as_str()
                .or_else(|| {
                    parents
                        .and_then(|items| items.first())
                        .and_then(Value::as_str)
                })
                .unwrap_or("");
            let merged_candidate = parents
                .and_then(|items| items.get(1))
                .and_then(Value::as_str)
                .unwrap_or("");
            integration = Some(json!({
                "target": intent["target"],
                "expected": expected,
                "candidate": merged_candidate,
                "commit": merge["commit"],
                "tree": verify["tree"],
                "stat": verify["stat"],
                "diff": verify["diff"],
                "checks": verify["checks"],
            }));
        }
        let merge = integration.as_ref().map(|value| {
            json!({
                "target": value["target"],
                "expected": value["expected"],
                "candidate": value["candidate"],
                "commit": value["commit"],
                "tree": value["tree"],
                "stat": value["stat"],
                "checks": value["checks"],
            })
        });
        let merged = merged_raw != 0 || latest_outbox.contains_key("merge");
        let cleaned = cleaned_raw != 0
            || latest_outbox
                .get("git.cleanup")
                .and_then(|value| value["removed"].as_bool())
                .unwrap_or(false);
        Ok(Some(json!({
            "id": id,
            "project": project,
            "workflow": workflow,
            "subject": subject,
            "phase": phase,
            "outcome": outcome,
            "code": code,
            "stage": stage,
            "error": error,
            "created": created,
            "started": started,
            "ended": ended,
            "response": response,
            "model": plan.pointer("/input/model"),
            "effort": plan.pointer("/input/effort"),
            "repo": plan.pointer("/input/repo"),
            "workspace": workspace,
            "candidate": candidate,
            "integration": integration,
            "merge": merge,
            "merged": merged,
            "cleaned": cleaned,
            "rollback": plan.pointer("/input/rollback").cloned().unwrap_or(Value::Null),
        })))
    }

    pub fn rollback_tasks(
        &self,
        source: &str,
        project: &str,
        issue_id: &str,
    ) -> Result<Vec<Value>> {
        let ids = {
            let db = self.db()?;
            let mut stmt = db.prepare(
                "SELECT id FROM agent_runs
                 WHERE json_extract(plan,'$.input.rollback.issueId')=?1
                   AND json_extract(plan,'$.input.rollback.source')=?2
                   AND json_extract(plan,'$.input.rollback.project')=?3
                 ORDER BY seq DESC LIMIT 20",
            )?;
            let rows = stmt.query_map(params![issue_id, source, project], |row| {
                row.get::<_, String>(0)
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        let mut tasks = Vec::new();
        for id in ids {
            if let Some(task) = self.task_snapshot(&id)? {
                tasks.push(task);
            }
        }
        Ok(tasks)
    }

    pub fn rollback_state(&self, original_run_id: &str) -> Result<Value> {
        let db = self.db()?;
        let row = db
            .query_row(
                "SELECT id,phase,outcome FROM agent_runs
                 WHERE json_extract(plan,'$.input.rollback.originalRunId')=?
                 ORDER BY seq DESC LIMIT 1",
                [original_run_id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Option<String>>(2)?,
                    ))
                },
            )
            .optional()?;
        Ok(row
            .map(|(id, phase, outcome)| rollback_status(id, phase, outcome))
            .unwrap_or_else(|| json!({"status":"none"})))
    }

    pub fn rollback_states(&self, original_ids: &[String]) -> Result<BTreeMap<String, Value>> {
        let mut states = BTreeMap::new();
        if original_ids.is_empty() {
            return Ok(states);
        }
        let placeholders = vec!["?"; original_ids.len()].join(",");
        let db = self.db()?;
        let mut stmt = db.prepare(&format!(
            "SELECT json_extract(plan,'$.input.rollback.originalRunId'),id,phase,outcome
             FROM agent_runs
             WHERE json_extract(plan,'$.input.rollback.originalRunId') IN ({placeholders})
             ORDER BY seq DESC"
        ))?;
        let mut rows = stmt.query(params_from_iter(original_ids.iter()))?;
        while let Some(row) = rows.next()? {
            let original: Option<String> = row.get(0)?;
            let Some(original) = original else {
                continue;
            };
            let id: String = row.get(1)?;
            let phase: String = row.get(2)?;
            let outcome: Option<String> = row.get(3)?;
            states
                .entry(original)
                .or_insert_with(|| rollback_status(id, phase, outcome));
        }
        Ok(states)
    }

    pub fn finished_workflow_waits(&self) -> Result<Vec<FinishedWait>> {
        let db = self.db()?;
        let mut stmt = db.prepare(
            "SELECT w.run,w.workflow,r.outcome,coalesce(r.code,''),coalesce(r.response,'')
             FROM workflow_waits w JOIN agent_runs r ON r.id=w.run
             WHERE w.acked IS NULL AND r.outcome IS NOT NULL
             ORDER BY r.ended,w.created LIMIT 500",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }
    pub fn has_run(&self, run: &str) -> bool {
        self.db()
            .ok()
            .and_then(|db| {
                db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM agent_runs WHERE id=?)",
                    [run],
                    |row| row.get::<_, bool>(0),
                )
                .ok()
            })
            .unwrap_or(false)
    }
    pub fn finished_run(&self, run: &str) -> Result<Option<FinishedWait>> {
        let db = self.db()?;
        Ok(db
            .query_row(
                "SELECT r.id,r.workflow,r.outcome,coalesce(r.code,''),coalesce(r.response,'')
                 FROM agent_runs r WHERE r.id=? AND r.outcome IS NOT NULL",
                [run],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, String>(4)?,
                    ))
                },
            )
            .optional()?)
    }
    pub fn ack_workflow_wait(&self, run: &str) -> Result<()> {
        self.write(|tx| {
            tx.execute(
                "UPDATE workflow_waits SET acked=? WHERE run=?",
                params![time(), run],
            )?;
            Ok(())
        })
    }
}

pub(crate) type FinishedWait = (String, String, String, String, String);

// Integration after approval or a dirty checkout never consumes a model slot.
pub(super) fn resume(tx: &Transaction, owner: &str, at: i64) -> Result<()> {
    tx.execute("UPDATE agent_runs SET phase='running',lease_owner=?1,lease_until=?2,heartbeat=?3,revision=revision+1
        WHERE id IN (SELECT run FROM agent_jobs WHERE (resume_after IS NULL OR resume_after<=?3))
        AND turn_active=0 AND phase='queued_resume' AND project IN (SELECT project FROM project_queues WHERE paused=0)",
        params![owner,at+60,at])?;
    tx.execute("UPDATE agent_runs SET lease_owner=?,lease_until=?,revision=revision+1 WHERE phase='running'
        AND lease_until<=? AND id IN (SELECT run FROM agent_jobs WHERE intent=1)",params![owner,at+60,at])?;
    Ok(())
}

struct Task {
    db: Arc<Runtime>,
    id: String,
    rev: i64,
    project: String,
    workflow: String,
    subject: String,
    plan: Value,
    workspace: Option<Workspace>,
    integration: Option<Merge>,
    candidate: Option<String>,
    recover: bool,
}
impl Runtime {
    pub fn dispatch(self: &Arc<Self>, state: &Shared) -> Result<()> {
        let jobs=self.write(|tx|{
            let mut stmt=tx.prepare("SELECT id,revision,project,workflow,subject,plan,workspace,integration,intent,candidate
                FROM agent_runs r JOIN agent_jobs j ON j.run=r.id WHERE phase='running' AND lease_owner=?
                AND j.dispatch_rev IS NOT revision")?;
            let mut rows=stmt.query([&self.owner])?;
            let mut jobs=vec![];
            while let Some(row)=rows.next()?{
                jobs.push(Task{db:self.clone(),id:row.get(0)?,rev:row.get(1)?,project:row.get(2)?,workflow:row.get(3)?,subject:row.get(4)?,
                    plan:serde_json::from_str(&row.get::<_,String>(5)?)?,
                    workspace:row.get::<_,Option<String>>(6)?.map(|s|serde_json::from_str(&s)).transpose()?,
                    integration:row.get::<_,Option<String>>(7)?.map(|s|serde_json::from_str(&s)).transpose()?,recover:row.get(8)?,candidate:row.get(9)?});
            }
            for j in &jobs{
                tx.execute("UPDATE agent_jobs SET dispatch_rev=? WHERE run=?",params![j.rev,j.id])?;
            }
            Ok(jobs)
        })?;
        for task in jobs {
            let state = state.clone();
            tokio::spawn(async move {
                if let Err(error) = task.run(state).await {
                    let reason = error.to_string();
                    let code = if reason.contains("merge_conflict") {
                        "merge_conflict"
                    } else if reason.contains("verification_failed") {
                        "verification_failed"
                    } else if reason.contains("wall_time_limit") {
                        "wall_time_limit"
                    } else if reason.contains("额度") {
                        "provider_usage_limit"
                    } else if reason.contains("人工检查") {
                        "merge_recovery"
                    } else {
                        "agent_error"
                    };
                    let _ = task.update(|tx| {
                        if code=="provider_usage_limit"{
                            let until=time()+300;
                            tx.execute("INSERT INTO provider_capacity(provider,retry_at) SELECT provider,? FROM agent_runs WHERE id=?
                                ON CONFLICT(provider) DO UPDATE SET retry_at=max(retry_at,excluded.retry_at)",params![until,task.id])?;
                            let safe:bool=tx.query_row("SELECT attempt<3 AND NOT EXISTS(
                                SELECT 1 FROM outbox WHERE run=?1 AND kind='agent.tool')
                                FROM agent_runs WHERE id=?1",[&task.id],|r|r.get(0))?;
                            if safe{
                                tx.execute("UPDATE agent_runs SET phase='deferred',lease_owner=NULL,lease_until=NULL,
                                    resume_at=?,revision=revision+1 WHERE id=?",params![until,task.id])?;
                                tx.execute("UPDATE agent_jobs SET stage='deferred' WHERE run=?",[&task.id])?;
                                tx.execute("UPDATE run_attempts SET ended=?,reason='provider_usage_limit' WHERE run=? AND ended IS NULL",params![time(),task.id])?;
                                emit(tx,Some(&task.id),"provider.deferred",json!({"retryAt":until}),time())?;
                                return Ok(())
                            }
                        }
                        tx.execute(
                            "UPDATE agent_jobs SET error=? WHERE run=?",
                            params![reason, task.id],
                        )?;
                        emit(tx, Some(&task.id), "agent.error", json!(reason), time())?;
                        finish(tx, &task.id, task.rev, Outcome::Failed(code), time())
                    });
                }
            });
        }
        Ok(())
    }
}

impl Task {
    fn update<T>(&self, change: impl FnOnce(&Transaction) -> Result<T>) -> Result<T> {
        self.db.write(|tx|{
            let at=time();
            ensure!(tx.execute("UPDATE agent_runs SET heartbeat=?,lease_until=? WHERE id=? AND revision=? AND phase='running'
                AND lease_owner=? AND lease_until>?",params![at,at+60,self.id,self.rev,self.db.owner,at])?==1,"任务已取消或租约已失效");
            change(tx)
        })
    }
    fn event(&self, kind: &str, data: Value) -> Result<()> {
        self.update(|tx| {
            if kind == "heartbeat" {
                return Ok(());
            }
            if kind == "agent.response" {
                tx.execute(
                    "UPDATE agent_runs SET response=? WHERE id=?",
                    params![data.as_str(), self.id],
                )?;
            }
            emit(tx, Some(&self.id), kind, data, time())?;
            Ok(())
        })
    }
    fn stage(&self, name: &str, detail: Value) -> Result<()> {
        self.update(|tx| {
            tx.execute(
                "UPDATE agent_jobs SET stage=? WHERE run=?",
                params![name, self.id],
            )?;
            emit(tx, Some(&self.id), name, detail, time())?;
            Ok(())
        })
    }

    fn begin_approval(&self, method: &str, params: &Value) -> Result<codex::ApprovalStart> {
        let policy: AgentPolicy =
            serde_json::from_value(self.plan["input"]["agentPolicy"].clone()).unwrap_or_default();
        let kind = match method {
            "item/commandExecution/requestApproval" => "command",
            "item/fileChange/requestApproval" => "file",
            "item/permissions/requestApproval" => "permissions",
            _ => bail!("不支持的审批请求类型"),
        };
        let command = params["command"].as_str().map(str::to_owned);
        let matched = command
            .as_deref()
            .and_then(|value| blacklist_match(value, &policy.blacklist));
        if matched.is_none() {
            self.event(
                "approval.auto",
                json!({"kind":kind,"command":command,"reason":params["reason"]}),
            )?;
            return Ok(codex::ApprovalStart::Reply(match kind {
                "permissions" => {
                    json!({"permissions":params["permissions"].clone(),"scope":"turn"})
                }
                _ => json!({"decision":"accept"}),
            }));
        }
        let id = uid();
        let tmm_enabled = policy.tmm_approval && !policy.tmm_chat.is_empty();
        self.update(|tx| {
            tx.execute(
                "INSERT INTO agent_approvals(id,run,kind,request,command,reason,matched,
                    tmm_enabled,tmm_chat,tmm_allowed,tmm_account,created,expires)
                 VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)",
                params![
                    id,
                    self.id,
                    kind,
                    params.to_string(),
                    command,
                    params["reason"].as_str(),
                    matched,
                    i64::from(tmm_enabled),
                    policy.tmm_chat,
                    json!(policy.tmm_allowed).to_string(),
                    policy.tmm_account,
                    time(),
                    time() + 3600
                ],
            )?;
            if tmm_enabled {
                tx.execute(
                    "INSERT INTO agent_approval_cards(approval,account,chat,allowed,state,updated)
                     VALUES(?,?,?,?,'pending',?)",
                    params![
                        id,
                        policy.tmm_account,
                        policy.tmm_chat,
                        json!(policy.tmm_allowed).to_string(),
                        time()
                    ],
                )?;
            }
            emit(
                tx,
                Some(&self.id),
                "approval.requested",
                json!({
                    "id":id,"source":"agent","kind":kind,"command":command,
                    "reason":params["reason"],"matched":matched,"tmm":tmm_enabled
                }),
                time(),
            )?;
            Ok(())
        })?;
        Ok(codex::ApprovalStart::Pending(id))
    }

    fn poll_approval(&self, approval: &str) -> Result<Option<String>> {
        let db = self.db.db()?;
        let value = db
            .query_row(
                "SELECT decision FROM agent_approvals WHERE id=? AND run=?",
                params![approval, self.id],
                |r| r.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten();
        Ok(value)
    }

    async fn run(&self, state: Shared) -> Result<()> {
        let input = &self.plan["input"];
        let repo = Path::new(field(input, "repo")?);
        ensure!(
            state
                .lock()
                .await
                .data
                .projects
                .get(&self.project)
                .is_some_and(|p| Path::new(p) == repo),
            "任务项目已解绑或目录已变化"
        );
        let ws = match &self.workspace {
            Some(w) => w.clone(),
            None => {
                let root = PathBuf::from(env::var("HOME")?).join(".codex/worktrees");
                let w = Workspace::new(repo, field(input, "branch")?, &self.id, &root)?;
                self.update(|tx| {
                    tx.execute(
                        "UPDATE agent_jobs SET workspace=?,stage='prepare_worktree' WHERE run=?",
                        params![json!(w).to_string(), self.id],
                    )?;
                    emit(tx, Some(&self.id), "prepare_worktree", json!(w), time())?;
                    Ok(())
                })?;
                w.prepare()?;
                w
            }
        };
        let mut integration = self.integration.clone();
        if integration.is_none()
            && let Some(sha) = &self.candidate
        {
            // A conflict resolution turn gets its own normal scheduler slot.
            // Recheck the target after queueing, before spending model tokens.
            let plan = ws.plan(sha)?;
            let m = if plan.conflicts.is_empty() {
                self.release_turn()?;
                ws.verify(&plan, &plan.tree, &self.id)?
            } else {
                let resolution = ws.resolution(&plan)?;
                self.stage("resolve_conflict",json!({"worktree":resolution.path,"files":plan.conflicts,"expected":plan.expected,"candidate":sha}))?;
                let prompt = format!(
                    "解决 Git 合并冲突。当前工作区已检出 Git 自动合并快照，HEAD^1 是目标分支 {}，HEAD^2 是候选提交 {}。仅修改冲突文件 {}。检查两边相对共同祖先的差异，保留目标分支已有功能和候选修复，不能直接覆盖一方。移除冲突标记并执行相关测试。无法兼容时返回 failed 并说明原因。不要执行 git add、commit 或 merge。原开发任务仅供理解意图：\n{}",
                    plan.expected,
                    sha,
                    json!(plan.conflicts),
                    field(input, "prompt")?
                );
                self.develop(&resolution, &prompt).await?;
                let tree = resolution.resolved_tree(&plan)?;
                let m = ws.verify(&plan, &tree, &self.id)?;
                resolution.close_resolution(&m)?;
                self.stage(
                    "merge.resolved",
                    json!({"tree":tree,"files":plan.conflicts}),
                )?;
                m
            };
            integration = self.record_merge(m, input["approval"] == true)?;
            if integration.is_none() {
                return Ok(());
            }
        }
        if integration.is_none() {
            self.stage(
                "agent_turn",
                json!({"model":input["model"],"effort":input["effort"]}),
            )?;
            self.develop(&ws, field(input, "prompt")?).await?;
            self.stage("commit_candidate", Value::Null)?;
            let Some(candidate) = ws.commit(&self.id, &self.workflow, &self.subject)? else {
                self.stage("no_changes", Value::Null)?;
                return self.complete(&ws);
            };
            self.update(|tx| {
                tx.execute(
                    "UPDATE agent_jobs SET candidate=? WHERE run=?",
                    params![candidate, self.id],
                )?;
                emit(
                    tx,
                    Some(&self.id),
                    "git.candidate",
                    json!(candidate),
                    time(),
                )?;
                Ok(())
            })?;
            let new = self.prepare(&ws, &candidate, input["approval"] == true)?;
            if new.is_none() {
                return Ok(());
            }
            integration = new;
        }
        let mut m = integration.context("缺少集成结果")?;
        let (store, binding) = {
            let svc = state.lock().await;
            ensure!(
                svc.data
                    .projects
                    .get(&self.project)
                    .is_some_and(|p| Path::new(p) == repo),
                "项目目录绑定已变化"
            );
            (
                svc.store.clone(),
                svc.data
                    .apps
                    .get(field(&self.plan["flow"], "source")?)
                    .cloned(),
            )
        };
        let (source, project) = self.project.split_once('/').context("项目无效")?;
        if !input["bug"].is_null()
            && !self.recover
            && let Some(binding) = binding
        {
            let bug = boards::issue(&store, source, &binding, project, &self.subject).await?;
            ensure!(bug == input["bug"], "事项已变化，已停止合并");
        }
        let lock_ws = ws.clone();
        let _lock = tokio::task::spawn_blocking(move || lock_ws.lock()).await??;
        if !self.recover {
            if ws.tip()? != m.expected {
                self.stage("merge.stale", json!({"expected":m.expected}))?;
                let Some(new) = self.prepare(&ws, &m.candidate, input["approval"] == true)? else {
                    return Ok(());
                };
                m = new;
            }
            if !ws.ready()? {
                return self.update(|tx|{
                    tx.execute("UPDATE agent_jobs SET stage='waiting_clean',resume_after=? WHERE run=?",params![time()+10,self.id])?;
                    tx.execute("UPDATE agent_runs SET phase='queued_resume',revision=revision+1,lease_owner=NULL,lease_until=NULL WHERE id=?",[&self.id])?;
                    emit(tx,Some(&self.id),"waiting_clean",json!("原工作区未清洁，等待自动复查"),time())?;
                    Ok(())
                });
            }
            self.update(|tx| {
                tx.execute(
                    "UPDATE agent_jobs SET intent=1,stage='merge' WHERE run=?",
                    [&self.id],
                )?;
                emit(
                    tx,
                    Some(&self.id),
                    "merge.intent",
                    json!({"expected":m.expected,"commit":m.commit,"target":m.target}),
                    time(),
                )?;
                Ok(())
            })?;
        }
        ws.apply(&m, self.recover)?;
        self.update(|tx| {
            tx.execute("UPDATE agent_jobs SET merged=1 WHERE run=?", [&self.id])?;
            emit(
                tx,
                Some(&self.id),
                "merge",
                json!({"commit":m.commit,"parents":[m.expected,m.candidate]}),
                time(),
            )?;
            Ok(())
        })?;
        if !input["bug"].is_null() {
            let _ = store.record_repair(
                &self.workflow,
                &self.id,
                source,
                project,
                &self.subject,
                now(),
            );
        }
        self.complete(&ws)
    }

    async fn develop(&self, ws: &Workspace, prompt: &str) -> Result<()> {
        let isolated = ws.clone();
        let mut copy = tokio::task::spawn_blocking(move || isolated.seed_node_modules());
        let mut heartbeat = tokio::time::interval(Duration::from_secs(5));
        loop {
            tokio::select! {
                ready=&mut copy=>{
                    if ready?? { self.event("dependencies.ready",json!("已复制本地 node_modules"))?; }
                    break;
                }
                _=heartbeat.tick()=> self.event("heartbeat",Value::Null)?,
            }
        }
        let mut begin = |method: &str, params: &Value| self.begin_approval(method, params);
        let mut poll = |id: &str| self.poll_approval(id);
        tokio::time::timeout(
            Duration::from_secs(1200),
            codex::run(
                ws,
                prompt,
                field(&self.plan["input"], "model")?,
                self.plan["input"]["effort"].as_str().unwrap_or_default(),
                |kind, value| self.event(kind, value),
                &mut begin,
                &mut poll,
            ),
        )
        .await
        .context("wall_time_limit")??;
        self.release_turn()
    }
    fn release_turn(&self) -> Result<()> {
        self.update(|tx| {
            tx.execute("UPDATE agent_runs SET turn_active=0 WHERE id=?", [&self.id])?;
            Ok(())
        })
    }

    fn prepare(&self, ws: &Workspace, sha: &str, approval: bool) -> Result<Option<Merge>> {
        self.stage("prepare_merge", json!(sha))?;
        let plan = ws.plan(sha)?;
        if !plan.conflicts.is_empty() {
            // Never wait for a model while holding the repository lock.
            self.update(|tx|{
                let n:i64=tx.query_row("SELECT count(*) FROM outbox WHERE run=? AND kind='resolve_conflict'",[&self.id],|r|r.get(0))?;
                ensure!(n<3,"merge_conflict: 多次修正期间目标仍在变化，请检查");
                tx.execute("UPDATE agent_jobs SET integration=NULL,stage='conflict_queued',resume_after=NULL WHERE run=?",[&self.id])?;
                tx.execute("UPDATE agent_runs SET phase='queued_resume',turn_active=1,revision=revision+1,lease_owner=NULL,lease_until=NULL WHERE id=?",[&self.id])?;
                scheduler::release(tx,&self.id,"merge_conflict",time())?;
                emit(tx,Some(&self.id),"merge.conflict",json!(plan),time())?;
                Ok(())
            })?;
            return Ok(None);
        }
        self.record_merge(ws.verify(&plan, &plan.tree, &self.id)?, approval)
    }

    fn record_merge(&self, m: Merge, approval: bool) -> Result<Option<Merge>> {
        let policy: AgentPolicy =
            serde_json::from_value(self.plan["input"]["agentPolicy"].clone()).unwrap_or_default();
        self.update(|tx|{
            let evidence=json!(m).to_string();
            tx.execute("UPDATE agent_jobs SET integration=?,stage='verify' WHERE run=?",params![evidence,self.id])?;
            emit(tx,Some(&self.id),"verify",json!(m),time())?;
            if approval{
                tx.execute("DELETE FROM approval_cards WHERE approval IN (SELECT id FROM approvals WHERE run=?)",[&self.id])?;
                tx.execute("DELETE FROM approvals WHERE run=? AND action IS NOT NULL",[&self.id])?;
                scheduler::request(tx,&self.id,self.rev,time(),Some(evidence))?;
                if policy.tmm_approval && !policy.tmm_chat.is_empty() {
                    let approval_id:String=tx.query_row(
                        "SELECT id FROM approvals WHERE run=? AND action IS NULL",
                        [&self.id],|r|r.get(0)
                    )?;
                    tx.execute(
                        "INSERT OR REPLACE INTO approval_cards(approval,account,chat,allowed,state,updated)
                         VALUES(?,?,?,?,'pending',?)",
                        params![approval_id,policy.tmm_account,policy.tmm_chat,
                            json!(policy.tmm_allowed).to_string(),time()],
                    )?;
                }
            }
            Ok(())
        })?;
        Ok((!approval).then_some(m))
    }

    fn complete(&self, ws: &Workspace) -> Result<()> {
        self.stage("cleanup_worktree", Value::Null)?;
        let err = ws.cleanup().err().map(|e| e.to_string());
        self.update(|tx| {
            tx.execute(
                "UPDATE agent_jobs SET cleaned=?,error=?,stage='finished' WHERE run=?",
                params![err.is_none(), err, self.id],
            )?;
            let event = emit(
                tx,
                Some(&self.id),
                "git.cleanup",
                json!({"removed":err.is_none(),"error":err}),
                time(),
            )?;
            if err.is_some() {
                notify(tx, event, "合并已完成，工作区清理需要检查")?;
            }
            finish(tx, &self.id, self.rev, Outcome::Succeeded, time())
        })
    }
}

#[cfg(test)]
mod approval_tests {
    use super::*;

    fn task(policy: AgentPolicy) -> Task {
        let db = Arc::new(Runtime::memory());
        let at = time();
        let plan = json!({"input":{"agentPolicy":policy},"flow":{}});
        db.write(|tx| {
            tx.execute(
                "INSERT INTO project_queues(project) VALUES('p')",
                [],
            )?;
            tx.execute(
                "INSERT INTO agent_runs(id,project,workflow,subject,plan,provider,created,phase,revision,
                    lease_owner,lease_until,heartbeat,turn_active)
                 VALUES('r1','p','w','s',?,'p',?,'running',1,?,?,?,1)",
                params![plan.to_string(), at, db.owner, at + 60, at],
            )?;
            tx.execute("INSERT INTO agent_jobs(run) VALUES('r1')", [])?;
            Ok(())
        })
        .unwrap();
        Task {
            db,
            id: "r1".into(),
            rev: 1,
            project: "p".into(),
            workflow: "w".into(),
            subject: "s".into(),
            plan,
            workspace: None,
            integration: None,
            candidate: None,
            recover: false,
        }
    }

    #[test]
    fn non_blacklisted_approval_is_auto_accepted_and_recorded() {
        let task = task(AgentPolicy {
            tmm_approval: true,
            tmm_chat: "g_test".into(),
            tmm_allowed: vec!["u1".into()],
            tmm_account: "me".into(),
            blacklist: vec![],
        });
        let result = task
            .begin_approval(
                "item/commandExecution/requestApproval",
                &json!({"command":"cargo test --offline","reason":"verify"}),
            )
            .unwrap();
        assert!(matches!(
            result,
            codex::ApprovalStart::Reply(value) if value["decision"] == "accept"
        ));
        let conn = task.db.db().unwrap();
        let auto: i64 = conn
            .query_row(
                "SELECT count(*) FROM outbox WHERE run='r1' AND kind='approval.auto'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(auto, 1);
        let pending: i64 = conn
            .query_row("SELECT count(*) FROM agent_approvals", [], |r| r.get(0))
            .unwrap();
        assert_eq!(pending, 0);
    }

    #[test]
    fn blacklisted_approval_waits_and_uses_shared_web_tmm_decision() {
        let task = task(AgentPolicy {
            tmm_approval: true,
            tmm_chat: "g_test".into(),
            tmm_allowed: vec!["u1".into()],
            tmm_account: "me".into(),
            blacklist: vec!["deploy --production".into()],
        });
        let codex::ApprovalStart::Pending(id) = task
            .begin_approval(
                "item/commandExecution/requestApproval",
                &json!({"command":"/bin/zsh -lc 'deploy --production'","reason":"release"}),
            )
            .unwrap()
        else {
            panic!("blacklisted command must wait for approval");
        };
        assert!(task.poll_approval(&id).unwrap().is_none());
        {
            let conn = task.db.db().unwrap();
            let (matched, enabled, card): (String, i64, String) = conn
                .query_row(
                    "SELECT a.matched,a.tmm_enabled,c.state FROM agent_approvals a
                     JOIN agent_approval_cards c ON c.approval=a.id WHERE a.id=?",
                    [&id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .unwrap();
            assert_eq!(matched, "deploy --production");
            assert_eq!(enabled, 1);
            assert_eq!(card, "pending");
            let summary = api::summary(&conn, time()).unwrap();
            assert!(
                summary["approvals"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|item| item["id"] == id && item["kind"] == "agent")
            );
            assert!(!summary["defaultBlacklist"].as_array().unwrap().is_empty());
        }
        let web = json!({"id":id,"action":"accept"});
        task.db
            .write(|tx| scheduler::decide_any(tx, &web, "web:local", time()))
            .unwrap();
        assert_eq!(task.poll_approval(&id).unwrap().as_deref(), Some("accept"));
        assert!(
            task.db
                .write(|tx| scheduler::decide_any(
                    tx,
                    &json!({"id":id,"action":"decline"}),
                    "tmm:u2",
                    time()
                ))
                .is_err()
        );
    }
}
