param(
    [string]$DaozaiExe,
    [string]$DesktopDirectory,
    [switch]$Guide
)

$ErrorActionPreference = 'Stop'
$env:PSModulePath = [System.IO.Path]::Combine($PSHOME, 'Modules')

if ($Guide -and !$DaozaiExe) {
    $running=@(Get-Process -Name daozai -ErrorAction SilentlyContinue | Where-Object { $_.SessionId -eq [Diagnostics.Process]::GetCurrentProcess().SessionId -and $_.Path } | Select-Object -ExpandProperty Path -Unique)
    if ($running.Count -eq 1) { $DaozaiExe=$running[0] }
}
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
$version=(Get-Item -LiteralPath $app).VersionInfo
$folder=if ($version.FileMajorPart -eq 0 -and $version.FileMinorPart -eq 6 -and $version.FileBuildPart -le 74) {'compatible-0.6.74'}else{'plugin'}
$sourcePlugin = Join-Path $PSScriptRoot $folder
if (!(Test-Path -LiteralPath $sourcePlugin)) {
    $preview=if ($folder -eq 'plugin') {'plugins\personal.compute-monitor'} else {'personal-compatible'}
    $sourcePlugin=Join-Path $PSScriptRoot $preview
}
foreach ($path in @($sourceExe, (Join-Path $sourcePlugin 'plugin.json'), (Join-Path $sourcePlugin 'main.js'), (Join-Path $sourcePlugin 'cover.png'))) {
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { throw '安装包不完整，请重新解压。' }
}

$destination = Join-Path $env:LOCALAPPDATA 'DaozaiRemoteMonitor'
$plugin = Join-Path $destination 'plugin'
$collector = Join-Path $destination 'daozai-compute-collector.exe'
$linkPath = Join-Path $desktop '岛仔（远端监控）.lnk'
if($Guide) {
    $prior=Join-Path $env:APPDATA 'Daozai\local-plugins\local-personal.compute-monitor.json'
    if(Test-Path -LiteralPath $prior){
        $active=@(Get-Process -Name daozai-compute-collector -ErrorAction SilentlyContinue | Where-Object { $_.SessionId -eq [Diagnostics.Process]::GetCurrentProcess().SessionId -and $_.Path })
        if($active.Count -eq 1 -and $active[0].Path -ne $collector) {
            Write-Host '已有独立安装的采集器正在运行。未替换文件或快捷方式。'
            & (Join-Path $PSScriptRoot 'guide.ps1') -DataDir (Join-Path $env:APPDATA 'Daozai') -Manifest (Join-Path $sourcePlugin 'plugin.json') -App $app -Collector $collector -ExistingOnly
            return
        }
    }
}
# WScript.Shell may narrow the .lnk path to the Windows ANSI code page.
# Use the Unicode shell interface for both the path and the launch arguments.
if (-not ('RemoteMonitorLink' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Runtime.InteropServices.ComTypes;
using System.Text;

public static class RemoteMonitorLink {
    [ComImport, Guid("00021401-0000-0000-C000-000000000046")]
    private class ShellLink {}

    [ComImport, InterfaceType(ComInterfaceType.InterfaceIsIUnknown),
     Guid("000214F9-0000-0000-C000-000000000046")]
    private interface IShellLinkW {
        void GetPath([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder path, int size, IntPtr info, int flags);
        void GetIDList(out IntPtr id);
        void SetIDList(IntPtr id);
        void GetDescription([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder text, int size);
        void SetDescription([MarshalAs(UnmanagedType.LPWStr)] string text);
        void GetWorkingDirectory([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder path, int size);
        void SetWorkingDirectory([MarshalAs(UnmanagedType.LPWStr)] string path);
        void GetArguments([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder text, int size);
        void SetArguments([MarshalAs(UnmanagedType.LPWStr)] string text);
        void GetHotkey(out short key);
        void SetHotkey(short key);
        void GetShowCmd(out int cmd);
        void SetShowCmd(int cmd);
        void GetIconLocation([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder path, int size, out int index);
        void SetIconLocation([MarshalAs(UnmanagedType.LPWStr)] string path, int index);
        void SetRelativePath([MarshalAs(UnmanagedType.LPWStr)] string path, int reserved);
        void Resolve(IntPtr window, int flags);
        void SetPath([MarshalAs(UnmanagedType.LPWStr)] string path);
    }

    public static string Target(string file) {
        var link = (IShellLinkW)new ShellLink();
        try {
            ((IPersistFile)link).Load(file, 0);
            var path = new StringBuilder(32768);
            link.GetPath(path, path.Capacity, IntPtr.Zero, 0);
            return path.ToString();
        } finally { Marshal.ReleaseComObject(link); }
    }

    public static void Save(string file, string collector, string app) {
        var link = (IShellLinkW)new ShellLink();
        try {
            link.SetPath(collector);
            link.SetArguments("--app \"" + app + "\"");
            link.SetWorkingDirectory(System.IO.Path.GetDirectoryName(collector));
            link.SetIconLocation(app, 0);
            link.SetDescription("启动岛仔及远端监控采集器");
            ((IPersistFile)link).Save(file, true);
        } finally { Marshal.ReleaseComObject(link); }
    }
}
'@
}
if (Test-Path -LiteralPath $linkPath) {
    $existing = [RemoteMonitorLink]::Target($linkPath)
    if (-not [string]::Equals($existing, $collector, [StringComparison]::OrdinalIgnoreCase)) {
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

[RemoteMonitorLink]::Save($linkPath, $collector, $app)
if (!$Guide) {
Write-Host '文件与启动快捷方式已准备好。'
Write-Host ('插件清单：' + (Join-Path $plugin 'plugin.json'))
Write-Host ('授权文件：' + $status)
Write-Host '请继续按照 README 中的步骤，在岛仔中安装并授权本地插件。'
}
if (-not (Test-Path -LiteralPath (Join-Path $env:SystemRoot 'System32\VCRUNTIME140.dll') -PathType Leaf)) {
    Write-Warning '可能需要安装微软 Visual C++ x64 运行库；下载地址见 README。'
}

if ($Guide) {
    & (Join-Path $PSScriptRoot 'guide.ps1') -DataDir $dataDir -Manifest (Join-Path $plugin 'plugin.json') -App $app -Collector $collector
}
