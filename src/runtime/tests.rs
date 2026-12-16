use super::*;

fn add(
    db: &Runtime,
    project: &str,
    flow: &str,
    subject: &str,
    version: &str,
    scenario: Scenario,
    provider: &str,
) -> String {
    let w = Work {
        uid: flow.into(),
        ..Default::default()
    };
    db.write(|tx| {
        enqueue(
            tx,
            Input {
                work: &w,
                project,
                subject_type: "issue",
                subject,
                version,
                snapshot: json!({"version":version}),
                scenario,
                provider,
            },
            1,
        )
    })
    .unwrap()
    .unwrap()
}

fn scalar(db: &Runtime, sql: &str) -> i64 {
    db.db().unwrap().query_row(sql, [], |r| r.get(0)).unwrap()
}

fn phase(db: &Runtime, id: &str) -> String {
    db.db()
        .unwrap()
        .query_row("SELECT phase FROM agent_runs WHERE id=?", [id], |r| {
            r.get(0)
        })
        .unwrap()
}

fn pending(db: &Runtime) -> Value {
    let data = api::summary(&db.db().unwrap(), 5).unwrap();
    let mut decision = data["approvals"][0].clone();
    decision["action"] = json!("accept");
    decision
}

#[test]
fn projects_rotate_under_load_and_pause_independently() {
    let db = Runtime::memory();
    for n in 0..105 {
        for project in ["a", "b"] {
            add(
                &db,
                project,
                &format!("{project}{}", n % 4),
                &n.to_string(),
                "1",
                Scenario::Success,
                "p",
            );
        }
        db.tick(1, 8).unwrap();
    }
    assert_eq!(
        scalar(&db, "SELECT count(*) FROM agent_runs WHERE phase='running'"),
        4
    );
    db.db()
        .unwrap()
        .execute("UPDATE project_queues SET paused=1 WHERE project='a'", [])
        .unwrap();
    for at in (4..340).step_by(3) {
        db.tick(at, 8).unwrap();
        assert_eq!(
            scalar(
                &db,
                "SELECT count(*) FROM (SELECT project FROM agent_runs WHERE phase='running' GROUP BY project HAVING count(*)>2)"
            ),
            0
        );
        assert_eq!(
            scalar(
                &db,
                "SELECT count(*) FROM (SELECT workflow FROM agent_runs WHERE phase='running' GROUP BY workflow HAVING count(*)>1)"
            ),
            0
        );
        if at == 166 {
            assert_eq!(
                scalar(
                    &db,
                    "SELECT count(*) FROM agent_runs WHERE project='b' AND outcome='succeeded'"
                ),
                105
            );
            assert_eq!(
                scalar(
                    &db,
                    "SELECT count(*) FROM agent_runs WHERE project='a' AND outcome IS NULL"
                ),
                103
            );
            db.db()
                .unwrap()
                .execute("UPDATE project_queues SET paused=0", [])
                .unwrap();
        }
    }
    assert_eq!(
        scalar(
            &db,
            "SELECT count(*) FROM report_deliveries WHERE status='sent'"
        ),
        210
    );
    assert_eq!(scalar(&db, "SELECT count(*) FROM notifications"), 210);
}

#[test]
fn durable_approval_releases_slot_serializes_versions_and_has_one_winner() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("runtime.db");
    let db = Runtime::open(&path).unwrap();
    let first = add(&db, "a", "w", "bug", "1", Scenario::Approval, "p");
    assert_eq!(
        first,
        add(&db, "a", "w", "bug", "1", Scenario::Failure, "p")
    );
    let next = add(&db, "a", "w", "bug", "2", Scenario::Success, "p");
    let other = add(&db, "a", "w", "other", "1", Scenario::Success, "p");
    db.tick(1, 1).unwrap();
    db.tick(4, 1).unwrap();
    assert_eq!(phase(&db, &other), "running");
    assert_eq!(phase(&db, &next), "queued");
    db.tick(7, 1).unwrap();
    let decision = pending(&db);
    let mut wrong = decision.clone();
    wrong["scope"] = json!("changed");
    assert!(
        db.write(|tx| scheduler::decide(tx, &wrong, "web", 8))
            .is_err()
    );
    // Exercise the existing TMM reply parser with a synthetic delivery receipt.
    // Only the server-side receipt maps card ID to the stored nonce and digest.
    let wait:cards::Wait=serde_json::from_value(json!({
        "task_id":decision["id"],"amid":"card1","chat":"group1","allowed":["alice"],
        "expires":now()+60,"actions":[{"id":"yes","label":"同意","style":"primary","behavior":"continue"}]
    })).unwrap();
    let reply = json!({"kind":"workflow-response","json":{"taskId":decision["id"],"cardId":"card1",
        "action":"yes","label":"同意"}});
    assert!(wait.accept("group1", "card1", "mallory", &reply).is_none());
    let action = wait.accept("group1", "card1", "alice", &reply).unwrap();
    assert_eq!(action.behavior, "continue");
    drop(db);
    let winners = std::thread::scope(|scope| {
        let handles = ["web:local", "tmm:alice"].map(|actor| {
            scope.spawn(|| {
                let db = Runtime::open(&path).unwrap();
                db.write(|tx| scheduler::decide(tx, &decision, actor, 8))
                    .is_ok()
            })
        });
        handles
            .into_iter()
            .map(|h| h.join().unwrap())
            .filter(|v| *v)
            .count()
    });
    assert_eq!(winners, 1);
    let db = Runtime::open(&path).unwrap();
    assert_eq!(
        scalar(
            &db,
            "SELECT count(*) FROM outbox WHERE kind='approval.resolved'"
        ),
        1
    );
    db.tick(9, 1).unwrap();
    assert_eq!(phase(&db, &first), "running");
    assert_eq!(phase(&db, &next), "queued");
    db.tick(12, 1).unwrap();
    assert_eq!(phase(&db, &first), "finished");
    assert_eq!(phase(&db, &next), "running");
}

#[test]
fn provider_window_is_scoped_and_never_reports_failure() {
    let db = Runtime::memory();
    let a = add(&db, "a", "a", "a", "1", Scenario::Cooldown, "shared");
    db.tick(1, 2).unwrap();
    db.tick(4, 2).unwrap();
    db.db()
        .unwrap()
        .execute("UPDATE provider_capacity SET retry_at=18004", [])
        .unwrap();
    let b = add(&db, "b", "b", "b", "1", Scenario::Success, "shared");
    let c = add(&db, "c", "c", "c", "1", Scenario::Success, "other");
    db.tick(5, 2).unwrap();
    assert_eq!(phase(&db, &a), "deferred");
    assert_eq!(phase(&db, &b), "deferred");
    assert_eq!(phase(&db, &c), "running");
    db.tick(8, 2).unwrap();
    db.tick(18003, 2).unwrap();
    assert_eq!(scalar(&db, "SELECT count(*) FROM report_deliveries"), 1);
    db.tick(18004, 2).unwrap();
    db.tick(18007, 2).unwrap();
    assert_eq!(
        scalar(
            &db,
            "SELECT count(*) FROM agent_runs WHERE outcome='succeeded'"
        ),
        3
    );
}

#[test]
fn outcomes_are_immutable_across_delivery_retries_expiry_and_lost_lease() {
    let db = Runtime::memory();
    for mode in [
        Scenario::Timeout,
        Scenario::ReportFailure,
        Scenario::Approval,
    ] {
        let name = format!("{mode:?}");
        add(&db, &name, &name, "a", "1", mode, "p");
    }
    db.tick(1, 4).unwrap();
    db.tick(4, 4).unwrap();
    let decision = pending(&db);
    assert!(
        db.write(|tx| scheduler::decide(tx, &decision, "web", 3604))
            .is_err()
    );
    db.tick(6, 4).unwrap();
    db.tick(10, 4).unwrap();
    let id = add(&db, "d", "w", "d", "1", Scenario::Success, "p");
    db.tick(11, 4).unwrap();
    db.tick(3604, 4).unwrap();
    assert!(
        db.write(|tx| scheduler::finish(tx, &id, 2, scheduler::Outcome::Succeeded, 3605))
            .is_err()
    );
    assert_eq!(
        scalar(
            &db,
            "SELECT count(*) FROM agent_runs WHERE code IN ('wall_time_limit','worker_lost')"
        ),
        2
    );
    assert_eq!(
        scalar(
            &db,
            "SELECT count(*) FROM agent_runs WHERE outcome='cancelled'"
        ),
        1
    );
    assert_eq!(
        scalar(&db, "SELECT count(*) FROM outbox WHERE kind='run.outcome'"),
        4
    );
    assert_eq!(scalar(&db, "SELECT count(*) FROM report_deliveries"), 3);
    assert_eq!(
        scalar(
            &db,
            "SELECT count(*) FROM report_deliveries JOIN agent_runs ON id=run WHERE status='failed' AND attempts=3 AND outcome='succeeded'"
        ),
        1
    );
}

#[test]
fn unknown_database_is_never_rebuilt() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("runtime.db");
    Connection::open(&path)
        .unwrap()
        .execute_batch(
            "PRAGMA user_version=90; CREATE TABLE saved(id); INSERT INTO saved VALUES(1)",
        )
        .unwrap();
    assert!(Runtime::open(&path).is_err());
    assert_eq!(
        Connection::open(path)
            .unwrap()
            .query_row("SELECT id FROM saved", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
}

#[test]
fn scan_backpressure_replay_and_cache_rebuild_do_not_lose_events() {
    let mut s = Service {
        data: Data::load(json!({"projects":{"tapd/45336192":"/fixture"}}), None).unwrap(),
        root: ".".into(),
        store: store::Store::memory().unwrap(),
        runtime: Arc::new(Runtime::memory()),
        im: None,
        ticket: None,
        busy: Default::default(),
        tests: vec![],
        cache_reset: false,
    };
    let sync = |store: &store::Store, ids: &[&str]| {
        let rows = ids
            .iter()
            .map(|id| boards::Row {
                id: id.to_string(),
                title: "bug".into(),
                issue_type: "bug".into(),
                status: "new".into(),
                created: 100,
                modified: 120,
            })
            .collect::<Vec<_>>();
        store.sync_project("tapd", "45336192", &rows, 100).unwrap();
    };
    sync(&s.store, &[]);
    sync(&s.store, &["a", "b"]);
    let scan = json!({"op":"runtime_scan","uid":s.data.works[0].uid,"project":"tapd/45336192","revision":0,"scenario":"success"});
    s.runtime
        .db()
        .unwrap()
        .execute(
            "INSERT INTO project_queues(project,max_pending) VALUES('tapd/45336192',1)",
            [],
        )
        .unwrap();
    assert_eq!(api::route(&s, &scan, 1).unwrap()["full"], true);
    assert_eq!(scalar(&s.runtime, "SELECT count(*) FROM agent_runs"), 1);
    s.runtime.tick(1, 2).unwrap();
    s.runtime.tick(4, 2).unwrap();
    assert_eq!(api::route(&s, &scan, 5).unwrap()["count"], 1);
    assert_eq!(s.data.works[0].event_cursor, 0);
    s.runtime
        .db()
        .unwrap()
        .execute_batch(
            "UPDATE project_queues SET max_pending=100; UPDATE scan_cursors SET cursor=0",
        )
        .unwrap();
    api::route(&s, &scan, 6).unwrap();
    assert_eq!(scalar(&s.runtime, "SELECT count(*) FROM agent_runs"), 2);
    s.store = store::Store::memory().unwrap();
    sync(&s.store, &[]);
    sync(&s.store, &["c"]);
    assert_eq!(api::route(&s, &scan, 7).unwrap()["count"], 1);
    assert_eq!(scalar(&s.runtime, "SELECT count(*) FROM agent_runs"), 3);
    let page = api::route(
        &s,
        &json!({"op":"runtime_list","project":"tapd/45336192","filter":"queued"}),
        7,
    )
    .unwrap();
    assert_eq!(page["total"], 2);
    assert_eq!(page["items"][0]["subject"], "b");
}

#[test]
fn rejection_and_cancellation_cannot_resume_or_be_replayed() {
    for action in ["decline", "cancel"] {
        let db = Runtime::memory();
        let id = add(&db, "a", "w", "bug", "1", Scenario::Approval, "p");
        db.tick(1, 1).unwrap();
        db.tick(4, 1).unwrap();
        let mut v = pending(&db);
        v["action"] = json!(action);
        db.write(|tx| scheduler::decide(tx, &v, "web", 5)).unwrap();
        db.tick(6, 1).unwrap();
        assert_eq!(phase(&db, &id), "finished");
        assert_eq!(
            scalar(
                &db,
                "SELECT count(*) FROM agent_runs WHERE code='approval_rejected'"
            ),
            i64::from(action == "decline")
        );
        assert_eq!(
            scalar(&db, "SELECT count(*) FROM report_deliveries"),
            i64::from(action == "decline")
        );
        assert!(db.write(|tx| scheduler::decide(tx, &v, "card", 7)).is_err());
    }
}

#[test]
fn v1_upgrade_preserves_queued_work_and_invalidates_only_the_cache_cursor() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("runtime.db");
    let mut conn = Connection::open(&path).unwrap();
    conn.execute_batch(include_str!("schema.sql")).unwrap();
    conn.execute("INSERT INTO scan_cursors VALUES('flow',0,123)", [])
        .unwrap();
    let tx = conn.transaction().unwrap();
    let w = Work {
        uid: "flow".into(),
        ..Default::default()
    };
    let id = enqueue(
        &tx,
        Input {
            work: &w,
            project: "a",
            subject_type: "issue",
            subject: "bug",
            version: "v1",
            scenario: Scenario::Approval,
            snapshot: Value::Null,
            provider: "p",
        },
        1,
    )
    .unwrap()
    .unwrap();
    tx.commit().unwrap();
    drop(conn);
    let db = Runtime::open(&path).unwrap();
    assert_eq!(scalar(&db, "PRAGMA user_version"), 2);
    assert_eq!(
        scalar(&db, "SELECT count(*) FROM scan_cursors WHERE epoch=''"),
        1
    );
    assert_eq!(
        add(&db, "a", "flow", "bug", "v1", Scenario::Approval, "p"),
        id
    );
    assert_eq!(phase(&db, &id), "queued");
}
