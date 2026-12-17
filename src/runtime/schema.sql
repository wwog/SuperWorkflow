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
    turn_active INTEGER NOT NULL DEFAULT 1,
    CHECK((phase='finished') = (outcome IS NOT NULL)),
    CHECK((phase='running') = (lease_owner IS NOT NULL))
);
CREATE INDEX active_project ON agent_runs(project,phase,seq) WHERE outcome IS NULL;
CREATE INDEX subject_order ON agent_runs(workflow,subject,seq) WHERE outcome IS NULL;
CREATE INDEX latest_result ON agent_runs(workflow,ended DESC) WHERE outcome IS NOT NULL;
CREATE INDEX rollback_original ON agent_runs(
    json_extract(plan,'$.input.rollback.originalRunId'),seq DESC
);
CREATE INDEX rollback_issue ON agent_runs(
    json_extract(plan,'$.input.rollback.source'),
    json_extract(plan,'$.input.rollback.project'),
    json_extract(plan,'$.input.rollback.issueId'),
    seq DESC
);
CREATE TABLE dispatch_ledger (
    workflow TEXT NOT NULL, flow_revision INTEGER NOT NULL,
    subject_type TEXT NOT NULL, subject TEXT NOT NULL, version TEXT NOT NULL,
    run TEXT NOT NULL UNIQUE REFERENCES agent_runs(id),
    PRIMARY KEY(workflow,flow_revision,subject_type,subject,version)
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
    expires INTEGER NOT NULL, action TEXT, actor TEXT, decided INTEGER,
    evidence TEXT
);
CREATE TABLE approval_cards (
    approval TEXT PRIMARY KEY REFERENCES approvals(id),
    account TEXT NOT NULL,
    receipt TEXT,
    state TEXT NOT NULL DEFAULT 'pending',
    sync_state TEXT NOT NULL DEFAULT 'none',
    sync_receipt TEXT,
    updated INTEGER NOT NULL DEFAULT 0,
    chat TEXT,
    allowed TEXT
);
CREATE TABLE agent_jobs (
    run TEXT PRIMARY KEY REFERENCES agent_runs(id),
    stage TEXT NOT NULL DEFAULT 'queued',
    dispatch_rev INTEGER,
    workspace TEXT, candidate TEXT, integration TEXT,
    intent INTEGER NOT NULL DEFAULT 0,
    merged INTEGER NOT NULL DEFAULT 0,
    cleaned INTEGER NOT NULL DEFAULT 0,
    error TEXT,
    resume_after INTEGER
);
CREATE TABLE agent_approvals (
    id TEXT PRIMARY KEY,
    run TEXT NOT NULL REFERENCES agent_runs(id),
    kind TEXT NOT NULL,
    request TEXT NOT NULL,
    command TEXT,
    reason TEXT,
    matched TEXT,
    tmm_enabled INTEGER NOT NULL DEFAULT 0,
    tmm_chat TEXT,
    tmm_allowed TEXT,
    tmm_account TEXT,
    decision TEXT CHECK(decision IN ('accept','decline','cancel')),
    actor TEXT,
    created INTEGER NOT NULL,
    decided INTEGER,
    expires INTEGER NOT NULL
);
CREATE INDEX agent_approvals_pending ON agent_approvals(run, created);
CREATE TABLE agent_approval_cards (
    approval TEXT PRIMARY KEY REFERENCES agent_approvals(id),
    account TEXT NOT NULL,
    chat TEXT NOT NULL,
    allowed TEXT NOT NULL,
    receipt TEXT,
    state TEXT NOT NULL DEFAULT 'pending',
    sync_state TEXT NOT NULL DEFAULT 'none',
    sync_receipt TEXT,
    updated INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE workflow_waits (
    run TEXT PRIMARY KEY REFERENCES agent_runs(id),
    workflow TEXT NOT NULL,
    created INTEGER NOT NULL,
    acked INTEGER
);
CREATE INDEX workflow_waits_pending ON workflow_waits(acked, created);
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
