-- CAD archive with trash requests.
--
-- An archived item keeps all its revisions, files and history; it is only
-- taken out of the daily work: lists, search, suggestions, the file browser
-- and *Get* of whole project groups leave it out, and it cannot be checked
-- out or revised until a manager restores it. Archiving is per item (all its
-- revisions together).
--
-- Managers of the item's project group and administrators archive at once;
-- the other CAD editors of the group send a trash request that a manager
-- decides (archive or keep). Who asked and who decided stays in the table
-- and in the audit log.
ALTER TABLE items ADD COLUMN archived_at TIMESTAMPTZ;
ALTER TABLE items ADD COLUMN archived_by UUID REFERENCES users (id);
ALTER TABLE items ADD COLUMN archive_reason TEXT NOT NULL DEFAULT ''
    CHECK (length(archive_reason) <= 2000);
ALTER TABLE items ADD CONSTRAINT items_archived_by_check
    CHECK ((archived_at IS NULL) = (archived_by IS NULL));
CREATE INDEX items_archived_idx ON items (project_id, archived_at) WHERE archived_at IS NOT NULL;

CREATE TABLE archive_requests (
    id             UUID PRIMARY KEY,
    item_id        UUID        NOT NULL REFERENCES items (id) ON DELETE CASCADE,
    requested_by   UUID        NOT NULL REFERENCES users (id),
    requested_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    reason         TEXT        NOT NULL DEFAULT '' CHECK (length(reason) <= 2000),
    status         TEXT        NOT NULL DEFAULT 'pending'
                   CHECK (status IN ('pending', 'approved', 'rejected', 'withdrawn')),
    decided_by     UUID        REFERENCES users (id),
    decided_at     TIMESTAMPTZ,
    decision_note  TEXT        NOT NULL DEFAULT '' CHECK (length(decision_note) <= 2000),
    CHECK ((status = 'pending') = (decided_at IS NULL)),
    CHECK ((decided_at IS NULL) = (decided_by IS NULL))
);
-- One open request per item: a second press of the trash button answers
-- "already requested by …".
CREATE UNIQUE INDEX archive_requests_one_pending ON archive_requests (item_id) WHERE status = 'pending';
CREATE INDEX archive_requests_pending_idx ON archive_requests (requested_at) WHERE status = 'pending';
CREATE INDEX archive_requests_requester_idx ON archive_requests (requested_by);
CREATE INDEX archive_requests_item_idx ON archive_requests (item_id);
