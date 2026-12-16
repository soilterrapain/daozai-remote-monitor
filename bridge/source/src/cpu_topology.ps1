# Return physical processor packages reported by Windows, ordered by DeviceID.
$cpus = @()
try {
    $cpus = @(Get-CimInstance Win32_Processor -ErrorAction Stop | Sort-Object DeviceID | ForEach-Object {
        if ($_.DeviceID -match '^CPU(\d+)$') {
            [ordered]@{index=[int]$Matches[1];cpu_load=if ($null -ne $_.LoadPercentage) {[int]$_.LoadPercentage} else {$null};cpu_temperature=$null}
        }
    })
} catch {}
