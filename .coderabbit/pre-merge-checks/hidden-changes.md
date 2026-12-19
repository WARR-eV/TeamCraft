---
id: no-hidden-changes
name: No hidden changes
mode: warning
---

Fail if the pull request contains a change its title and description do not
account for and that could act against users or the project:

- new network requests or hosts, telemetry, or data sent anywhere;
- obfuscated, minified or encoded code or data (long base64 or hex strings,
  generated blobs) without a stated source;
- behaviour that depends on dates, user names, host names or environment
  variables without a reason;
- new binaries, or scripts that run during build, test or install;
- tests changed so that they pass without checking what they checked
  before.

A large unrelated change mixed into a small fix fails too: it belongs in its
own pull request. Answer in one or two sentences per problem.
