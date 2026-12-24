<#
Measures a process and all its descendants, including WebView2 processes.
Private working set is physical memory not shared with others; commit is reserved
private memory. CPU is the average over the sample window as a share of the whole machine;
processes that exit during the window are not counted.
#>
param(
    [Parameter(Mandatory)][int]$ProcessId,
    [int]$SampleSeconds = 10
)
$ErrorActionPreference = 'Stop'

function Get-Tree([int]$RootId) {
    $all = Get-CimInstance Win32_Process
    $children = $all | Group-Object ParentProcessId -AsHashTable
    $byId = @{}; $all | ForEach-Object { $byId[[int]$_.ProcessId] = $_ }
    $queue = [Collections.Generic.Queue[int]]::new(); $queue.Enqueue($RootId)
    while ($queue.Count) {
        $id = $queue.Dequeue()
        if (-not $byId.ContainsKey($id)) { continue }
        $parent = $byId[$id]; $parent
        # A reused parent ID must not pull in older, unrelated processes.
        $children[[uint32]$id] | Where-Object { $_ -and $_.CreationDate -ge $parent.CreationDate -and $_.ProcessId -ne $id } |
            ForEach-Object { $queue.Enqueue([int]$_.ProcessId) }
    }
}

$first = @(Get-Tree $ProcessId)
if (-not $first) { throw "Process $ProcessId is not running" }
$clock = [Diagnostics.Stopwatch]::StartNew()
Start-Sleep -Seconds $SampleSeconds
$tree = @(Get-Tree $ProcessId)
$elapsed = $clock.Elapsed.TotalSeconds
$ids = $tree.ProcessId
$before = @{}; $first | ForEach-Object { $before[$_.ProcessId] = $_.KernelModeTime + $_.UserModeTime }
$ticks = ($tree | ForEach-Object { $_.KernelModeTime + $_.UserModeTime - [uint64]$before[$_.ProcessId] } | Measure-Object -Sum).Sum
$perf = Get-CimInstance Win32_PerfRawData_PerfProc_Process | Where-Object { $ids -contains $_.IDProcess }

[pscustomobject]@{
    processes          = $tree.Count
    privateWorkingSetMB = [math]::Round(($perf | Measure-Object WorkingSetPrivate -Sum).Sum / 1MB, 1)
    commitMB           = [math]::Round(($perf | Measure-Object PrivateBytes -Sum).Sum / 1MB, 1)
    cpuPercentOfMachine = [math]::Round($ticks / 1e7 / $elapsed / [Environment]::ProcessorCount * 100, 2)
    sampleSeconds      = [math]::Round($elapsed, 1)
    names              = ($tree | Group-Object Name | ForEach-Object { "$($_.Name) x$($_.Count)" }) -join ', '
} | ConvertTo-Json -Compress
