# Alphavito Academy — Windows and Mac app

The secure desktop app for **academy.alphavito.com** (Law 151/2020 training).

**Download (Windows):** open [Releases](../../releases/latest) and run `Alphavito Academy_x.y.z_x64-setup.exe`.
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

## On a Mac

**Download:** open [Releases](../../releases/latest) and open `Alphavito Academy_x.y.z_aarch64.dmg` (Apple
silicon: M1 and later) or `Alphavito Academy_x.y.z_x64.dmg` (Intel), then drag the app to Applications.
It needs macOS 11 or later. Sign-in, the forced update and the exam computer work as on Windows, with
these differences:

- **Exam computer:** the identity is a one-way hash of the Mac's serial number and hardware UUID.
  The security key is made by macOS in the login keychain and cannot be exported (it is not in the
  Secure Enclave chip: that needs an Apple provisioning profile, which can be added later).
- **First exam:** macOS asks the person to switch Alphavito Academy on under **System Settings →
  Privacy & Security → Accessibility**. Without that the app cannot block the keyboard, so the exam
  does not start.
- **During an exam:** the window covers the screen and stays on top; the Dock and menu bar are hidden;
  macOS itself turns off Command-Tab, Force Quit, Hide and log out; only the plain arrow keys and the
  mouse work (Shift-Command-3/4/5 screenshots, Command-C/X/V/Q and all other keys are blocked); the
  clipboard is kept empty; the Mac block-list (`MAC_SEB_LIST` and `MAC_EXTRA_LIST` in
  `src-tauri/src/lockdown.rs`) is closed and kept closed; the exam does not run in a virtual machine
  or while someone is connected with Screen Sharing or Remote Management.
- **Weaker than Windows:** the window is marked as not shareable, but on macOS 15.4 and later screen
  recorders that use Apple's ScreenCaptureKit can still record it, so closing those programs is what
  protects the exam. The app can close only programs of the person signed in to the Mac.

## Security of updates

Updates are accepted only if they are signed with the Alphavito update key (checked by the app with
the public key built into it), and the installer and app are signed with the Alphavito code-signing
certificate. The private keys are never in this repository: they are kept offline by the owner and
stored only as encrypted GitHub Actions secrets.

## Publishing a new version (owner)

1. One time only: run `scripts/new-keys.ps1` on your own computer and add the secrets and the variable
   it lists under **Settings → Secrets and variables → Actions**.
2. **Actions → Build and publish the app → Run workflow**, enter the new version (for example
   `1.0.1`). The release appears under Releases when every build has finished (about 15 minutes for
   Windows, about 30 more with the Mac).
   Tick **Test build** to publish it as a pre-release: you can download and try the installer, but
   installed apps do not update to it. When it works, open that release on GitHub, choose **Edit**,
   untick **Set as a pre-release**, tick **Set as the latest release** and save: installed apps then
   update to it the next time they open.

## Source

`src-tauri/src/main.rs` (the app), `dist/index.html` (start-up screen), `src-tauri/tauri.conf.json`
(settings), `.github/workflows/release.yml` (build, signing and publishing). Built with
[Tauri](https://tauri.app).

## Turning on the Mac app (owner, one time)

**Test build** releases always include the Mac app. Normal releases include it only when the
repository **variable** `MAC_BUILD` is `true`; once it is on, every release includes the Mac app, so
installed Macs always find their update.

To publish it for everyone, macOS requires the app to be signed with an Apple **Developer ID**
certificate and notarized by Apple; otherwise macOS refuses to open it with a warning that only
**System Settings → Privacy & Security → Open Anyway** gets past, the Accessibility switch must be
turned on again after every update, and the keychain may ask for the Mac password after updates.

1. Join the Apple Developer Program (US$99 a year) as an individual or as Alphavito (an organization
   needs a D-U-N-S number).
2. In the Apple Developer account, create a **Developer ID Application** certificate, install it on a
   Mac and export it from Keychain Access as a `.p12` file with a password.
3. At appleid.apple.com create an **app-specific password** for your Apple ID.
4. Add these secrets under **Settings → Secrets and variables → Actions**:
   - `APPLE_CERTIFICATE`: the `.p12` file as base64 (`base64 -i cert.p12 | pbcopy`)
   - `APPLE_CERTIFICATE_PASSWORD`: the `.p12` password
   - `APPLE_SIGNING_IDENTITY`: the certificate's name, like `Developer ID Application: Alphavito (TEAMID)`
   - `APPLE_ID`, `APPLE_PASSWORD` (the app-specific password) and `APPLE_TEAM_ID`
5. Add the variable `MAC_BUILD` = `true`.

Before these steps you can already try the Mac app: **Test build** releases include an ad-hoc signed
Mac app (not notarized). A normal release with `MAC_BUILD` on refuses to build it without the Apple
secrets. Leave `MAC_BUILD` off until then, because installed Macs need every normal release to
include their update.

