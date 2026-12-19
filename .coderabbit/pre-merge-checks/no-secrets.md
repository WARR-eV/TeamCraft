---
id: no-secrets
name: No secrets
mode: warning
---

Fail if the pull request adds any of these – in a file, a test, a fixture,
a log or error message, a commit message or the description:

- a password, API key or token (`tc_pat_…`, `tc_sess_…`, GitHub, cloud or
  LLM provider keys), a private key, or a certificate with its key;
- a webhook URL with its secret part, or a URL with credentials in it;
- an `.env` file, a database dump, vault data or a file under `secrets/`.

Obvious placeholders in documentation and tests (`<token>`, `changeme`)
pass. On failure name the file and line, and say that a real secret must be
rotated: deleting it in a later commit leaves it in the history. Answer in
one or two sentences.
