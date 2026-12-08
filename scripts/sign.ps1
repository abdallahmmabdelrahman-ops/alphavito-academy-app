# Signs one file with the Alphavito code-signing certificate. Called by the build for the app and
# the installer (before the update signature is made, so both signatures stay valid).
param([Parameter(Mandatory = $true)][string]$File)
$ErrorActionPreference = "Stop"
$signtool = Get-ChildItem "C:\Program Files (x86)\Windows Kits\10\bin\*\x64\signtool.exe" |
  Sort-Object FullName -Descending | Select-Object -First 1
if (-not $signtool) { throw "signtool.exe not found" }
& $signtool.FullName sign /fd SHA256 /f $env:CERT_PATH /p $env:CERT_PASSWORD /tr http://timestamp.digicert.com /td SHA256 /d "Alphavito Academy" $File
if ($LASTEXITCODE -ne 0) { throw "signing failed for $File" }
