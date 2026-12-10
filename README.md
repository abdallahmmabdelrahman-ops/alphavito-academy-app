# Alphavito Academy — Windows app

The secure desktop app for **academy.alphavito.com** (Law 151/2020 training).

**Download:** open [Releases](../../releases/latest) and run `Alphavito Academy_x.y.z_x64-setup.exe`.
The first time, Windows may say the publisher is unknown or that SmartScreen protected your PC: choose
**More info → Run anyway**. The installer then trusts the Alphavito signing certificate, so later
updates install quietly.

## What the app does

- **Signs you in** to the academy in its own window and **keeps itself up to date**: every time it
  opens it checks this repository for a newer release, verifies its signature and installs it before
  it opens the academy. If the check cannot be made (for example no internet), it stops with
  **Try again** rather than opening an old version.
- **Binds you to one exam computer.** It reads the BIOS serial, the motherboard serial and the Windows
  machine ID and sends only a one-way hash of them. Your first computer becomes your exam computer;
  any other one waits for the administrator's approval.
- **Protects the exam.** While an exam is open the window is full screen and on top, it shows as
  black in screenshots, screen recordings and screen sharing, copy / paste / print are blocked, and
  leaving the window is recorded. When the exam starts, the screen-capture, meeting and remote-control
  programs from the Safe Exam Browser block-list must be closed (the app offers to close them), and
  they are closed again if started during the exam. Only the arrow keys and the mouse work; Print
  Screen, Win + Shift + S, copy, cut, Alt + Tab and every other key are blocked, and the clipboard is
  kept empty. The exam does not run in a virtual machine or over Remote Desktop. Blocked attempts are
  reported to the academy. The block-list is in `src-tauri/src/lockdown.rs`.

## Security of updates

Updates are accepted only if they are signed with the Alphavito update key (checked by the app with
the public key built into it), and the installer and app are signed with the Alphavito code-signing
certificate. The private keys are never in this repository: they are kept offline by the owner and
stored only as encrypted GitHub Actions secrets.

## Publishing a new version (owner)

1. One time only: run `scripts/new-keys.ps1` on your own computer and add the secrets and the variable
   it lists under **Settings → Secrets and variables → Actions**.
2. **Actions → Build and publish the Windows app → Run workflow**, enter the new version (for example
   `1.0.1`). The release appears under Releases when the build finishes (about 15 minutes).
   Tick **Test build** to publish it as a pre-release: you can download and try the installer, but
   installed apps do not update to it. When it works, open that release on GitHub, choose **Edit**,
   untick **Set as a pre-release**, tick **Set as the latest release** and save: installed apps then
   update to it the next time they open.

## Source

`src-tauri/src/main.rs` (the app), `dist/index.html` (start-up screen), `src-tauri/tauri.conf.json`
(settings), `.github/workflows/release.yml` (build, signing and publishing). Built with
[Tauri](https://tauri.app).
