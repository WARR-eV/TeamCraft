---
id: workflows-and-dependencies
name: Workflows and dependencies
mode: warning
paths:
  - ".github/**"
  - "scripts/**"
  - "**/Cargo.toml"
  - "**/Cargo.lock"
  - "deny.toml"
  - "vendor/**"
  - "**/build.rs"
  - "Dockerfile"
  - "deploy/**"
  - "packaging/**"
  - "plugins/**/*.csproj"
  - "plugins/**/nuget.config"
---

Fail if:

- a workflow uses `pull_request_target` or `workflow_run` with code from
  the pull request, writes `${{ github.event.* }}` or `${{ github.head_ref }}`
  straight into a `run:` step, widens `permissions:`, or gives secrets to a
  job that runs code from a fork;
- a new third-party action comes from an owner the workflows do not use yet
  and the description does not say why;
- a dependency comes from a git URL, a path outside the repository or
  another registry, or has a licence the project does not allow (allowed:
  MIT, Apache-2.0, BSD, ISC, Zlib, Unlicense, MPL-2.0; LGPL only for a
  component loaded separately);
- a new crate is missing from the licence table in `README.md`;
- a file under `vendor/` is edited;
- a build script, workflow or install script downloads and runs code
  without checking a checksum.

Answer in one or two sentences per problem.
