//! Transactional project queues and isolated Codex workers.
pub(crate) mod channel;
mod codex;
mod live;
mod workspace;
use super::*;
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use std::{os::unix::fs::PermissionsExt, sync::Mutex as DbMutex};

pub(crate) mod api;
mod scheduler;
#[cfg(test)]
mod tests;

const SCHEMA_VERSION: i64 = 1;

pub(crate) const DEFAULT_BLACKLIST: &[&str] = &[
    "rm -rf /",
    "rm -rf ~",
    "rm -rf .",
    "git reset --hard",
    "git clean -fd",
    "git clean -fdx",
    "git push --force",
    "git push -f",
    "git branch -D",
    "sudo ",
    "chmod -R 777",
    "curl * | sh",
    "curl * | bash",
    "wget * | sh",
    "wget * | bash",
    "mkfs",
    "dd if=",
    "shutdown",
    "reboot",
    "kill -9 1",
];

pub(crate) fn default_blacklist() -> Vec<String> {
    DEFAULT_BLACKLIST
        .iter()
        .map(|item| (*item).to_owned())
        .collect()
}

fn normalized_command(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn pattern_matches(pattern: &str, command: &str) -> bool {
    let pattern = normalized_command(pattern);
    if pattern.is_empty() {
        return false;
    }
    if !pattern.contains('*') {
        return command.contains(&pattern);
    }
    let mut cursor = 0;
    for segment in pattern.split('*').filter(|part| !part.is_empty()) {
        let Some(found) = command[cursor..].find(segment) else {
            return false;
        };
        cursor += found + segment.len();
    }
    true
}

pub(crate) fn blacklist_match(command: &str, custom: &[String]) -> Option<String> {
    let command = normalized_command(command);
    DEFAULT_BLACKLIST
        .iter()
        .map(|item| (*item).to_owned())
        .chain(custom.iter().cloned())
        .find(|pattern| pattern_matches(pattern, &command))
}

pub struct Runtime {
    conn: DbMutex<Connection>,
    owner: String,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "snake_case")]
enum Scenario {
    Codex,
    #[cfg(test)]
    Success,
    #[cfg(test)]
    Approval,
    #[cfg(test)]
    Failure,
    #[cfg(test)]
    Cooldown,
    #[cfg(test)]
    ReportFailure,
    #[cfg(test)]
    Timeout,
}

struct Input<'a> {
    work: &'a Work,
    project: &'a str,
    subject_type: &'a str,
    subject: &'a str,
    version: &'a str,
    snapshot: Value,
    scenario: Scenario,
    provider: &'a str,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub(crate) struct AgentPolicy {
    pub blacklist: Vec<String>,
    pub tmm_approval: bool,
    pub tmm_chat: String,
    pub tmm_allowed: Vec<String>,
    pub tmm_account: String,
}

impl Runtime {
    pub fn open(path: &Path) -> Result<Self> {
        if path.exists() {
            let stale = Connection::open(path)
                .ok()
                .and_then(|conn| {
                    conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
                        .ok()
                })
                .is_none_or(|version| version != SCHEMA_VERSION);
            if stale {
                for suffix in ["-wal", "-shm", ""] {
                    let mut stale_path = path.as_os_str().to_owned();
                    stale_path.push(suffix);
                    let stale_path = PathBuf::from(stale_path);
                    if stale_path.exists() {
                        fs::remove_file(stale_path)?;
                    }
                }
            }
        }
        let file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(path)?;
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
        Self::init(Connection::open(path)?)
    }

    #[cfg(test)]
    pub fn memory() -> Self {
        Self::init(Connection::open_in_memory().unwrap()).unwrap()
    }

    fn init(mut conn: Connection) -> Result<Self> {
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.execute_batch(
            "PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;",
        )?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let version = tx.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))?;
        ensure!(
            (0..=4).contains(&version),
            "不支持的 runtime.db 版本 {version}，已保留原数据库"
        );
        if version == 0 {
            tx.execute_batch(include_str!("schema.sql"))?;
        } else {
            ensure!(
                version == SCHEMA_VERSION,
                "runtime.db 结构版本不匹配，请删除缓存后重新启动"
            );
        }
        // Index-only additions are safe to apply to existing runtime databases.
        tx.execute_batch(
            "CREATE INDEX IF NOT EXISTS rollback_original ON agent_runs(
                json_extract(plan,'$.input.rollback.originalRunId'),seq DESC
             );
             CREATE INDEX IF NOT EXISTS rollback_issue ON agent_runs(
                json_extract(plan,'$.input.rollback.source'),
                json_extract(plan,'$.input.rollback.project'),
                json_extract(plan,'$.input.rollback.issueId'),
                seq DESC
             );",
        )?;
        tx.commit()?;
        Ok(Self {
            conn: DbMutex::new(conn),
            owner: uid(),
        })
    }

    pub(crate) fn db(&self) -> Result<std::sync::MutexGuard<'_, Connection>> {
        self.conn
            .lock()
            .map_err(|_| anyhow::anyhow!("运行时数据库锁异常"))
    }

    fn write<T>(&self, f: impl FnOnce(&Transaction) -> Result<T>) -> Result<T> {
        let mut db = self.db()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let value = f(&tx)?;
        tx.commit()?;
        Ok(value)
    }

    pub fn version(&self) -> Result<i64> {
        Ok(self
            .db()?
            .query_row("SELECT coalesce(max(seq),0) FROM outbox", [], |r| r.get(0))?)
    }
}

fn emit(db: &Connection, id: Option<&str>, kind: &str, detail: Value, at: i64) -> Result<i64> {
    db.execute(
        "INSERT INTO outbox(run,kind,detail,at) VALUES(?,?,?,?)",
        params![id, kind, detail.to_string(), at],
    )?;
    Ok(db.last_insert_rowid())
}

fn notify(db: &Connection, event: i64, message: &str) -> Result<()> {
    db.execute(
        "INSERT INTO notifications(event,message) VALUES(?,?)",
        params![event, message],
    )?;
    Ok(())
}

// A full queue stops the scan before its cursor moves past this event.
fn enqueue(tx: &Transaction, input: Input, at: i64) -> Result<Option<String>> {
    let Input {
        work,
        project,
        subject_type,
        subject,
        version,
        snapshot,
        scenario,
        provider,
    } = input;
    let key = params![
        work.uid,
        work.revision as i64,
        subject_type,
        subject,
        version
    ];
    if let Some(existing) = tx.query_row(
        "SELECT d.run, r.outcome FROM dispatch_ledger d JOIN agent_runs r ON r.id=d.run
         WHERE d.workflow=? AND d.flow_revision=? AND d.subject_type=? AND d.subject=? AND d.version=?",
        key, |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))).optional()? {
        // Repoint only cancelled issue dispatches. The old run and its audit trail stay intact.
        if subject_type != "issue" || existing.1.as_deref() != Some("cancelled") {
            return Ok(Some(existing.0));
        }
    }
    tx.execute(
        "INSERT OR IGNORE INTO project_queues(project) VALUES(?)",
        [project],
    )?;
    let full: bool = tx.query_row(
        "SELECT (SELECT count(*) FROM agent_runs WHERE project=?1 AND outcome IS NULL)>=max_pending
        FROM project_queues WHERE project=?1",
        [project],
        |r| r.get(0),
    )?;
    if full {
        return Ok(None);
    }
    let id = uid();
    let executor = match scenario {
        Scenario::Codex => "codex",
        #[cfg(test)]
        _ => "test",
    };
    let plan = json!({"executor":executor,"policyVersion":1,"revision":work.revision,
        "flow":work.flow,"graph":work.graph,"subjectType":subject_type,"version":version,
        "input":snapshot,"scenario":scenario});
    tx.execute(
        "INSERT INTO agent_runs(id,project,workflow,subject,plan,provider,created,phase)
        VALUES(?,?,?,?,?,?,?,'queued')",
        params![
            id,
            project,
            work.uid,
            subject,
            plan.to_string(),
            provider,
            at
        ],
    )?;
    tx.execute(
        "INSERT INTO dispatch_ledger VALUES(?,?,?,?,?,?)
         ON CONFLICT(workflow,flow_revision,subject_type,subject,version)
         DO UPDATE SET run=excluded.run",
        params![
            work.uid,
            work.revision as i64,
            subject_type,
            subject,
            version,
            id
        ],
    )?;
    if scenario == Scenario::Codex {
        tx.execute("INSERT INTO agent_jobs(run) VALUES(?)", [&id])?;
        tx.execute(
            "INSERT OR IGNORE INTO workflow_waits(run,workflow,created) VALUES(?,?,?)",
            params![id, work.uid, at],
        )?;
    }
    emit(
        tx,
        Some(&id),
        "run.queued",
        json!({"project":project,"subject":subject}),
        at,
    )?;
    Ok(Some(id))
}
