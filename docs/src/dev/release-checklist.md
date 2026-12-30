# Release checklist

This is the list a maintainer follows to cut a release. How the workflow
builds and publishes is described [below](#how-releases-are-built); the
release rules for agents are in
[CLAUDE.md](https://github.com/WARR-eV/TeamCraft/blob/main/CLAUDE.md). The
workflow is `.github/workflows/release.yml`. Nothing is published before the
maintainer pushes the tag. CI on `main` must be green before a release
([Merging](ci.md#merging)).

**Version numbers.** Until 1.0 every regular release raises the middle number
(0.3.0, 0.4.0, …), and the last number is only for a fix of the latest
release (0.3.1): no new feature, no migration the fix does not need. A
release may contain breaking changes while the version is `0.x`. 1.0.0 is the
first release without the work-in-progress notices; from then on
[Semantic Versioning](https://semver.org) and the
[support policy](../admin/support-policy.md) apply. Versions have no
suffixes (`-rc.1`, `-beta`): the Windows installer accepts numbers only. The
reasons are in the research page
[Version numbers until 1.0 and after](../research/version-numbers.md).

## 1. Before the release

- [ ] `main` is green: the CI workflow (`ci.yml`, fmt, clippy, tests on
  PostgreSQL 16 and 18, Windows build; macOS only weekly), `docs.yml` and
  `release.yml` (build only; it runs nightly, so start it with *Run workflow*
  on `main` when the commit is newer than the last nightly build) all pass on
  the commit to release.
- [ ] The latest run of the scale check (`scale.yml`, manual or weekly) passed
  on this commit or a later one, or a failure is known and written down in
  the release notes.
- [ ] `CHANGELOG.md` has every change since the last tag under *Unreleased*,
  grouped as *Added*, *Changed*, *Fixed* and *Security*. Each entry is
  taken from a merged change; nothing is added from memory.
- [ ] The version section of `CHANGELOG.md` has a **Mixed versions** part, and
  the row of the release in the upgrade guide's
  [table](../admin/upgrade.md#breaking-changes-per-version) says the same in
  short. Both directions are covered: the new server with the previous desktop
  app, and the new desktop app with the previous server. See
  [Mixed versions of server and desktop](#mixed-versions-of-server-and-desktop).
- [ ] The threat model (`docs/src/dev/threat-model.md`) and
  `docs/OPEN_WORK.md` show no open finding that the release claims to fix.
- [ ] The work-in-progress and no-warranty notices are still in the README,
  `docs/src/index.md`, the web footer and the desktop *About* dialog, unless
  the maintainer decides that this release is the first stable one.

## 2. Version bump

The version must be the same in three files. The release workflow refuses a
mismatch. A regular release raises the middle number and sets the last one to
0 (0.3.0 → 0.4.0); a fix release raises only the last one (0.3.0 → 0.3.1).

- [ ] `Cargo.toml` (`version`)
- [ ] `desktop/Cargo.toml` (`version`)
- [ ] `desktop/tauri.conf.json` (`version`)
- [ ] Also `docs/theme/doxygen.js` (`version`, shown in the title and footer
  of the book); the release workflow does not check this one.
- [ ] Run `cargo check` and `cargo check --manifest-path desktop/Cargo.toml`
  so that both `Cargo.lock` files follow, then commit the bump on `main`
  through a pull request.
- [ ] Move the *Unreleased* entries of `CHANGELOG.md` under the new version
  heading, with the date, and leave an empty *Unreleased* section.
- [ ] Once the bump is merged, start `release.yml` with *Run workflow* on
  `main` (or wait for the nightly build). Its installers (workflow artifacts)
  and the `:edge` image are the **candidate**: the build of the commit that
  will be tagged. Nothing is published as a release yet.

## 3. Soak time

- [ ] Run the candidate for the soak period before the tag. Before 1.0 that
  is as long as the checks below take; from the road map stage *Release
  candidates* on, at least **7 days**, and 1.0.0 needs two weeks without a
  blocker. A bug rated as blocking is fixed on `main`, and the soak starts
  again with the build of the fix.
- [ ] Test the candidate: the install from the container image with
  `deploy/install.sh`, an upgrade from the previous release with data, and
  one desktop installer per platform. With one installer *with local
  server*, on a computer without PostgreSQL and with the desktop app
  connected to another server: TeamCraft Local installs next to it, starts
  its local server by itself, the browser offers to create the administrator,
  the app signs in, quitting it stops the server, and the desktop app still
  shows its own server.
- [ ] Run the [desktop update test](#desktop-update-test) for each install
  type.
- [ ] Desktop first use (*Getting started*, #422), with a fresh settings
  folder: (1) a new **viewer without a group** signs in – the wizard ends on
  the group step with *Copy user name*, nothing is created in the working
  folder; (2) a new **CAD editor in a group with an assembly** signs in –
  *Show* opens the revision tab with *Check out and open* highlighted and the
  loop tip, *Check out and open* opens the assembly with its parts; after
  *Cancel check-out* the tip gives way to *This is your daily loop*;
  (3) *Settings → Connections → Add another account* and sign in – the
  wizard opens once more for that account, not again for the first one.
- [ ] Desktop: a running Inventor is reused (#350, #483), on Windows with
  Inventor started by hand and a part of a group without a default CAD
  version: (1) *Check out and open* an Inventor part – it opens in that
  Inventor, its window comes to the front and the toast ends with "(the
  instance that was already running)"; (2) with two Inventor versions
  installed and the **older** one running, the same – the toast names the
  older version; (3) a group whose default CAD program pins the **other**
  version – a new instance of that version starts and the toast says which
  one is running; (4) Inventor started *as administrator* – a new instance
  starts with the note that Inventor runs as administrator; (5) Inventor
  **minimized** – it is restored and comes to the front; (6) *Check out and
  open* right after starting Inventor by hand, while its splash screen still
  shows – the file opens in that Inventor once it is ready. Paste the toast
  of any step that differs into #483.
- [ ] Desktop: a running SOLIDWORKS is reused (#557), on Windows with
  SOLIDWORKS started by hand and a group whose default CAD program is
  SolidWorks without a version: (1) *Check out and open* a `.SLDPRT` – it
  opens in that SOLIDWORKS, no second `SLDWORKS.exe` appears in the Task
  Manager, no error about the log, the toast ends with "(the instance that
  was already running)"; (2) the same again for a second part – both are
  open in the one SOLIDWORKS; (3) *Open in CAD* on the first part again – it
  comes to the front, not a second copy; (4) an assembly `.SLDASM`, then one
  of its parts – the part opens in its own window; (5) SOLIDWORKS started
  *as administrator* – a new instance starts with the note that SolidWorks
  runs as administrator; (6) SOLIDWORKS **minimized** – it is restored and
  comes to the front. Paste the toast of any step that differs into #557.
- [ ] Desktop CAD loop without the guide (#408), on Windows with Inventor and
  someone who has not used TeamCraft before. They get a CAD editor account in
  a group with an Inventor assembly (the screenshot seed data or a real
  project), the installed desktop app and no other help. Without reading the
  guide they (1) get the project group (*Getting started*, or *Tools → Get
  Project Groups…*); (2) open the assembly in Inventor (*Check out and
  open*); (3) change one of its parts in the context of the assembly
  (*Check out parts…* on the assembly, edit the part in Inventor, save);
  (4) check in both (*Check in all* in the Worklist, or *Check in…* on each).
  Write down every step where they hesitated or asked, with the screen they
  were on: a step that needed help is a finding for #408 (a new issue).
- [ ] New parts in a checked-out assembly (#561), on Windows with Inventor:
  check out an assembly, add a new sub-assembly with two new parts in
  Inventor, save, and click only *Check in all* (keep the ticks, *Create
  items and check in*). All three are items on the server, the assembly's
  BOM lists the sub-assembly, the sub-assembly's BOM lists the two parts, and
  no new file became a file of another item.
- [ ] Note what was found in the soak in the changelog or in the release
  notes.
- [ ] If the installers carry the CAD add-in
  ([The CAD add-in in the installers](#the-cad-add-in-in-the-installers)):
  `plugins/cad-addins` is unchanged since it was built, or a new build is
  pinned.

## 4. Tag

- [ ] Tag the commit the candidate was built from:
  `git tag -a v0.3.0 -m "TeamCraft 0.3.0"` and `git push origin v0.3.0`.
  Do not move a tag that was pushed; use a new version instead (a fix of
  0.3.0 is 0.3.1).
- [ ] Watch `release.yml` for the tag. It builds everything again from the tag,
  runs the install smoke test against the new image, and creates the GitHub
  Release. Every `0.x` version is marked as a pre-release.
- [ ] If a job failed for a reason outside the code – a runner that lost its
  network, the registry not showing a just-pushed tag – use *Re-run failed
  jobs* on the tag's run (`gh run rerun <run id> --failed`) within a day (the
  image digests are kept one day). It reruns the failed job and the ones that
  wait for it, such as the GitHub Release. Do not tag again. A failure in the
  code needs a fix release.

## 5. Verify the assets

- [ ] The GitHub Release lists the server archives (Linux x86_64 and ARM64),
  the desktop installers (AppImage, `.deb`, `.rpm`,
  Flatpak, `.dmg`, `.msi`, NSIS setup and portable `.zip`) and `SHA256SUMS.txt`.
  *Paused since 2026-11-22:* the Windows x64 server archive and the three
  installers *with local server* (`TeamCraft-with-local-server_…`) – when they
  are switched on again ([How releases are built](#how-releases-are-built)),
  check them here too.
  *Paused since 0.2.17:* the macOS `.dmg` and `.app.zip` (no macOS runner was
  available for 0.2.16) – check them again once the row is back.
- [ ] Download `SHA256SUMS.txt` and at least one archive and check the hash
  with `sha256sum -c SHA256SUMS.txt --ignore-missing`. A mismatch means
  the release is withdrawn, not patched.
- [ ] Once there is a [release signing key](#release-signing-key): the release
  also lists `SHA256SUMS.txt.sig`. Without it, apps that carry the key refuse
  the update.
- [ ] The release notes are the generated notes, with the changelog section
  added when it is more complete.

## 6. Container image tags

The image `ghcr.io/warr-ev/teamcraft` is published by CI only.

- [ ] The workflow sets `:<version>`, `:<major>.<minor>` and `:latest` (also
  for `0.x`). For `v0.3.0` that is `0.3.0`, `0.3` and `latest`; a fix
  `v0.3.1` moves `0.3` and `latest` to it. There is no `:<major>` tag.
  Check the tags on the registry after the run and report any mismatch.
- [ ] The `:edge` tag comes from `main`; it is not a release.
- [ ] Pull the image by its release tag and check `/readyz` on a test
  instance. Do not build or push an image by hand.

## 7. Announcement

- [ ] Publish the GitHub Release (it is created by the workflow; check that it
  is not a draft). Put the changelog's *Mixed versions* part at the top of its
  notes, above the generated *What's Changed* list.
- [ ] Update the install examples that name a version (`deploy/install.sh`
  help text and the Docker guide) through a pull request, if they still
  name an older release.
- [ ] Post the announcement with the link to the release and the changelog
  section. Say what changed for operators first: configuration, migrations
  and the upgrade path.
- [ ] Report security fixes in the release through the advisory that was
  prepared under [SECURITY.md](https://github.com/WARR-eV/TeamCraft/blob/main/SECURITY.md),
  and publish it on the release day.

## Release signing key

The desktop app can check that a release's `SHA256SUMS.txt` was signed by the
project (#467). **It does not yet:** `desktop/release-key.pub` holds no key,
`release.yml` has no secret and releases are unsigned. Setting it up is the
maintainers' decision – who holds the private key, where the copy lives and
who may change the secrets. What is built:

* With the secret `RELEASE_SIGNING_KEY`, the tag's run signs the list and
  publishes `SHA256SUMS.txt.sig` (step *Sign the checksum list*): an Ed25519
  signature (64 raw bytes) of the line `TeamCraft release v<version>`, a line
  feed, and the bytes of `SHA256SUMS.txt`. Without the secret the step is
  skipped.
* With a key in `desktop/release-key.pub`, the app built from it installs
  only a release with a valid signature. Apps released before that do not
  look at the signature.

**Create** the key once, on a trusted computer, not in CI and never inside
the repository:

```sh
openssl genpkey -algorithm ed25519 -out teamcraft-release.pem
openssl pkey -in teamcraft-release.pem -pubout -outform DER | tail -c 32 | od -An -v -tx1 | tr -d ' \n'; echo
gh secret set RELEASE_SIGNING_KEY < teamcraft-release.pem
```

The second command prints the public key (64 hex digits). Add it as a line to
`desktop/release-key.pub` through a pull request. Set the secret **before**
the first tag whose app carries the key: a release without
`SHA256SUMS.txt.sig` is refused by every such app.

**Keep** an offline copy of the private key (encrypted storage, or
`openssl pkey -aes256` for a passphrase-protected copy) with more than one
maintainer. The secret must be the unencrypted PEM. GitHub cannot show it
again, and anyone who can change the workflows of the repository can use it;
a protected environment with required reviewers narrows that and is part of
the decision.

**Rotate** in two releases, so installed apps keep updating:

1. Add the new public key as a second line and release, still signed with the
   **old** secret.
2. Set the secret to the new private key, remove the old line and release.

An app that skipped release 1 refuses release 2; its user downloads the new
version from the release page. **A leaked key** is rotated the same way at
once, but it stays trusted by every installed app that has it: say so in the
release notes and a security advisory. **A lost key** cannot sign release 1:
remove the line, add the new one and ask users to download by hand.

## Desktop update test

Run this for each release right after its tag, on one computer per install
type (#469). It checks the update notice and the update window (#377)
against the **published** release, so it starts from the previous release
installed the normal way. Releases before the fix of #493 (0.2.13 and older)
never find an update; start from a later one.

**Before every install type**

- [ ] Install the previous release and sign in to a test
  server. *Settings → Updates → Tell me when a new version is out* is on.
- [ ] *Help → Check for Updates…* names the new version. The green pill
  *TeamCraft x.y.z is available* is in the status bar, and its tooltip names
  the installed version. Both pills (with the Ko-fi one) fit side by side
  when the window is narrow.
- [ ] A click on the pill opens the update window: release notes of the new
  version, *Update now* (or the package-manager hint), *Skip
  this version*, *Remind me later* and *Release page*.
- [ ] *Release page* opens `github.com/WARR-eV/TeamCraft/releases/tag/v<new
  version>` in the browser.
- [ ] Connected to a server of another minor version (0.x), the window also
  says *Your server runs … and needs TeamCraft Desktop …* (#468).

**Skip and remind**

- [ ] *Skip this version*: the pill goes and stays away after a restart.
  *Help → Check for Updates…* still offers the version (asked on purpose).
- [ ] *Remind me later* (after undoing the skip: delete `update_dismissed` in
  `settings.json` while the app is closed): the pill goes. After a restart
  it stays away – the reminder runs three days. *Help → Check for Updates…*
  ends the reminder and opens the update window with the pill.
- [ ] *×* on the pill is the same as *Skip this version*.

**Per install type**

| Install | Expected after *Update now* |
|---|---|
| Windows `.msi` (per machine, under *Program Files*) | the `.msi` lands in *Downloads*, *Verified: …* is shown, *Close TeamCraft and install?* → *Close and install* ends the app and starts the installer; after it, the app starts in the new version with the same sign-in, working folder and settings |
| Windows NSIS `-setup.exe` (per user, under `AppData\Local`) | as for the `.msi`, with the `-setup.exe` |
| Windows portable `.zip` | *Update now* → *Replace and restart?* → *Replace and restart*: the files in the app's folder are replaced, TeamCraft restarts in the new version and the `*.old` files are gone after that start; *Not now* changes nothing; a read-only folder gives an error and *Show the file* (#466). The zip holds `.teamcraft-portable`; a `TeamCraft.exe` copied alone into another folder offers no *Update now*, only the line to download from the release page and *Release page* (#533); after a good swap whose restart failed, the window opened again shows *Restart now* / *Close TeamCraft* |
| macOS `.dmg` | *Update now*: the `.dmg` opens; drag TeamCraft to *Applications* and replace the old one |
| Linux AppImage | *Update now* → *Replace and restart*: the AppImage file is replaced (still executable) and TeamCraft restarts in the new version; a read-only folder gives an error and *Show the file* (#466) |
| Flatpak | no download: the window names `flatpak update` |
| `.deb` / `.rpm` | no download: the window names the package manager |

For each row also check:

- [ ] *Not now* in *Close TeamCraft and install?* leaves the app running.
- [ ] During a check-in or a *Get*, *Update now* refuses with *A check-in or
  download is running – update when it has finished*.
- [ ] *Help → About* shows the new version after the update. The status bar
  pill is gone.

**Checksum mismatch.** The app checks the downloaded file against
`SHA256SUMS.txt` of the same release. A file that does not match is deleted
and nothing changes. This cannot be provoked against a real release without
changing a published asset – never do that. It is covered by the unit tests
in `desktop/src/update.rs` (`verify_digest`, the checksum list parser; a bad or
missing signature: `a_signed_release_needs_a_valid_signature`).
Manually, check only that a broken network during the download ends in an
error message with *Report…* and leaves no partial file in *Downloads*.

**Policies.** While the previous release is still installed on one computer,
set `CheckForUpdates` to `0`
([Desktop policy and silent install test](#desktop-policy-and-silent-install-test)):
no pill appears.

Write down what failed in the release notes or as an issue; a failure that
blocks the update is fixed in a fix release (0.3.1).

## Desktop policy and silent install test

Run this once on each operating system, and again for a release that changes
`desktop/src/policy.rs`, `deploy/desktop-policies/` or the installers (#474).
[Deploying the desktop app](../admin/desktop-deployment.md) describes the
policies. Use a test computer or a virtual machine and a test server: the
steps need administrator rights and write system-wide settings. Note any
TeamCraft policies that are already set and put them back afterwards. Take the
templates from `teamcraft-desktop-policies-<version>.zip` of the release.

The app reads the policies **once, at start**: quit and start it after every
change.

### What to check

Set these values (`https://plm.example.org` stands for the test server's
address; the folder is one that exists or can be created):

| Policy | Value | Expected in the app |
|---|---|---|
| `ServerUrl` | the test server | the connect screen is prefilled and read-only; no *Switch server…* in *Settings* |
| `AllowOtherServers` | `0` | no other server can be added or switched to |
| `CheckForUpdates` | `0` | switch off and disabled; no update pill; *Help → Check for Updates…* refuses with *This setting is set by your organization.* |
| `CrashReportPrompt` | `0` | switch off and disabled |
| `UsageStatistics` | `0` | switch off and disabled |
| `ShowDonateTag` | `0` | no Ko-fi tag at start; switch off and disabled |
| `ReportUrl` | `https://helpdesk.example.org/issues/new` | *Settings* shows the address, disabled; *Report a problem* opens it |
| `OrganizationName` | `Prüflabor Ω` | *Managed by Prüflabor Ω* in *Settings* and *About*, umlaut and Ω as written |
| `WorkspaceRoot` | a folder with an umlaut, e.g. `D:\Prüfstände` | with a fresh settings folder, *Getting started* shows this folder as a line, and a new working folder is created in it |
| `CadAddins` | `0` | `cad-link.json` holds `"cad_addins": false` (Windows: `%LOCALAPPDATA%\TeamCraft`); the Inventor add-in says *Your organization turned off the TeamCraft add-ins …* |
| `CadAddinsRequired` | `0` | each user decides; *Settings → CAD add-ins* offers *Remove* as usual. What `1` does needs an installer that carries the add-in (the released ones do not yet) |

*Settings* marks each fixed setting *Set by your organization*. Then, on each
system:

- [ ] Every row of the table is as expected.
- [ ] A wrong type counts as not set: give `CheckForUpdates` the text `"0"`
  instead of the number – the switch can be used again.
- [ ] Remove all values and start again: no *Managed by*, every setting can be
  changed and shows the user's earlier choice.

### Windows: registry

- [ ] In an elevated PowerShell:

  ```powershell
  $k = 'HKLM\Software\Policies\TeamCraft'
  reg add $k /v ServerUrl /t REG_SZ /d https://plm.example.org /f
  reg add $k /v ReportUrl /t REG_SZ /d https://helpdesk.example.org/issues/new /f
  reg add $k /v OrganizationName /t REG_SZ /d 'Prüflabor Ω' /f
  reg add $k /v WorkspaceRoot /t REG_SZ /d 'D:\Prüfstände' /f
  foreach ($n in 'AllowOtherServers','CheckForUpdates','CrashReportPrompt','UsageStatistics','ShowDonateTag','CadAddins','CadAddinsRequired') {
    reg add $k /v $n /t REG_DWORD /d 0 /f
  }
  ```

- [ ] Run the checks above.
- [ ] The computer wins: set `OrganizationName` to `User` below
  `HKCU\Software\Policies\TeamCraft` – the app still names the computer's.
  Delete the value below `HKLM` – it now names `User`.
- [ ] `reg delete HKLM\Software\Policies\TeamCraft /f` and the same below
  `HKCU`.

### Windows: ADMX (Group Policy and Intune)

- [ ] Copy `TeamCraft.admx` to `%SystemRoot%\PolicyDefinitions`,
  `en-US\TeamCraft.adml` to its `en-US` folder and `de-DE\TeamCraft.adml` to
  its `de-DE` folder.
- [ ] `gpedit.msc` (Windows Pro or Enterprise): *Computer Configuration* and
  *User Configuration → Administrative Templates → TeamCraft Desktop* each
  list eleven settings, without an error message when the editor opens. With a
  German display language the texts are German.
- [ ] Enable the text settings with the values of the table and *Disable* the
  switches (under *Computer Configuration*), leave *Allow other servers* not
  configured, run `gpupdate /force` and `reg query
  HKLM\Software\Policies\TeamCraft`: the texts are `REG_SZ`, the switches
  `REG_DWORD` `0x0`. Run the checks above.
- [ ] Set every setting back to *Not configured*, run `gpupdate /force` and
  check that the key holds no values.
- [ ] Intune, where a tenant is available: *Devices → Configuration → Import
  ADMX* with `TeamCraft.admx` and `en-US\TeamCraft.adml` alone ends as
  *Available*; a profile from it with two settings reaches a test computer and
  the app shows them.

### macOS: configuration profile

While releases have no `.dmg` (see [How releases are
built](#how-releases-are-built)), build the app from the release tag
(`cargo tauri build --config '{"bundle":{"active":true}}'` in `desktop/`).

- [ ] Copy `macos/teamcraft-policies.mobileconfig`, set the values of the
  table (folder `/Users/Shared/Prüfstände`), give both `PayloadUUID`s new ones
  (`uuidgen`) and check it with `plutil -lint`.
- [ ] Deploy it with the MDM, or double-click it and install it under *System
  Settings → General → Device Management*.
- [ ] `plutil -p "/Library/Managed Preferences/io.github.rudalabs.teamcraft.plist"`
  (or the file of that name in the folder of the user below) lists the values.
  If neither file exists, the app cannot see the profile: that is a finding.
- [ ] Run the checks above (no Inventor add-in here: only `cad-link.json`, in
  the folder of the add-in socket).
- [ ] Remove the profile: the file is gone and the app is unmanaged.

### Linux: `policies.json`

Use the `.deb`, `.rpm` or AppImage.

- [ ] Copy `linux/policies.json`, set the values of the table (folder
  `/srv/Prüfstände`) and install it with
  `sudo install -D -m 644 -o root -g root policies.json /etc/teamcraft/policies.json`.
- [ ] Run the checks above (no Inventor add-in here: only `cad-link.json`, in
  the folder of the add-in socket).
- [ ] A broken file (delete the closing `}`) counts as no policies: the app
  starts unmanaged.
- [ ] `sudo rm /etc/teamcraft/policies.json`.

### Windows: silent install for all users

On a computer (or a fresh virtual machine) without TeamCraft, with a second,
non-administrator user account. In an elevated PowerShell, in the folder with
the downloaded `.msi`:

- [ ] Install; the exit code is `0` (or `3010`, restart needed) and no window
  appears:

  ```powershell
  $msi = (Resolve-Path .\TeamCraft_<version>_x64_en-US.msi).Path
  $p = Start-Process msiexec -ArgumentList '/i', "`"$msi`"", '/qn', '/norestart', '/l*v', 'install.log' -Wait -PassThru
  $p.ExitCode
  ```

- [ ] The program is in `C:\Program Files\TeamCraft`, not below `AppData`, and
  `Get-ItemProperty HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\* | Where-Object DisplayName -eq TeamCraft`
  lists it with the release's version. The app was not started.
- [ ] The second user finds *TeamCraft* in the Start menu, starts it and gets
  the connect screen, with the policies of `HKLM` if any are set.
- [ ] Without WebView2 (only on a virtual machine that has none): the same
  install downloads the runtime and the app starts.
- [ ] Upgrade: with the previous release installed this way, install the new
  `.msi` with the same command – one entry under *Installed apps*, with the
  new version, and the user's settings are kept.
- [ ] Uninstall: the same command with `/x` instead of `/i` ends with exit
  code `0`, removes the program, the Start menu entry and the list entry. The
  users' settings and working folders stay.
- [ ] Without elevation, `msiexec /i … /qn` ends with another exit code (such
  as `1603`) and installs nothing.

Note the date, the release, the operating system versions and what failed in
#474 (or the release notes).

## Mixed versions of server and desktop

Server and desktop app are not updated at the same moment. The administrator
upgrades the server once, but each person installs the desktop update when
the app offers it, and some take days. Someone may also install a new desktop
release before the administrator has upgraded the server. Every release
therefore says what happens in both cases, measured against the **previous
release**:

1. **New server, previous desktop app** – the team after the server upgrade,
   before everyone has updated the app.
2. **New desktop app, previous server** – one person a release ahead of the
   server.

How to find out, from the diff between the two tags (`git diff
v<previous>..v<new> -- src/api src/services desktop/ui/js desktop/src`):

- **Routes:** a route the new app calls but the previous server lacks answers
  404. Check that the app handles it: it leaves the part out or names the
  older server, and nothing else breaks. A route the previous app calls that
  was removed or renamed breaks that app outright, so call it out in bold.
- **Fields:** a field the new app reads but the previous server does not send
  arrives as `undefined`. Check the fallback: a missing id must not make an own
  lock look foreign, and a missing flag must not hide or tick a step. A field
  the previous app reads that changed meaning, or was dropped, changes what
  that app shows.
- **Behaviour without a new field:** list the server-side fixes that every app
  gets with the upgrade (notifications, search, permissions) and the desktop
  features that need the new server to work fully.
- **Version notice:** the app warns only when the versions do not fit
  (`desktop/src/compat.rs`). Before 1.0 that means a different
  `major.minor` – and since every regular release raises the middle number,
  an app one release behind or ahead of its server **always** shows the
  notice; a fix release (0.3.1 with 0.3.0) shows none. After 1.0, an app newer
  than the server warns, and an older app does not. The notice does not
  block the sign-in, so say what still works and whether the previous app's
  update notice offers the new release (releases before #493 never did).
- **Migrations and settings** are covered by the upgrade guide row; here, only
  what they mean for the other side.

Write it as *Mixed versions* in the version section of `CHANGELOG.md`, in two
bullets (one per case). Write "works as before" when nothing changes, so the
reader knows the case was checked. Copy it into the GitHub Release notes and
in short into the upgrade guide row. When a case breaks real work (an app
cannot check in, or data looks wrong), the announcement says which side to
update first.

## What is not part of a release

- No package registries. Nothing is published to crates.io, npm or a similar
  registry.
- No code signing yet. Installers are not signed (see
  [below](#how-releases-are-built)); the release notes say so.
- No backport branch unless the support policy requires one.

## The CAD add-in in the installers

The Inventor add-in is built against the Inventor API assembly of an installed
Inventor. CI has none and must not get one, so a person builds it and the
release workflow only takes that build over, checked. Without an entry in
`packaging/cad-addin-pin.json` (the state now) the installers are built
**without** the add-in; the log of the step *CAD add-in (Windows x64)* says so,
and *Settings → CAD add-ins* in such an app says it too.

**The pin file stays empty** until Autodesk has confirmed in writing that the
built add-in may be passed on, or the project has developer access whose terms
allow it. The [Autodesk General Terms](https://www.autodesk.com/company/terms-of-use/en/general-terms)
(section 8.3, checked on 2026-12-24 in their version of 2026-11-11) give the
APIs and SDKs that come with a product for applications for one's own internal
use and point to a separate developer licence (Autodesk Platform Services
Terms) for other purposes; education offerings are further limited to learning,
teaching and research. Publishing an add-in built this way is therefore not
clearly allowed. This is how the project reads the terms for now, not legal
advice: read the current terms before changing anything here.

**The way without passing anything on** stays open to everyone who has
Inventor: build and install the add-in on your own computer with
`plugins/cad-addins/inventor/install.ps1` (guide
[Inventor add-in](../guide/inventor-addin.md#build-it-from-the-source)).

Also: the add-in is **not signed** – Inventor 2027 blocks it until the user
unticks *Block* in its Add-In Manager – and the built files can hold folder
paths of the computer that built them.

The steps below are prepared for the day the confirmation is there. On a
Windows computer with Inventor 2025 or later, the .NET 8 SDK and Git:

1. Check out the commit of `main` to build from, with nothing changed under
   `plugins/cad-addins`.
2. `powershell -ExecutionPolicy Bypass -File plugins\cad-addins\inventor\pack-release.ps1`
   It builds, checks that exactly the add-in's eight files came out and none of
   Autodesk, and prints the zip, its SHA-256, the version, the commit, the git
   tree of `plugins/cad-addins` and the two steps below, filled in.
3. Upload the zip as the asset of a release of its own (`gh release create
   cad-addin-<version>-<tree> …`; a tag that starts with `v` would start a
   TeamCraft release).
4. Enter `url`, `sha256`, `version` and `tree` in `packaging/cad-addin-pin.json`
   through a pull request. The change under `packaging/` makes that pull request
   build everything with `release.yml`: check there that the step says the
   add-in was put into the installers.

From then on every run of `release.yml` downloads the zip (only from this
repository's release assets), and **fails** when the SHA-256, the file list or
the version does not match, or when `plugins/cad-addins` is no longer the tree
the add-in was built from. Any change there – also of its documentation – needs
a new build and a new entry, or `"addin": null`; until then no Windows x64
installers are built and a tag gets no GitHub Release. So build the add-in
after the last such change and before the version bump's candidate build. The
add-in goes into the Windows x64 `.msi` and `-setup.exe`, not into the portable
zip and not into the ARM64 installers (Inventor is an x64 program).

To try an entry before it is published:
`node scripts/cad-addin-pin.mjs --out <empty folder> --zip <the zip>`.

## How releases are built

`main` is the development branch. Until 1.0 every release raises the middle
number and any release may contain breaking changes; from 1.0 on, version
numbers follow [Semantic Versioning](https://semver.org) (see the top of this
page).

**Paused for the next releases** (since 2026-11-22, to make releases faster):
the job `local-server` is switched off (`if: false && …`) and the `server`
job builds only Linux – the Windows x64 server and the macOS sidecar were
needed only by the installers *with local server*. To bring them back: drop
`false &&`, uncomment the two server matrix rows and add `local-server` to
the `needs` of `publish` (the top of `release.yml` says the same). The
description below is the full build.

**macOS installer paused** (since 0.2.17, 2026-12-09): the `macos-latest` row of
the `desktop` matrix is commented out. For 0.2.16 GitHub had no macOS arm64
runner for hours; the job never started, the `publish` job that needs it was
skipped, and 0.2.16 got its image but no GitHub Release. Without the row a
release does not wait for a macOS runner; Macs get no `.dmg`, and the app's
update window offers only the release page (no *Update now*, `pick_asset`
finds no `_aarch64.dmg`). To bring it back: uncomment the row (the top of
`release.yml` says the same) and check the `.dmg` under *Verify the assets*.
Run the Desktop app workflow by hand on `main` first (*Run workflow*): pull
requests and pushes no longer build the app on macOS, only the weekly run and
manual runs do (`docs/src/dev/ci.md`, *Merging*).

**Build artifacts.** `.github/workflows/release.yml` builds the server
binaries (Linux x86_64/ARM64, Windows x64) and the desktop installers
(AppImage, `.deb`, `.rpm` and Flatpak bundles for x86_64/aarch64, `.dmg`,
and for Windows x64 and ARM64 `.msi`, NSIS `-setup.exe` and a portable
`.zip`), and the desktop installers *with local server* (job `local-server`:
the app plus the server as `teamcraft-server` and PostgreSQL's programs from
theseus-rs/postgresql-binaries, checksum-checked, for Windows x64, macOS
Apple silicon and Linux x86_64; each smoke-tested with its bundled server –
it takes the server binaries of the `server` job, for macOS an unreleased
`sidecar-macos-aarch64` artifact; the Tauri CLI comes prebuilt through
`taiki-e/install-action` – on Windows on ARM, where it has no prebuilt one and its
`cargo-binstall` fallback needs the `unzip` the runner lacks, `cargo install`
builds it, cached in `~/.cargo/bin` by rust-cache, since 0.2.17). The artifacts are kept for 14 days. The workflow
builds `main` every night (01:07 UTC) when `main` has changed outside the
documentation since its last successful build – not on every push, where
each push cancelled the build of the one before. *Run workflow* builds any
branch at once. A pull request that changes the workflow, `packaging/` or
`desktop/tauri.conf.json` (or `desktop/tauri.local-server.conf.json`) builds
everything before it is merged.

**Container image.** The same workflow builds `ghcr.io/warr-ev/teamcraft`
from the `Dockerfile` on an amd64 and an arm64 runner and publishes it:
`:edge` from `main` (nightly, or *Run workflow* on `main`), `:<version>`,
`:<major>.<minor>` and `:latest` for a tag (`latest` also for 0.x; the
workflow would leave it alone for a suffixed version such as `-rc.1`, which
releases no longer use). The manifest job reads the new tag back before
the GitHub Release is made, and asks ghcr.io again for up to a minute when
the tag is not visible at once. A pull request that changes the
`Dockerfile` or `deploy/` builds the image without publishing it. Before
anything is published, a smoke test runs `deploy/install.sh` with the fresh
image against PostgreSQL and checks `/readyz`, an administrator, the health
check, an upgrade run and the uninstall. Images are built by CI only.
`deploy/install.sh` is checked with `bash -n` and `shellcheck` in CI.

**Cutting a release** (the short form of the list above):

1. Set the same version in `Cargo.toml`, `desktop/Cargo.toml` and
   `desktop/tauri.conf.json` (the workflow refuses a mismatch), run
   `cargo check` and `cargo check --manifest-path desktop/Cargo.toml` so both
   `Cargo.lock` files follow, and merge it.
2. Tag the merge commit and push: `git tag -a v0.3.0 -m "TeamCraft 0.3.0"`
   and `git push origin v0.3.0`.
3. The workflow builds everything again from the tag, writes
   `SHA256SUMS.txt` and creates the GitHub Release with generated notes – as a
   **pre-release** for every `0.x` version. The desktop
   app's *Update now* (#377) picks its file by these names
   (`TeamCraft_<version>_x64_en-US.msi`, `_x64-setup.exe`, `_x64_portable.zip`,
   `_aarch64.dmg`, `_amd64.AppImage`, `TeamCraft-with-local-server_…`) and
   checks it against `SHA256SUMS.txt` – rename an asset only together with
   `desktop/src/update.rs` `pick_asset`.

The installers are not code-signed yet (macOS: ad-hoc signature, Windows:
unsigned); signing needs certificates as repository secrets and is a
follow-up. Nothing else is published (no package registries).
