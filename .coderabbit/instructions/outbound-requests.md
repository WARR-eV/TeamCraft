---
id: outbound-requests
name: Requests the server makes
paths:
  - "src/webhooks.rs"
  - "src/services/webhooks.rs"
  - "src/llm/**"
  - "src/delivery.rs"
  - "src/mattermost.rs"
  - "src/notify.rs"
  - "src/malware.rs"
---

The server sends requests to URLs partly chosen by administrators
(boundary B5).

- **SSRF:** webhooks take only `http` / `https` without credentials; every
  resolved address is checked when the connection is made (the guarded
  resolver refuses loopback, private, link-local, metadata and NAT64/6to4
  forms unless the host is listed); no redirects, no proxy. Flag a new HTTP
  client that skips this.
- A new outbound request needs a reason in the pull request, and the same
  guard when users can influence the target.
- Secrets (webhook secrets, the LLM key, SMTP and Mattermost credentials)
  never appear in logs, errors, audit entries or notifications; URLs with
  tokens are not logged.
- Deliveries carry only what the receiver may see (restricted project
  groups).
