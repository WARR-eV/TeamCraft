# Windows test machine for CAD tests by an agent

How to set up a Windows machine on which an AI coding agent (Claude Code)
tests TeamCraft against a real CAD program without anyone at the keyboard –
opening a file in the running Inventor (#483), the Inventor add-in (#433), the
desktop app's *Check out and open*. A cloud session runs in a Linux container
and cannot start a Windows CAD program; this machine is where those tests run.

## What the machine needs

* **Windows 11 x64**, physical or a VM. Inventor supports x64 only; an ARM64
  VM is enough for COM tests, not for the whole workflow.
* **The CAD program, licensed so that it starts without a dialog** (network or
  education licence; a sign-in licence may ask to sign in again). Turn off the
  start page and the startup dialogs, set a default project (`.ipj`). Install
  the developer tools (SDK) for add-in work.
* **Tools:** Git, Rust (MSVC toolchain), Node.js for the UI tests, for the
  add-in Visual Studio Build Tools with the .NET SDK, the repository cloned.
* **Test data:** the NIST files in `tests/fixtures/cad` and a TeamCraft server
  (`teamcraft local` or a test server).

## How the agent works on it

**Recommended: Claude Code inside the Claude desktop app on that machine.**
One session there has both a shell (`cargo`, PowerShell, git) and *computer
use* (screenshots, clicks, typing). A plain terminal session can look at a
screenshot a script saved, but it cannot click.

* Check through **COM and scripts** wherever possible: whether Inventor runs,
  which instance, which documents are open, which project is active. That is
  repeatable and gives a clear pass or fail.
* Use **computer use** only for what is visible alone: dialogs, the desktop
  app's messages, startup prompts, the add-in's ribbon.
* Switch on **Remote Control** in the same desktop app (*Settings → Claude
  Code → Remote Control*, share the repository folder): a cloud session, or the
  maintainer on the phone, can then use the machine and its screen too.
* The first time, computer use asks which apps it may control – allow the CAD
  program and TeamCraft Desktop.
* Allow on that machine what the tests need: `cargo test`/`cargo build` in the
  project's Claude settings and staging files in its git guard; otherwise the
  session stops at the same refusals as a cloud session. Tags and pushes go
  through the maintainer's own Git access there.

## Headless: no monitor, but a logged-in desktop

The machine can stand without a monitor or be a VM. It cannot do without a
**logged-in, unlocked Windows desktop**: the CAD program renders with the
graphics card, its COM interface works only in an interactive session (not
from a service), and computer use needs a visible screen.

* **Automatic login** of a separate test account (e.g. Sysinternals
  *Autologon*); no lock screen, no screen saver, no sleep; Windows Update
  active hours so that a restart lands on the logged-in desktop again.
* **Start at login:** the Claude desktop app (and a GitHub runner, below)
  through the Startup folder or a scheduled task *at log on*, interactive –
  never as a Windows service.
* **Graphics:** a physical PC gets an HDMI/DisplayPort **dummy plug**, so the
  graphics card renders at a normal resolution; a VM gets GPU pass-through or
  vGPU, a cloud GPU instance, or the CAD program's software graphics (slow,
  enough for opening files and add-in tests).
* **Remote Desktop locks the desktop when it disconnects.** Hand the session
  back to the console instead (`tscon %sessionname% /dest:console`), or watch
  the machine through VNC, Parsec or the VM console.
* Without any session, a CAD program's file API (Inventor's Apprentice) can
  read files, but it can neither open them in a running program nor load
  add-ins.

## Repeatable tests: a self-hosted GitHub runner

* A GitHub Actions runner on the same machine, started with `run.cmd` in the
  logged-in session (not as a service), with a label such as `inventor`.
* A manually started workflow runs the CAD tests, which stay opt-in (an
  environment variable such as `TEAMCRAFT_INVENTOR_TESTS=1`), so normal CI is
  unchanged. An agent then pushes from any session and reads the logs.
* Check that the CAD licence allows automated test runs.

Related: [Release checklist](release-checklist.md) (the manual Windows tests),
[Set up CAD programs for a project group](../admin/cad-setup.md).
