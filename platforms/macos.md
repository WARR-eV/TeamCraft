# TeamCraft on macOS

Local build and test from the command line (macOS 12 or newer, Apple
silicon or Intel). Releases contain the desktop app for Apple silicon
(`.dmg`, `.app.zip`) but no macOS server binary: build the server as below
or run the Docker image.

**Paused for the next releases** (since 2026-11-22): the installer *with local server* is not
built.

**Paused since 0.2.17:** the macOS desktop installer itself (`.dmg`, `.app.zip`) – GitHub
had no macOS runner for the release of 0.2.16. Releases from 0.2.17 on have no Mac download; an
installed app stays as it is (the *Mixed versions* notes of each release in the CHANGELOG say
what it lacks with a newer server), and the app builds from source as below.

**Just try it** (when the installer is back): `TeamCraft-with-local-server_<version>_aarch64.dmg` from the
[Releases page](https://github.com/WARR-eV/TeamCraft/releases) (Apple
silicon) installs *TeamCraft Local*, an app of its own next to the desktop
app, with the server and PostgreSQL: open it with *right-click → Open* the
first time; it starts its local server by itself. If macOS still blocks the
bundled server, run
`xattr -dr com.apple.quarantine "/Applications/TeamCraft Local.app"` once.
With Homebrew's PostgreSQL (`brew install postgresql@18`), a server built as
below runs the same test installation with `teamcraft local`. See
[Try it on your computer](https://warr-ev.github.io/TeamCraft/guide/local-server.html).

## 1. Prerequisites

```sh
xcode-select --install                                           # compiler and linker
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh   # Rust (stable)
```

PostgreSQL 16 or newer – either [Docker Desktop](https://www.docker.com/products/docker-desktop/)
or Homebrew:

```sh
brew install postgresql@17 && brew services start postgresql@17
createuser --createdb teamcraft && createdb -O teamcraft teamcraft
export TEAMCRAFT_DATABASE_URL=postgres://teamcraft@localhost/teamcraft
```

## 2. Run

```sh
git clone https://github.com/WARR-eV/TeamCraft.git && cd TeamCraft
docker compose up -d db     # skip when you use Homebrew's PostgreSQL
cargo run --release         # first build takes a few minutes
```

Open the setup link the server prints at start (`…/login?setup=…`), create
the administrator, then a project group (*Projects → New project group*) and your first item.

## 3. Test

```sh
cargo test                                   # unit + end-to-end tests (needs the database)
cargo clippy --all-targets -- -D warnings
curl -s http://localhost:8080/readyz         # {"status":"ok",…}
```

A guided tour through every feature is in the documentation:
[Manual test tour](https://warr-ev.github.io/TeamCraft/guide/tour.html).

## 4. Desktop app (optional)

No extra packages – macOS ships the web view:

```sh
cd desktop && cargo run                     # connect to localhost:8080
```

## Troubleshooting

| Symptom | Fix |
|---|---|
| `cannot connect to PostgreSQL` after 20 s | Docker Desktop running? `brew services list` shows `postgresql@17` started? |
| `role "teamcraft" does not exist` | run the `createuser` / `createdb` lines above |
| `xcrun: error: invalid active developer path` | `xcode-select --install` |
| port 8080 in use (AirPlay receiver uses 5000/7000, not 8080) | `TEAMCRAFT_BIND_ADDR=127.0.0.1:8081 cargo run` |
| a virtual machine (Parallels, UTM) or another computer cannot reach the server | start it with `TEAMCRAFT_BIND_ADDR=0.0.0.0:8080` and allow port 8080 in the macOS firewall; in Parallels' *Shared Network* the Mac is usually `10.211.55.2` (see [Windows, §5](windows.md#5-server-on-another-computer)) |
