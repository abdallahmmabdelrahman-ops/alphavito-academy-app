# Makes the update file that installed Windows apps download, from a signed setup file, and points
# latest.json of a release at it. The website keeps offering the setup file itself.
# The update file holds that setup and asks for the permission in front of everything else, so that
# apps up to 1.2.3 can update too (see update-helper/src/main.rs).
# Needs: src-tauri/icons/icon.ico, CERT_PATH, CERT_PASSWORD, TAURI_SIGNING_PRIVATE_KEY(_PASSWORD), GH_TOKEN.
param(
  [Parameter(Mandatory = $true)][string]$Setup,
  [Parameter(Mandatory = $true)][string]$Version,
  [Parameter(Mandatory = $true)][string]$Repo,
  [switch]$NoUpload
)
$ErrorActionPreference = "Stop"; $PSNativeCommandUseErrorActionPreference = $true
if (@(Get-Item $Setup).Count -ne 1) { throw "The setup file was not found" }
$env:SETUP_EXE = (Resolve-Path $Setup).Path
$env:HELPER_ICON = (Resolve-Path src-tauri/icons/icon.ico).Path
(Get-Content update-helper/Cargo.toml -Raw) -replace '(?m)^version = ".*"$', "version = `"$Version`"" | Set-Content update-helper/Cargo.toml -NoNewline
cargo build --release --manifest-path update-helper/Cargo.toml
New-Item -ItemType Directory -Force out | Out-Null
$name = "Alphavito.Academy_$($Version)_x64-update.exe"; $tag = "v$Version"
Copy-Item update-helper/target/release/alphavito-academy-update.exe "out/$name"
./scripts/sign.ps1 "out/$name"
npx tauri signer sign --app-version $Version "out/$name"
gh release download $tag --repo $Repo --pattern latest.json --dir out --clobber
$j = Get-Content out/latest.json -Raw | ConvertFrom-Json -DateKind String
if ($j.version -ne $Version) { throw "latest.json is for $($j.version)" }
$mine = @($j.platforms.PSObject.Properties | Where-Object Name -like 'windows-x86_64*')
if ($mine.Count -eq 0) { throw "latest.json has no Windows update" }
foreach ($x in $mine) {
  $x.Value.signature = (Get-Content "out/$name.sig" -Raw).Trim()
  $x.Value.url = "https://github.com/$Repo/releases/download/$tag/$name"
}
$j | ConvertTo-Json -Depth 10 | Set-Content out/latest.json
Get-Content out/latest.json
if ($NoUpload) { return }
# The file first, so that latest.json never points at a missing one.
gh release upload $tag "out/$name" "out/$name.sig" --repo $Repo --clobber
gh release upload $tag out/latest.json --repo $Repo --clobber
