---
id: desktop-and-add-ins
name: Desktop app, CAD add-ins and plugins
paths:
  - "desktop/**"
  - "plugins/**"
---

The desktop app and the CAD add-ins run on engineers' computers with their
rights. The server's answers, files in the working folder and messages from
add-ins and plugins are untrusted.

- **Paths:** every file name, folder or path from the server or a message
  stays inside the working folder – no `..`, absolute paths, drive letters,
  UNC paths or symlinks out. A Get never writes outside it.
- **Processes:** programs start with an argument list (`Command::arg`), never
  a shell string. PowerShell scripts are constants run with `-File` and get
  values only as parameters; flag `Invoke-Expression`, `-Command` with
  values in it, `Start-Process` with user text and script text built from
  strings.
- **Opening:** links only to `https` or the configured server; files only
  from the working folder; nothing executable started because of a server
  answer.
- **Tauri:** flag new commands that read or write arbitrary paths, wider
  capabilities, a weaker CSP and `dangerous*` settings.
- **Tokens** stay in the system keychain – never in files, logs, crash
  reports or usage reports.
- **Local channels** (the add-ins' named pipe or Unix socket, the SolidCraft
  bridge folder) accept only the current user; every request is checked (a
  known action on a file of this working folder) and its size is limited.
