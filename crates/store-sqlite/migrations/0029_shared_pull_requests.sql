-- Merged pull requests kept once for each item they are the work of.
--
-- Each row is a merged pull request of a tracked repository and one item it is the work of, with
-- the commit it was merged as (NULL while it is unread, and for good once the tracker says the
-- pull was not merged), the version tag of the answer that said so, and `unread_at`: when the
-- tracker last refused to show the pull, while its merge commit is still to be read (NULL once the
-- tracker answered). The table is rebuilt so that a pull request that is the work of several items
-- has a row for each of them; every row is kept as it is.
CREATE TABLE tracker_pulls_0029 (
    project_id INTEGER NOT NULL,
    repo TEXT NOT NULL,
    number INTEGER NOT NULL CHECK (number >= 1),
    item_id INTEGER NOT NULL,
    merge_commit TEXT,
    etag TEXT,
    unread_at INTEGER CHECK (unread_at IS NULL OR merge_commit IS NULL),
    PRIMARY KEY (project_id, repo, number, item_id),
    FOREIGN KEY (project_id, item_id) REFERENCES items (project_id, id)
        DEFERRABLE INITIALLY DEFERRED
) STRICT;

INSERT INTO tracker_pulls_0029 (project_id, repo, number, item_id, merge_commit, etag, unread_at)
SELECT project_id, repo, number, item_id, merge_commit, etag, unread_at
FROM tracker_pulls;

DROP TABLE tracker_pulls;
ALTER TABLE tracker_pulls_0029 RENAME TO tracker_pulls;

CREATE INDEX tracker_pulls_by_item ON tracker_pulls (project_id, item_id);

CREATE INDEX tracker_pulls_unread ON tracker_pulls (project_id, unread_at)
    WHERE unread_at IS NOT NULL;
