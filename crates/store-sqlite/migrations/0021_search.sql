-- The search index of work items: the text of each item, searched by its words through a
-- full-text index; the vector a model made of each item, with the model's name and version; and
-- the newest event of each project the indexer has read.

-- The text an item is searched by: its title, its summary (empty when it has none) and its notes,
-- newest first, joined and cut to the length the indexer keeps. One row per item.
CREATE TABLE item_text (
    id INTEGER PRIMARY KEY,
    project_id INTEGER NOT NULL,
    item_id INTEGER NOT NULL,
    title TEXT NOT NULL,
    summary TEXT NOT NULL,
    notes TEXT NOT NULL,
    UNIQUE (project_id, item_id),
    FOREIGN KEY (project_id, item_id) REFERENCES items (project_id, id)
        DEFERRABLE INITIALLY DEFERRED
) STRICT;

-- The words of `item_text`, kept in step with it by the triggers below. Words are compared
-- without case or accents.
CREATE VIRTUAL TABLE item_text_words USING fts5(
    title,
    summary,
    notes,
    content = 'item_text',
    content_rowid = 'id',
    tokenize = 'unicode61 remove_diacritics 2'
);

CREATE TRIGGER item_text_inserted AFTER INSERT ON item_text BEGIN
    INSERT INTO item_text_words (rowid, title, summary, notes)
        VALUES (new.id, new.title, new.summary, new.notes);
END;

CREATE TRIGGER item_text_deleted AFTER DELETE ON item_text BEGIN
    INSERT INTO item_text_words (item_text_words, rowid, title, summary, notes)
        VALUES ('delete', old.id, old.title, old.summary, old.notes);
END;

CREATE TRIGGER item_text_updated AFTER UPDATE ON item_text BEGIN
    INSERT INTO item_text_words (item_text_words, rowid, title, summary, notes)
        VALUES ('delete', old.id, old.title, old.summary, old.notes);
    INSERT INTO item_text_words (rowid, title, summary, notes)
        VALUES (new.id, new.title, new.summary, new.notes);
END;

-- The vector of an item's title and summary, as little-endian 32-bit floats, with the model and
-- the version of it that made the vector. One row per item.
CREATE TABLE item_vectors (
    project_id INTEGER NOT NULL,
    item_id INTEGER NOT NULL,
    model TEXT NOT NULL,
    version TEXT NOT NULL,
    vector BLOB NOT NULL CHECK (length(vector) > 0 AND length(vector) % 4 = 0),
    PRIMARY KEY (project_id, item_id),
    FOREIGN KEY (project_id, item_id) REFERENCES items (project_id, id)
        DEFERRABLE INITIALLY DEFERRED
) STRICT;

CREATE INDEX item_vectors_by_model ON item_vectors (project_id, model, version);

-- The newest event of the project the indexer has read.
CREATE TABLE search_cursors (
    project_id INTEGER PRIMARY KEY NOT NULL
        REFERENCES projects (id) DEFERRABLE INITIALLY DEFERRED,
    event_id INTEGER NOT NULL
) STRICT;
