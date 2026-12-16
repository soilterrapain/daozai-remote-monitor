if (-not ('DaozaiPickerNative' -as [type])) {
Add-Type -TypeDefinition @'
using System;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;

public static class DaozaiPickerNative {
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")] static extern IntPtr GetDlgItem(IntPtr h, int id);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr FindWindowEx(IntPtr p, IntPtr after, string cls, string title);
    [DllImport("user32.dll", CharSet=CharSet.Unicode, SetLastError=true)] static extern IntPtr SendMessageTimeout(IntPtr h, uint msg, IntPtr w, IntPtr l, uint flags, uint ms, out IntPtr result);
    [DllImport("user32.dll", CharSet=CharSet.Unicode, EntryPoint="SendMessageTimeoutW", SetLastError=true)] static extern IntPtr SendText(IntPtr h, uint msg, IntPtr w, string l, uint flags, uint ms, out IntPtr result);
    static string Class(IntPtr h) { var b = new StringBuilder(256); GetClassName(h,b,b.Capacity); return b.ToString(); }
    static string Title(IntPtr h) { var b = new StringBuilder(512); GetWindowText(h,b,b.Capacity); return b.ToString(); }
    static bool Same(string a,string b) { return String.Equals(a,b,StringComparison.OrdinalIgnoreCase); }
    // The public PowerShell entry point always supplies GetForegroundWindow().
    // Exposed separately so the same validation can be exercised on an isolated desktop.
    public static bool FillChecked(IntPtr h, string app, string step, string path) {
        return FillStatus(h,app,step,path,false)==1;
    }
    public static int FillStatus(IntPtr h, string app, string step, string path, bool requireForeground) {
        try {
            if (h == IntPtr.Zero || !Path.IsPathRooted(app) || !Path.IsPathRooted(path) || !File.Exists(app) || !File.Exists(path)
                || !Same(Path.GetFileName(app),"daozai.exe")) return 0;
            if (step != "plugin" && step != "file") return 0;
            if (!Same(Path.GetFileName(path),step=="plugin" ? "plugin.json" : "compute-plugin-status.json")) return 0;
            if (Class(h) != "#32770") return 0;
            string title=Title(h);
            if (step=="plugin" ? !(title=="选择本地插件的 plugin.json" || title=="Choose the local plugin.json")
                : !(title=="选择要授权读取的本地文件" || title=="Choose a local file to authorize")) return 0;
            uint pid; GetWindowThreadProcessId(h,out pid);
            using (var p=Process.GetProcessById((int)pid))
            using (var self=Process.GetCurrentProcess()) {
                if (p.SessionId != self.SessionId || !Same(Path.GetFullPath(p.MainModule.FileName),Path.GetFullPath(app))) return 0;
            }
            // Common dialog filename control (cmb13 / 0x47c).
            IntPtr combo=GetDlgItem(h,0x47c);
            if (combo==IntPtr.Zero || Class(combo)!="ComboBoxEx32") return 0;
            IntPtr inner=FindWindowEx(combo,IntPtr.Zero,"ComboBox",null);
            if (inner==IntPtr.Zero) return 0;
            IntPtr edit=FindWindowEx(inner,IntPtr.Zero,"Edit",null);
            if (edit==IntPtr.Zero) return 0;
            IntPtr length;
            if (SendMessageTimeout(edit,0x000E,IntPtr.Zero,IntPtr.Zero,3,500,out length)==IntPtr.Zero) return 0;
            if (length!=IntPtr.Zero) return 2;
            IntPtr result;
            string full=Path.GetFullPath(path);
            if (requireForeground && GetForegroundWindow()!=h) return 0;
            if (SendText(edit,0x000C,IntPtr.Zero,full,3,500,out result)==IntPtr.Zero || result==IntPtr.Zero) return 0;
            if (SendMessageTimeout(edit,0x000E,IntPtr.Zero,IntPtr.Zero,3,500,out length)==IntPtr.Zero || length.ToInt64()!=full.Length) return 0;
            return 1;
        } catch { return 0; }
    }
}

'@
}
if (-not (Get-Variable DaozaiPickerUsed -Scope Script -ErrorAction SilentlyContinue)) { $script:DaozaiPickerUsed = @{} }
function Set-DaozaiPickerName {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory)][string]$App,
        [Parameter(Mandatory)][ValidateSet('plugin','file')][string]$Step,
        [Parameter(Mandatory)][string]$Path
    )
    try {
        $window = [DaozaiPickerNative]::GetForegroundWindow()
        if ($window -eq [IntPtr]::Zero) { return $false }
        $key = $window.ToInt64().ToString()
        if ($script:DaozaiPickerUsed.ContainsKey($key)) { return $false }
        $result = [DaozaiPickerNative]::FillStatus($window, $App, $Step, $Path, $true)
        if ($result -eq 1 -or $result -eq 2) { $script:DaozaiPickerUsed[$key] = $true }
        return $result -eq 1
    } catch { return $false }
}
