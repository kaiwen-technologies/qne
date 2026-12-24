<# Memory of the whole process tree with N idle modules, as frames or as webviews. #>
param([string]$Exe = "$PSScriptRoot\target\release\module-isolation-spike.exe", [int[]]$Counts = @(0, 1, 5, 10), [int]$Settle = 12)
$meter = "$PSScriptRoot\..\..\scripts\measure-process-tree.ps1"
$work = Join-Path $env:TEMP "qne-hold-$PID"; New-Item -ItemType Directory $work | Out-Null
foreach ($mode in 'iframe', 'webview') {
    foreach ($n in $Counts) {
        $p = Start-Process $Exe "$mode `"$work\$mode-$n.json`" netblock nortc hold:$n" -PassThru -RedirectStandardOutput "$work\$mode-$n.log"
        Start-Sleep $Settle
        $ready = [bool](Select-String -Quiet -Pattern '^holding' "$work\$mode-$n.log")
        $m = & $meter -ProcessId $p.Id -SampleSeconds 5 | ConvertFrom-Json
        "$mode modules=$n ready=$ready processes=$($m.processes) privateWS=$($m.privateWorkingSetMB)MB commit=$($m.commitMB)MB cpu=$($m.cpuPercentOfMachine)%"
        Stop-Process -Id $p.Id
    }
}
