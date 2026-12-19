# Version numbers until 1.0 and after

**Question:** the road map in `docs/OPEN_WORK.md` reserved version numbers for
milestones – 0.2 *Proofing*, 0.3 *Real data*, 0.5 *Beta*, 0.9 *Release
candidate*, then 1.0.0 – while every real release in between was a patch
release (0.2.0 to 0.2.20). The jumps say nothing a user can act on, and a
milestone that takes longer than planned has no number left. Which scheme
fits a project that ships a server, a desktop app and installers for three
operating systems, is work in progress until 1.0 and wants a plain promise
after it? Investigated on 2026-12-19, when *Proofing* was closed.

## Summary

* Semantic Versioning leaves `0.y.z` free: "anything MAY change at any time"
  [S1]. Cargo, the tool TeamCraft is built with, reads the first non-zero
  number as the breaking one: for `0.y.z`, a new `y` is a breaking release
  and a new `z` a compatible one [C1, C2]. TeamCraft's desktop app already
  works like that – before 1.0 app and server must share `0.y`
  (`desktop/src/compat.rs`).
* SolidCraft, the CAD program TeamCraft has a plugin for, numbers its
  releases `0.MINOR.PATCH` with a new MINOR for every release – 0.52.0 on
  2026-11-29, 0.68.0 on 2026-12-19 – and a PATCH only for a fix of one
  (0.60.1, 0.60.2, 0.67.1) [SC1]. Its plugin interface has a version of
  its own (`craft:plugin@0.2.0`).
* Installers rule out suffixes: a Windows `.msi` takes a version of three
  numbers (255.255.65535 at most) [M1], and Tauri accepts only a numeric
  pre-release part for it [T1], so `1.0.0-rc.1` – the release candidate the
  release checklist planned – would fail the Windows build. Debian and RPM
  packages sort pre-releases with `~`, not `-` [D1, R1].
* **Decision:** every release raises MINOR (0.3.0, 0.4.0, …); PATCH only for
  a fix of the latest release; 1.0.0 is the first release without the
  work-in-progress notices, then Semantic Versioning in full. No version
  number is reserved for a milestone and no suffixes are used.

## What TeamCraft did until 0.2.20

* 21 versions, 0.2.0 to 0.2.20, each one with new features, some with
  migrations and API additions – all as patch releases. Because the desktop
  app compares only `0.y`, its version notice never told the user of a
  0.2.3 app that the server ran 0.2.20.
* The road map table named 0.3, 0.5 and 0.9 as milestones. Releases between
  them could only count the patch number up.
* The release checklist planned candidates as `v1.0.0-rc.1` tags. The
  workflow handles a suffix (pre-release, no `:latest`), but the desktop
  build passes the version to Tauri unchanged, and the Windows installer
  would refuse it [T1].
* Container images get `:<version>`, `:<major>.<minor>` and, without a
  suffix, `:latest` (`release.yml`). The GitHub Release of every `0.x`
  version is marked as a pre-release.

## How SolidCraft numbers its releases

Read from its release list on 2026-12-19 [SC1]:

* A regular release is `v0.MINOR.0`, nearly one a day: 17 of them from
  0.52.0 (2026-11-29) to 0.68.0 (2026-12-19). The newest one is GitHub's
  *Latest* release.
* A fix of a release raises PATCH: 0.60.1 and 0.60.2 the same day as 0.60.0,
  0.67.1 a few hours after 0.67.0. A fix that is still being tried out is
  marked as a pre-release (0.58.1 to 0.58.3).
* Nightly builds are separate pre-releases with a suffix,
  `v0.68.0-nightly.20261219.226.1` (version, date, run number). The suffix
  appears in the file names of their installers, `.msi` included;
  SolidCraft does not build with Tauri, which refuses such a version
  [T1].
* Every release note says what an upgrade means for existing files:
  "Designs from every earlier version open in this one."

## Constraints from the outside

| Where | Rule | Source |
|---|---|---|
| Semantic Versioning | `0.y.z` is initial development; pre-releases sort before the release (`1.0.0-rc.1 < 1.0.0`); software used in production "should probably already be 1.0.0" | [S1] |
| Cargo | the left-most non-zero number is the breaking one: `^0.2.3` means `>=0.2.3, <0.3.0` | [C1, C2] |
| Windows Installer | `ProductVersion` is `major.minor.build`, at most 255.255.65535; a fourth field is ignored | [M1] |
| Tauri `.msi` | one pre-release identifier at most, numeric only | [T1] |
| Debian `.deb` | the last `-` separates the Debian revision; a pre-release needs `~` (`1.0~rc1 < 1.0`), so `1.0.0-rc.1` would sort **after** 1.0.0 | [D1] |
| RPM | `Version` may not contain `-`; `~` sorts lower than the base version | [R1] |

## Options

1. **Milestone numbers (until now).** Fixed numbers for the stages, patch
   releases in between. The numbers jump, a late milestone has no number
   left, and patch releases carry features, so the patch number promises
   nothing.
2. **A new MINOR for every release (SolidCraft).** `0.3.0`, `0.4.0`, … one
   step per release, `0.3.1` only for a fix of 0.3.0. The number counts
   releases; the stage a release belongs to is written in its notes. It
   matches SemVer's `0.y.z` and Cargo's reading, and the version notice of
   the desktop app becomes useful: an app of another release learns that it
   should be updated.
3. **Calendar versions** (`2026.12`, [V1]). Says how recent a release is,
   but not whether it breaks anything; it also leaves no room for the 1.0
   promise the road map is built around.
4. **Pre-releases of 1.0** (`1.0.0-beta.3`). Expresses "on the way to 1.0"
   directly, but needs the suffixes the installers refuse or misorder, and
   puts every work-in-progress release under the number of the first stable
   one.

## Decision

Option 2.

* **Until 1.0:** `0.MINOR.PATCH`. Every regular release raises MINOR by one
  and resets PATCH (0.2.20 → 0.3.0 → 0.4.0). PATCH is for a fix of the
  latest release only – no new feature, no migration that is not needed for
  the fix – and fits every app and server of the same MINOR.
* **1.0.0** is the first release without the work-in-progress notices. From
  then on Semantic Versioning: MAJOR for a breaking change of the REST API,
  the MCP tools, the configuration, the CLI or an upgrade that is not
  automatic; MINOR for new features; PATCH for fixes. The support policy
  says how long a MINOR gets fixes.
* **No suffixes** (`-rc.1`, `-beta`). A candidate for 1.0 is a normal 0.x
  release; the soak of the release checklist runs on the nightly build of
  the commit to tag. SolidCraft's nightly pre-releases are not taken over:
  TeamCraft's nightly builds stay workflow artifacts and the `:edge` image,
  because Tauri would refuse their suffix.
* **Each release note says what the upgrade means for the other side,** as
  SolidCraft's does for designs: TeamCraft's *Mixed versions* part.
* **The road map names stages, not numbers.** A stage takes as many
  releases as it needs; the release that completes it says so in its notes.
* **Interfaces keep their own versions,** as SolidCraft's plugin interface
  does: `/api/v1`, the CAD add-in protocol `teamcraft.cad` v1, the
  SolidCraft bridge files (`"version": 1`).

Consequences:

* Two releases in a row now differ in MINOR, so a desktop app one release
  behind its server (or ahead of it) shows the version notice
  (`desktop/src/compat.rs`) – it does not block the sign-in. Each release's
  *Mixed versions* part says so.
* The image tag `:0.3` follows 0.3.0 and its fixes, `:latest` the newest
  release, as before.
* MINOR stays far below the installer limit of 255 [M1].
* Nothing in the code changes: `compat.rs`, the update check and
  `release.yml` already handle any `0.y.z`.

## Sources

* [S1] Semantic Versioning 2.0.0, items 4 and 11 and the FAQ –
  <https://semver.org/>
* [C1] The Cargo Book, *SemVer Compatibility* –
  <https://doc.rust-lang.org/cargo/reference/semver.html>
* [C2] The Cargo Book, *Specifying Dependencies* (caret requirements) –
  <https://doc.rust-lang.org/cargo/reference/specifying-dependencies.html>
* [M1] Microsoft, *ProductVersion property* (Windows Installer) –
  <https://learn.microsoft.com/en-us/windows/win32/msi/productversion>
* [T1] Tauri bundler 1.2.0 release notes (`.msi`: pre-release and build
  identifiers numeric only) – <https://v2.tauri.app/release/tauri-bundler/v1.2.0/>
* [D1] `deb-version(7)` – <https://manpages.debian.org/unstable/dpkg-dev/deb-version.7.en.html>
* [R1] RPM, *Spec file format* (`Version`, `~`) –
  <https://rpm.org/docs/6.0.x/manual/spec.html>
* [V1] Calendar Versioning – <https://calver.org/>
* [SC1] SolidCraft's releases, read with `gh release list` and
  `gh release view` on 2026-12-19 –
  <https://github.com/tangency-labs/solidcraft/releases>; its plugin
  interface: `plugins/solidcraft/wit/plugin.wit`.

## Status

Applied with the release of 0.3.0: road map (`docs/OPEN_WORK.md`), release
checklist, support policy and upgrade guide.
