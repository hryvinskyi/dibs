-- The token each member stores for the outside tracker, sealed: the cipher's nonce and ciphertext,
-- with the id of the key it was sealed under, so a row of another key is told apart without
-- trying it. The token itself is never kept in the clear.
--
-- `login` is the tracker's login the token signs in as; one member of a project stores a login at
-- most, its case aside. `scopes` is the JSON list of scopes the tracker reported when the token
-- was set, NULL for a token that reports none. `last_used_at` is written at most once a minute.
-- `refused_at` and `refused_reason` say when and why the token was found not usable, until a new
-- one is stored: `refused` (the tracker refused it), `missing_permission` (it may not do what was
-- asked) or `unreadable` (it does not open under the server's key).
CREATE TABLE tracker_tokens (
    project_id INTEGER NOT NULL,
    member_id INTEGER NOT NULL,
    key_id BLOB NOT NULL CHECK (length(key_id) = 8),
    nonce BLOB NOT NULL,
    ciphertext BLOB NOT NULL,
    login TEXT NOT NULL COLLATE NOCASE,
    scopes TEXT,
    set_at INTEGER NOT NULL,
    last_used_at INTEGER,
    refused_at INTEGER,
    refused_reason TEXT CHECK (refused_reason IN ('refused', 'missing_permission', 'unreadable')),
    PRIMARY KEY (project_id, member_id),
    UNIQUE (project_id, login),
    FOREIGN KEY (project_id, member_id) REFERENCES members (project_id, id)
        DEFERRABLE INITIALLY DEFERRED,
    CHECK ((refused_at IS NULL) = (refused_reason IS NULL))
) STRICT;
