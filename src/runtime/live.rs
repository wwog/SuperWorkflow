use super::*;
use scheduler::{Outcome, finish};
use workspace::{Merge, Workspace};

fn time() -> i64 {
    now() as i64
}

pub(super) fn manual(tx: &Transaction, s: &Service, v: &Value, at: i64) -> Result<Value> {
    let project = field(v, "project")?;
    let path = s.data.projects.get(project).context("项目已解绑")?;
    ensure!(
        directory(&s.root, path)? == *path && v["path"] == *path,
        "项目路径已变化"
    );
    let token = uuid::Uuid::parse_str(field(v, "token")?)?.to_string();
    let prompt = field(v, "prompt")?.trim();
    ensure!(
        !prompt.is_empty() && prompt.len() <= 16000,
        "请填写任务，最多 16000 字节"
    );
    let (source, p) = project.split_once('/').context("项目编号无效")?;
    let mut w = Work {
        uid: format!("manual/{project}/{token}"),
        ..Default::default()
    };
    w.flow.name = prompt.chars().take(42).collect();
    w.flow.source = source.into();
    w.flow.project = p.into();
    let merge = v["approveMerge"].as_bool().context("缺少合并策略")?;
    let id = submit(tx, &w, path, &token, "1", prompt, merge, json!(null), at)?;
    Ok(json!({"id":id}))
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
    at: i64,
) -> Result<String> {
    let project = key(&w.flow.source, &w.flow.project)?;
    let branch = workspace::target(Path::new(path))?;
    let input = json!({"repo":path,"branch":branch,"prompt":prompt,"model":cli::DEFAULT_MODEL,
        "effort":"medium","approval":approval,"bug":bug});
    enqueue(
        tx,
        Input {
            work: w,
            project: &project,
            subject_type: if input["bug"].is_null() {
                "manual"
            } else {
                "issue"
            },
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
    pub fn repair(
        &self,
        w: &Work,
        path: &str,
        bug: &Value,
        prompt: &str,
        approval: bool,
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
                time(),
            )
        })
    }
    pub async fn wait_result(&self, id: &str) -> Result<String> {
        loop {
            let (status, msg, code): (Option<String>, Option<String>, Option<String>) =
                self.db()?.query_row(
                    "SELECT outcome,response,code FROM agent_runs WHERE id=?",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )?;
            if let Some(status) = status {
                ensure!(
                    status == "succeeded",
                    "Agent 任务 {id} 结束：{}",
                    code.unwrap_or(status)
                );
                return Ok(msg.unwrap_or_default());
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    }
}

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
                json!({"model":input["model"],"effort":"medium"}),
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
        if !input["bug"].is_null() && !self.recover {
            let bug = providers::issue(
                source,
                &binding.context("看板已解绑")?,
                project,
                &self.subject,
            )
            .await?;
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
        tokio::time::timeout(
            Duration::from_secs(1200),
            codex::run(
                ws,
                prompt,
                field(&self.plan["input"], "model")?,
                |kind, value| self.event(kind, value),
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
        self.update(|tx|{
            let evidence=json!(m).to_string();
            tx.execute("UPDATE agent_jobs SET integration=?,stage='verify' WHERE run=?",params![evidence,self.id])?;
            emit(tx,Some(&self.id),"verify",json!(m),time())?;
            if approval{
                tx.execute("DELETE FROM approval_cards WHERE approval IN (SELECT id FROM approvals WHERE run=?)",[&self.id])?;
                tx.execute("DELETE FROM approvals WHERE run=? AND action IS NOT NULL",[&self.id])?;
                scheduler::request(tx,&self.id,self.rev,time(),Some(evidence))?;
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
