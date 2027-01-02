# Packs the built Windows app into an MSIX package for the Microsoft Store.
#
#   scripts/make_msix.ps1 -Exe <path to the built .exe> -Version 1.2.7 -IdentityName <...> `
#       -Publisher "CN=..." -PublisherDisplayName "..." -Out <folder>
#
# Writes AlphavitoAcademy_<version>_x64.msix (unsigned: upload this one to Partner Center, which signs
# it) and, with -TestSign, AlphavitoAcademy_<version>_x64_test.msix signed with a throwaway certificate
# for trying the package on a computer before it is in the Store.
param(
  [Parameter(Mandatory)] [string] $Exe,
  [Parameter(Mandatory)] [string] $Version,
  [Parameter(Mandatory)] [string] $IdentityName,
  [Parameter(Mandatory)] [string] $Publisher,
  [Parameter(Mandatory)] [string] $PublisherDisplayName,
  [Parameter(Mandatory)] [string] $Out,
  [switch] $TestSign
)
$ErrorActionPreference = "Stop"
if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw "Version must look like 1.2.7" }
if ($Publisher -notmatch '^CN=') { throw "Publisher must start with CN= (copy it from Partner Center)" }

$sdk = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\makeappx.exe" | Sort-Object FullName -Descending | Select-Object -First 1
if (-not $sdk) { throw "makeappx.exe not found: install the Windows SDK" }
$bin = $sdk.DirectoryName

$root = Split-Path -Parent $PSScriptRoot
$layout = Join-Path $Out "layout"
Remove-Item -Recurse -Force $layout -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force (Join-Path $layout "Assets") | Out-Null

Copy-Item $Exe (Join-Path $layout "Alphavito Academy.exe")
python (Join-Path $root "scripts/make_store_assets.py") (Join-Path $root "app-icon.png") (Join-Path $layout "Assets")
if ($LASTEXITCODE) { throw "Store pictures failed" }

$esc = { param($s) [Security.SecurityElement]::Escape($s) }
$m = Get-Content (Join-Path $root "store/AppxManifest.template.xml") -Raw
$m = $m.Replace("{{IDENTITY_NAME}}", (& $esc $IdentityName)).Replace("{{PUBLISHER}}", (& $esc $Publisher))
$m = $m.Replace("{{PUBLISHER_DISPLAY_NAME}}", (& $esc $PublisherDisplayName)).Replace("{{VERSION}}", "$Version.0")
Set-Content (Join-Path $layout "AppxManifest.xml") $m -Encoding UTF8

$pkg = Join-Path $Out "AlphavitoAcademy_${Version}_x64.msix"
& "$bin\makeappx.exe" pack /o /d $layout /p $pkg
if ($LASTEXITCODE) { throw "makeappx failed" }
Write-Host "Store package: $pkg"

if ($TestSign) {
  # A throwaway certificate whose name matches the package's publisher, as Windows requires.
  $cert = New-SelfSignedCertificate -Type Custom -Subject $Publisher -KeyUsage DigitalSignature `
    -FriendlyName "Alphavito Academy Store test" -CertStoreLocation "Cert:\CurrentUser\My" `
    -TextExtension @("2.5.29.37={text}1.3.6.1.5.5.7.3.3", "2.5.29.19={text}")
  $pfx = Join-Path ([IO.Path]::GetTempPath()) "store-test.pfx"
  $pw = ConvertTo-SecureString -String "store-test" -Force -AsPlainText
  Export-PfxCertificate -Cert $cert -FilePath $pfx -Password $pw | Out-Null
  Export-Certificate -Cert $cert -FilePath (Join-Path $Out "AlphavitoAcademy_store_test.cer") | Out-Null
  $test = Join-Path $Out "AlphavitoAcademy_${Version}_x64_test.msix"
  Copy-Item $pkg $test
  & "$bin\signtool.exe" sign /fd SHA256 /f $pfx /p "store-test" $test
  if ($LASTEXITCODE) { throw "Test signing failed" }
  Remove-Item $pfx
  Write-Host "Test package: $test"
}
