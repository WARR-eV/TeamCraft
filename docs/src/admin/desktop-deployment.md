# Deploying the desktop app

An IT department that rolls TeamCraft Desktop out to many computers can preset
settings with the operating system's usual tools. The app only **reads**
these *policies*, once at start; nothing about them is sent anywhere
(`desktop/src/policy.rs`, #378).

## Policies

| Policy              | Type   | Values                                                                                                   |
|---------------------|--------|----------------------------------------------------------------------------------------------------------|
| `ServerUrl`         | text   | The TeamCraft server (`https://…`). The app starts with it; the connect screen is prefilled and read-only; other servers – and the local test server – are refused, unless `AllowOtherServers` is `1` |
| `AllowOtherServers` | switch | `1`: users may add other servers although `ServerUrl` is set (it is then only the default)              |
| `CheckForUpdates`   | switch | `1`: the release check (hourly) is on and cannot be turned off; `0`: no checks at all                      |
| `CrashReportPrompt` | switch | `0`: crash reports stay on the computer and are never offered for sharing; `1`: always offered          |
| `WorkspaceRoot`     | text   | The folder new working folders are created in (an absolute path); users can still choose another one. *Getting started* then shows the folder as a line instead of asking. CAD programs are configured with your own deployment tools ([Set up CAD programs](cad-setup.md)) |
| `ReportUrl`         | text   | Where *Report a problem* sends reports: your help desk's issue form (`https://…`), opened with the reviewed report as `title` and `body`; replaces *Settings → Report problems to*, which shows *Set by your organization* |
| `OrganizationName`  | text   | Shown as *Managed by …* in *Settings* and *About* (one line, at most 64 characters)                     |
| `UsageStatistics`   | switch | `0`: the app counts, keeps and sends no usage report to its server (#383); `1`: it reports to its own server and users cannot switch it off; not set: each user chooses (*Settings → Privacy*, on unless switched off, #473). Fixed either way, the switch shows *Set by your organization*. `DO_NOT_TRACK` or `TEAMCRAFT_NO_TELEMETRY` in the computer's environment keeps the report off even at `1`. Whether the server shares a summary with the developers is its administrator's choice ([Privacy](privacy.md)) |
| `ShowDonateTag`     | switch | `0`: the *Support us on Ko-fi* tag is never shown and users cannot turn it on; `1`: it shows once per start of the app and users cannot turn it off; not set: it shows once per start and each user can switch it off in *Settings → Support TeamCraft*. The link (`https://ko-fi.com/warr_ev`) is fixed in the app and cannot be changed (#403) |
| `CadAddins`         | switch | `0`: the app opens no link for the TeamCraft add-ins in CAD programs (the [Inventor add-in](../guide/inventor-addin.md)) – no named pipe or socket – and writes `cad_addins: false` into `cad-link.json`, so the add-ins say *Your organization turned off the TeamCraft add-ins …* instead of offering *Start TeamCraft*; Inventor works as without the add-in; *Settings → CAD add-ins* does not install or update the add-in (removing stays possible). `1` or not set: the link is on. There is no user setting for it yet |
| `CadAddinsRequired` | switch | `1`: the app installs and updates the Inventor add-in it carries when it starts while Inventor is closed (another build or an incomplete one is replaced, a newer one stays), and *Settings → CAD add-ins* offers no *Remove*. Nothing happens with a build that does not carry the add-in files (the released installers do not yet), without Inventor 2025 or later, or with `CadAddins` = `0`. `0` or not set: each user decides |

A *switch* is the number `0` or `1` (`REG_DWORD` on Windows; an integer or a
boolean in a profile or the JSON file). A value of the **wrong type or out of
range counts as not set** – an address that is not `http(s)`, a relative
folder, a name over 64 characters or with a line break. Removing a policy
brings back the user's own choice: the app never overwrites it.

A setting fixed by a policy is shown in *Settings* as **Set by your
organization** and is disabled; *Settings* and *About* name the organisation.

## Windows

Registry values under `Software\Policies\TeamCraft` in
`HKEY_LOCAL_MACHINE` or `HKEY_CURRENT_USER`; the machine wins, value by value. A key or value that exists and cannot be read
is written to `policy-error.log` in the app's configuration folder.

* **Group Policy:** copy `TeamCraft.admx` to `%SystemRoot%\PolicyDefinitions`
  (or the central store `\\<domain>\SYSVOL\<domain>\Policies\PolicyDefinitions`)
  and `en-US\TeamCraft.adml` to its `en-US` folder (for German editors also
  `de-DE\TeamCraft.adml` to its `de-DE` folder). The policies are under
  *Administrative Templates → TeamCraft Desktop*, for the computer and the user.
* **Intune:** *Devices → Configuration → Import ADMX* with `TeamCraft.admx` and
  `en-US\TeamCraft.adml` (the German ADML is only for the Group Policy editor).
* **By hand or script:** `reg add "HKLM\Software\Policies\TeamCraft" /v ServerUrl /t REG_SZ /d https://plm.example.org`.
* **Silent install:** the `.msi` installs for all users of the computer
  (under *Program Files*). From an elevated prompt or your deployment tool,
  `msiexec /i TeamCraft_<version>_x64_en-US.msi /qn /norestart` installs it
  without questions (ARM64: `_arm64_en-US.msi`); it does not start the app. A
  computer without the Microsoft Edge WebView2 Runtime needs internet access
  during the install, which then downloads it. The `-setup.exe` installs for
  one user only.

## macOS

A configuration profile for the preference domain
`io.github.rudalabs.teamcraft`, deployed with your MDM. The computer's
managed preferences win over the user's
(`/Library/Managed Preferences/[<user>/]io.github.rudalabs.teamcraft.plist`,
read with `plutil`). `macos/teamcraft-policies.mobileconfig` is an example:
change the values, give both `PayloadUUID`s new values (`uuidgen`) and leave
out a key to let users choose.

## Linux

A JSON object in `/etc/teamcraft/policies.json` (readable by the users, owned
by root). The **Flatpak** does not see the computer's `/etc` from its sandbox,
so this file does not apply to it: roll out the `.deb`, `.rpm` or AppImage
where policies are needed. For example:

```json
{
  "ServerUrl": "https://plm.example.org",
  "CheckForUpdates": 0,
  "OrganizationName": "Example Lab"
}
```

## The Inventor add-in for all users of a computer

The desktop app installs the add-in for the signed-in Windows user only. IT
can instead copy it for all users into
`%ALLUSERSPROFILE%\Autodesk\Inventor Addins\TeamCraft\` – the folder the
Inventor API help names for add-ins of all users and every version (*What is
an Add-In?*, source A1 of the research page
[CAD add-ins](../research/cad-addins.md)). The files are the eight that
`plugins/cad-addins/inventor/install.ps1 -StageTo <folder>` writes (see the
[Inventor add-in](../guide/inventor-addin.md#build-it-from-the-source) guide
for the build). Do not set `CadAddinsRequired` then: the app would install a
second copy for the user. This way of installing has not been tried with
Inventor yet; check it on one computer first.

## The templates

The templates are in
[`deploy/desktop-policies/`](https://github.com/WARR-eV/TeamCraft/tree/main/deploy/desktop-policies)
and attached to every release as
`teamcraft-desktop-policies-<version>.zip`, listed in the release's
`SHA256SUMS.txt`.

## Checking a computer

*Settings* shows *Managed by …* and the fixed settings. Policies are read at
start: restart the app after changing them.
