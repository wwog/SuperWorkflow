use super::*;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use std::{
    collections::{BTreeMap, HashSet},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    path::Path,
    sync::{Arc as StdArc, Mutex as StdMutex},
    time::Duration,
};

#[derive(Clone)]
pub struct Store {
    conn: StdArc<StdMutex<Connection>>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct SyncState {
    pub total_issues: i64,
    pub initial_sync_at: u64,
    pub synced_at: u64,
    pub last_error: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct SyncResult {
    pub baseline: bool,
    pub total: usize,
    pub inserted: usize,
    pub events: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct IssueRecord {
    pub id: String,
    pub issue_type: String,
    pub title: String,
    pub status: String,
    pub created_at: i64,
    pub modified_at: i64,
    pub first_seen_at: i64,
    pub last_seen_at: i64,
    pub repaired_at: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct EventRecord {
    pub id: i64,
    pub issue_id: String,
    pub issue_type: String,
    pub kind: String,
    pub from_status: String,
    pub to_status: String,
    pub title: String,
    pub created_at: i64,
    pub modified_at: i64,
    pub occurred_at: i64,
    pub ingested_at: i64,
}

#[derive(Clone, Debug)]
pub struct MatchedEvent {
    pub event: EventRecord,
    pub reason: &'static str,
}

#[derive(Clone, Debug, Default)]
pub struct EventScan {
    pub selected: Vec<MatchedEvent>,
    pub next_cursor: i64,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(parent)?;
        }
        fs::OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(path)?;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
        let conn = Connection::open(path).context("无法打开 SQLite 数据库")?;
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.execute_batch("PRAGMA foreign_keys = ON;")?;
        init(&conn)?;
        Ok(Self {
            conn: StdArc::new(StdMutex::new(conn)),
        })
    }

    #[cfg(test)]
    pub fn memory() -> Result<Self> {
        let conn = Connection::open_in_memory().context("无法创建内存 SQLite 数据库")?;
        init(&conn)?;
        Ok(Self {
            conn: StdArc::new(StdMutex::new(conn)),
        })
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Connection>> {
        self.conn
            .lock()
            .map_err(|_| anyhow::anyhow!("数据库连接锁异常"))
    }

    pub fn sync_project(
        &self,
        source: &str,
        project: &str,
        rows: &[boards::Row],
        at: u64,
    ) -> Result<SyncResult> {
        let mut conn = self.lock()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let initial: i64 = tx
            .query_row(
                "SELECT initial_sync_at FROM projects WHERE source=?1 AND project=?2",
                params![source, project],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or(0);
        let baseline = initial == 0;
        let mut ids = HashSet::new();
        let mut inserted = 0;
        let mut events = 0;
        for row in rows {
            ensure!(
                !row.id.is_empty()
                    && row.id.len() <= 128
                    && !row.status.is_empty()
                    && ids.insert(row.id.clone()),
                "重复或无效的缺陷记录，未更新数据库"
            );
            let previous: Option<String> = tx
                .query_row(
                    "SELECT status FROM issues WHERE source=?1 AND project=?2 AND issue_id=?3",
                    params![source, project, row.id],
                    |value| value.get(0),
                )
                .optional()?;
            if let Some(old_status) = previous {
                tx.execute(
                    "UPDATE issues SET issue_type=?1, title=?2, status=?3, created_at=?4, modified_at=?5, last_seen_at=?6 WHERE source=?7 AND project=?8 AND issue_id=?9",
                    params![
                        row.issue_type,
                        row.title,
                        row.status,
                        row.created,
                        row.modified,
                        at as i64,
                        source,
                        project,
                        row.id
                    ],
                )?;
                if !baseline && old_status != row.status {
                    insert_event(
                        &tx,
                        source,
                        project,
                        row,
                        "status",
                        &old_status,
                        row.modified,
                        at,
                    )?;
                    events += 1;
                }
            } else {
                tx.execute(
                    "INSERT INTO issues(source,project,issue_id,issue_type,title,status,created_at,modified_at,first_seen_at,last_seen_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?9)",
                    params![
                        source,
                        project,
                        row.id,
                        row.issue_type,
                        row.title,
                        row.status,
                        row.created,
                        row.modified,
                        at as i64
                    ],
                )?;
                inserted += 1;
                if !baseline {
                    insert_event(&tx, source, project, row, "new", "", row.created, at)?;
                    events += 1;
                }
            }
        }
        let now = at as i64;
        tx.execute(
            "INSERT INTO projects(source,project,initial_sync_at,synced_at,last_error) VALUES(?1,?2,?3,?3,'') ON CONFLICT(source,project) DO UPDATE SET initial_sync_at=CASE WHEN projects.initial_sync_at=0 THEN excluded.initial_sync_at ELSE projects.initial_sync_at END, synced_at=excluded.synced_at, last_error=''",
            params![source, project, now],
        )?;
        tx.commit()?;
        Ok(SyncResult {
            baseline,
            total: rows.len(),
            inserted,
            events,
        })
    }

    pub fn record_sync_error(
        &self,
        source: &str,
        project: &str,
        error: &str,
        at: u64,
    ) -> Result<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO projects(source,project,initial_sync_at,synced_at,last_error) VALUES(?1,?2,0,?3,?4) ON CONFLICT(source,project) DO UPDATE SET last_error=excluded.last_error",
            params![source, project, at as i64, error.chars().take(500).collect::<String>()],
        )?;
        Ok(())
    }

    pub fn sync_state(&self, source: &str, project: &str) -> Result<SyncState> {
        let conn = self.lock()?;
        let (initial, synced, last_error): (i64, i64, String) = conn
            .query_row(
                "SELECT initial_sync_at,synced_at,last_error FROM projects WHERE source=?1 AND project=?2",
                params![source, project],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?
            .unwrap_or((0, 0, String::new()));
        let total_issues: i64 = conn.query_row(
            "SELECT COUNT(*) FROM issues WHERE source=?1 AND project=?2",
            params![source, project],
            |row| row.get(0),
        )?;
        Ok(SyncState {
            total_issues,
            initial_sync_at: initial.max(0) as u64,
            synced_at: synced.max(0) as u64,
            last_error,
        })
    }

    pub fn latest_event_id(&self, source: &str, project: &str) -> Result<i64> {
        let conn = self.lock()?;
        Ok(conn.query_row(
            "SELECT COALESCE(MAX(id),0) FROM issue_events WHERE source=?1 AND project=?2",
            params![source, project],
            |row| row.get(0),
        )?)
    }

    pub fn get_issue(&self, source: &str, project: &str, id: &str) -> Result<Option<IssueRecord>> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT issue_id,issue_type,title,status,created_at,modified_at,first_seen_at,last_seen_at,COALESCE((SELECT MAX(repaired_at) FROM workflow_repairs r WHERE r.source=issues.source AND r.project=issues.project AND r.issue_id=issues.issue_id),0) FROM issues WHERE source=?1 AND project=?2 AND issue_id=?3",
            params![source, project, id],
            issue_row,
        )
        .optional()
        .map_err(Into::into)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn list_issues(
        &self,
        source: &str,
        project: &str,
        status: &str,
        query: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Value> {
        let conn = self.lock()?;
        let limit = limit.clamp(1, 500);
        let offset = offset.max(0);
        let total: i64 = conn.query_row(
            "SELECT COUNT(*) FROM issues WHERE source=?1 AND project=?2 AND (?3='' OR status=?3) AND (?4='' OR instr(lower(issue_id),lower(?4))>0 OR instr(lower(title),lower(?4))>0)",
            params![source, project, status, query.trim()],
            |row| row.get(0),
        )?;
        let mut stmt = conn.prepare(
            "SELECT issue_id,issue_type,title,status,created_at,modified_at,first_seen_at,last_seen_at,COALESCE((SELECT MAX(repaired_at) FROM workflow_repairs r WHERE r.source=issues.source AND r.project=issues.project AND r.issue_id=issues.issue_id),0) FROM issues WHERE source=?1 AND project=?2 AND (?3='' OR status=?3) AND (?4='' OR instr(lower(issue_id),lower(?4))>0 OR instr(lower(title),lower(?4))>0) ORDER BY modified_at DESC, issue_id ASC LIMIT ?5 OFFSET ?6",
        )?;
        let items = stmt
            .query_map(
                params![source, project, status, query.trim(), limit, offset],
                issue_row,
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut status_counts = Vec::new();
        let mut status_stmt = conn.prepare(
            "SELECT status,COUNT(*) FROM issues WHERE source=?1 AND project=?2 GROUP BY status ORDER BY COUNT(*) DESC,status ASC",
        )?;
        let status_rows = status_stmt.query_map(params![source, project], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })?;
        for row in status_rows {
            let (status, count) = row?;
            status_counts.push(json!({"status":status,"count":count}));
        }
        Ok(json!({
            "items": items,
            "total": total,
            "statuses": status_counts,
            "limit": limit,
            "offset": offset,
        }))
    }

    pub fn select_events(&self, flow: &Flow, cursor: i64, limit: usize) -> Result<EventScan> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id,issue_id,issue_type,kind,from_status,to_status,title,created_at,modified_at,occurred_at,ingested_at FROM issue_events WHERE source=?1 AND project=?2 AND id>?3 ORDER BY id ASC LIMIT 500",
        )?;
        let rows = stmt.query_map(params![flow.source, flow.project, cursor], |row| {
            Ok(EventRecord {
                id: row.get(0)?,
                issue_id: row.get(1)?,
                issue_type: row.get(2)?,
                kind: row.get(3)?,
                from_status: row.get(4)?,
                to_status: row.get(5)?,
                title: row.get(6)?,
                created_at: row.get(7)?,
                modified_at: row.get(8)?,
                occurred_at: row.get(9)?,
                ingested_at: row.get(10)?,
            })
        })?;
        let mut selected = Vec::new();
        let mut next_cursor = cursor;
        let limit = limit.clamp(1, 100);
        for row in rows {
            let event = row?;
            next_cursor = event.id;
            if let Some(reason) = event_reason(flow, &event) {
                selected.push(MatchedEvent { event, reason });
                if selected.len() >= limit {
                    break;
                }
            }
        }
        Ok(EventScan {
            selected,
            next_cursor,
        })
    }

    pub fn update_issue_status(
        &self,
        source: &str,
        project: &str,
        id: &str,
        status: &str,
        at: u64,
    ) -> Result<()> {
        let conn = self.lock()?;
        conn.execute(
            "UPDATE issues SET status=?1,modified_at=?2,last_seen_at=?2 WHERE source=?3 AND project=?4 AND issue_id=?5",
            params![status, at as i64, source, project, id],
        )?;
        Ok(())
    }

    pub fn record_repair(
        &self,
        workflow_uid: &str,
        task_id: &str,
        source: &str,
        project: &str,
        issue_id: &str,
        at: u64,
    ) -> Result<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT OR IGNORE INTO workflow_repairs(workflow_uid,task_id,source,project,issue_id,repaired_at,status) VALUES(?1,?2,?3,?4,?5,?6,'completed')",
            params![workflow_uid, task_id, source, project, issue_id, at as i64],
        )?;
        Ok(())
    }

    pub fn daily_stats(
        &self,
        source: &str,
        project: &str,
        from: i64,
        to: i64,
        actionable: &[String],
    ) -> Result<Value> {
        ensure!(from < to, "统计时间范围无效");
        let conn = self.lock()?;
        let total_issues: i64 = conn.query_row(
            "SELECT COUNT(*) FROM issues WHERE source=?1 AND project=?2",
            params![source, project],
            |row| row.get(0),
        )?;
        let new_bugs: i64 = conn.query_row(
            "SELECT COUNT(*) FROM issues WHERE source=?1 AND project=?2 AND created_at>=?3 AND created_at<?4",
            params![source, project, from, to],
            |row| row.get(0),
        )?;
        let ingested_bugs: i64 = conn.query_row(
            "SELECT COUNT(DISTINCT issue_id) FROM issue_events WHERE source=?1 AND project=?2 AND kind='new' AND ingested_at>=?3 AND ingested_at<?4",
            params![source, project, from, to],
            |row| row.get(0),
        )?;
        let repaired_bugs: i64 = conn.query_row(
            "SELECT COUNT(DISTINCT issue_id) FROM workflow_repairs WHERE source=?1 AND project=?2 AND repaired_at>=?3 AND repaired_at<?4",
            params![source, project, from, to],
            |row| row.get(0),
        )?;
        let actionable: HashSet<&str> = if actionable.is_empty() {
            ["new", "reopened", "open", "待处理", "重新打开"]
                .into_iter()
                .collect()
        } else {
            actionable.iter().map(String::as_str).collect()
        };
        let mut reopened = HashSet::new();
        let mut stmt = conn.prepare(
            "SELECT issue_id,from_status,to_status,COALESCE(NULLIF(occurred_at,0),ingested_at) FROM issue_events WHERE source=?1 AND project=?2 AND kind='status' AND COALESCE(NULLIF(occurred_at,0),ingested_at)>=?3 AND COALESCE(NULLIF(occurred_at,0),ingested_at)<?4",
        )?;
        let rows = stmt.query_map(params![source, project, from, to], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        for row in rows {
            let (issue_id, old_status, new_status) = row?;
            if !actionable.contains(old_status.as_str()) && actionable.contains(new_status.as_str())
            {
                reopened.insert(issue_id);
            }
        }
        let mut status_counts = BTreeMap::new();
        let mut status_stmt = conn.prepare(
            "SELECT status,COUNT(*) FROM issues WHERE source=?1 AND project=?2 GROUP BY status ORDER BY COUNT(*) DESC,status ASC",
        )?;
        let status_rows = status_stmt.query_map(params![source, project], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })?;
        for row in status_rows {
            let (status, count) = row?;
            status_counts.insert(status, count);
        }
        let mut repairs_by_workflow = Vec::new();
        let mut repair_stmt = conn.prepare(
            "SELECT workflow_uid,COUNT(DISTINCT issue_id) FROM workflow_repairs WHERE source=?1 AND project=?2 AND repaired_at>=?3 AND repaired_at<?4 GROUP BY workflow_uid ORDER BY COUNT(DISTINCT issue_id) DESC,workflow_uid ASC",
        )?;
        let repair_rows = repair_stmt.query_map(params![source, project, from, to], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })?;
        for row in repair_rows {
            let (workflow_uid, count) = row?;
            repairs_by_workflow.push(json!({"workflowUid":workflow_uid,"repairedBugs":count}));
        }
        Ok(json!({
            "source": source,
            "project": project,
            "from": from,
            "to": to,
            "totalIssues": total_issues,
            "newBugs": new_bugs,
            "ingestedBugs": ingested_bugs,
            "reopenedBugs": reopened.len(),
            "repairedBugs": repaired_bugs,
            "statusCounts": status_counts.into_iter().map(|(status,count)|json!({"status":status,"count":count})).collect::<Vec<_>>(),
            "repairsByWorkflow": repairs_by_workflow,
        }))
    }
}

fn init(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS projects (
            source TEXT NOT NULL,
            project TEXT NOT NULL,
            initial_sync_at INTEGER NOT NULL DEFAULT 0,
            synced_at INTEGER NOT NULL DEFAULT 0,
            last_error TEXT NOT NULL DEFAULT '',
            PRIMARY KEY(source, project)
        );
        CREATE TABLE IF NOT EXISTS issues (
            source TEXT NOT NULL,
            project TEXT NOT NULL,
            issue_id TEXT NOT NULL,
            issue_type TEXT NOT NULL DEFAULT '',
            title TEXT NOT NULL,
            status TEXT NOT NULL,
            created_at INTEGER NOT NULL DEFAULT 0,
            modified_at INTEGER NOT NULL DEFAULT 0,
            first_seen_at INTEGER NOT NULL,
            last_seen_at INTEGER NOT NULL,
            PRIMARY KEY(source, project, issue_id)
        );
        CREATE INDEX IF NOT EXISTS idx_issues_created ON issues(source, project, created_at);
        CREATE INDEX IF NOT EXISTS idx_issues_first_seen ON issues(source, project, first_seen_at);
        CREATE TABLE IF NOT EXISTS issue_events (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            source TEXT NOT NULL,
            project TEXT NOT NULL,
            issue_id TEXT NOT NULL,
            issue_type TEXT NOT NULL DEFAULT '',
            kind TEXT NOT NULL,
            from_status TEXT NOT NULL DEFAULT '',
            to_status TEXT NOT NULL DEFAULT '',
            title TEXT NOT NULL DEFAULT '',
            created_at INTEGER NOT NULL DEFAULT 0,
            modified_at INTEGER NOT NULL DEFAULT 0,
            occurred_at INTEGER NOT NULL DEFAULT 0,
            ingested_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_issue_events_project ON issue_events(source, project, id);
        CREATE INDEX IF NOT EXISTS idx_issue_events_ingested ON issue_events(source, project, ingested_at);
        CREATE TABLE IF NOT EXISTS workflow_repairs (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            workflow_uid TEXT NOT NULL,
            task_id TEXT NOT NULL,
            source TEXT NOT NULL,
            project TEXT NOT NULL,
            issue_id TEXT NOT NULL,
            repaired_at INTEGER NOT NULL,
            status TEXT NOT NULL DEFAULT 'completed',
            UNIQUE(workflow_uid, task_id, issue_id)
        );
        CREATE INDEX IF NOT EXISTS idx_workflow_repairs_project ON workflow_repairs(source, project, repaired_at);",
    )?;
    Ok(())
}

fn issue_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<IssueRecord> {
    Ok(IssueRecord {
        id: row.get(0)?,
        issue_type: row.get(1)?,
        title: row.get(2)?,
        status: row.get(3)?,
        created_at: row.get(4)?,
        modified_at: row.get(5)?,
        first_seen_at: row.get(6)?,
        last_seen_at: row.get(7)?,
        repaired_at: row.get(8)?,
    })
}

fn insert_event(
    tx: &rusqlite::Transaction<'_>,
    source: &str,
    project: &str,
    row: &boards::Row,
    kind: &str,
    from_status: &str,
    occurred_at: i64,
    ingested_at: u64,
) -> Result<()> {
    let occurred = if occurred_at > 0 {
        occurred_at
    } else {
        ingested_at as i64
    };
    tx.execute(
        "INSERT INTO issue_events(source,project,issue_id,issue_type,kind,from_status,to_status,title,created_at,modified_at,occurred_at,ingested_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
        params![
            source,
            project,
            row.id,
            row.issue_type,
            kind,
            from_status,
            row.status,
            row.title,
            row.created,
            row.modified,
            occurred,
            ingested_at as i64
        ],
    )?;
    Ok(())
}

fn event_reason(flow: &Flow, event: &EventRecord) -> Option<&'static str> {
    if flow.source == "jira" && !flow.issue_type.is_empty() && event.issue_type != flow.issue_type {
        return None;
    }
    if !flow.matches(&event.title, &event.to_status) {
        return None;
    }
    let actionable = |status: &str| flow.actionable.iter().any(|item| item == status);
    match event.kind.as_str() {
        "new" if flow.mode != "return" => Some("新增"),
        "status" if flow.mode != "new" => {
            if !actionable(&event.from_status) && actionable(&event.to_status) {
                Some("重新进入待处理")
            } else {
                None
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, status: &str, created: i64, modified: i64) -> boards::Row {
        boards::Row {
            id: id.into(),
            issue_type: "bug".into(),
            title: "sample".into(),
            status: status.into(),
            created,
            modified,
        }
    }

    fn flow(mode: &str) -> Flow {
        Flow {
            source: "tapd".into(),
            project: "1".into(),
            mode: mode.into(),
            actionable: vec!["new".into(), "reopened".into()],
            ..Default::default()
        }
    }

    #[test]
    fn initial_sync_is_a_baseline_without_events() {
        let store = Store::memory().unwrap();
        let result = store
            .sync_project(
                "tapd",
                "1",
                &[row("1", "new", 80, 90), row("2", "closed", 70, 75)],
                100,
            )
            .unwrap();
        assert!(result.baseline);
        assert_eq!(result.inserted, 2);
        assert_eq!(result.events, 0);
        assert_eq!(store.latest_event_id("tapd", "1").unwrap(), 0);
        assert_eq!(store.sync_state("tapd", "1").unwrap().total_issues, 2);
    }

    #[test]
    fn offline_new_and_reopened_issues_become_events() {
        let store = Store::memory().unwrap();
        store
            .sync_project("tapd", "1", &[row("1", "closed", 80, 90)], 100)
            .unwrap();
        let result = store
            .sync_project(
                "tapd",
                "1",
                &[row("1", "reopened", 80, 260), row("2", "new", 250, 250)],
                300,
            )
            .unwrap();
        assert!(!result.baseline);
        assert_eq!(result.inserted, 1);
        assert_eq!(result.events, 2);
        for mode in ["new", "return", "both"] {
            let scan = store.select_events(&flow(mode), 0, 10).unwrap();
            assert!(!scan.selected.is_empty());
            assert_eq!(scan.next_cursor, 2);
        }
        let both = store.select_events(&flow("both"), 0, 10).unwrap();
        assert_eq!(both.selected.len(), 2);
        assert!(both.selected.iter().any(|item| item.event.kind == "new"));
        assert!(
            both.selected.iter().any(
                |item| item.event.from_status == "closed" && item.event.to_status == "reopened"
            )
        );
    }

    #[test]
    fn filtered_events_advance_cursor_and_status_update_does_not_emit_event() {
        let store = Store::memory().unwrap();
        store
            .sync_project("tapd", "1", &[row("1", "new", 80, 90)], 100)
            .unwrap();
        store
            .sync_project(
                "tapd",
                "1",
                &[row("1", "closed", 80, 150), row("2", "new", 160, 160)],
                200,
            )
            .unwrap();
        let scan = store.select_events(&flow("new"), 0, 10).unwrap();
        assert_eq!(scan.selected.len(), 1);
        assert_eq!(scan.selected[0].event.issue_id, "2");
        assert_eq!(scan.next_cursor, 2);
        let before = store.latest_event_id("tapd", "1").unwrap();
        store
            .update_issue_status("tapd", "1", "2", "reopened", 210)
            .unwrap();
        store
            .sync_project("tapd", "1", &[row("2", "reopened", 160, 210)], 220)
            .unwrap();
        assert_eq!(store.latest_event_id("tapd", "1").unwrap(), before);
    }

    #[test]
    fn daily_stats_count_new_reopened_and_repaired_bugs() {
        let store = Store::memory().unwrap();
        store
            .sync_project("tapd", "1", &[row("1", "closed", 80, 90)], 100)
            .unwrap();
        store
            .sync_project(
                "tapd",
                "1",
                &[row("1", "reopened", 80, 260), row("2", "new", 240, 240)],
                300,
            )
            .unwrap();
        store
            .record_repair("workflow-1", "task-1", "tapd", "1", "1", 270)
            .unwrap();
        let stats = store
            .daily_stats("tapd", "1", 200, 400, &["new".into(), "reopened".into()])
            .unwrap();
        assert_eq!(stats["newBugs"], 1);
        assert_eq!(stats["ingestedBugs"], 1);
        assert_eq!(stats["reopenedBugs"], 1);
        assert_eq!(stats["repairedBugs"], 1);
        assert_eq!(stats["repairsByWorkflow"][0]["workflowUid"], "workflow-1");
    }

    #[test]
    fn lists_issues_with_filters_and_repair_marker() {
        let store = Store::memory().unwrap();
        store
            .sync_project(
                "tapd",
                "1",
                &[
                    row("1", "new", 80, 90),
                    boards::Row {
                        title: "列表刷新失败".into(),
                        status: "closed".into(),
                        ..row("2", "closed", 70, 75)
                    },
                ],
                100,
            )
            .unwrap();
        store
            .record_repair("workflow-1", "task-1", "tapd", "1", "1", 120)
            .unwrap();
        let all = store.list_issues("tapd", "1", "", "", 50, 0).unwrap();
        assert_eq!(all["total"], 2);
        assert_eq!(all["items"].as_array().unwrap().len(), 2);
        let filtered = store
            .list_issues("tapd", "1", "closed", "刷新", 50, 0)
            .unwrap();
        assert_eq!(filtered["total"], 1);
        assert_eq!(filtered["items"][0]["id"], "2");
        let issue = store.get_issue("tapd", "1", "1").unwrap().unwrap();
        assert_eq!(issue.repaired_at, 120);
        assert_eq!(all["statuses"].as_array().unwrap().len(), 2);
    }
}
