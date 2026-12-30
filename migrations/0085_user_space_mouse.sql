-- The account's settings of a 3D mouse in the browser's 3D viewer (#380), as
-- JSON (domain::SpaceMouseSettings). '' = the defaults. The desktop app keeps
-- its own in its settings file.
ALTER TABLE users ADD COLUMN space_mouse TEXT NOT NULL DEFAULT '';
