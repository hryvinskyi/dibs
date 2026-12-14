-- The passes that talk to the tracker on a schedule, one row per project and pass: `pass` is
-- `worker` or `ingest`. `leased_until` is the end of the hold of the run under way, NULL while
-- none runs; a hold that ran out was left by a run that stopped, and the next run takes it.
-- `last_ended_at` is when a run last ended.
CREATE TABLE tracker_passes (
    project_id INTEGER NOT NULL REFERENCES projects (id) DEFERRABLE INITIALLY DEFERRED,
    pass TEXT NOT NULL CHECK (pass IN ('worker', 'ingest')),
    leased_until INTEGER,
    last_ended_at INTEGER,
    PRIMARY KEY (project_id, pass)
) STRICT;
