-- What yw keeps of its writes to the outside tracker.
--
-- `tracker_actions` holds each write waiting to be made, or made, for one item: filed in the
-- transaction of the change that asked for it, numbered in the order filed. `kind` is
-- `create_issue`, `set_fields`, `comment` or `close`, and `payload` the JSON of what it writes.
-- `author_id` is the member whose change asked for it and whose token writes it, NULL when nobody's
-- change did; `login` the tracker login a member's own request filed it under. `version` counts
-- every time the row was stored, so a write of a row read at an older version is refused.
CREATE TABLE tracker_actions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id INTEGER NOT NULL,
    item_id INTEGER NOT NULL,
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
    FOREIGN KEY (project_id, item_id) REFERENCES items (project_id, id)
        DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (project_id, author_id) REFERENCES members (project_id, id)
        DEFERRABLE INITIALLY DEFERRED
) STRICT;

CREATE INDEX tracker_actions_by_state ON tracker_actions (project_id, state, not_before);
CREATE INDEX tracker_actions_by_item ON tracker_actions (project_id, item_id, id);
CREATE INDEX tracker_actions_by_author ON tracker_actions (project_id, author_id, id);

-- The row yw last wrote on the board for each item, or found there and took as written: its
-- column (NULL for none) and the JSON list of its fields, each `[name, value or null]`.
CREATE TABLE tracker_rows (
    project_id INTEGER NOT NULL,
    item_id INTEGER NOT NULL,
    board_column TEXT,
    fields TEXT NOT NULL,
    written_at INTEGER NOT NULL,
    adopted INTEGER NOT NULL CHECK (adopted IN (0, 1)),
    PRIMARY KEY (project_id, item_id),
    FOREIGN KEY (project_id, item_id) REFERENCES items (project_id, id)
        DEFERRABLE INITIALLY DEFERRED
) STRICT;

-- Where each reading of the tracker left off, by the source it reads.
CREATE TABLE tracker_cursors (
    project_id INTEGER NOT NULL REFERENCES projects (id) DEFERRABLE INITIALLY DEFERRED,
    source TEXT NOT NULL,
    cursor TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (project_id, source)
) STRICT;

-- What the tracker last said of each member's token: the pause yw keeps before calling under it
-- again, how many pauses came in a row, and what each interface said was left of its allowance
-- and when that allowance starts again.
CREATE TABLE tracker_token_state (
    project_id INTEGER NOT NULL,
    member_id INTEGER NOT NULL,
    paused_until INTEGER,
    pause_repeats INTEGER NOT NULL CHECK (pause_repeats >= 0),
    rest_remaining INTEGER,
    rest_reset_at INTEGER,
    graphql_remaining INTEGER,
    graphql_reset_at INTEGER,
    PRIMARY KEY (project_id, member_id),
    FOREIGN KEY (project_id, member_id) REFERENCES members (project_id, id)
        DEFERRABLE INITIALLY DEFERRED
) STRICT;

-- Each write made under a member's token, kept long enough to count the writes of the last hour.
CREATE TABLE tracker_writes (
    id INTEGER PRIMARY KEY,
    project_id INTEGER NOT NULL,
    member_id INTEGER NOT NULL,
    written_at INTEGER NOT NULL,
    FOREIGN KEY (project_id, member_id) REFERENCES members (project_id, id)
        DEFERRABLE INITIALLY DEFERRED
) STRICT;

CREATE INDEX tracker_writes_by_member ON tracker_writes (project_id, member_id, written_at);
CREATE INDEX tracker_writes_by_time ON tracker_writes (written_at);
