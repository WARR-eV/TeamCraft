---
id: security-guards-intact
name: Security guards intact
mode: warning
---

Fail if the pull request weakens a security control without saying so, and
why, in its description:

- removes or loosens an authentication, permission or visibility check
  (`Actor::require`, `ensure_editable`, `access::*`, `csrf_guard`, token
  scopes, `refuse_demo_write`);
- removes or raises a size, count, time or memory limit, or bypasses the
  SSRF guard of webhooks;
- turns off TLS verification, weakens the CSP or other security headers,
  cookie attributes, or the token checks of OIDC;
- deletes, skips (`#[ignore]`) or loosens a security or guard test –
  `tests/architecture_guards.rs`, `tests/read_permissions.rs`,
  `tests/web_security.rs`, `tests/parser_robustness.rs` or a test the threat
  model names – or adds an entry to `NOT_GUARDED` / `NOT_AUDITED` without a
  reason;
- adds `unsafe` without a `// SAFETY:` comment, or an `#[allow]` of the
  no-panic lints in the file readers.

A change that the description explains and that updates
`docs/src/dev/threat-model.md` passes, with a note. Answer in one or two
sentences per problem.
