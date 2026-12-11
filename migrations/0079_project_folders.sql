-- Folders created on purpose in a project group, also while they are empty
-- (an engineer prepares a sub-folder for a team member's sub-assembly). The
-- folders of files and items still come from files.folder and items.folder;
-- these rows only add folders that hold nothing yet. `path` is normalised
-- like files.folder (domain::normalize_folder, never empty).
CREATE TABLE project_folders (
    id          UUID PRIMARY KEY,
    project_id  UUID        NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
    path        TEXT        NOT NULL CHECK (path <> ''),
    created_by  UUID        NOT NULL REFERENCES users (id),
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (project_id, path)
);
