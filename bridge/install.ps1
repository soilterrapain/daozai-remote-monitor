param(
    [string]$DaozaiExe,
    [string]$DesktopDirectory
)

$ErrorActionPreference = 'Stop'
$env:PSModulePath = [System.IO.Path]::Combine($PSHOME, 'Modules')

if (-not $DaozaiExe) {
    Add-Type -AssemblyName System.Windows.Forms
    $dialog = New-Object System.Windows.Forms.OpenFileDialog
    $dialog.Title = '请选择岛仔程序 daozai.exe'
    $dialog.Filter = '岛仔程序 (daozai.exe)|daozai.exe|可执行程序 (*.exe)|*.exe'
    $dialog.CheckFileExists = $true
    try {
        if ($dialog.ShowDialog() -ne [System.Windows.Forms.DialogResult]::OK) {
            throw '未选择岛仔程序。'
        }
        $DaozaiExe = $dialog.FileName
    } finally {
        $dialog.Dispose()
    }
}

$app = [System.IO.Path]::GetFullPath($DaozaiExe)
if (-not (Test-Path -LiteralPath $app -PathType Leaf) -or
    -not [string]::Equals([System.IO.Path]::GetFileName($app), 'daozai.exe', [System.StringComparison]::OrdinalIgnoreCase)) {
    throw '请选择已有的 daozai.exe。'
}
if (-not $DesktopDirectory) {
    $DesktopDirectory = [Environment]::GetFolderPath('DesktopDirectory')
}
$desktop = [System.IO.Path]::GetFullPath($DesktopDirectory)
if (-not (Test-Path -LiteralPath $desktop -PathType Container)) {
    throw '找不到桌面目录。'
}

$sourceExe = Join-Path $PSScriptRoot 'daozai-compute-collector.exe'
$sourcePlugin = Join-Path $PSScriptRoot 'plugin'
foreach ($path in @($sourceExe, (Join-Path $sourcePlugin 'plugin.json'), (Join-Path $sourcePlugin 'main.js'), (Join-Path $sourcePlugin 'cover.png'))) {
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { throw '安装包不完整，请重新解压。' }
}

$destination = Join-Path $env:LOCALAPPDATA 'DaozaiRemoteMonitor'
$plugin = Join-Path $destination 'plugin'
$collector = Join-Path $destination 'daozai-compute-collector.exe'
$linkPath = Join-Path $desktop '岛仔（远端监控）.lnk'
$shell = New-Object -ComObject WScript.Shell
if (Test-Path -LiteralPath $linkPath) {
    $existing = $shell.CreateShortcut($linkPath)
    if (-not [string]::Equals($existing.TargetPath, $collector, [StringComparison]::OrdinalIgnoreCase)) {
        throw '桌面已有同名快捷方式，未覆盖。请先重命名该快捷方式。'
    }
}

New-Item -ItemType Directory -Force -Path $destination, $plugin | Out-Null
function Copy-PackageFile([string]$Source, [string]$Target) {
    if ([string]::Equals([System.IO.Path]::GetFullPath($Source), [System.IO.Path]::GetFullPath($Target), [StringComparison]::OrdinalIgnoreCase)) { return }
    if ((Test-Path -LiteralPath $Target -PathType Leaf) -and
        (Get-FileHash -LiteralPath $Source -Algorithm SHA256).Hash -eq (Get-FileHash -LiteralPath $Target -Algorithm SHA256).Hash) { return }
    Copy-Item -LiteralPath $Source -Destination $Target -Force
}
try {
    Copy-PackageFile $sourceExe $collector
    foreach ($name in @('plugin.json', 'main.js', 'cover.png')) {
        Copy-PackageFile (Join-Path $sourcePlugin $name) (Join-Path $plugin $name)
    }
} catch {
    throw ('无法复制安装文件：' + $_.Exception.Message + '。若正在更新，请关闭岛仔及其远端监控采集器后重试。')
}

$dataDir = Join-Path $env:APPDATA 'Daozai'
New-Item -ItemType Directory -Force -Path $dataDir | Out-Null
$status = Join-Path $dataDir 'compute-plugin-status.json'
if (-not (Test-Path -LiteralPath $status)) {
    [System.IO.File]::WriteAllText($status, '{"updated_at":0}', (New-Object System.Text.UTF8Encoding($false)))
}

$shortcut = $shell.CreateShortcut($linkPath)
$shortcut.TargetPath = $collector
$shortcut.Arguments = '--app "' + $app + '"'
$shortcut.WorkingDirectory = [System.IO.Path]::GetDirectoryName($app)
$shortcut.IconLocation = $app + ',0'
$shortcut.Description = '启动岛仔及远端监控采集器'
$shortcut.Save()

Write-Host '文件与启动快捷方式已准备好。'
Write-Host ('插件清单：' + (Join-Path $plugin 'plugin.json'))
Write-Host ('授权文件：' + $status)
Write-Host '请继续按照 README 中的步骤，在岛仔中安装并授权本地插件。'
if (-not (Test-Path -LiteralPath (Join-Path $env:SystemRoot 'System32\VCRUNTIME140.dll') -PathType Leaf)) {
    Write-Warning '可能需要安装微软 Visual C++ x64 运行库；下载地址见 README。'
}
