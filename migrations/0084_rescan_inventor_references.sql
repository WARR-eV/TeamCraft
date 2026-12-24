-- The reader of Inventor assemblies counts instances better (#650): the
-- stored counts of the current versions are read again by the startup scan
-- (files::scan_unscanned_references), which replaces the stored references.
-- Until a version is read, no BOM line is removed or changed by its counts.
-- Only the flag is reset: references and BOM lines stay as they are.

UPDATE file_versions fv
SET references_scanned = FALSE
FROM files f
WHERE fv.file_id = f.id
  AND fv.version = f.current_version
  AND f.format = 'inventor-assembly';
