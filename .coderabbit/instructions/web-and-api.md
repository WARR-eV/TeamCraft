---
id: web-and-api
name: Web UI, REST API and sign-in
paths:
  - "src/web/**"
  - "src/api/**"
  - "src/auth.rs"
  - "src/oidc.rs"
  - "src/oidc/**"
  - "src/lib.rs"
  - "src/util.rs"
  - "src/httprange.rs"
  - "templates/**"
  - "static/**"
  - "shared/**"
---

- **Authentication:** `/api/v1` takes `Authorization: Bearer` only, never
  cookies; web routes use the session cookie (`HttpOnly`, `SameSite=Lax`,
  `Secure` on https). Token scopes are checked in the extractor; the live
  demo account refuses every write (`auth::refuse_demo_write`).
- **CSRF:** every non-GET web route stays behind `csrf_guard`; a route
  mounted outside it (like the OIDC back-channel logout) needs its own
  credential.
- **Thin handlers:** permission and visibility checks are in the services; a
  handler that reads the database itself or skips the service is a finding.
- **XSS:** MiniJinja autoescapes – flag `|safe` and HTML built in Rust from
  user text. No inline scripts or styles, no `unsafe-inline` or
  `unsafe-eval` in the CSP. In JavaScript flag `innerHTML`, `outerHTML`,
  `insertAdjacentHTML`, `document.write`, `eval`, `new Function` and string
  timers on data from the server or the URL – `textContent` is the rule.
- Redirect targets go through `util::safe_redirect_target`; downloads keep
  `Content-Disposition: attachment` and `nosniff`; file names go through
  `util::sanitize_filename`.
- **OIDC:** state, nonce and PKCE stay; ID and logout tokens are verified
  against the provider's keys before any claim is read; `alg: none` and
  foreign keys are refused; endpoints need https except on loopback.
- `X-Forwarded-For` is read only from `TEAMCRAFT_TRUSTED_PROXIES`, from the
  right.
- Errors shown to users carry no SQL, paths, tokens or stack traces.
