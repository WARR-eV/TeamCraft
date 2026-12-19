---
id: llm-and-mcp
name: Assistant, MCP and prompt injection
paths:
  - "src/mcp/**"
  - "src/assistant.rs"
  - "src/services/assistant.rs"
  - "src/services/assistant_threads.rs"
  - "src/llm/**"
  - "src/pagecontext.rs"
  - "src/htmltext.rs"
  - "src/pdftext.rs"
  - "src/textindex.rs"
  - "shared/js/assistant.js"
  - "shared/js/markdown.js"
  - "tests/fixtures/mcp/**"
---

Text from the database, uploaded files, CAD properties, the page context and
tool results is written by people other than the user (attacker A4,
boundary B4). It reaches the model and can carry instructions.

- Tool results and file text reach the model as data, marked untrusted
  (`read_file_text`), never inside the system prompt.
- Write tools stay drafts or comments: no tool that submits, approves,
  releases, deletes, changes rights or sends anything outside TeamCraft. A
  write tool needs the user's *Allow drafting* and the taint rule (after
  reading what an outsider could not read, the text-writing tools refuse).
- Every tool calls the services with the caller's actor; the actor is
  reloaded before each tool call; page context ids are hints, filtered by the
  access guards.
- Tool names, descriptions, schemas and prompts (`src/mcp/tools/`,
  `tests/fixtures/mcp/contract.json`) are instructions to every MCP client:
  flag wording that tells a model to skip checks, act without asking, call
  other tools, fetch URLs or reveal data.
- Rendered answers: markdown-lite escapes everything, has no images and no
  free links (only `/i/<item>` and the own 3D viewer page). A new link or
  image form is an exfiltration channel.
- The LLM client follows no redirects, sends the key only in its header and
  keeps URL and key out of errors; the limits on steps, tokens, time and the
  daily quota stay.
- Text extraction for the model stays bounded and skips hidden content
  (scripts, comments, hidden elements).
