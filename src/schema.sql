PRAGMA foreign_keys = ON;
CREATE TABLE IF NOT EXISTS job_revisions (
    job_id TEXT NOT NULL, revision INTEGER NOT NULL, name TEXT NOT NULL,
    schedule TEXT NOT NULL, script INTEGER NOT NULL, command TEXT NOT NULL,
    created INTEGER NOT NULL, PRIMARY KEY(job_id, revision)
);
CREATE TABLE IF NOT EXISTS jobs (
    id TEXT PRIMARY KEY, revision INTEGER NOT NULL, enabled INTEGER NOT NULL,
    FOREIGN KEY(id,revision) REFERENCES job_revisions(job_id,revision)
);
CREATE TABLE IF NOT EXISTS schedule_changes (
    id INTEGER PRIMARY KEY, previous TEXT NOT NULL, proposed TEXT NOT NULL,
    state TEXT NOT NULL, created INTEGER NOT NULL
);
CREATE UNIQUE INDEX IF NOT EXISTS one_pending ON schedule_changes(state) WHERE state='pending';
-- These pointers are made current only after read-back.
CREATE TABLE IF NOT EXISTS staged_jobs (
    id TEXT PRIMARY KEY, revision INTEGER NOT NULL, enabled INTEGER NOT NULL,
    FOREIGN KEY(id,revision) REFERENCES job_revisions(job_id,revision)
);
CREATE TABLE IF NOT EXISTS runs (
    id INTEGER PRIMARY KEY, job_id TEXT NOT NULL, revision INTEGER NOT NULL,
    trigger TEXT NOT NULL, started INTEGER NOT NULL, finished INTEGER, duration INTEGER,
    result TEXT NOT NULL, code INTEGER, signal INTEGER, reason TEXT
);
CREATE INDEX IF NOT EXISTS runs_by_job ON runs(job_id,started DESC,id DESC);
CREATE INDEX IF NOT EXISTS unfinished ON runs(job_id) WHERE finished IS NULL;
CREATE TABLE IF NOT EXISTS preferences (
    key TEXT PRIMARY KEY, value INTEGER NOT NULL
);
