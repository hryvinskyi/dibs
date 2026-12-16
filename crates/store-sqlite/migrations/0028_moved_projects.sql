-- That a project moved to another server: when, and the address it moved to when the operator gave
-- it. Both are null while the project is served here.
ALTER TABLE projects ADD COLUMN moved_at INTEGER;
ALTER TABLE projects ADD COLUMN moved_to TEXT CHECK (moved_to IS NULL OR moved_at IS NOT NULL);
