-- The live change feed (#603, docs/src/research/live-updates.md).
--
-- Every audit entry gets the id of the transaction that wrote it. A reader
-- remembers the snapshot of its last read and asks for the entries visible
-- now that were not visible then (`pg_visible_in_snapshot`), so it misses
-- none, whatever order the transactions commit in, and a long-running
-- transaction holds back nobody but itself.
--
-- The column is added without a default first (no rewrite of a large
-- audit log), then new rows get the writer's id. Older entries stay NULL:
-- they are never part of a feed.
ALTER TABLE audit_log ADD COLUMN writer_xid xid8;
ALTER TABLE audit_log ALTER COLUMN writer_xid SET DEFAULT pg_current_xact_id();
CREATE INDEX audit_log_writer_xid_idx ON audit_log (writer_xid) WHERE writer_xid IS NOT NULL;
