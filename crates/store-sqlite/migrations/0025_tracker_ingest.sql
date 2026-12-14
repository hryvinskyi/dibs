-- What the reading of the tracker keeps between its passes.
--
-- A pass that stopped before its end says why in `stopped` (`no_reader_token` or
-- `reader_allowance`), when in `stopped_at`, and in `resume_at` the step the next pass starts
-- from; all three are NULL once a pass ran to its end.
ALTER TABLE tracker_passes ADD COLUMN stopped TEXT
    CHECK (stopped IS NULL OR stopped IN ('no_reader_token', 'reader_allowance'));
ALTER TABLE tracker_passes ADD COLUMN stopped_at INTEGER;
ALTER TABLE tracker_passes ADD COLUMN resume_at TEXT;

-- The login a note was written under on the tracker, when its writer is no member: the note is
-- then the tracker's reader's.
ALTER TABLE item_notes ADD COLUMN tracker_author TEXT;

-- The login an item's issue was opened under on the tracker, when the item was made from an issue
-- someone who is no member opened: the item is then created by the tracker's reader.
ALTER TABLE items ADD COLUMN tracker_author TEXT;

-- Each deployment of a tracked repository seen, by the tracker's id of it: the environment, the
-- commit deployed, when it was made, and `progress`: `pending` while no status said it ended,
-- `succeeded` once one said it succeeded, `ended` once one said it failed or was replaced.
CREATE TABLE tracker_deployments (
    project_id INTEGER NOT NULL REFERENCES projects (id) DEFERRABLE INITIALLY DEFERRED,
    repo TEXT NOT NULL,
    deployment_id INTEGER NOT NULL,
    environment TEXT NOT NULL,
    commit_sha TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    progress TEXT NOT NULL CHECK (progress IN ('pending', 'succeeded', 'ended')),
    statuses_etag TEXT,
    PRIMARY KEY (project_id, repo, deployment_id)
) STRICT;

CREATE INDEX tracker_deployments_by_progress
    ON tracker_deployments (project_id, progress, created_at);

-- Whether `within_sha` contains `commit_sha` in a repository, as the tracker answered it once:
-- a commit never stops being contained, so the answer is asked once per pair.
CREATE TABLE tracker_commit_checks (
    project_id INTEGER NOT NULL REFERENCES projects (id) DEFERRABLE INITIALLY DEFERRED,
    repo TEXT NOT NULL,
    commit_sha TEXT NOT NULL,
    within_sha TEXT NOT NULL,
    contained INTEGER NOT NULL CHECK (contained IN (0, 1)),
    PRIMARY KEY (project_id, repo, commit_sha, within_sha)
) STRICT;

-- Each merged pull request of an item, of a tracked repository, with the commit it was merged
-- as (NULL while it is unread, and for good once the tracker says the pull was not merged), the
-- version tag of the answer that said so, and `unread_at`: when the tracker last refused to show
-- the pull, while its merge commit is still to be read (NULL once the tracker answered).
CREATE TABLE tracker_pulls (
    project_id INTEGER NOT NULL,
    repo TEXT NOT NULL,
    number INTEGER NOT NULL CHECK (number >= 1),
    item_id INTEGER NOT NULL,
    merge_commit TEXT,
    etag TEXT,
    unread_at INTEGER CHECK (unread_at IS NULL OR merge_commit IS NULL),
    PRIMARY KEY (project_id, repo, number),
    FOREIGN KEY (project_id, item_id) REFERENCES items (project_id, id)
        DEFERRABLE INITIALLY DEFERRED
) STRICT;

CREATE INDEX tracker_pulls_by_item ON tracker_pulls (project_id, item_id);

CREATE INDEX tracker_pulls_unread ON tracker_pulls (project_id, unread_at)
    WHERE unread_at IS NOT NULL;

-- Each environment a commit of a tracked repository reached, and when yw first saw it there.
CREATE TABLE tracker_reached (
    project_id INTEGER NOT NULL REFERENCES projects (id) DEFERRABLE INITIALLY DEFERRED,
    repo TEXT NOT NULL,
    commit_sha TEXT NOT NULL,
    environment TEXT NOT NULL,
    at INTEGER NOT NULL,
    PRIMARY KEY (project_id, repo, commit_sha, environment)
) STRICT;
