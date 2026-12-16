ALTER TABLE agent_runs ADD COLUMN turn_active INTEGER NOT NULL DEFAULT 1;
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
ALTER TABLE approvals ADD COLUMN evidence TEXT;
CREATE TABLE approval_cards (
    approval TEXT PRIMARY KEY REFERENCES approvals(id),
    account TEXT NOT NULL, receipt TEXT, state TEXT NOT NULL
);
PRAGMA user_version=3;
