use super::*;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use std::{
    collections::{BTreeMap, HashSet},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    path::Path,
    sync::{Arc as StdArc, Mutex as StdMutex},
    time::Duration,
};

// Pre-release cache schema. Version mismatches discard the derived cache instead of migrating it.
const SCHEMA_VERSION: i64 = 3;

#[derive(Clone)]
pub struct Store {
    path: Option<PathBuf>,
    conn: StdArc<StdMutex<Connection>>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunOverview {
    pub latest_run: Option<Value>,
    pub latest_event: Option<Value>,
    pub run_count: i64,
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
    pub updated: usize,
    pub events: usize,
    pub inserted_ids: Vec<String>,
    pub changed_ids: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct IssueRecord {
    pub id: String,
    pub issue_type: String,
    pub title: String,
    pub status: String,
    pub owner: String,
    pub priority: String,
    pub severity: String,
    pub reporter: String,
    pub description: String,
    pub url: String,
    pub created_at: i64,
    pub modified_at: i64,
    pub first_seen_at: i64,
    pub last_seen_at: i64,
    pub repaired_at: i64,
    pub repaired_task_id: String,
    pub repaired_workflow_uid: String,
    pub last_status_event_at: i64,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct RepairRecord {
    pub workflow_uid: String,
    pub task_id: String,
    pub repaired_at: i64,
    pub status: String,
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
    pub fn open(path: &Path) -> Result<(Self, bool)> {
        if let Some(parent) = path.parent() {
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(parent)?;
        }
        let reset = path.exists()
            && Connection::open(path).ok().and_then(|conn| {
                conn.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))
                    .ok()
            }) != Some(SCHEMA_VERSION);
        if reset {
            for suffix in ["", "-wal", "-shm"] {
                let mut file = path.as_os_str().to_os_string();
                file.push(suffix);
                let _ = fs::remove_file(Path::new(&file));
            }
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
        conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        Ok((
            Self {
                path: Some(path.to_owned()),
                conn: StdArc::new(StdMutex::new(conn)),
            },
            reset,
        ))
    }

    #[cfg(test)]
    pub fn memory() -> Result<Self> {
        let conn = Connection::open_in_memory().context("无法创建内存 SQLite 数据库")?;
        conn.execute_batch("PRAGMA foreign_keys = ON;")?;
        init(&conn)?;
        conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        Ok(Self {
            path: None,
            conn: StdArc::new(StdMutex::new(conn)),
        })
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Connection>> {
        self.conn
            .lock()
            .map_err(|_| anyhow::anyhow!("数据库连接锁异常"))
    }

    // History reads run on a blocking thread with their own connection. A long
    // JSON decode must not hold the service lock or the writer connection.
    pub fn reader(&self) -> Result<Self> {
        let Some(path) = &self.path else {
            return Ok(self.clone());
        };
        let conn = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        conn.busy_timeout(Duration::from_secs(5))?;
        Ok(Self {
            path: None,
            conn: StdArc::new(StdMutex::new(conn)),
        })
    }

    #[cfg(test)]
    pub fn test_snapshot(&self, source: &str, project: &str) -> Result<Self> {
        self.test_projects(&BTreeSet::from([(source.into(), project.into())]))
    }

    pub fn test_projects(&self, projects: &BTreeSet<(String, String)>) -> Result<Self> {
        // A private temporary SQLite database bounds the page cache and disappears
        // on close. Never copy run_records or unrelated projects into a preview.
        let mut copy = Connection::open("")?;
        copy.pragma_update(None, "cache_size", -2048)?;
        init(&copy)?;
        {
            let reader = self.reader()?;
            let mut db = reader.lock()?;
            let db = db.transaction()?;
            let tx = copy.transaction()?;
            for table in ["projects", "issues", "issue_events", "workflow_repairs"] {
                let mut select = db.prepare(&format!(
                    "SELECT * FROM {table} WHERE source=?1 AND project=?2"
                ))?;
                let columns = select.column_count();
                let placeholders = vec!["?"; columns].join(",");
                let mut insert =
                    tx.prepare(&format!("INSERT INTO {table} VALUES ({placeholders})"))?;
                for (source, project) in projects {
                    let mut rows = select.query(params![source, project])?;
                    while let Some(row) = rows.next()? {
                        for i in 0..columns {
                            insert
                                .raw_bind_parameter(i + 1, row.get::<_, rusqlite::types::Value>(i)?)?;
                        }
                        insert.raw_execute()?;
                    }
                }
            }
            tx.commit()?;
        }
        Ok(Self {
            path: None,
            conn: StdArc::new(StdMutex::new(copy)),
        })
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
        let mut updated = 0;
        let mut events = 0;
        let mut inserted_ids = Vec::new();
        let mut changed_ids = Vec::new();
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
                    "UPDATE issues SET issue_type=?1, title=?2, status=?3, owner=?4, priority=?5, severity=?6, reporter=?7, description=?8, url=?9, created_at=?10, modified_at=?11, last_seen_at=?12 WHERE source=?13 AND project=?14 AND issue_id=?15",
                    params![
                        row.issue_type,
                        row.title,
                        row.status,
                        row.owner,
                        row.priority,
                        row.severity,
                        row.reporter,
                        row.description,
                        row.url,
                        row.created,
                        row.modified,
                        at as i64,
                        source,
                        project,
                        row.id
                    ],
                )?;
                if old_status != row.status {
                    updated += 1;
                    changed_ids.push(row.id.clone());
                    if !baseline {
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
                }
            } else {
                tx.execute(
                    "INSERT INTO issues(source,project,issue_id,issue_type,title,status,owner,priority,severity,reporter,description,url,created_at,modified_at,first_seen_at,last_seen_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?15)",
                    params![
                        source,
                        project,
                        row.id,
                        row.issue_type,
                        row.title,
                        row.status,
                        row.owner,
                        row.priority,
                        row.severity,
                        row.reporter,
                        row.description,
                        row.url,
                        row.created,
                        row.modified,
                        at as i64
                    ],
                )?;
                inserted += 1;
                inserted_ids.push(row.id.clone());
                changed_ids.push(row.id.clone());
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
            updated,
            events,
            inserted_ids,
            changed_ids,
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
            "SELECT issues.issue_id,issues.issue_type,issues.title,issues.status,issues.created_at,issues.modified_at,issues.first_seen_at,issues.last_seen_at,COALESCE(r.repaired_at,0),COALESCE(r.task_id,''),COALESCE(r.workflow_uid,''),issues.owner,issues.priority,issues.severity,issues.reporter,issues.description,issues.url,COALESCE((SELECT MAX(e.ingested_at) FROM issue_events e WHERE e.source=issues.source AND e.project=issues.project AND e.issue_id=issues.issue_id AND e.kind='status'),0)
             FROM issues
             LEFT JOIN workflow_repairs r ON r.id=(
                SELECT x.id FROM workflow_repairs x
                WHERE x.source=issues.source AND x.project=issues.project AND x.issue_id=issues.issue_id
                ORDER BY x.repaired_at DESC,x.id DESC LIMIT 1
             )
             WHERE issues.source=?1 AND issues.project=?2 AND issues.issue_id=?3",
            params![source, project, id],
            issue_row,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn missing_tapd_issues(
        &self,
        project: &str,
        rows: &[boards::Row],
    ) -> Result<BTreeMap<String, i64>> {
        let active: HashSet<_> = rows.iter().map(|row| row.id.as_str()).collect();
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT issue_id,last_seen_at FROM issues WHERE source='tapd' AND project=?1",
        )?;
        let mut missing = BTreeMap::new();
        let mut records = stmt.query([project])?;
        while let Some(record) = records.next()? {
            let id: String = record.get(0)?;
            if !active.contains(id.as_str()) {
                missing.insert(id, record.get(1)?);
            }
        }
        Ok(missing)
    }

    pub fn remove_tapd_issues(
        &self,
        project: &str,
        deleted: &BTreeMap<String, i64>,
    ) -> Result<usize> {
        if deleted.is_empty() {
            return Ok(0);
        }
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        let mut removed = 0;
        for (id, last_seen) in deleted {
            // A concurrent sync may have seen a restored issue during the recycle bin lookup.
            removed += tx.execute(
                "DELETE FROM issues WHERE source='tapd' AND project=?1 AND issue_id=?2 AND last_seen_at=?3",
                params![project, id, last_seen],
            )?;
        }
        tx.commit()?;
        Ok(removed)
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
            "SELECT issues.issue_id,issues.issue_type,issues.title,issues.status,issues.created_at,issues.modified_at,issues.first_seen_at,issues.last_seen_at,COALESCE(r.repaired_at,0),COALESCE(r.task_id,''),COALESCE(r.workflow_uid,''),issues.owner,issues.priority,issues.severity,issues.reporter,issues.description,issues.url,COALESCE((SELECT MAX(e.ingested_at) FROM issue_events e WHERE e.source=issues.source AND e.project=issues.project AND e.issue_id=issues.issue_id AND e.kind='status'),0)
             FROM issues
             LEFT JOIN workflow_repairs r ON r.id=(
                SELECT x.id FROM workflow_repairs x
                WHERE x.source=issues.source AND x.project=issues.project AND x.issue_id=issues.issue_id
                ORDER BY x.repaired_at DESC,x.id DESC LIMIT 1
             )
             WHERE issues.source=?1 AND issues.project=?2 AND (?3='' OR issues.status=?3) AND (?4='' OR instr(lower(issues.issue_id),lower(?4))>0 OR instr(lower(issues.title),lower(?4))>0)
             ORDER BY issues.modified_at DESC,issues.issue_id ASC LIMIT ?5 OFFSET ?6",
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

    pub fn project_issues(&self, source: &str, project: &str) -> Result<Vec<IssueRecord>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT issues.issue_id,issues.issue_type,issues.title,issues.status,issues.created_at,issues.modified_at,issues.first_seen_at,issues.last_seen_at,COALESCE(r.repaired_at,0),COALESCE(r.task_id,''),COALESCE(r.workflow_uid,''),issues.owner,issues.priority,issues.severity,issues.reporter,issues.description,issues.url,COALESCE((SELECT MAX(e.ingested_at) FROM issue_events e WHERE e.source=issues.source AND e.project=issues.project AND e.issue_id=issues.issue_id AND e.kind='status'),0)
             FROM issues
             LEFT JOIN workflow_repairs r ON r.id=(
                SELECT x.id FROM workflow_repairs x
                WHERE x.source=issues.source AND x.project=issues.project AND x.issue_id=issues.issue_id
                ORDER BY x.repaired_at DESC,x.id DESC LIMIT 1
             )
             WHERE issues.source=?1 AND issues.project=?2
             ORDER BY issues.modified_at DESC,issues.issue_id ASC",
        )?;
        let rows = stmt
            .query_map(params![source, project], issue_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn select_events(&self, flow: &Flow, cursor: i64, limit: usize) -> Result<EventScan> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id,issue_id,issue_type,kind,from_status,to_status,title,created_at,modified_at,occurred_at,ingested_at,
                    EXISTS (SELECT 1 FROM issues i WHERE i.source=e.source AND i.project=e.project AND i.issue_id=e.issue_id)
             FROM issue_events e WHERE source=?1 AND project=?2 AND id>?3
             ORDER BY id ASC LIMIT 500",
        )?;
        let rows = stmt.query_map(params![flow.source, flow.project, cursor], |row| {
            let event = EventRecord {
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
            };
            Ok((event, row.get::<_, bool>(11)?))
        })?;
        let mut selected = Vec::new();
        let mut next_cursor = cursor;
        let limit = limit.clamp(1, 100);
        for row in rows {
            let (event, present) = row?;
            next_cursor = event.id;
            if present && let Some(reason) = event_reason(flow, &event) {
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

    pub fn latest_repair(
        &self,
        source: &str,
        project: &str,
        issue_id: &str,
    ) -> Result<Option<RepairRecord>> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT workflow_uid,task_id,repaired_at,status FROM workflow_repairs
             WHERE source=?1 AND project=?2 AND issue_id=?3
             ORDER BY repaired_at DESC,id DESC LIMIT 1",
            params![source, project, issue_id],
            repair_row,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn repairs_for_issue(
        &self,
        source: &str,
        project: &str,
        issue_id: &str,
    ) -> Result<Vec<RepairRecord>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT workflow_uid,task_id,repaired_at,status FROM workflow_repairs
             WHERE source=?1 AND project=?2 AND issue_id=?3
             ORDER BY repaired_at DESC,id DESC LIMIT 30",
        )?;
        let rows = stmt.query_map(params![source, project, issue_id], repair_row)?;
        rows.collect::<rusqlite::Result<Vec<_>>>().map_err(Into::into)
    }

    pub fn issue_history(&self, source: &str, project: &str, issue_id: &str) -> Result<Value> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "WITH records AS (
                SELECT r.id,r.workflow_uid,r.task_id,r.at,r.state,r.kind,r.event,r.issue_id,
                       COALESCE(p.preview,r.payload) AS preview
                FROM run_records r
                LEFT JOIN run_previews p
                  ON p.workflow_uid=r.workflow_uid AND p.task_id=r.task_id AND p.record_id=r.id
             )
             SELECT workflow_uid,task_id,at,state,kind,event,preview FROM records
             WHERE (
                issue_id=?1
                OR json_extract(preview,'$.id')=?1
                OR json_extract(preview,'$.bug.id')=?1
                OR json_extract(preview,'$.data.issue.id')=?1
                OR EXISTS (
                    SELECT 1 FROM json_each(preview,'$.issues') entry
                    WHERE json_extract(entry.value,'$.id')=?1
                )
                OR EXISTS (
                    SELECT 1 FROM json_each(preview,'$.data.issues') entry
                    WHERE json_extract(entry.value,'$.id')=?1
                )
             )
             AND (json_extract(preview,'$.source') IS NULL OR json_extract(preview,'$.source')='' OR json_extract(preview,'$.source')=?2)
             AND (json_extract(preview,'$.bug.project') IS NULL OR json_extract(preview,'$.bug.project')='' OR json_extract(preview,'$.bug.project')=?3)
             ORDER BY id DESC LIMIT 200",
        )?;
        let mut rows = stmt.query(params![issue_id, source, project])?;
        let mut index: BTreeMap<String, usize> = BTreeMap::new();
        let mut items: Vec<Value> = Vec::new();
        while let Some(row) = rows.next()? {
            let workflow_uid: String = row.get(0)?;
            let task_id: String = row.get(1)?;
            let at: i64 = row.get(2)?;
            let raw: String = row.get(6)?;
            let payload: Value = serde_json::from_str(&raw)?;
            let payload = if payload.get("agentRunId").is_some() {
                payload
            } else {
                // Legacy rows have only the full checkpoint.
                history_preview(&payload)
            };
            let key = format!("{workflow_uid}\0{task_id}");
            if let Some(&position) = index.get(&key) {
                if let Some(object) = items[position].as_object_mut() {
                    let first = object
                        .get("triggerAt")
                        .and_then(Value::as_i64)
                        .unwrap_or(at);
                    object.insert("triggerAt".into(), json!(first.min(at)));
                    let count = object
                        .get("recordCount")
                        .and_then(Value::as_i64)
                        .unwrap_or(1)
                        + 1;
                    object.insert("recordCount".into(), json!(count));
                }
                continue;
            }
            let steps = payload["steps"].as_array().cloned().unwrap_or_default();
            let done_steps = steps
                .iter()
                .filter(|step| {
                    matches!(
                        step["status"].as_str(),
                        Some("success" | "skip" | "error" | "cancelled")
                    )
                })
                .count();
            let pending_steps = steps
                .iter()
                .filter(|step| matches!(step["status"].as_str(), Some("pending" | "pending_agent")))
                .count();
            let matched_title = payload["issues"]
                .as_array()
                .or_else(|| payload["data"]["issues"].as_array())
                .and_then(|items| {
                    items
                        .iter()
                        .find(|item| item["id"].as_str() == Some(issue_id))
                })
                .and_then(|item| item["title"].as_str())
                .filter(|value| !value.is_empty());
            let bug_title = matched_title.or_else(|| {
                payload["bug"]["title"]
                    .as_str()
                    .filter(|value| !value.is_empty())
            });
            let message = payload["msg"].as_str().unwrap_or("");
            let title = bug_title.unwrap_or(message);
            let agent_run_id = payload["agentRunId"].as_str().unwrap_or_default();
            index.insert(key, items.len());
            items.push(json!({
                "workflowUid": workflow_uid,
                "taskId": task_id,
                "at": at,
                "triggerAt": at,
                "state": payload["state"],
                "kind": payload["kind"],
                "event": payload["event"],
                "msg": payload["msg"],
                "title": title,
                "recordCount": 1,
                "itemErrors": payload["itemErrors"],
                "stepCount": steps.len(),
                "doneSteps": done_steps,
                "pendingSteps": pending_steps,
                "agentRunId": agent_run_id,
            }));
        }
        let total = items.len();
        Ok(json!({"items": items, "total": total}))
    }

    pub fn add_run(&self, workflow_uid: &str, run: &Value) -> Result<()> {
        ensure!(workflow_uid.len() <= 128, "工作流标识无效");
        let task_id = run["taskId"].as_str().unwrap_or_default();
        let at = run["at"].as_i64().unwrap_or_default();
        let state = run["state"].as_str().unwrap_or_default();
        let kind = run["kind"].as_str().unwrap_or_default();
        let event = run["event"].as_str().unwrap_or_default();
        let issue_id = run["id"].as_str().unwrap_or_default();
        let summary = serde_json::to_string(&run_summary(run))?;
        let payload = serde_json::to_string(run)?;
        let preview = serde_json::to_string(&history_preview(run))?;
        let mut conn = self.lock()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // The next checkpoint contains the cumulative steps. Archive only the
        // superseded wait event, never a legacy record or a recovery-only row.
        if run["cumulative"] == true && run["steps"].as_array().is_some_and(|v| !v.is_empty()) {
            tx.execute(
                "UPDATE run_records SET payload=json_set(summary,
                    '$.workflowUid',workflow_uid,'$.checkpoint',json('true'),
                    '$.steps',json_array(json_remove(json_extract(payload,'$.steps[#-1]'),'$.input','$.output','$.delta')),
                    '$.data.issues',(SELECT json_group_array(json_object('id',json_extract(value,'$.id')))
                        FROM json_each(run_records.payload,'$.data.issues')))
                 WHERE id=(SELECT MAX(id) FROM run_records WHERE task_id=?1 AND workflow_uid=?2)
                   AND state IN ('pending','pending_agent') AND json_extract(payload,'$.cumulative')=1",
                params![task_id,workflow_uid],
            )?;
        }
        tx.execute(
            "INSERT INTO run_records(workflow_uid,task_id,at,state,kind,event,issue_id,summary,payload) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![
                workflow_uid,
                task_id,
                at,
                state,
                kind,
                event,
                issue_id,
                summary,
                payload,
            ],
        )?;
        tx.execute(
            "INSERT INTO run_previews(workflow_uid,task_id,record_id,preview) VALUES(?,?,?,?)
             ON CONFLICT(workflow_uid,task_id) DO UPDATE SET record_id=excluded.record_id,preview=excluded.preview",
            params![workflow_uid, task_id, tx.last_insert_rowid(), preview],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn list_runs(&self, workflow_uid: &str, page: i64, limit: i64) -> Result<Value> {
        let conn = self.lock()?;
        let limit = limit.clamp(1, 100);
        let total: i64 = conn.query_row(
            "SELECT COUNT(*) FROM run_records WHERE workflow_uid=?1",
            params![workflow_uid],
            |row| row.get(0),
        )?;
        let pages = ((total + limit - 1) / limit).max(1);
        let page = page.clamp(1, pages);
        let offset = (page - 1) * limit;
        let mut stmt = conn.prepare(
            "SELECT summary FROM run_records WHERE workflow_uid=?1 ORDER BY id DESC LIMIT ?2 OFFSET ?3",
        )?;
        let rows = stmt.query_map(params![workflow_uid, limit, offset], |row| {
            row.get::<_, String>(0)
        })?;
        let mut items = Vec::new();
        for row in rows {
            items.push(serde_json::from_str::<Value>(&row?)?);
        }
        Ok(json!({
            "items": items,
            "total": total,
            "page": page,
            "limit": limit,
            "pages": pages,
        }))
    }

    pub fn workflow_history(
        &self,
        workflow_uid: &str,
        before: Option<i64>,
        limit: i64,
        filter: &str,
    ) -> Result<Value> {
        let conn = self.lock()?;
        let limit = limit.clamp(1, 100);
        let filter = filter.trim();
        let total: i64 = conn.query_row(
            "SELECT COUNT(DISTINCT task_id) FROM run_records
             WHERE workflow_uid=?1
               AND (?2='' OR instr(lower(task_id),lower(?2))>0)",
            params![workflow_uid, filter],
            |row| row.get(0),
        )?;
        let mut stmt = conn.prepare(
            "WITH latest AS (
                SELECT task_id, MAX(id) AS id
                FROM run_records
                WHERE workflow_uid=?1
                  AND (?2='' OR instr(lower(task_id),lower(?2))>0)
                GROUP BY task_id
             )
             SELECT r.task_id, latest.id, COALESCE(p.preview,r.payload),
                (SELECT MIN(at) FROM run_records f WHERE f.workflow_uid=?1 AND f.task_id=r.task_id),
                (SELECT COUNT(*) FROM run_records c WHERE c.workflow_uid=?1 AND c.task_id=r.task_id),
                (SELECT kind FROM run_records f WHERE f.workflow_uid=?1 AND f.task_id=r.task_id ORDER BY id ASC LIMIT 1)
             FROM latest JOIN run_records r ON r.id=latest.id
             LEFT JOIN run_previews p ON p.workflow_uid=r.workflow_uid AND p.task_id=r.task_id AND p.record_id=r.id
             WHERE (?3 IS NULL OR latest.id < ?3)
             ORDER BY latest.id DESC LIMIT ?4",
        )?;
        let rows = stmt.query_map(params![workflow_uid, filter, before, limit + 1], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, String>(5)?,
            ))
        })?;
        let mut items = Vec::new();
        for row in rows {
            let (task_id, cursor, raw, trigger_at, record_count, trigger_kind) = row?;
            let payload: Value = serde_json::from_str(&raw)?;
            let preview = if payload.get("issues").is_some() && payload.get("startedAt").is_some() {
                payload
            } else {
                history_preview(&payload)
            };
            let payload = &preview;
            let issues = payload["issues"].as_array().context("历史事项格式异常")?;
            let steps = payload["steps"].as_array().context("历史步骤格式异常")?;
            let done_steps = steps
                .iter()
                .filter(|step| {
                    matches!(
                        step["status"].as_str(),
                        Some("success" | "skip" | "error" | "cancelled")
                    )
                })
                .count();
            let pending_steps = steps
                .iter()
                .filter(|step| matches!(step["status"].as_str(), Some("pending" | "pending_agent")))
                .count();
            let started_at = payload["startedAt"]
                .as_u64()
                .unwrap_or(trigger_at.max(0) as u64);
            let bug = payload["bug"].clone();
            let title = bug["title"]
                .as_str()
                .filter(|value| !value.is_empty())
                .or_else(|| payload["msg"].as_str())
                .unwrap_or("运行记录");
            items.push(json!({
                "taskId": task_id,
                "cursor": cursor,
                "triggerAt": trigger_at,
                "startedAt": started_at,
                "lastAt": payload["at"],
                "triggerKind": trigger_kind,
                "trigger": payload["event"],
                "state": payload["state"],
                "msg": payload["msg"],
                "title": title,
                "issueCount": issues.len(),
                "issues": issues,
                "recordCount": record_count,
                "itemErrors": payload["itemErrors"],
                "stepCount": steps.len(),
                "doneSteps": done_steps,
                "pendingSteps": pending_steps,
                "steps": steps,
                "trace": payload["trace"],
            }));
        }
        let has_more = items.len() > limit as usize;
        if has_more {
            items.truncate(limit as usize);
        }
        let next_cursor = if has_more {
            items.last().and_then(|item| item["cursor"].as_i64())
        } else {
            None
        };
        Ok(json!({
            "items": items,
            "total": total,
            "limit": limit,
            "hasMore": has_more,
            "nextCursor": next_cursor,
        }))
    }

    pub fn latest_task_run(&self, task_id: &str) -> Result<Option<Value>> {
        let raw = self
            .lock()?
            .query_row(
                "SELECT payload FROM run_records WHERE task_id=?1 ORDER BY id DESC LIMIT 1",
                [task_id],
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        raw.map(|text| serde_json::from_str(&text))
            .transpose()
            .map_err(Into::into)
    }

    pub fn task_runs(&self, task_id: &str) -> Result<Vec<Value>> {
        let conn = self.lock()?;
        let mut stmt =
            conn.prepare("SELECT payload FROM run_records WHERE task_id=?1 ORDER BY id ASC")?;
        let rows = stmt.query_map(params![task_id], |row| row.get::<_, String>(0))?;
        let mut items = Vec::new();
        for row in rows {
            items.push(serde_json::from_str::<Value>(&row?)?);
        }
        Ok(items)
    }

    pub fn all_runs(&self, workflow_uid: &str) -> Result<Vec<Value>> {
        let conn = self.lock()?;
        let mut stmt =
            conn.prepare("SELECT payload FROM run_records WHERE workflow_uid=?1 ORDER BY id DESC")?;
        let rows = stmt.query_map(params![workflow_uid], |row| row.get::<_, String>(0))?;
        let mut items = Vec::new();
        for row in rows {
            items.push(serde_json::from_str::<Value>(&row?)?);
        }
        Ok(items)
    }

    pub fn delete_runs(&self, workflow_uid: &str) -> Result<()> {
        let conn = self.lock()?;
        conn.execute(
            "DELETE FROM run_records WHERE workflow_uid=?1",
            params![workflow_uid],
        )?;
        Ok(())
    }

    pub fn run_overview(&self, workflow_uid: &str) -> Result<RunOverview> {
        let conn = self.lock()?;
        let run_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM run_records WHERE workflow_uid=?1",
            params![workflow_uid],
            |row| row.get(0),
        )?;
        let latest_run = conn
            .query_row(
                "SELECT summary FROM run_records WHERE workflow_uid=?1 ORDER BY id DESC LIMIT 1",
                params![workflow_uid],
                |row| row.get::<_, String>(0),
            )
            .optional()?
            .map(|raw| serde_json::from_str::<Value>(&raw))
            .transpose()?;
        let latest_event = conn
            .query_row(
                "SELECT summary FROM run_records WHERE workflow_uid=?1 AND event<>'' AND state IN ('hit','pending') ORDER BY id DESC LIMIT 1",
                params![workflow_uid],
                |row| row.get::<_, String>(0),
            )
            .optional()?
            .map(|raw| serde_json::from_str::<Value>(&raw))
            .transpose()?;
        Ok(RunOverview {
            latest_run,
            latest_event,
            run_count,
        })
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
            owner TEXT NOT NULL DEFAULT '',
            priority TEXT NOT NULL DEFAULT '',
            severity TEXT NOT NULL DEFAULT '',
            reporter TEXT NOT NULL DEFAULT '',
            description TEXT NOT NULL DEFAULT '',
            url TEXT NOT NULL DEFAULT '',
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
        CREATE INDEX IF NOT EXISTS idx_workflow_repairs_project ON workflow_repairs(source, project, repaired_at);
        CREATE TABLE IF NOT EXISTS run_records (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            workflow_uid TEXT NOT NULL,
            task_id TEXT NOT NULL,
            at INTEGER NOT NULL,
            state TEXT NOT NULL,
            kind TEXT NOT NULL DEFAULT '',
            event TEXT NOT NULL DEFAULT '',
            issue_id TEXT NOT NULL DEFAULT '',
            summary TEXT NOT NULL,
            payload TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS run_previews (
            workflow_uid TEXT NOT NULL,
            task_id TEXT NOT NULL,
            record_id INTEGER NOT NULL REFERENCES run_records(id) ON DELETE CASCADE,
            preview TEXT NOT NULL,
            PRIMARY KEY(workflow_uid,task_id)
        );
        CREATE INDEX IF NOT EXISTS idx_run_records_workflow ON run_records(workflow_uid, id DESC);
        CREATE INDEX IF NOT EXISTS idx_run_records_task ON run_records(task_id, id ASC);
        CREATE INDEX IF NOT EXISTS idx_run_records_event ON run_records(workflow_uid, event, state, id DESC);
        CREATE INDEX IF NOT EXISTS idx_run_records_issue ON run_records(issue_id);",
    )?;
    Ok(())
}

// Persist a small projection for the history list. Full contexts are read only
// for the selected task. Legacy rows without a projection use the same fallback.
fn history_preview(payload: &Value) -> Value {
    let data = &payload["data"];
    let issues: Vec<Value> = data["issues"]
        .as_array()
        .into_iter()
        .flatten()
        .map(compact_history_bug)
        .collect();
    let issues = if issues.is_empty() && payload["bug"].is_object() {
        vec![compact_history_bug(&payload["bug"])]
    } else {
        issues
    };
    let steps: Vec<Value> = payload["steps"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|step| {
            json!({
                "nodeId": step["nodeId"],
                "kind": step["kind"],
                "name": step["name"],
                "status": step["status"],
                "branch": step["branch"],
                "iteration": step["iteration"],
                "message": step["message"].as_str().map(|m| m.chars().take(180).collect::<String>()),
                "startedAt": step["startedAt"],
                "finishedAt": step["finishedAt"],
                "nextNodeId": step["nextNodeId"],
                "nextNodeName": step["nextNodeName"],
            })
        })
        .collect();
    json!({
        "at":payload["at"], "state":payload["state"], "event":payload["event"],
        "id":payload["id"], "source":payload["source"],
        "msg":payload["msg"], "bug":{"id":payload["bug"]["id"],"title":payload["bug"]["title"],"project":payload["bug"]["project"]},
        "startedAt":data["runtime"]["startedAt"],
        "issues":issues, "steps":steps, "itemErrors":payload["itemErrors"],
        "agentRunId":agent_run_id_in_run(payload),
        "trace":payload["trace"].as_array().map(|lines| &lines[lines.len().saturating_sub(8)..]),
    })
}

fn run_summary(run: &Value) -> Value {
    let bug = if run["bug"].is_object() {
        json!({
            "id": run["bug"]["id"],
            "title": run["bug"]["title"],
            "status": run["bug"]["status"],
            "priority": run["bug"]["priority"],
            "owner": run["bug"]["owner"],
        })
    } else {
        Value::Null
    };
    let title = run["bug"]["title"]
        .as_str()
        .filter(|value| !value.is_empty())
        .or_else(|| run["msg"].as_str())
        .unwrap_or("运行记录");
    json!({
        "taskId": run["taskId"],
        "at": run["at"],
        "state": run["state"],
        "kind": run["kind"],
        "event": run["event"],
        "id": run["id"],
        "source": run["source"],
        "msg": run["msg"],
        "itemErrors": run["itemErrors"],
        "title": title,
        "bug": bug,
        "trace": run["trace"].as_array().map(|lines| &lines[lines.len().saturating_sub(8)..]),
        "cli": run["cli"],
        "model": run["model"],
        "effort": run["effort"],
        "stepCount": run["steps"].as_array().map_or(0, Vec::len),
        "hasPrompt": run["prompt"].as_str().is_some_and(|value| !value.is_empty())
            || run["injectPrompt"]
                .as_array()
                .is_some_and(|items| !items.is_empty()),
        "hasOutput": run["output"].as_str().is_some_and(|value| !value.is_empty()),
    })
}

fn compact_history_bug(bug: &Value) -> Value {
    let description: String = bug["description"]
        .as_str()
        .unwrap_or_default()
        .chars()
        .take(1200)
        .collect();
    json!({
        "id": bug["id"],
        "title": bug["title"],
        "description": description,
        "status": bug["status"],
        "priority": bug["priority"],
        "severity": bug["severity"],
        "owner": bug["owner"],
        "reporter": bug["reporter"],
        "source": bug["source"],
        "project": bug["project"],
        "url": bug["url"],
        "assets": bug["assets"].as_array().map(|a| &a[..a.len().min(8)]),
        "created": bug["created"],
        "modified": bug["modified"],
        "event": bug["event"],
    })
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
        repaired_task_id: row.get(9)?,
        repaired_workflow_uid: row.get(10)?,
        owner: row.get(11)?,
        priority: row.get(12)?,
        severity: row.get(13)?,
        reporter: row.get(14)?,
        description: row.get(15)?,
        url: row.get(16)?,
        last_status_event_at: row.get(17)?,
    })
}

fn repair_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<RepairRecord> {
    Ok(RepairRecord {
        workflow_uid: row.get(0)?,
        task_id: row.get(1)?,
        repaired_at: row.get(2)?,
        status: row.get(3)?,
    })
}

fn uuid_at(value: &str, start: usize) -> bool {
    let Some(candidate) = value.get(start..start + 36) else {
        return false;
    };
    candidate.bytes().enumerate().all(|(index, byte)| {
        if matches!(index, 8 | 13 | 18 | 23) {
            byte == b'-'
        } else {
            byte.is_ascii_hexdigit()
        }
    })
}

fn agent_run_id_in_text(text: &str) -> Option<String> {
    let mut offset = 0;
    while let Some(found) = text[offset..].find("Agent ") {
        let start = offset + found + "Agent ".len();
        if uuid_at(text, start) {
            return Some(text[start..start + 36].to_owned());
        }
        offset = start;
    }
    None
}

fn agent_run_id_in_run(run: &Value) -> String {
    if let Some(id) = run
        .pointer("/data/repair/runId")
        .and_then(Value::as_str)
        .filter(|id| uuid_at(id, 0))
    {
        return id.to_owned();
    }
    if let Some(trace) = run["trace"].as_array() {
        for item in trace {
            if let Some(value) = item.as_str()
                && let Some(id) = agent_run_id_in_text(value)
            {
                return id;
            }
        }
    }
    if let Some(steps) = run["steps"].as_array() {
        for step in steps {
            for pointer in [
                "/output/repair/runId",
                "/input/repair/runId",
                "/output/repair/output",
                "/input/repair/output",
                "/message",
            ] {
                if let Some(value) = step.pointer(pointer).and_then(Value::as_str)
                    && let Some(id) = agent_run_id_in_text(value)
                {
                    return id;
                }
            }
        }
    }
    String::new()
}

#[allow(clippy::too_many_arguments)]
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
            owner: String::new(),
            priority: String::new(),
            severity: String::new(),
            reporter: String::new(),
            description: String::new(),
            url: String::new(),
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
    fn tapd_cleanup_keeps_history_and_skips_removed_events() -> Result<()> {
        let db = Store::memory()?;
        let rows = [row("1", "new", 120, 120), row("2", "new", 140, 140)];
        db.sync_project("tapd", "1", &[], 100)?;
        db.sync_project("tapd", "1", &rows, 150)?;
        db.sync_project("tapd", "2", &rows, 150)?;
        db.sync_project("jira", "1", &rows, 150)?;
        db.record_repair("workflow", "task", "tapd", "1", "2", 160)?;
        let missing = db.missing_tapd_issues("1", &rows[..1])?;
        assert_eq!(missing, BTreeMap::from([("2".into(), 150)]));
        assert_eq!(db.remove_tapd_issues("1", &missing)?, 1);
        assert_eq!(db.remove_tapd_issues("1", &missing)?, 0);
        assert!(db.get_issue("tapd", "1", "2")?.is_none());
        assert!(db.get_issue("tapd", "2", "2")?.is_some());
        assert!(db.get_issue("jira", "1", "2")?.is_some());
        assert_eq!(db.sync_state("tapd", "1")?.total_issues, 1);
        let list = db.list_issues("tapd", "1", "", "", 20, 0)?;
        assert_eq!(list["total"], 1);
        assert_eq!(list["statuses"][0]["count"], 1);
        assert!(db.latest_repair("tapd", "1", "2")?.is_some());
        assert_eq!(db.latest_event_id("tapd", "1")?, 2);
        let scan = db.select_events(&flow("both"), 0, 10)?;
        assert_eq!(scan.next_cursor, 2);
        assert_eq!(scan.selected.len(), 1);
        assert_eq!(scan.selected[0].event.issue_id, "1");
        Ok(())
    }

    #[test]
    fn tapd_missing_alone_and_stale_confirmation_do_not_delete() -> Result<()> {
        let db = Store::memory()?;
        let rows = [row("1", "new", 80, 90)];
        db.sync_project("tapd", "1", &rows, 100)?;
        db.sync_project("tapd", "1", &[], 200)?;
        let missing = db.missing_tapd_issues("1", &[])?;
        assert_eq!(missing.len(), 1);
        db.sync_project("tapd", "1", &rows, 300)?;
        assert_eq!(db.remove_tapd_issues("1", &missing)?, 0);
        assert!(db.get_issue("tapd", "1", "1")?.is_some());
        Ok(())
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
    fn database_sync_exposes_inserted_changed_ids_and_owner_snapshot() {
        let store = Store::memory().unwrap();
        let mut first = row("1", "new", 10, 20);
        first.owner = "小林".into();
        first.priority = "高".into();
        first.description = "列表不刷新".into();
        first.url = "https://example.test/1".into();
        let baseline = store
            .sync_project("tapd", "1", &[first.clone()], 100)
            .unwrap();
        assert!(baseline.baseline);
        assert_eq!(baseline.inserted, 1);
        assert_eq!(baseline.updated, 0);
        assert_eq!(baseline.inserted_ids, ["1"]);
        let stored = store.project_issues("tapd", "1").unwrap();
        assert_eq!(stored[0].owner, "小林");
        assert_eq!(stored[0].priority, "高");
        assert_eq!(stored[0].description, "列表不刷新");

        let mut changed = first;
        changed.status = "resolved".into();
        changed.owner = "小王".into();
        let mut second = row("2", "new", 30, 40);
        second.owner = "小王".into();
        let result = store
            .sync_project("tapd", "1", &[changed, second], 200)
            .unwrap();
        assert!(!result.baseline);
        assert_eq!(result.inserted, 1);
        assert_eq!(result.updated, 1);
        assert_eq!(result.inserted_ids, ["2"]);
        assert_eq!(result.changed_ids, ["1", "2"]);
        let stored = store.project_issues("tapd", "1").unwrap();
        let one = stored.iter().find(|issue| issue.id == "1").unwrap();
        assert_eq!(one.status, "resolved");
        assert_eq!(one.owner, "小王");
        assert_eq!(one.last_status_event_at, 200);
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
        assert_eq!(issue.repaired_task_id, "task-1");
        assert_eq!(issue.repaired_workflow_uid, "workflow-1");
        assert_eq!(all["statuses"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn issue_history_tracks_agent_run_and_repair_records() {
        let store = Store::memory().unwrap();
        store
            .add_run(
                "workflow-1",
                &json!({
                    "workflowUid": "workflow-1",
                    "taskId": "task-1",
                    "at": 100,
                    "state": "pending_agent",
                    "kind": "执行",
                    "event": "新增",
                    "id": "BUG-1",
                    "msg": "Agent 已入队",
                    "steps": [{"kind":"repair","status":"pending_agent"}]
                }),
            )
            .unwrap();
        store
            .add_run(
                "workflow-1",
                &json!({
                    "workflowUid": "workflow-1",
                    "taskId": "task-1",
                    "at": 120,
                    "state": "hit",
                    "kind": "手动运行",
                    "event": "新增",
                    "id": "BUG-1",
                    "msg": "完成",
                    "trace": ["Agent 31b427e1-1fa8-48cd-936c-a12a9c88fb98 · model · high"],
                    "steps": [
                        {"kind":"issue","status":"success"},
                        {"kind":"repair","status":"success","message":"Agent 修复完成"}
                    ]
                }),
            )
            .unwrap();
        store
            .record_repair(
                "workflow-1",
                "31b427e1-1fa8-48cd-936c-a12a9c88fb98",
                "tapd",
                "1",
                "BUG-1",
                130,
            )
            .unwrap();
        let latest = store.latest_repair("tapd", "1", "BUG-1").unwrap().unwrap();
        assert_eq!(
            latest.task_id,
            "31b427e1-1fa8-48cd-936c-a12a9c88fb98"
        );
        let history = store.issue_history("tapd", "1", "BUG-1").unwrap();
        assert_eq!(history["total"], 1);
        assert_eq!(history["items"][0]["taskId"], "task-1");
        assert_eq!(history["items"][0]["triggerAt"], 100);
        assert_eq!(history["items"][0]["recordCount"], 2);
        assert_eq!(
            history["items"][0]["agentRunId"],
            "31b427e1-1fa8-48cd-936c-a12a9c88fb98"
        );
    }

    #[test]
    fn issue_history_includes_every_issue_in_batch_run() {
        let store = Store::memory().unwrap();
        store
            .add_run(
                "workflow-1",
                &json!({
                    "workflowUid": "workflow-1",
                    "taskId": "task-batch",
                    "at": 100,
                    "state": "hit",
                    "kind": "定时",
                    "event": "新增",
                    "id": "BUG-1",
                    "source": "tapd",
                    "msg": "批量发送 3 条",
                    "bug": {"id": "BUG-1", "project": "1", "title": "第一条"},
                    "data": {"issues": [
                        {"id": "BUG-1", "project": "1", "title": "第一条"},
                        {"id": "BUG-2", "project": "1", "title": "第二条"},
                        {"id": "BUG-3", "project": "1", "title": "第三条"}
                    ]},
                    "steps": []
                }),
            )
            .unwrap();

        for issue in ["BUG-1", "BUG-2", "BUG-3"] {
            let history = store.issue_history("tapd", "1", issue).unwrap();
            assert_eq!(history["total"], 1, "{issue}");
            assert_eq!(history["items"][0]["taskId"], "task-batch");
            let expected = match issue {
                "BUG-1" => "第一条",
                "BUG-2" => "第二条",
                _ => "第三条",
            };
            assert_eq!(history["items"][0]["title"], expected);
        }
        assert_eq!(store.issue_history("jira", "1", "BUG-2").unwrap()["total"], 0);
        assert_eq!(store.issue_history("tapd", "2", "BUG-2").unwrap()["total"], 0);
    }

    #[test]
    fn run_records_page_summaries_and_load_steps_only_for_task() {
        let store = Store::memory().unwrap();
        for index in 0..25 {
            store
                .add_run(
                    "workflow-1",
                    &json!({
                        "workflowUid": "workflow-1",
                        "taskId": format!("task-{index}"),
                        "at": 100 + index,
                        "state": if index == 24 { "hit" } else { "skip" },
                        "kind": "定时",
                        "event": if index == 24 { "新增" } else { "" },
                        "id": format!("BUG-{index}"),
                        "msg": "执行结束",
                        "bug": {"id": format!("BUG-{index}"), "title": "示例缺陷", "status": "new"},
                        "data": {"large": "payload"},
                        "steps": [{"nodeId":"issue","output":{"issues":[{"id":format!("BUG-{index}")}]}}],
                    }),
                )
                .unwrap();
        }
        let first = store.list_runs("workflow-1", 1, 20).unwrap();
        assert_eq!(first["total"], 25);
        assert_eq!(first["pages"], 2);
        assert_eq!(first["items"].as_array().unwrap().len(), 20);
        assert!(first["items"][0].get("steps").is_none());
        assert_eq!(first["items"][0]["stepCount"], 1);
        let second = store.list_runs("workflow-1", 2, 20).unwrap();
        assert_eq!(second["page"], 2);
        assert_eq!(second["items"].as_array().unwrap().len(), 5);
        let task = store.task_runs("task-24").unwrap();
        assert_eq!(task.len(), 1);
        assert_eq!(task[0]["steps"][0]["nodeId"], "issue");
        let overview = store.run_overview("workflow-1").unwrap();
        assert_eq!(overview.run_count, 25);
        assert_eq!(overview.latest_run.unwrap()["state"], "hit");
        assert_eq!(overview.latest_event.unwrap()["event"], "新增");
        store.delete_runs("workflow-1").unwrap();
        assert_eq!(store.run_overview("workflow-1").unwrap().run_count, 0);
    }

    #[test]
    fn disk_reader_and_project_preview_do_not_copy_history() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (db, _) = Store::open(&dir.path().join("boards.db"))?;
        db.add_run("flow",&json!({"taskId":"t","state":"hit","steps":[{"nodeId":"n","input":{"big":"x".repeat(65536)}}]}))?;
        let reader = db.reader()?;
        let before = reader.workflow_history("flow", None, 20, "")?;
        assert_eq!(before["total"], 1);
        assert!(before.to_string().len() < 4096);
        db.lock()?.execute("DELETE FROM run_previews", [])?;
        assert_eq!(reader.workflow_history("flow", None, 20, "")?, before);
        assert!(db.test_snapshot("tapd", "1")?.task_runs("t")?.is_empty());
        Ok(())
    }

    #[test]
    fn cumulative_waits_keep_single_full_history() {
        let store = Store::memory().unwrap();
        for state in ["pending", "pending_agent", "hit"] {
            store
                .add_run(
                    "flow",
                    &json!({"taskId":"t","state":state,"cumulative":true,
                "steps":[{"nodeId":"1","output":{"text":"x".repeat(10000)}}],
                "data":{"issues":[{"id":"A"}]}}),
                )
                .unwrap();
        }
        let rows = store.task_runs("t").unwrap();
        assert_eq!(rows.len(), 3);
        for row in &rows[..2] {
            assert_eq!(row["checkpoint"], true);
            assert_eq!(row["data"]["issues"][0]["id"], "A");
            assert!(row.to_string().len() < 1000);
        }
        assert_eq!(store.latest_task_run("t").unwrap().unwrap(), rows[2]);
        assert!(rows[2]["steps"][0]["output"]["text"].is_string());
    }

    #[test]
    fn workflow_history_groups_records_and_reports_branch_progress() {
        let store = Store::memory().unwrap();
        store
            .add_run(
                "workflow-1",
                &json!({
                    "workflowUid":"workflow-1",
                    "taskId":"task-a",
                    "at":100,
                    "state":"pending",
                    "kind":"手动事项",
                    "event":"手动运行",
                    "msg":"读取 2 条缺陷",
                    "bug":{"id":"BUG-1","title":"第一条缺陷","status":"new"},
                    "data":{"runtime":{"startedAt":99},"issues":[
                        {"id":"BUG-1","title":"第一条缺陷","status":"new","description":"desc 1"},
                        {"id":"BUG-2","title":"第二条缺陷","status":"open","description":"desc 2"}
                    ]},
                    "steps":[
                        {"nodeId":"issue","kind":"issue","name":"缺陷扫描","status":"success","message":"读取 2 条缺陷"},
                        {"nodeId":"send","kind":"send","name":"发送卡片","status":"pending","message":"等待响应"}
                    ]
                }),
            )
            .unwrap();
        store
            .add_run(
                "workflow-1",
                &json!({
                    "workflowUid":"workflow-1",
                    "taskId":"task-a",
                    "at":120,
                    "state":"hit",
                    "kind":"Agent 完成",
                    "event":"手动运行",
                    "msg":"Agent 修复完成",
                    "bug":{"id":"BUG-1","title":"第一条缺陷","status":"new"},
                    "data":{"runtime":{"startedAt":99},"issues":[
                        {"id":"BUG-1","title":"第一条缺陷","status":"new","description":"desc 1"},
                        {"id":"BUG-2","title":"第二条缺陷","status":"open","description":"desc 2"}
                    ]},
                    "steps":[
                        {"nodeId":"issue","kind":"issue","name":"缺陷扫描","status":"success","message":"读取 2 条缺陷"},
                        {"nodeId":"send","kind":"send","name":"发送卡片","status":"success","branch":"out","message":"已收到卡片响应"},
                        {"nodeId":"repair","kind":"repair","name":"Agent 开发","status":"success","branch":"yes","message":"Agent 修复完成"},
                        {"nodeId":"record","kind":"record","name":"记录结果","status":"success","message":"完成"}
                    ]
                }),
            )
            .unwrap();
        let history = store
            .workflow_history("workflow-1", None, 100, "")
            .unwrap();
        assert_eq!(history["total"], 1);
        assert_eq!(history["hasMore"], false);
        let item = &history["items"][0];
        assert_eq!(item["taskId"], "task-a");
        assert_eq!(item["triggerAt"], 100);
        assert_eq!(item["startedAt"], 99);
        assert_eq!(item["state"], "hit");
        assert_eq!(item["recordCount"], 2);
        assert_eq!(item["issueCount"], 2);
        assert_eq!(item["stepCount"], 4);
        assert_eq!(item["doneSteps"], 4);
        assert_eq!(item["pendingSteps"], 0);
        assert_eq!(item["steps"][1]["branch"], "out");
        assert_eq!(item["issues"][1]["id"], "BUG-2");
    }

    #[test]
    fn workflow_history_pages_newest_first_with_cursor() {
        let store = Store::memory().unwrap();
        for index in 0..5 {
            store
                .add_run(
                    "workflow-1",
                    &json!({
                        "workflowUid":"workflow-1",
                        "taskId":format!("task-{index}"),
                        "at":100 + index,
                        "state":"hit",
                        "kind":"定时",
                        "steps":[]
                    }),
                )
                .unwrap();
        }
        let first = store.workflow_history("workflow-1", None, 2, "").unwrap();
        assert_eq!(first["total"], 5);
        assert_eq!(first["hasMore"], true);
        let first_ids: Vec<_> = first["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["taskId"].as_str().unwrap())
            .collect();
        assert_eq!(first_ids, vec!["task-4", "task-3"]);
        let cursor = first["nextCursor"].as_i64().unwrap();
        let second = store
            .workflow_history("workflow-1", Some(cursor), 2, "")
            .unwrap();
        assert_eq!(second["hasMore"], true);
        let second_ids: Vec<_> = second["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["taskId"].as_str().unwrap())
            .collect();
        assert_eq!(second_ids, vec!["task-2", "task-1"]);
        let last = store
            .workflow_history("workflow-1", second["nextCursor"].as_i64(), 2, "")
            .unwrap();
        assert_eq!(last["hasMore"], false);
        assert_eq!(last["items"].as_array().unwrap().len(), 1);
        assert_eq!(last["items"][0]["taskId"], "task-0");
    }

    #[test]
    fn workflow_history_filters_by_task_id_case_insensitively() {
        let store = Store::memory().unwrap();
        for (index, task_id) in ["Task-Alpha", "task-beta", "other-gamma"].into_iter().enumerate() {
            store
                .add_run(
                    "workflow-1",
                    &json!({
                        "taskId": task_id,
                        "at": 100 + index,
                        "state": "hit",
                        "steps": []
                    }),
                )
                .unwrap();
        }
        let filtered = store
            .workflow_history("workflow-1", None, 20, "alpha")
            .unwrap();
        assert_eq!(filtered["total"], 1);
        assert_eq!(filtered["items"][0]["taskId"], "Task-Alpha");
        let shared = store
            .workflow_history("workflow-1", None, 20, "TASK-")
            .unwrap();
        assert_eq!(shared["total"], 2);
        let none = store
            .workflow_history("workflow-1", None, 20, "missing")
            .unwrap();
        assert_eq!(none["total"], 0);
        assert!(none["items"].as_array().unwrap().is_empty());
    }

    #[test]
    fn schema_version_mismatch_deletes_and_rebuilds_cache() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("boards.db");
        let (store, reset) = Store::open(&path).unwrap();
        assert!(!reset);
        store
            .add_run(
                "workflow-1",
                &json!({"taskId":"task-1","at":1,"state":"hit","steps":[]}),
            )
            .unwrap();
        drop(store);
        let conn = Connection::open(&path).unwrap();
        conn.pragma_update(None, "user_version", 1).unwrap();
        drop(conn);
        let (store, reset) = Store::open(&path).unwrap();
        assert!(reset);
        assert_eq!(store.run_overview("workflow-1").unwrap().run_count, 0);
        assert_eq!(store.list_runs("workflow-1", 1, 20).unwrap()["total"], 0);
    }
}
