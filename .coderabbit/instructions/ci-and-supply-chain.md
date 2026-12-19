---
id: ci-and-supply-chain
name: CI, dependencies and packaging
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

- **Workflows:** flag `pull_request_target` or `workflow_run` that check out
  or run pull request code; `${{ github.event.* }}`, `${{ github.head_ref }}`
  and other values an attacker controls written straight into `run:` (pass
  them through `env:`); `permissions:` wider than the job needs; secrets in
  jobs that run code from forks; a new third-party action from an owner the
  workflows do not use yet (name it, so a maintainer checks it); downloads
  run without a checksum.
- `scripts/ci-changes.sh` decides which jobs run: a change that lets a job
  skip files it should test is a finding.
- **Dependencies:** a new crate or package needs a licence the project
  allows (MIT, Apache-2.0, BSD, ISC, Zlib, Unlicense, MPL-2.0; LGPL only for
  a component loaded separately; never GPL, AGPL, SSPL or proprietary) and a
  line in the README's licence table. Flag git or path dependencies from
  outside the repository, other registries, changed checksums in lock files,
  names close to well-known crates, and build scripts or proc macros that
  download or run anything.
- `vendor/` holds third-party crates unchanged: any edit there is a finding.
- **Docker and install scripts:** the image stays non-root and distroless;
  no secrets in build arguments or layers; nothing downloaded is piped into
  a shell.
