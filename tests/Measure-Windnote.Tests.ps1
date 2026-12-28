Describe 'Windows player memory counters' {
    It 'counts nested renderers once and excludes unrelated WebView2 processes' {
        Mock Get-CimInstance {
            if ($ClassName -eq 'Win32_Process') {
                foreach ($row in @(
                    @('Windnote.exe', 1, 0),
                    @('msedgewebview2.exe', 2, 1),
                    @('msedgewebview2.exe', 3, 2),
                    @('QQMusic.exe', 4, 0),
                    @('QQMusic.exe', 5, 4),
                    @('music-helper.exe', 6, 5),
                    @('media.exe', 7, 6),
                    @('unrelated.exe', 8, 0),
                    @('msedgewebview2.exe', 9, 8)
                )) {
                    [PSCustomObject]@{
                        Name = $row[0]
                        ProcessId = $row[1]
                        ParentProcessId = $row[2]
                        PrivatePageCount = $row[1] * 1MB
                    }
                }
            } else {
                if ($Filter -match 'IDProcess=[89]') { throw 'Measured an unrelated application' }
                foreach ($id in 1..9) {
                    [PSCustomObject]@{ IDProcess = $id; WorkingSetPrivate = $id * 512KB }
                }
            }
        }
        $result = @(& "$PSScriptRoot\..\scripts\Measure-Windnote.ps1" -CompareQQMusic)
        if ($result.Count -ne 2 -or $result[0].Time -ne $result[1].Time) { throw 'Different snapshots' }
        $windnote, $qq = $result
        if ($windnote.Player -ne 'Windnote.exe' -or $windnote.Processes -ne 3 -or
            $windnote.PrivateCommitMiB -ne 6 -or $windnote.PrivateWorkingSetMiB -ne 3) {
            throw 'Incorrect Windnote totals'
        }
        if ($qq.Player -ne 'QQMusic.exe' -or $qq.Processes -ne 4 -or
            $qq.PrivateCommitMiB -ne 22 -or $qq.PrivateWorkingSetMiB -ne 11) {
            throw 'Incorrect QQ Music totals'
        }
        Assert-MockCalled Get-CimInstance -Times 2 -Exactly
    }

    It 'skips the sample when a renderer disappears during measurement' {
        Mock Get-CimInstance {
            if ($ClassName -eq 'Win32_Process') {
                [PSCustomObject]@{ Name='Windnote.exe'; ProcessId=42; ParentProcessId=1; PrivatePageCount=10MB }
                [PSCustomObject]@{ Name='msedgewebview2.exe'; ProcessId=43; ParentProcessId=42; PrivatePageCount=5MB }
            } else {
                [PSCustomObject]@{ IDProcess=42; WorkingSetPrivate=3MB }
            }
        }
        $result = @(& "$PSScriptRoot\..\scripts\Measure-Windnote.ps1" 3>$null)
        if ($result.Count) { throw 'Incomplete sample was included' }
    }
}
