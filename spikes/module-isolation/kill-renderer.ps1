<# Kills the newest renderer (a module's) and checks that the shell and other modules survive. #>
param([string]$Exe = "$PSScriptRoot\target\release\module-isolation-spike.exe")
$work = Join-Path $env:TEMP "qne-kill-$PID"; New-Item -ItemType Directory $work | Out-Null
$p = Start-Process $Exe "iframe `"$work\r.json`" netblock nortc hold:3" -PassThru -RedirectStandardOutput "$work\log.txt"
Start-Sleep 12
function Renderers { Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'" | Where-Object { $_.CommandLine -like "*$work*" -and $_.CommandLine -like '*--type=renderer*' } | Sort-Object CreationDate }
$before = @(Renderers)
"ready=$([bool](Select-String -Quiet '^holding' "$work\log.txt")) renderers=$($before.Count)"
Stop-Process -Id $before[-1].ProcessId -Force
Start-Sleep 4
$p.Refresh()
$left = @(Renderers)
"after kill: hostRunning=$(-not $p.HasExited) windowResponding=$($p.Responding) renderers=$($left.Count) shellRendererAlive=$($left.ProcessId -contains $before[0].ProcessId)"
Stop-Process -Id $p.Id
