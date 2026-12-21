"""Check the unmodified release in a disposable GitHub-hosted Windows VM.

The real installer and collector run here. Saved plugin settings and grants
are test inputs. No desktop clicks, remote machines or SSH keys are needed.
"""
import base64
import hashlib
import json
import os
from pathlib import Path
import socket
import subprocess as sp
import sys
import tempfile
import time
import urllib.request
import zipfile

APP = "https://github.com/Renly1994/xiaotang-daozai/releases/download/v0.6.77/Daozai-v0.6.77-windows-x64.zip"
ZIP = "https://github.com/soilterrapain/daozai-remote-monitor/releases/download/v1.2.0-installer.1/remote-monitor-1.2.0-windows-x64-installer.1.zip"
APP_HASH = "c4feae95b7595fdeb05edf330f12cb4df3747ab2bf8a742e85e3f224a13a0f0b"
ZIP_HASH = "9ece3a97b3321a9d80864f29515a2a57607c486ebc12ea165dee9b4a1dedde7d"
EXE_HASH = "c25ddb0805cca07c43747359c9a576fda1826299c13639eb94f600d93f3dd1ce"
INTERVAL = 10
QUIET = 2 * INTERVAL + 3


def report(line):
    print(line, flush=True)
    with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as out:
        print(line, file=out)
        print(file=out)


def require(ok, reason):
    if not ok:
        raise RuntimeError(reason)


def download(url, expected, folder):
    request = urllib.request.Request(url, headers={"User-Agent": "Daozai-release-check"})
    with urllib.request.urlopen(request, timeout=60) as response:
        data = response.read()
    require(hashlib.sha256(data).hexdigest() == expected, "release SHA-256 mismatch")
    archive = folder.with_suffix(".zip")
    archive.write_bytes(data)
    with zipfile.ZipFile(archive) as z:
        z.extractall(folder)


def powershell(code, env):
    # Only fixed expressions are used. File paths are passed in the environment.
    result = sp.run(["powershell.exe", "-NoProfile", "-NonInteractive", "-Command",
                     "$ErrorActionPreference='Stop'; " + code + "; exit 0"], env=env, capture_output=True,
                    timeout=45)
    require(result.returncode == 0, "Windows setup or process check failed")
    return result.stdout.decode("utf-8").strip()


def wait_for(check, seconds, failure):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        if check():
            return
        time.sleep(0.2)
    raise RuntimeError(failure)


def make_record(plugin, port):
    manifest = json.loads((plugin / "plugin.json").read_bytes())
    require(manifest["version"] == "1.2.0", "unexpected plugin")
    values = {item["key"]: item["default"] for item in manifest["settings"]}
    require(json.loads(values["hosts"]) == [], "unexpected preconfigured host")
    values.update(interval=str(INTERVAL), place_gpu="off", place_temp="off", place_vram="off",
                  hosts=json.dumps([dict(name="Local", target="本机", enabled="true"),
                                    dict(name="Probe", target="127.0.0.1", enabled="true")]),
                  ssh_options=json.dumps([dict(target="127.0.0.1", port=str(port))]))
    package = dict(manifest=manifest, source=(plugin / "main.js").read_text(encoding="utf-8"),
                   cover=base64.b64encode((plugin / "cover.png").read_bytes()).decode())
    return dict(origin=str(plugin / "plugin.json"), from_market=False, package=package,
                enabled=True, values=values, storage=None, material_granted=False)


def install(root, env):
    download(APP, APP_HASH, root / "app")
    download(ZIP, ZIP_HASH, root / "package")
    app, = (root / "app").rglob("daozai.exe")
    env.update(APPDATA=str(root / "roaming"), LOCALAPPDATA=str(root / "local"),
               DAOZAI_DATA_DIR=str(root / "roaming/Daozai"), CHECK_APP=str(app),
               CHECK_DESKTOP=str(root / "desktop"))
    for key in ("APPDATA", "LOCALAPPDATA", "CHECK_DESKTOP"):
        Path(env[key]).mkdir()
    installer = root / "package/files/install.ps1"
    env["CHECK_INSTALLER"] = str(installer)
    # Keep error locations and exception identifiers without printing user data.
    code = """
        $ErrorActionPreference = 'Stop'
        try {
            foreach ($attempt in 1,2) {
                & $env:CHECK_INSTALLER -DaozaiExe $env:CHECK_APP -DesktopDirectory $env:CHECK_DESKTOP | Out-Null
            }
        } catch {
            [Console]::WriteLine(('line {0} {1} {2:X8}' -f $_.InvocationInfo.ScriptLineNumber,
                $_.Exception.GetType().Name, $_.Exception.HResult))
            [Console]::WriteLine(($_.ScriptStackTrace -replace '[^0-9\n]', ''))
            if ($_.Exception.InnerException) {
                [Console]::WriteLine(('{0} {1:X8}' -f $_.Exception.InnerException.GetType().Name,
                    $_.Exception.InnerException.HResult))
            }
            exit 1
        }"""
    result = sp.run(["powershell.exe", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass",
                     "-Command", code], env=env, capture_output=True, timeout=45)
    if result.returncode:
        info = result.stdout.decode("ascii", "replace").strip().replace("\n", " ")
        raise RuntimeError("install.ps1 failed " + info[:160])
    folder = root / "local/DaozaiRemoteMonitor"
    exe = folder / "daozai-compute-collector.exe"
    require(hashlib.sha256(exe.read_bytes()).hexdigest() == EXE_HASH, "installed EXE mismatch")
    env["CHECK_EXE"] = str(exe)
    powershell("""
        $link = @(Get-ChildItem -LiteralPath $env:CHECK_DESKTOP -Filter *.lnk)
        if ($link.Count -ne 1) {throw 'link count'}
        $shell = New-Object -ComObject Shell.Application
        $s = $shell.NameSpace($env:CHECK_DESKTOP).ParseName($link[0].Name).GetLink
        if ($s.Path -ne $env:CHECK_EXE -or $s.Arguments -ne ('--app "'+$env:CHECK_APP+'"')) {
            throw 'shortcut mismatch'
        }""", env)
    report("PASS · 1.2.0 installer.1 ZIP, installed EXE and Daozai 0.6.77 archive verified by SHA-256. "
           "Ran install.ps1 twice without the guide and verified its shortcut.")
    return app, exe


def exercise(root, env, listener):
    app, exe = install(root, env)
    data = Path(env["DAOZAI_DATA_DIR"])
    snapshot = data / "compute-plugin-status.json"
    record = data / "local-plugins/local-personal.compute-monitor.json"
    require(snapshot.is_file() and not record.exists(), "missing initial file or unexpected grant")
    record.parent.mkdir(exist_ok=True)
    cfg = make_record(exe.parent / "plugin", listener.getsockname()[1])
    collector = None

    def save(enabled, granted):
        cfg.update(enabled=enabled, source_grant={"File": str(snapshot)} if granted else None)
        tmp = record.with_suffix(".tmp")
        tmp.write_text(json.dumps(cfg), encoding="utf-8")
        tmp.replace(record)

    # The ephemeral listener accepts and closes SSH connections before authentication.
    # It counts attempts independently of whether the snapshot changes.
    def contacts():
        count = 0
        while True:
            try:
                client, _ = listener.accept()
            except BlockingIOError:
                return count
            client.close()
            count += 1

    def check_alive():
        require(collector.poll() is None, "collector exited unexpectedly")

    def app_pid():
        return powershell("""Get-Process -Name daozai -ErrorAction SilentlyContinue |
            Where-Object { $_.Path -eq $env:CHECK_APP } | Select-Object -ExpandProperty Id""", env)

    def launch():
        nonlocal collector
        require(not app_pid(), "test host already running")
        collector = sp.Popen([exe, "--app", app], cwd=exe.parent, env=env,
                             stdout=sp.DEVNULL, stderr=sp.DEVNULL)
        wait_for(app_pid, 15, "Daozai did not start")
        check_alive()

    def stop_host():
        powershell("""Get-Process -Name daozai -ErrorAction SilentlyContinue |
            Where-Object { $_.Path -eq $env:CHECK_APP } | Stop-Process -Force""", env)

    def quiet(label, initial=False):
        start = time.monotonic()
        if not initial:
            wait_for(lambda: snapshot.read_bytes() == b"{}", 7, "snapshot not cleared")
        elapsed = time.monotonic() - start
        before = snapshot.stat().st_mtime_ns
        expected = snapshot.read_bytes()
        require(not json.loads(expected).get("hosts"), "unexpected readings")
        end = time.monotonic() + QUIET
        while time.monotonic() < end:
            check_alive()
            require(contacts() == 0, "new SSH attempt during " + label)
            require(snapshot.stat().st_mtime_ns == before and snapshot.read_bytes() == expected,
                    "unexpected snapshot update during " + label)
            time.sleep(0.2)
        require(app_pid() and not contacts(), "host exited or a new connection arrived")
        check_alive()
        status = "no readings" if initial else f"empty snapshot after {elapsed:.1f}s"
        report(f"PASS · {label} — {status}, 0 new SSH attempts and 0 writes over {QUIET}s.")

    def active(label, minimum=1):
        count = 0

        def ready():
            nonlocal count
            check_alive()
            count += contacts()
            snap = json.loads(snapshot.read_bytes())
            rows = snap.get("hosts", [])
            if len(rows) != 2 or count < minimum:
                return False
            sample = rows[0].get("sample") or {}
            return (snap.get("schema") == 1 and rows[0]["local"] and not rows[0]["failed"]
                    and 0 <= sample.get("cpu_load", -1) <= 100 and sample.get("memory_total", 0) > 0
                    and rows[1]["failed"] and abs(time.time() - snap["updated_at"]) < 10)

        wait_for(ready, 32, "missing CPU/memory or SSH positive control during " + label)
        report(f"PASS · {label} — live CPU and RAM, {count} loopback SSH connection(s).")

    try:
        save(True, False)
        launch()
        quiet("First launch without a grant", initial=True)
        save(True, True)
        active("Enabled with a matching file grant", minimum=2)
        save(True, False)
        quiet("File grant revoked")
        save(True, True)
        active("File grant restored")
        save(False, True)
        quiet("Plugin disabled with grant retained")
        saved = record.read_bytes()
        stop_host()
        require(collector.wait(timeout=35) == 0, "collector failed to exit")
        require(not contacts(), "new SSH attempt after host exit")
        report("PASS · Collector exited automatically after the test host stopped.")
        launch()
        quiet("Restarted Daozai and collector while disabled")
        require(record.read_bytes() == saved, "disabled record changed")
        save(True, True)
        active("Re-enabled after restart")
        save(False, True)
        wait_for(lambda: snapshot.read_bytes() == b"{}", 7, "final snapshot not cleared")
    finally:
        if collector is not None:
            if collector.poll() is None:
                collector.terminate()
                collector.wait(timeout=10)
            stop_host()


def main():
    require(sys.platform == "win32" and os.getenv("RUNNER_ENVIRONMENT") == "github-hosted"
            and os.getenv("GITHUB_ACTIONS") == "true", "requires a disposable hosted Windows runner")
    env = {k: v for k, v in os.environ.items() if not k.startswith(("ACTIONS_", "GITHUB_", "RUNNER_"))}
    version = powershell("$os=Get-CimInstance Win32_OperatingSystem; $os.Caption+' '+$os.Version", env)
    report(f"## Remote Monitor 1.2.0 · {version}")
    report("Disposable GitHub-hosted VM. Synthetic saved settings and file grant, real Windows "
           "readings. SSH attempts counted on loopback only, no login. Restart covers the two "
           "applications, not an OS reboot. No UI clicks or raw logs.")
    with tempfile.TemporaryDirectory(dir=os.environ["RUNNER_TEMP"]) as folder, socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        probe.listen()
        probe.setblocking(False)
        exercise(Path(folder), env, probe)


if __name__ == "__main__":
    main()
