# Run ONCE on your own Windows computer (not on a server), in PowerShell:
#   powershell -ExecutionPolicy Bypass -File new-keys.ps1
# It creates, in a folder called AlphavitoKeys in your user folder:
#   alphavito-codesign.pfx / .cer   the code-signing certificate (signs the app and the installer)
#   WINDOWS_CERT_PFX.txt            the same certificate as text, to paste into a GitHub secret
#   alphavito-update.key / .pub     the update key (the app only installs updates signed with it)
# Needs Node.js (https://nodejs.org) for the update key.
# Keep the folder safe and offline (for example on an encrypted USB stick). Anyone with these files and
# their passwords could publish an update that your users' computers would trust.
$ErrorActionPreference = "Stop"
$dir = Join-Path $env:USERPROFILE "AlphavitoKeys"
New-Item -ItemType Directory -Force $dir | Out-Null

Write-Host "1/2  Code-signing certificate (valid 5 years, usable ONLY for signing programs)" -ForegroundColor Cyan
$cert = New-SelfSignedCertificate -Type CodeSigningCert -Subject "CN=Alphavito Academy, O=Alphavito, C=EG" `
  -KeyAlgorithm RSA -KeyLength 3072 -HashAlgorithm SHA256 -KeyExportPolicy Exportable `
  -CertStoreLocation Cert:\CurrentUser\My -NotAfter (Get-Date).AddYears(5)
$pw = Read-Host "Choose a password for the certificate (you will paste it into GitHub as WINDOWS_CERT_PASSWORD)" -AsSecureString
Export-PfxCertificate -Cert $cert -FilePath (Join-Path $dir "alphavito-codesign.pfx") -Password $pw | Out-Null
Export-Certificate -Cert $cert -FilePath (Join-Path $dir "alphavito-codesign.cer") | Out-Null
[Convert]::ToBase64String([IO.File]::ReadAllBytes((Join-Path $dir "alphavito-codesign.pfx"))) |
  Set-Content (Join-Path $dir "WINDOWS_CERT_PFX.txt")
# The private key now lives only in the .pfx file; remove the copy from this computer's certificate store.
Remove-Item ("Cert:\CurrentUser\My\" + $cert.Thumbprint)

Write-Host "2/2  Update key (you will be asked for a password: paste it into GitHub as TAURI_SIGNING_PRIVATE_KEY_PASSWORD)" -ForegroundColor Cyan
npx --yes @tauri-apps/cli signer generate -w (Join-Path $dir "alphavito-update.key")

Write-Host ""
Write-Host "Done. Files are in $dir" -ForegroundColor Green
Write-Host "In GitHub: alphavito-academy-app > Settings > Secrets and variables > Actions"
Write-Host "  Secrets:  WINDOWS_CERT_PFX                  = contents of WINDOWS_CERT_PFX.txt"
Write-Host "            WINDOWS_CERT_PASSWORD             = the certificate password"
Write-Host "            TAURI_SIGNING_PRIVATE_KEY         = contents of alphavito-update.key"
Write-Host "            TAURI_SIGNING_PRIVATE_KEY_PASSWORD= the update key password"
Write-Host "  Variables: TAURI_UPDATER_PUBKEY             = contents of alphavito-update.key.pub"
Write-Host "Then delete WINDOWS_CERT_PFX.txt and move the folder somewhere safe and offline."
