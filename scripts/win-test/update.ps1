# TEST BRANCH ONLY. Installs a published version, opens it as a student does, and watches it update itself.
param([string]$From, [string]$Mode = "quiet", [int]$Opens = 2)
$ErrorActionPreference = 'Continue'; $start = Get-Date
$dl = "https://github.com/abdallahmmabdelrahman-ops/alphavito-academy-app/releases/download/v$From/Alphavito.Academy_${From}_x64-setup.exe"
if (-not (Test-Path setup.exe)) { Invoke-WebRequest $dl -OutFile setup.exe }
function Ver { $r = Get-ItemProperty HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*, HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*, HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\* -EA SilentlyContinue | ? DisplayName -like 'Alphavito*'; ($r | % { "$($_.DisplayVersion)@$($_.InstallLocation)" }) -join ';' }
function Procs { (Get-CimInstance Win32_Process | ? { $_.Name -match 'alphavito' -or $_.Name -match 'setup' -or $_.Name -eq 'consent.exe' } | % { "$($_.Name)[$($_.ProcessId)<$($_.ParentProcessId)] $($_.CommandLine)" }) -join ' || ' }
"UAC: EnableLUA=$((Get-ItemProperty HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System).EnableLUA) ConsentPromptBehaviorAdmin=$((Get-ItemProperty HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System).ConsentPromptBehaviorAdmin) OS=$((Get-CimInstance Win32_OperatingSystem).Caption) user=$(whoami)"
$p = Start-Process .\setup.exe '/S' -PassThru -Wait; "INSTALL $From exit $($p.ExitCode) -> $(Ver)"
$exe = @("$env:ProgramFiles\Alphavito Academy\alphavito-academy.exe", "$env:LOCALAPPDATA\Alphavito Academy\alphavito-academy.exe") | ? { Test-Path $_ } | select -First 1
"EXE $exe $((Get-Item $exe).VersionInfo.FileVersion)"
$pol = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System'
if ($Mode -in 'allowed','killed') { Set-ItemProperty $pol ConsentPromptBehaviorAdmin 0 }  # as if Yes were always chosen
if ($Mode -in 'noanswer','ok','yes','standard') { Set-ItemProperty $pol ConsentPromptBehaviorAdmin 5; Set-ItemProperty $pol PromptOnSecureDesktop 0 }  # an ordinary PC: Windows asks; on this desktop so that it can be seen
if ($Mode -eq 'denyuser') { Set-ItemProperty $pol ConsentPromptBehaviorUser 0 }  # company rule: no permission question, just no
if ($Mode -eq 'blocktemp') {  # company rule: nothing may start from the temporary folder
  Set-ItemProperty $pol ConsentPromptBehaviorAdmin 5; Set-ItemProperty $pol PromptOnSecureDesktop 0
  $c = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\Safer\CodeIdentifiers'; New-Item "$c\0\Paths\{11111111-2222-3333-4444-555555555555}" -Force | Out-Null
  Set-ItemProperty $c DefaultLevel 0x40000 -Type DWord; Set-ItemProperty $c TransparentEnabled 1 -Type DWord; Set-ItemProperty $c PolicyScope 0 -Type DWord; Set-ItemProperty $c ExecutableTypes @('EXE') -Type MultiString
  Set-ItemProperty "$c\0\Paths\{11111111-2222-3333-4444-555555555555}" ItemData 'C:\Users\student\AppData\Local\Temp\*'; Set-ItemProperty "$c\0\Paths\{11111111-2222-3333-4444-555555555555}" SaferFlags 0 -Type DWord }
if ($Mode -eq 'killed') { Start-Process pwsh '-NoProfile -Command "while(1){ Get-Process | ? { $_.Name -like ''Alphavito Academy* setup'' -or $_.Name -eq ''Alphavito Academy setup'' } | Stop-Process -Force -EA SilentlyContinue; Start-Sleep -Milliseconds 150 }"' -WindowStyle Hidden }  # security software that stops the setup
if ($Mode -eq 'sac') {  # like Smart App Control: Windows' code integrity refuses programs from the student's folders
  Set-ItemProperty $pol ConsentPromptBehaviorAdmin 0
  $x = "$env:RUNNER_TEMP\deny.xml"; $m = "$env:RUNNER_TEMP\pol.xml"
  Copy-Item C:\Windows\schemas\CodeIntegrity\ExamplePolicies\AllowAll.xml "$env:RUNNER_TEMP\all.xml"; attrib -r "$env:RUNNER_TEMP\all.xml"; icacls "$env:RUNNER_TEMP\all.xml" /grant "Everyone:F" | Out-Null
  powershell -NoProfile -Command "`$r = New-CIPolicyRule -Deny -FilePathRule 'C:\Users\student\AppData\Local\Temp\*'; New-CIPolicy -MultiplePolicyFormat -FilePath '$x' -Rules `$r -UserPEs; Merge-CIPolicy -OutputFilePath '$m' -PolicyPaths '$env:RUNNER_TEMP\all.xml','$x' | Out-Null; Set-CIPolicyIdInfo -FilePath '$m' -PolicyName avtest -ResetPolicyID; Set-RuleOption -FilePath '$m' -Option 0; Set-RuleOption -FilePath '$m' -Option 18; Set-RuleOption -FilePath '$m' -Option 3 -Delete; Set-RuleOption -FilePath '$m' -Option 6; ConvertFrom-CIPolicy '$m' '$env:RUNNER_TEMP\pol.cip'"
  CiTool.exe --update-policy "$env:RUNNER_TEMP\pol.cip" -json | Select -First 5 }
"whoami sid: $((whoami /user /fo csv | ConvertFrom-Csv).SID)"
$pw = 'Av!' + [guid]::NewGuid().ToString('N').Substring(0, 14); $sec = ConvertTo-SecureString $pw -AsPlainText -Force
New-LocalUser student -Password $sec | Out-Null; if ($Mode -notin 'standard','denyuser') { Add-LocalGroupMember Administrators student }; Add-LocalGroupMember Users student -EA SilentlyContinue
$cred = New-Object Management.Automation.PSCredential("$env:COMPUTERNAME\student", $sec)
Start-Process cmd.exe '/c exit' -Credential $cred -LoadUserProfile -WorkingDirectory C:\ -Wait; sleep 3; "profile: $(Test-Path C:\Users\student\AppData\Local)"
function Open-App([string]$File, [string]$Arg = '') {  # with the student's own folders, as at a normal sign-in
  Set-Content C:\Users\Public\open.cmd "@echo off`r`nset USERPROFILE=C:\Users\student`r`nset LOCALAPPDATA=C:\Users\student\AppData\Local`r`nset APPDATA=C:\Users\student\AppData\Roaming`r`nset TEMP=C:\Users\student\AppData\Local\Temp`r`nset TMP=C:\Users\student\AppData\Local\Temp`r`nset USERNAME=student`r`nmkdir %TEMP% 2>nul`r`nstart `"`" `"$File`" $Arg`r`n"
  Start-Process cmd.exe '/c C:\Users\Public\open.cmd' -Credential $cred -LoadUserProfile -WorkingDirectory C:\ -WindowStyle Hidden }
function Open-App-Old([string]$File, [string]$Arg = '') {  # as an ordinary student starts it: without administrator rights
  $a = if ($Arg) { New-ScheduledTaskAction -Execute $File -Argument $Arg } else { New-ScheduledTaskAction -Execute $File }
  Register-ScheduledTask -TaskName av -Force -Action $a -Principal (New-ScheduledTaskPrincipal -UserId (whoami) -LogonType Interactive -RunLevel Limited) -Settings (New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries) | Out-Null
  Start-ScheduledTask av }
$sig = '[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow(); [DllImport("user32.dll")] public static extern int GetWindowThreadProcessId(IntPtr h, out int p); [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, System.Text.StringBuilder s, int n);'
Add-Type -MemberDefinition $sig -Name W -Namespace U
function Front { $p = 0; $h = [U.W]::GetForegroundWindow(); [void][U.W]::GetWindowThreadProcessId($h, [ref]$p); $b = New-Object Text.StringBuilder 200; [void][U.W]::GetWindowText($h, $b, 200); "$((Get-Process -Id $p -EA SilentlyContinue).Name):'$b'" }
function Level { Get-Process alphavito-academy -EA SilentlyContinue | % { $o = whoami /groups > $null; "pid $($_.Id)" } }
if ($Mode -eq 'over') { "---- the new setup file is run by hand over $From"; Invoke-WebRequest ($dl -replace [regex]::Escape($From), '1.2.7') -OutFile "C:\Users\Public\new-setup.exe"; Open-App "C:\Users\Public\new-setup.exe" '/P'; sleep 25; "AFTER SETUP $(Ver)"; $Opens = 2 }
if ($Mode -in 'stuck','stucksame') {  # the real Windows setting: the question comes on its own dimmed screen. Then the setup is run by hand.
  Set-ItemProperty $pol ConsentPromptBehaviorAdmin 5; Set-ItemProperty $pol PromptOnSecureDesktop $(if ($Mode -eq 'stuck') { 1 } else { 0 })
  Invoke-WebRequest ($dl -replace [regex]::Escape($From), '1.2.7') -OutFile "C:\Users\Public\new-setup.exe"
  function Look([string]$n) { "LOOK $n : $(Ver) | front=$(Front) | $((Get-CimInstance Win32_Process | ? { $_.Name -match 'alphavito|setup|installer' -or $_.Name -eq 'consent.exe' } | % { "$($_.Name)[$($_.ProcessId)] $($_.CreationDate.ToString('HH:mm:ss'))" }) -join ' || ')"; python scripts/android-test/shot.py "$n" 640 }
  "---- setup by hand, nothing else open"; Open-App "C:\Users\Public\new-setup.exe"; sleep 10; Look "clean"
  Get-Process consent -EA SilentlyContinue | Stop-Process -Force; sleep 3; Look "clean-answered-no"
  foreach ($k in 1..2) { "---- old app opened, time $k"; Open-App $exe; sleep 15; Look "old$k" }
  "---- setup by hand while the old question waits"; Open-App "C:\Users\Public\new-setup.exe"; sleep 15; Look "hand-1"; sleep 20; Look "hand-2"
  "---- everything ended, as after a restart; setup by hand"; Get-Process consent, alphavito-academy, new-setup -EA SilentlyContinue | Stop-Process -Force; sleep 5; Look "ended"; Open-App "C:\Users\Public\new-setup.exe"; sleep 12; Look "hand-after"
  $Opens = 0
}
for ($o = 1; $o -le $Opens; $o++) {
  "---- OPEN $o"; if (-not (Get-Process alphavito-academy -EA SilentlyContinue)) { Open-App $exe } else { "still open from before: closing it"; Stop-Process -Name alphavito-academy -Force; sleep 3; Open-App $exe }
  $last = ''; $said = $false
  for ($t = 0; $t -lt $(if ($Mode -in "xx") { 165 } else { 75 }); $t += 3) { sleep 3; $hp = Get-Process | ? { $_.Name -match '-installer$|setup$|^update' -and $_.MainWindowTitle -eq 'Alphavito Academy' } | select -First 1
    if ($hp -and $Mode -ne 'noanswer' -and -not $said) { python scripts/android-test/shot.py "message$o" 800; "MESSAGE in front: $(Front) from $($hp.Name)"; $ws = New-Object -ComObject WScript.Shell; [void]$ws.AppActivate($hp.Id); sleep 1; $ws.SendKeys('{ENTER}'); $said = $true; sleep 2 }
    $n = "$(Ver) | front=$(Front) | $(Procs)";
    if ($Mode -eq 'yes' -and -not $said -and (Get-Process consent -EA SilentlyContinue)) { python scripts/android-test/shot.py "ask$o" 800; sleep 1; $ws = New-Object -ComObject WScript.Shell; [void]$ws.AppActivate((Get-Process consent)[0].Id); sleep 1; $ws.SendKeys('%y'); $said = $true; "answered Yes; front=$(Front)" } if ($n -ne $last) { "t=$($t+3)s $n"; $last = $n; python scripts/android-test/shot.py "open$o-$($t+3)" 640 } }
  "FRONT AT END: $(Front)"; "AFTER OPEN $o : version $(Ver) file $((Get-Item $exe).VersionInfo.FileVersion) running $([bool](Get-Process alphavito-academy -EA SilentlyContinue))"; python scripts/android-test/shot.py "open$o-end" 700
}
Get-WinEvent -FilterHashtable @{LogName='Application'; StartTime=$start; Level=1,2,3} -EA SilentlyContinue | ? { $_.Message -match 'alphavito|setup' -or $_.ProviderName -match 'SoftwareRestriction' } | select -First 12 | % { "EVENT $($_.TimeCreated) $($_.ProviderName) $($_.Message -replace '\s+',' ')".Substring(0, [Math]::Min(900, "EVENT $($_.TimeCreated) $($_.ProviderName) $($_.Message -replace '\s+',' ')".Length)) }
Get-ChildItem $env:TEMP -Filter 'alphavito*' | % { "TEMP $($_.FullName)" }
if ($Mode -eq 'sac') { Get-WinEvent -FilterHashtable @{LogName='Microsoft-Windows-CodeIntegrity/Operational'; StartTime=$start} -EA SilentlyContinue | ? { $_.Id -in 3077, 3033 } | select -First 4 | % { "EVENT $($_.Id) $(($_.Message -replace '\s+',' ').Substring(0, 330))" } }
