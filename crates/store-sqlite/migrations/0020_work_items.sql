-- Work items as members shape them: the fields they set, the place of each item in its project's
-- queue, the stage its work is at, the holds that keep it waiting, the notes, evidence and links
-- written on it; and, on the event log, which events the retention keeps and which items each
-- event names. Times are nanoseconds since the Unix epoch.

-- `severity` is `S1` to `S4`; `module`, `environment` and `work_type` are names the project's
-- settings list; `summary` is empty when the item has none. `rank` places the item in the queue:
-- items are read by rank, compared byte by byte, then by id. `stage` goes with `status`: `open`
-- with an open item, `claimed`, `in_review` and `ready_for_qa` with a claimed one, `closed` with a
-- done or dropped one. `import_key` is the key an importer gave the item, unique in its project.
ALTER TABLE items ADD COLUMN severity TEXT;
ALTER TABLE items ADD COLUMN module TEXT;
ALTER TABLE items ADD COLUMN environment TEXT;
ALTER TABLE items ADD COLUMN work_type TEXT;
ALTER TABLE items ADD COLUMN summary TEXT NOT NULL DEFAULT '';
ALTER TABLE items ADD COLUMN rank TEXT NOT NULL DEFAULT '' COLLATE BINARY;
ALTER TABLE items ADD COLUMN stage TEXT NOT NULL DEFAULT 'open'
    CHECK (stage IN ('open', 'claimed', 'in_review', 'ready_for_qa', 'closed'));
ALTER TABLE items ADD COLUMN import_key TEXT;

UPDATE items SET stage = CASE
    WHEN status IN ('done', 'dropped') THEN 'closed'
    WHEN status = 'claimed' AND EXISTS (
        SELECT 1 FROM claims c
        WHERE c.project_id = items.project_id AND c.item_id = items.id
          AND c.review_prs IS NOT NULL
    ) THEN 'in_review'
    WHEN status = 'claimed' THEN 'claimed'
    ELSE 'open'
END;

CREATE INDEX items_by_rank ON items (project_id, rank, id);
CREATE UNIQUE INDEX items_by_import_key ON items (project_id, import_key);

-- A hold keeps an item waiting. `kind` is what it waits for, as JSON (`{"kind": "until_item", …}`,
-- `{"kind": "until_commit", …}` or `{"kind": "needs_person"}`); `waits_for` is the item an
-- `until_item` hold waits for, so the holds a change of that item may lift are found by index.
-- `source_key` is the key of the scripted write that set it, unique in the project.
CREATE TABLE item_holds (
    project_id INTEGER NOT NULL,
    id INTEGER NOT NULL,
    item_id INTEGER NOT NULL,
    kind TEXT NOT NULL CHECK (json_valid(kind) AND json_type(kind, '$.kind') = 'text'),
    waits_for INTEGER GENERATED ALWAYS AS (
        CASE WHEN json_extract(kind, '$.kind') = 'until_item'
            THEN json_extract(kind, '$.item') END
    ) VIRTUAL,
    text TEXT NOT NULL,
    set_by INTEGER NOT NULL,
    set_at INTEGER NOT NULL,
    source_key TEXT,
    PRIMARY KEY (project_id, id),
    UNIQUE (project_id, source_key),
    FOREIGN KEY (project_id, item_id) REFERENCES items (project_id, id)
        DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (project_id, set_by) REFERENCES members (project_id, id)
        DEFERRABLE INITIALLY DEFERRED
) STRICT;

CREATE INDEX item_holds_by_item ON item_holds (project_id, item_id);
CREATE INDEX item_holds_by_awaited ON item_holds (project_id, waits_for)
    WHERE waits_for IS NOT NULL;

-- A note on an item. `published` says it is also posted on the item's issue in the tracker.
-- `source_key` is the key of the scripted write that made it, unique in the project.
CREATE TABLE item_notes (
    project_id INTEGER NOT NULL,
    id INTEGER NOT NULL,
    item_id INTEGER NOT NULL,
    author INTEGER NOT NULL,
    at INTEGER NOT NULL,
    text TEXT NOT NULL,
    published INTEGER NOT NULL CHECK (published IN (0, 1)),
    source_key TEXT,
    PRIMARY KEY (project_id, id),
    UNIQUE (project_id, source_key),
    FOREIGN KEY (project_id, item_id) REFERENCES items (project_id, id)
        DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (project_id, author) REFERENCES members (project_id, id)
        DEFERRABLE INITIALLY DEFERRED
) STRICT;

CREATE INDEX item_notes_by_item ON item_notes (project_id, item_id, at);

-- Evidence given on an item, kept once per item by the hash of its text.
CREATE TABLE item_evidence (
    project_id INTEGER NOT NULL,
    item_id INTEGER NOT NULL,
    author INTEGER NOT NULL,
    at INTEGER NOT NULL,
    text TEXT NOT NULL,
    hash TEXT NOT NULL,
    UNIQUE (project_id, item_id, hash),
    FOREIGN KEY (project_id, item_id) REFERENCES items (project_id, id)
        DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (project_id, author) REFERENCES members (project_id, id)
        DEFERRABLE INITIALLY DEFERRED
) STRICT;

-- How one item relates to another. A pair is related one way of each kind; a `differs` link
-- answers the pair both ways, so it is kept once whichever way it was given.
CREATE TABLE item_links (
    project_id INTEGER NOT NULL,
    from_id INTEGER NOT NULL,
    to_id INTEGER NOT NULL,
    kind TEXT NOT NULL
        CHECK (kind IN ('same', 'follow_up', 'sibling', 'twin', 'found_at', 'differs')),
    by INTEGER NOT NULL,
    at INTEGER NOT NULL,
    UNIQUE (project_id, from_id, to_id, kind),
    CHECK (from_id <> to_id),
    FOREIGN KEY (project_id, from_id) REFERENCES items (project_id, id)
        DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (project_id, to_id) REFERENCES items (project_id, id)
        DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (project_id, by) REFERENCES members (project_id, id)
        DEFERRABLE INITIALLY DEFERRED
) STRICT;

CREATE INDEX item_links_to ON item_links (project_id, to_id);
CREATE UNIQUE INDEX item_links_differ_once
    ON item_links (project_id, min(from_id, to_id), max(from_id, to_id))
    WHERE kind = 'differs';

-- `kept` says the retention never removes the event: it records the life of an item or a claim.
ALTER TABLE events ADD COLUMN kept INTEGER NOT NULL DEFAULT 0 CHECK (kept IN (0, 1));

CREATE INDEX events_unkept_by_time ON events (project_id, at) WHERE kept = 0;

-- Each item an event names, so an item's history is read without reading the whole log.
CREATE TABLE event_items (
    project_id INTEGER NOT NULL,
    item_id INTEGER NOT NULL,
    event_id INTEGER NOT NULL,
    PRIMARY KEY (project_id, item_id, event_id)
) STRICT, WITHOUT ROWID;

-- The steps the store runs once, after the migrations, on rows a migration cannot work out by
-- itself. A step is pending until `done` is 1.
CREATE TABLE store_steps (
    name TEXT PRIMARY KEY NOT NULL,
    done INTEGER NOT NULL DEFAULT 0 CHECK (done IN (0, 1))
) STRICT;

-- Ranks the items stored so far in the order the ready list gave them, marks the stored events
-- the retention keeps, and indexes them by the items they name.
INSERT INTO store_steps (name) VALUES ('work_items');
