-- The reader of Inventor assemblies counts instances better (#650): the
-- stored counts are read again by the server's scan
-- (files::scan_unscanned_references), which replaces the stored references.
-- Every version is marked; the scan reads the current ones, and an old one
-- that is restored or copied later is read then.
-- Until a version is read, no BOM line is removed or changed by its counts.
-- Only the flag is reset: references and BOM lines stay as they are.

UPDATE file_versions fv
SET references_scanned = FALSE
FROM files f
WHERE fv.file_id = f.id
  AND f.format = 'inventor-assembly';
