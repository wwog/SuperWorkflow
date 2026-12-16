CREATE TABLE project_queues (
    project TEXT PRIMARY KEY,
    paused INTEGER NOT NULL DEFAULT 0,
    max_active INTEGER NOT NULL DEFAULT 2 CHECK(max_active > 0),
    max_pending INTEGER NOT NULL DEFAULT 500,
    revision INTEGER NOT NULL DEFAULT 1,
    last_claim INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE agent_runs (
    seq INTEGER PRIMARY KEY,
    id TEXT NOT NULL UNIQUE,
    project TEXT NOT NULL REFERENCES project_queues,
    workflow TEXT NOT NULL,
    subject TEXT NOT NULL,
    plan TEXT NOT NULL,
    provider TEXT NOT NULL,
    phase TEXT NOT NULL CHECK(phase IN ('queued','running','waiting_approval','queued_resume','deferred','finished')),
    revision INTEGER NOT NULL DEFAULT 1,
    created INTEGER NOT NULL,
    started INTEGER,
    ended INTEGER,
    attempt INTEGER NOT NULL DEFAULT 0,
    heartbeat INTEGER,
    lease_owner TEXT,
    lease_until INTEGER,
    resume_at INTEGER,
    response TEXT,
    outcome TEXT CHECK(outcome IN ('succeeded','failed','cancelled')),
    code TEXT,
    CHECK((phase='finished') = (outcome IS NOT NULL)),
    CHECK((phase='running') = (lease_owner IS NOT NULL))
);
CREATE INDEX active_project ON agent_runs(project,phase,seq) WHERE outcome IS NULL;
CREATE INDEX subject_order ON agent_runs(workflow,subject,seq) WHERE outcome IS NULL;
CREATE INDEX latest_result ON agent_runs(workflow,ended DESC) WHERE outcome IS NOT NULL;
CREATE TABLE dispatch_ledger (
    workflow TEXT NOT NULL, flow_revision INTEGER NOT NULL,
    subject_type TEXT NOT NULL, subject TEXT NOT NULL, version TEXT NOT NULL,
    run TEXT NOT NULL UNIQUE REFERENCES agent_runs(id),
    PRIMARY KEY(workflow,flow_revision,subject_type,subject,version)
);
CREATE TABLE scan_cursors (
    workflow TEXT NOT NULL, flow_revision INTEGER NOT NULL, cursor INTEGER NOT NULL,
    PRIMARY KEY(workflow,flow_revision)
);
CREATE TABLE run_attempts (
    seq INTEGER PRIMARY KEY, run TEXT NOT NULL REFERENCES agent_runs(id),
    workflow TEXT NOT NULL, owner TEXT NOT NULL, started INTEGER NOT NULL,
    ended INTEGER, reason TEXT
);
CREATE INDEX rotation ON run_attempts(workflow,seq);
CREATE TABLE provider_capacity (provider TEXT PRIMARY KEY, retry_at INTEGER NOT NULL);
CREATE TABLE approvals (
    id TEXT PRIMARY KEY, run TEXT NOT NULL UNIQUE REFERENCES agent_runs(id),
    nonce TEXT NOT NULL, scope TEXT NOT NULL, revision INTEGER NOT NULL DEFAULT 1,
    expires INTEGER NOT NULL, action TEXT, actor TEXT, decided INTEGER
);
CREATE TABLE outbox (
    seq INTEGER PRIMARY KEY AUTOINCREMENT, run TEXT REFERENCES agent_runs(id),
    kind TEXT NOT NULL, at INTEGER NOT NULL, detail TEXT NOT NULL
);
CREATE INDEX timeline ON outbox(run,seq);
CREATE UNIQUE INDEX one_result ON outbox(run) WHERE kind='run.outcome';
CREATE TABLE report_deliveries (
    run TEXT PRIMARY KEY REFERENCES agent_runs(id),
    event INTEGER NOT NULL UNIQUE REFERENCES outbox(seq),
    status TEXT NOT NULL DEFAULT 'pending', attempts INTEGER NOT NULL DEFAULT 0,
    next_at INTEGER NOT NULL
);
CREATE TABLE notifications (
    event INTEGER PRIMARY KEY REFERENCES outbox(seq), message TEXT NOT NULL
);
CREATE TABLE read_cursors (recipient TEXT PRIMARY KEY, event INTEGER NOT NULL);
PRAGMA user_version=1;
