"""Exercise the actual Daozai plugin runtime using synthetic snapshots only."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

EXE = Path(sys.argv[1]).resolve(strict=True)
MANIFEST = Path(__file__).resolve().parents[1] / "plugin.json"
NOW = 1800000000
HOST = dict(name="DEMO", local=True, detail=False, failed=False, age=0,
            sample=dict(cpu_load=22, gpu_load=48, gpu_temperature=56,
                        gpu_memory_used=2048, gpu_memory_total=8192))
FAILED = dict(HOST, failed=True, age=12)
RECOVERED = dict(HOST, name="NEW", sample=dict(HOST["sample"], cpu_load=71))


def run(folder, name, state, *, hosts=None, lag=0, source="ready", raw=None,
        contains="", excludes="", pinned=False, deadline=None, mode="all"):
    data = dict(schema=1, updated_at=NOW-lag, hosts=hosts if hosts is not None else [HOST])
    item = dict(status=source)
    if source == "ready":
        item["text"] = raw if raw is not None else json.dumps(data)
    mock = dict(now=NOW*1000, settings=dict(mode=mode), sources=dict(default=item))
    path = folder / "mock.json"
    path.write_text(json.dumps(mock), encoding="utf-8")
    result = subprocess.run([str(EXE), "--plugin-test", str(MANIFEST), "--input", str(path)],
                            env=dict(os.environ, DAOZAI_DATA_DIR=str(folder)),
                            capture_output=True, encoding="utf-8", timeout=15)
    if result.returncode:
        raise RuntimeError((name, result.stderr, result.stdout))
    out = json.loads(result.stdout.strip().splitlines()[-1])
    body = json.dumps(out.get("canvas"), ensure_ascii=False)
    status = out.get("status") or {}
    if status.get("state") != state or contains not in body or (excludes and excludes in body):
        raise AssertionError((name, out))
    if bool(out.get("pinned")) != pinned:
        raise AssertionError((name, "pinned", out))
    if deadline is not None and status.get("expires_at") != NOW+deadline:
        raise AssertionError((name, "expiry", out))
    if name == "partial":
        labels = [node["text"] for node in out["pinned"]["canvas"]["nodes"]]
        if "C71" not in labels or "C22" in labels:
            raise AssertionError(labels)
    print("PASS", name)


with tempfile.TemporaryDirectory() as directory:
    d = Path(directory)
    run(d, "first", "idle", source="unconfigured", contains="授权")
    run(d, "initial-file", "idle", raw='{"updated_at":0}', contains="等待采集器")
    run(d, "empty", "idle", hosts=[], contains="添加主机")
    run(d, "config", "idle", raw='{"invalid":true}', contains="主机名称")
    run(d, "waiting", "idle", hosts=[dict(HOST, age=None, sample=None)], contains="采集中")
    run(d, "healthy", "running", contains="C22%", pinned=True, deadline=90)
    run(d, "cached", "paused", hosts=[FAILED], contains="上次读数")
    run(d, "near-limit", "paused", hosts=[dict(FAILED, age=115)], lag=4,
        contains="C22%", deadline=1)
    run(d, "expired", "paused", hosts=[dict(FAILED, age=115)], lag=5,
        contains="已过期", excludes="C22%")
    run(d, "expired-null", "paused", hosts=[dict(FAILED, age=125, sample=None)],
        contains="已过期", excludes="上次读数")
    run(d, "no-cache", "paused", hosts=[dict(FAILED, age=None, sample=None, local=False)],
        contains="检查 SSH", excludes="上次读数")
    run(d, "partial", "paused", hosts=[FAILED, RECOVERED], contains="上次读数", pinned=True)
    run(d, "missing-file", "offline", source="offline")
    run(d, "broken-json", "offline", raw="{")
    run(d, "before-snapshot-limit", "running", lag=89, deadline=1, pinned=True)
    run(d, "snapshot-limit", "offline", lag=90, excludes="C22%")
    run(d, "recovered", "running", hosts=[RECOVERED], contains="C71%", excludes="上次读数", pinned=True)
    for preset in ("cpu", "gpu", "ram", "custom"):
        run(d, preset, "running", mode=preset, pinned=True)
    run(d, "twenty", "running", hosts=[dict(HOST, name=str(i)) for i in range(20)], pinned=True)
