# TEST BRANCH ONLY. Installs a published version, opens it as a student does, and watches it update itself.
param([string]$From, [int]$Opens = 3)
$ErrorActionPreference = 'Continue'; $start = Get-Date
$dl = "https://github.com/abdallahmmabdelrahman-ops/alphavito-academy-downloads/releases/download/v$From/Alphavito.Academy_${From}_x64-setup.exe"
Invoke-WebRequest $dl -OutFile setup.exe
function Ver { $r = Get-ItemProperty HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*, HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*, HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\* -EA SilentlyContinue | ? DisplayName -like 'Alphavito*'; ($r | % { "$($_.DisplayVersion)@$($_.InstallLocation)" }) -join ';' }
function Procs { (Get-CimInstance Win32_Process | ? { $_.Name -match 'alphavito' -or $_.Name -match 'setup' -or $_.Name -eq 'consent.exe' } | % { "$($_.Name)[$($_.ProcessId)<$($_.ParentProcessId)] $($_.CommandLine)" }) -join ' || ' }
"UAC: EnableLUA=$((Get-ItemProperty HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System).EnableLUA) ConsentPromptBehaviorAdmin=$((Get-ItemProperty HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System).ConsentPromptBehaviorAdmin) OS=$((Get-CimInstance Win32_OperatingSystem).Caption) user=$(whoami)"
$p = Start-Process .\setup.exe '/S' -PassThru -Wait; "INSTALL $From exit $($p.ExitCode) -> $(Ver)"
$exe = @("$env:ProgramFiles\Alphavito Academy\alphavito-academy.exe", "$env:LOCALAPPDATA\Alphavito Academy\alphavito-academy.exe") | ? { Test-Path $_ } | select -First 1
"EXE $exe $((Get-Item $exe).VersionInfo.FileVersion)"
for ($o = 1; $o -le $Opens; $o++) {
  "---- OPEN $o"; if (-not (Get-Process alphavito-academy -EA SilentlyContinue)) { Start-Process explorer.exe "`"$exe`"" } else { "still open from before: closing it"; Stop-Process -Name alphavito-academy -Force; sleep 3; Start-Process explorer.exe "`"$exe`"" }
  $last = ''
  for ($t = 0; $t -lt 90; $t += 3) { sleep 3; $n = "$(Ver) | $(Procs)"; if ($n -ne $last) { "t=$($t+3)s $n"; $last = $n; python scripts/android-test/shot.py "open$o-$($t+3)" 560 } }
  "AFTER OPEN $o : version $(Ver) file $((Get-Item $exe).VersionInfo.FileVersion) running $([bool](Get-Process alphavito-academy -EA SilentlyContinue))"; python scripts/android-test/shot.py "open$o-end" 700
}
Get-WinEvent -FilterHashtable @{LogName='Application'; StartTime=$start; Level=1,2,3} -EA SilentlyContinue | ? { $_.Message -match 'alphavito|setup' } | select -First 12 | % { "EVENT $($_.TimeCreated) $($_.ProviderName) $($_.Message -replace '\s+',' ')".Substring(0, [Math]::Min(900, "EVENT $($_.TimeCreated) $($_.ProviderName) $($_.Message -replace '\s+',' ')".Length)) }
Get-ChildItem $env:TEMP -Filter 'alphavito*' | % { "TEMP $($_.FullName)" }
