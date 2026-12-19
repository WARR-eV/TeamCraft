---
id: no-injection
name: No injection
mode: warning
---

Fail if a value that a user, an uploaded file, the database, the server's
answer (in the desktop app) or a CAD add-in controls reaches one of these
sinks without its safe form:

- **SQL** text instead of a bind parameter (`format!`, `push_str` or `+` with
  a value that is not a constant; a sort column not from a fixed list);
- a **shell or PowerShell** command string, `Invoke-Expression` or
  `-Command`, instead of an argument list or `-File` with parameters;
- a **file system path** without the check that it stays inside its root
  (vault, working folder, staging folder);
- **HTML** without escaping (`|safe`, `innerHTML` and its relatives), a
  redirect target without `safe_redirect_target`, a URL the server fetches
  without the SSRF guard;
- a regular expression, glob or format string built from it.

On failure name where the value comes from, the sink, the file and line –
one or two sentences per problem.
