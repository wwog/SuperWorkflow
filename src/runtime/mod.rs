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

pub struct Runtime {
    conn: DbMutex<Connection>,
    owner: String,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "snake_case")]
enum Scenario {
    Success,
    Approval,
    Failure,
    Cooldown,
    ReportFailure,
    Timeout,
    Codex,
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

impl Runtime {
    pub fn open(path: &Path) -> Result<Self> {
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
            (0..=3).contains(&version),
            "不支持的 runtime.db 版本 {version}，已保留原数据库"
        );
        if version == 0 {
            tx.execute_batch(include_str!("schema.sql"))?;
        }
        if version < 2 {
            // Existing cursors have no known cache generation. Replay behind the ledger.
            tx.execute_batch(
                "ALTER TABLE scan_cursors ADD COLUMN epoch TEXT NOT NULL DEFAULT '';
                PRAGMA user_version=2;",
            )?;
        }
        if version < 3 {
            tx.execute_batch(include_str!("live.sql"))?;
        }
        tx.commit()?;
        Ok(Self {
            conn: DbMutex::new(conn),
            owner: uid(),
        })
    }

    fn db(&self) -> Result<std::sync::MutexGuard<'_, Connection>> {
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
        "SELECT run FROM dispatch_ledger WHERE workflow=? AND flow_revision=? AND subject_type=? AND subject=? AND version=?",
        key, |r|r.get(0)).optional()? {
        return Ok(Some(existing));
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
    let plan = json!({"executor":if scenario==Scenario::Codex {"codex"}else{"rehearsal"},"policyVersion":1,"revision":work.revision,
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
        "INSERT INTO dispatch_ledger VALUES(?,?,?,?,?,?)",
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
