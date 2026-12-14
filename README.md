# Alphavito Academy — Windows, Mac and Android app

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

## Android app

The same app runs on Android phones (Android 7 or later) as an APK that students install from the
academy site, not from Google Play. During an exam it blocks screenshots and screen recording, blocks
copying, hides the system bars, asks Android to pin the app to the screen, refuses to run with
accessibility apps that can read the screen or on an emulator, and reports leaving the app. A student
can still unpin it (that is reported). Installed APKs check `android.json` in the downloads repository
when they open and offer the newer APK, which Android installs over the old one.

**The Android signing key must never change.** Android installs an update only when it is signed with
the same key as the installed app, and the app's device identity depends on it too. The APK is signed
with the Alphavito code-signing key (`WINDOWS_CERT_PFX`, the same key `scripts/new-keys.ps1` made and
you keep offline), or with a separate key when the secrets `ANDROID_KEYSTORE` (the keystore as base64)
and `ANDROID_KEYSTORE_PASSWORD` (and optionally `ANDROID_KEY_ALIAS`) exist. So do not make new keys
with `scripts/new-keys.ps1` once the Android app is out: if the Windows certificate ever has to change,
first copy the current PFX into `ANDROID_KEYSTORE` and its password into `ANDROID_KEYSTORE_PASSWORD`.
The release stops if the key differs from the one that signed the APK students already have. If the
key is ever lost, students have to uninstall the app and install the new one, and their phones need
approving again as exam devices.

**Build and publish the app** builds the APK into each release next to the Windows and Mac files.
**Build the Android app (test)** builds a test APK, without publishing it, on every push to the
`android-app` branch (signed with a throwaway key when the secrets are missing).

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
   update to it the next time they open. Then run **Actions → Copy a release to the downloads
   repository** with that tag (for example `v1.0.1`), so the downloads repository has it as the latest
   release too.

## Downloads repository (keeping this code private)

Students download the app, and installed apps (from version 1.2.3) get updates, from the public
repository `alphavito-academy-downloads`, which holds only installers and update files. Each release
here is copied there at the end of **Build and publish the app** (`.github/workflows/mirror.yml`,
`scripts/mirror-release.sh`). That lets this repository be made private without breaking downloads or
updates.

One time only, the copy needs a token:

1. GitHub → your picture → **Settings → Developer settings → Personal access tokens → Fine-grained
   tokens → Generate new token**.
2. Name `Alphavito downloads`, expiry as long as you like (when it expires, releases stop being
   copied until you make a new one). **Repository access → Only select repositories →
   alphavito-academy-downloads**. **Permissions → Repository permissions → Contents → Read and
   write**. Generate, and copy the token.
3. In this repository: **Settings → Secrets and variables → Actions → New repository secret**, name
   `DOWNLOADS_TOKEN`, paste the token, save.

Apps older than 1.2.3 still look for updates here, so make this repository private only once
students have moved to 1.2.3 or later. Anyone left on an older version can install again from the
academy site.

## Source

`src-tauri/src/lib.rs` (the app), `src-tauri/src/android.rs` and
`src-tauri/gen/android/app/src/main/java/com/alphavito/academy/ExamLockPlugin.kt` (Android), `dist/index.html` (start-up screen), `src-tauri/tauri.conf.json`
(settings), `.github/workflows/release.yml` (build, signing and publishing). Built with
[Tauri](https://tauri.app).

## How the Mac app is signed

Every release includes the Mac app (Apple silicon and Intel). Without an Apple Developer account it is
signed with the same Alphavito code-signing certificate as the Windows app (`scripts/mac-sign-setup.sh`),
so no extra secrets are needed:

- The first time it is opened, macOS says it cannot verify the app. The person opens **System Settings
  → Privacy & Security**, presses **Open Anyway**, and then **Open**. This happens once per Mac.
- Updates keep the same signature, so the **Accessibility** permission stays switched on after an update.
- The keychain may still ask for the Mac password after an update, the first time the app uses its
  security key.

### Later: Apple Developer ID (optional, US$99 a year)

With an Apple Developer account, macOS opens the app with no warning and no password questions.

1. Join the Apple Developer Program as an individual or as Alphavito (an organization needs a D-U-N-S
   number).
2. In the Apple Developer account, create a **Developer ID Application** certificate, install it on a
   Mac and export it from Keychain Access as a `.p12` file with a password.
3. At appleid.apple.com create an **app-specific password** for your Apple ID.
4. Add these secrets under **Settings → Secrets and variables → Actions**:
   - `APPLE_CERTIFICATE`: the `.p12` file as base64 (`base64 -i cert.p12 | pbcopy`)
   - `APPLE_CERTIFICATE_PASSWORD`: the `.p12` password
   - `APPLE_SIGNING_IDENTITY`: the certificate's name, like `Developer ID Application: Alphavito (TEAMID)`
   - `APPLE_ID`, `APPLE_PASSWORD` (the app-specific password) and `APPLE_TEAM_ID`

The next release is then signed and notarized by Apple. Because the signature changes once, Mac users
switch Accessibility on one more time after that update.

## Microsoft Store

The Windows app can also be published in the Microsoft Store, which signs it so Windows installs it
without Smart App Control or SmartScreen warnings. See [store/README.md](store/README.md).
