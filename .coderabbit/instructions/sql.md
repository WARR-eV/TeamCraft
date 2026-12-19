---
id: sql
name: SQL and data access
paths:
  - "src/**/*.rs"
  - "migrations/**"
---

- **Bind every value** (`$1` with `.bind(…)`, `ANY($n)` for lists).
  `format!` into SQL text is allowed only for compile-time constants (column
  lists such as `COLUMNS`) and the guard fragments of `services::access`.
  Flag any `format!`, `push_str` or `+` that puts a request value, a name,
  file content or database text into the SQL string.
- Sort columns, directions and other identifiers come from a fixed `match`
  or list, never from the request.
- `LIKE` / `ILIKE` patterns from users escape `%`, `_` and `\`.
- Queries over items, revisions, files and the tables that copy their
  content apply the visibility guard for the actor (`access::item_visible`
  and its siblings, `ensure_visible`); a hidden object answers like a
  missing one.
- Writes happen only in `src/services/`, in one transaction, with
  `FOR UPDATE` on the rows they change and `audit::record`. No `sqlx` in
  `src/web/`, `src/api/` or `src/mcp/`.
- Migrations: only new numbered files – an edited existing migration is a
  finding. Flag `SECURITY DEFINER`, `GRANT`, dropped `CHECK` or foreign-key
  constraints, and data migrations that move rows between project groups or
  widen visibility.
