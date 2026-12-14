-- The forge: the pass that reads the tracker's pull requests, the comments a member files on an
-- issue or pull request no item stands for, and the pull requests the forge read.
--
-- `tracker_actions` is rebuilt so that an action writes either on an item's issue (`item_id`)
-- or on an issue or pull request it names outright (`target_repo`, `target_number`), never both
-- and never neither. `comment_key` is the key a member filed a comment under, unique in its
-- project. Every row and every id is kept, and the next action is numbered after all of them.
CREATE TABLE tracker_actions_0026 (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id INTEGER NOT NULL,
    item_id INTEGER,
    target_repo TEXT,
    target_number INTEGER CHECK (target_number IS NULL OR target_number >= 1),
    comment_key TEXT,
    author_id INTEGER,
    kind TEXT NOT NULL CHECK (kind IN ('create_issue', 'set_fields', 'comment', 'close')),
    payload TEXT NOT NULL,
    login TEXT,
    state TEXT NOT NULL CHECK (state IN ('queued', 'held', 'running', 'done', 'failed', 'blocked',
                                         'cancelled', 'waiting_for_token', 'unknown')),
    attempts INTEGER NOT NULL CHECK (attempts >= 0),
    not_before INTEGER,
    last_error TEXT,
    result TEXT,
    version INTEGER NOT NULL CHECK (version >= 1),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    CHECK ((item_id IS NOT NULL AND target_repo IS NULL AND target_number IS NULL)
        OR (item_id IS NULL AND target_repo IS NOT NULL AND target_number IS NOT NULL)),
    FOREIGN KEY (project_id, item_id) REFERENCES items (project_id, id)
        DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (project_id, author_id) REFERENCES members (project_id, id)
        DEFERRABLE INITIALLY DEFERRED
) STRICT;

INSERT INTO tracker_actions_0026 (id, project_id, item_id, target_repo, target_number,
    comment_key, author_id, kind, payload, login, state, attempts, not_before, last_error, result,
    version, created_at, updated_at)
SELECT id, project_id, item_id, NULL, NULL, NULL, author_id, kind, payload, login, state,
    attempts, not_before, last_error, result, version, created_at, updated_at
FROM tracker_actions;

-- The numbering goes on from the highest id ever handed out, even one whose row is gone.
UPDATE sqlite_sequence
SET seq = max(seq, (SELECT seq FROM sqlite_sequence WHERE name = 'tracker_actions'))
WHERE name = 'tracker_actions_0026'
  AND EXISTS (SELECT 1 FROM sqlite_sequence WHERE name = 'tracker_actions');
INSERT INTO sqlite_sequence (name, seq)
SELECT 'tracker_actions_0026', seq FROM sqlite_sequence
WHERE name = 'tracker_actions'
  AND NOT EXISTS (SELECT 1 FROM sqlite_sequence WHERE name = 'tracker_actions_0026');

DROP TABLE tracker_actions;
ALTER TABLE tracker_actions_0026 RENAME TO tracker_actions;

CREATE INDEX tracker_actions_by_state ON tracker_actions (project_id, state, not_before);
CREATE INDEX tracker_actions_by_item ON tracker_actions (project_id, item_id, id);
CREATE INDEX tracker_actions_by_author ON tracker_actions (project_id, author_id, id);
CREATE INDEX tracker_actions_by_target
    ON tracker_actions (project_id, target_repo, target_number, id);
CREATE UNIQUE INDEX tracker_actions_by_key ON tracker_actions (project_id, comment_key)
    WHERE comment_key IS NOT NULL;

-- `tracker_passes` is rebuilt to take the forge as a pass, and to keep what a pass's last run
-- could not read: `unread` is the JSON list of the names of those reads, `[]` for none.
CREATE TABLE tracker_passes_0026 (
    project_id INTEGER NOT NULL REFERENCES projects (id) DEFERRABLE INITIALLY DEFERRED,
    pass TEXT NOT NULL CHECK (pass IN ('worker', 'ingest', 'forge')),
    leased_until INTEGER,
    last_ended_at INTEGER,
    stopped TEXT CHECK (stopped IS NULL OR stopped IN ('no_reader_token', 'reader_allowance')),
    stopped_at INTEGER,
    resume_at TEXT,
    unread TEXT NOT NULL DEFAULT '[]',
    PRIMARY KEY (project_id, pass)
) STRICT;

INSERT INTO tracker_passes_0026 (project_id, pass, leased_until, last_ended_at, stopped,
    stopped_at, resume_at)
SELECT project_id, pass, leased_until, last_ended_at, stopped, stopped_at, resume_at
FROM tracker_passes;

DROP TABLE tracker_passes;
ALTER TABLE tracker_passes_0026 RENAME TO tracker_passes;

-- Each pull request of a tracked repository the forge read, as last read: `end_state` is NULL
-- while it is open, else `merged` or `closed`; `etag` the version tag of the answer it was last
-- read alone from; `reported` the end yw recorded of it, NULL while none is; `mergeable_told`
-- whether it merges cleanly, as yw was last told (1 or 0), NULL before yw was.
CREATE TABLE tracker_forge_pulls (
    project_id INTEGER NOT NULL REFERENCES projects (id) DEFERRABLE INITIALLY DEFERRED,
    repo TEXT NOT NULL,
    number INTEGER NOT NULL CHECK (number >= 1),
    end_state TEXT CHECK (end_state IS NULL OR end_state IN ('merged', 'closed')),
    merged_at INTEGER,
    updated_at INTEGER NOT NULL,
    author TEXT,
    head_ref TEXT NOT NULL,
    head_repo TEXT,
    base_ref TEXT NOT NULL,
    etag TEXT,
    reported TEXT CHECK (reported IS NULL OR reported IN ('merged', 'closed')),
    mergeable_told INTEGER CHECK (mergeable_told IS NULL OR mergeable_told IN (0, 1)),
    PRIMARY KEY (project_id, repo, number)
) STRICT;
