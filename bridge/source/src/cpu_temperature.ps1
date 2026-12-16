# Read existing sensor providers only. Never start a driver or monitoring application.
$cpuTemperature = $null
if ($collectCpuTemp) {
    foreach ($mapName in @('Local\CoreTempMappingObjectEx','Local\CoreTempMappingObject','Global\CoreTempMappingObjectEx','Global\CoreTempMappingObject')) {
        $map = $null; $view = $null; $reader = $null
        try {
            $map = [System.IO.MemoryMappedFiles.MemoryMappedFile]::OpenExisting($mapName, [System.IO.MemoryMappedFiles.MemoryMappedFileRights]::Read)
            $view = $map.CreateViewStream(0, 2686, [System.IO.MemoryMappedFiles.MemoryMappedFileAccess]::Read)
            $reader = New-Object System.IO.BinaryReader($view)
            $view.Position = 1536
            $cores = $reader.ReadUInt32(); $cpus = $reader.ReadUInt32()
            $view.Position = 2684
            $fahrenheit = $reader.ReadByte(); $delta = $reader.ReadByte()
            if ($cores -gt 0 -and $cpus -gt 0 -and $cpus -le 128 -and $cores -le 256 -and ([long]$cores * $cpus) -le 256 -and $fahrenheit -le 1 -and $delta -le 1) {
                $best = $null
                for ($i = 0; $i -lt ($cores * $cpus); $i++) {
                    $view.Position = 1536 + 8 + 4 * $i
                    $v = $reader.ReadSingle()
                    if ($delta) {
                        $view.Position = 1024 + 4 * [int][Math]::Floor($i / $cores)
                        $limit = $reader.ReadUInt32()
                        if (!$limit -or $v -lt 0) { continue }
                        $v = $limit - $v
                    } elseif ($v -eq 0) { continue }
                    if ($fahrenheit) { $v = ($v - 32) * 5 / 9 }
                    if ($v -ge 0 -and $v -le 150 -and ($null -eq $best -or $v -gt $best)) { $best = $v }
                }
                if ($null -ne $best) { $cpuTemperature = [Math]::Round($best, 1) }
            }
        } catch {} finally {
            if ($reader) { $reader.Dispose() }
            if ($view) { $view.Dispose() }
            if ($map) { $map.Dispose() }
        }
        if ($null -ne $cpuTemperature) { break }
    }
    if ($null -eq $cpuTemperature) {
        foreach ($ns in @('root\LibreHardwareMonitor','root\OpenHardwareMonitor')) {
            try {
                $sensors = Get-CimInstance -Namespace $ns -ClassName Sensor -Filter "SensorType='Temperature'" -ErrorAction Stop
                $candidates = @($sensors | Where-Object {
                    $_.Identifier -match '^/(intelcpu|amdcpu|cpu)/' -and
                    $_.Name -match '(?i)(package|tctl|tdie)' -and
                    $null -ne $_.Value -and $_.Value -ge 0 -and $_.Value -le 150
                } | Sort-Object @{Expression={if ($_.Name -match '(?i)tdie') { 0 } elseif ($_.Name -match '(?i)tctl') { 1 } else { 2 }}})
                if ($candidates.Count) {
                    $cpuTemperature = [Math]::Round([double]($candidates | Measure-Object -Property Value -Maximum).Maximum, 1)
                    break
                }
            } catch {}
        }
    }
}
