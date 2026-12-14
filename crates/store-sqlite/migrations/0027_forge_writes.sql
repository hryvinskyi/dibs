-- What the forge writes and measures: the commit statuses it wrote, the tag of each claimed
-- branch's last comparison with its base, each repository's default branch, and the commits slot
-- holds name, resolved.
--
-- `tracker_forge_pulls` is rebuilt to keep the commit each pull request's head stands at, which a
-- row kept before had not read. Its rows are not kept, and the place of each listing of pull
-- requests is forgotten with them, so the next pass reads them again from a first listing; every
-- other listing keeps its place.
DROP TABLE tracker_forge_pulls;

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
    head_sha TEXT NOT NULL,
    base_ref TEXT NOT NULL,
    etag TEXT,
    reported TEXT CHECK (reported IS NULL OR reported IN ('merged', 'closed')),
    mergeable_told INTEGER CHECK (mergeable_told IS NULL OR mergeable_told IN (0, 1)),
    PRIMARY KEY (project_id, repo, number)
) STRICT;

DELETE FROM tracker_cursors WHERE source LIKE 'pulls %';

-- The last commit status the forge wrote on each commit under each context, and when.
CREATE TABLE tracker_forge_statuses (
    project_id INTEGER NOT NULL REFERENCES projects (id) DEFERRABLE INITIALLY DEFERRED,
    repo TEXT NOT NULL,
    sha TEXT NOT NULL,
    context TEXT NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('success', 'failure')),
    description TEXT NOT NULL,
    written_at INTEGER NOT NULL,
    PRIMARY KEY (project_id, repo, sha, context)
) STRICT;

CREATE INDEX tracker_forge_statuses_by_time ON tracker_forge_statuses (project_id, written_at);

-- The version tag of the last comparison of each claimed branch with its base.
CREATE TABLE tracker_forge_comparisons (
    project_id INTEGER NOT NULL REFERENCES projects (id) DEFERRABLE INITIALLY DEFERRED,
    repo TEXT NOT NULL,
    base TEXT NOT NULL,
    branch TEXT NOT NULL,
    etag TEXT NOT NULL,
    PRIMARY KEY (project_id, repo, base, branch)
) STRICT;

-- Each tracked repository's default branch, with the tag of the answer that named it.
CREATE TABLE tracker_forge_repos (
    project_id INTEGER NOT NULL REFERENCES projects (id) DEFERRABLE INITIALLY DEFERRED,
    repo TEXT NOT NULL,
    default_branch TEXT NOT NULL,
    etag TEXT,
    PRIMARY KEY (project_id, repo)
) STRICT;

-- Each commit a slot hold names (`named_sha`, as the hold names it), with the first repository
-- that holds it and its full name there.
CREATE TABLE tracker_forge_commits (
    project_id INTEGER NOT NULL REFERENCES projects (id) DEFERRABLE INITIALLY DEFERRED,
    named_sha TEXT NOT NULL,
    repo TEXT NOT NULL,
    full_sha TEXT NOT NULL,
    PRIMARY KEY (project_id, named_sha)
) STRICT;
