# Read Windows counters only. Neither player is launched or controlled.
param(
    [ValidateRange(1,120)][int] $Samples = 1,
    [ValidateRange(1,60)][int] $IntervalSeconds = 5,
    [switch] $CompareQQMusic
)
$ErrorActionPreference = 'Stop'
$players = @('Windnote.exe')
if ($CompareQQMusic) { $players += 'QQMusic.exe' }

function Get-PlayerProcessTree {
    param([object[]] $Rows, [string] $Name)
    # Seed all instances, including same-name renderer processes, exactly once.
    $ids = @($Rows | Where-Object { $_.Name -eq $Name } | Select-Object -ExpandProperty ProcessId)
    if (!$ids.Count) { return }
    do {
        $previous = $ids.Count
        $ids += @($Rows | Where-Object {
            $_.ParentProcessId -in $ids -and $_.ProcessId -notin $ids -and $_.Name -notin $players
        } | Select-Object -ExpandProperty ProcessId)
    } while ($ids.Count -gt $previous)
    $Rows | Where-Object { $_.ProcessId -in $ids }
}

for ($sample = 0; $sample -lt $Samples; $sample++) {
    if ($sample -gt 0) { Start-Sleep -Seconds $IntervalSeconds }
    $query = @{ClassName = 'Win32_Process'; Property = @('Name','ProcessId','ParentProcessId','PrivatePageCount')}
    if (!$CompareQQMusic) { $query.Filter = "Name='Windnote.exe' OR Name='msedgewebview2.exe'" }
    $rows = @(Get-CimInstance @query)
    $groups = [ordered]@{}
    foreach ($player in $players) {
        $members = @(Get-PlayerProcessTree -Rows $rows -Name $player)
        if ($members.Count) { $groups[$player] = $members }
        elseif ($sample -eq 0) { Write-Warning "$player is not running." }
    }
    if (!$groups.Count) { break }
    # A single counter snapshot keeps both players on the same sampling clock.
    $filter = ($groups.Values | ForEach-Object { foreach ($row in $_) { "IDProcess=$($row.ProcessId)" } }) -join ' OR '
    $counters = @(Get-CimInstance -ClassName Win32_PerfFormattedData_PerfProc_Process -Filter $filter -Property IDProcess,WorkingSetPrivate)
    $time = Get-Date -Format 'HH:mm:ss'
    foreach ($player in $groups.Keys) {
        $members = $groups[$player]
        $ids = $members.ProcessId
        $usage = @($counters | Where-Object { $_.IDProcess -in $ids })
        if ($usage.Count -ne $members.Count) {
            Write-Warning "Incomplete counters for $player. Skipping this result."
            continue
        }
        $commit = ($members | Measure-Object -Property PrivatePageCount -Sum).Sum
        $working = ($usage | Measure-Object -Property WorkingSetPrivate -Sum).Sum
        [PSCustomObject]@{
            Time = $time
            Player = $player
            Processes = $members.Count
            PrivateWorkingSetMiB = [math]::Round($working / 1MB, 1)
            PrivateCommitMiB = [math]::Round($commit / 1MB, 1)
        }
    }
}
