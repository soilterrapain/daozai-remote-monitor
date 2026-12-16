"""Exercise Daozai's plugin runtime with synthetic snapshots only."""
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
            sample=dict(cpu_load=22, gpu_load=48, cpu_temperature=67, gpu_temperature=56,
                        gpu_memory_used=2048, gpu_memory_total=8192,
                        memory_used=32768, memory_total=65536))
FAILED = dict(HOST, failed=True, age=12)
RECOVERED = dict(HOST, name="NEW", sample=dict(HOST["sample"], cpu_load=71))
METRICS = ("cpu", "gpu", "cpu_temp", "temp", "ram", "vram")
HEADERS = dict(cpu="CPU", gpu="GPU", cpu_temp="CPU 温度", temp="GPU 温度",
               ram="内存", vram="显存")


def placements(**kwargs):
    return dict({"place_" + k: "off" for k in METRICS},
                **{"place_" + k: v for k, v in kwargs.items()})


def run(folder, name, state, *, hosts=None, lag=0, source="ready", raw=None,
        contains="", excludes="", pinned=False, deadline=None, options=None, page=0):
    data = dict(schema=1, updated_at=NOW-lag, hosts=hosts if hosts is not None else [HOST])
    item = dict(status=source)
    if source == "ready":
        item["text"] = raw if raw is not None else json.dumps(data)
    mock = dict(now=NOW*1000, settings=options or {}, storage={"page":page},sources=dict(default=item))
    path = folder / "mock.json"
    path.write_text(json.dumps(mock), encoding="utf-8")
    result = subprocess.run([str(EXE), "--plugin-test", str(MANIFEST), "--input", str(path)],
                            env=dict(os.environ, DAOZAI_DATA_DIR=str(folder),
                                     APPDATA=str(folder / "appdata"),
                                     LOCALAPPDATA=str(folder / "local")),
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
    print("PASS", name)
    return out


def texts(nodes):
    return [n["text"] for n in nodes if "text" in n]


def headers(out):
    return texts(out["canvas"]["nodes"]) + [t for n in out["canvas"]["nodes"] for t in texts(n.get("group", []))]


def frames(out):
    canvas = out["pinned"]["canvas"]
    return canvas if isinstance(canvas, list) else [canvas]


def bar_text(out):
    return [t for frame in frames(out) for t in texts(frame["nodes"])]


with tempfile.TemporaryDirectory() as directory:
    d = Path(directory)
    first = run(d, "first", "idle", source="unconfigured", contains="授权")
    copies = [n["hit"]["copy"] for n in first["canvas"]["nodes"] if "hit" in n]
    assert copies == [r"%APPDATA%\Daozai\compute-plugin-status.json"], copies
    run(d, "initial-file", "idle", raw='{"updated_at":0}', contains="添加第一台远端电脑")
    run(d, "empty", "idle", hosts=[], contains="添加第一台远端电脑",excludes="添加本机")
    row=dict(name="自动编号",target="demo",enabled="true")
    run(d, "saved-wait", "idle",hosts=[], options={"hosts":json.dumps([row])},contains="等待采集器")
    run(d, "disabled", "idle",hosts=[],options={"hosts":json.dumps([dict(row,enabled="false")])},contains="主机均已停用")
    run(d, "config", "idle", raw='{"invalid":true}', contains="主机名称")
    run(d, "waiting", "idle", hosts=[dict(HOST, age=None, sample=None)], contains="采集中")
    run(d, "healthy", "running", contains="22%", pinned=True, deadline=90)
    run(d, "cached", "paused", hosts=[FAILED], contains="上次读数")
    run(d, "near-limit", "paused", hosts=[dict(FAILED, age=115)], lag=4,
        contains="22%", deadline=86)
    run(d, "expired", "paused", hosts=[dict(FAILED, age=115)], lag=5,
        contains="已过期", excludes="22%")
    run(d, "expired-null", "paused", hosts=[dict(FAILED, age=125, sample=None)],
        contains="已过期", excludes="上次读数")
    run(d, "no-cache", "paused", hosts=[dict(FAILED, age=None, sample=None, local=False)],
        contains="检查 SSH", excludes="上次读数")
    for issue,label in [("ssh_dns", "找不到主机"), ("ssh_auth", "登录失败"), ("ssh_trust", "核对指纹"),
                        ("ssh_timeout", "连接超时"), ("ssh_refused", "连接被拒"), ("ssh_config", "检查地址"),
                        ("ssh_duplicate", "地址重复"), ("ssh_options", "检查选项"), ("ssh_data", "没有读数")]:
        run(d,issue,"paused",hosts=[dict(FAILED,local=False,age=None,sample=None,issue=issue)],
            contains=label,excludes="上次读数")
    partial = run(d, "partial", "paused", hosts=[FAILED, RECOVERED], contains="上次读数", pinned=True)
    assert "C71" in bar_text(partial) and "C22" not in bar_text(partial)
    groups = [n for n in partial["canvas"]["nodes"][-1]["group"] if "opacity" in n]
    assert len(groups) == 2 and groups[0]["opacity"]["map"] == [0, 1] and groups[1]["opacity"]["map"] == [1, 0]
    assert partial["canvas"]["binds"]["cache0"]["countdown"]["target_at"] == NOW + 108
    run(d, "missing-file", "offline", source="offline")
    run(d, "broken-json", "offline", raw="{")
    run(d, "before-snapshot-limit", "running", lag=89, deadline=1, pinned=True)
    run(d, "snapshot-limit", "offline", lag=90, excludes="22%")
    run(d, "recovered", "running", hosts=[RECOVERED], contains="71%", excludes="上次读数", pinned=True)
    run(d, "thresholds", "idle", options=dict(usage_warn="90", usage_critical="80"), contains="阈值")
    run(d, "twenty", "running", hosts=[dict(HOST, name=str(i)) for i in range(20)], pinned=True)
    run(d, "detail-only", "running", hosts=[dict(HOST, detail=True)])

    expected_pin = dict(cpu="C22", gpu="G48", cpu_temp="C67°", temp="56°", ram="M50", vram="V25")
    for metric in METRICS:
        for place in ("off", "bar", "page", "both"):
            opts = placements(**{metric: place})
            has_page = place in ("page", "both")
            has_bar = place in ("bar", "both")
            out = run(d, metric + "-" + place, "running", options=opts, pinned=has_bar)
            assert any(t.startswith(HEADERS[metric]) for t in headers(out)) == has_page, (metric, place, headers(out))
            if has_bar:
                assert bar_text(out)[1:] == [expected_pin[metric]], (metric, place, bar_text(out))

    opts = placements(cpu="both", gpu="both", temp="both", ram="page", vram="page")
    out = run(d, "classic-bar-with-page-ram", "running", options=opts, pinned=True)
    assert all(t in headers(out) for t in ("CPU", "GPU", "GPU 温度"))
    assert any(t.startswith("内存") for t in headers(out))
    assert any(t.startswith("显存") for t in headers(out))
    assert bar_text(out)[1:] == ["56°", "C22", "G48"], bar_text(out)
    opts = placements(**{k: "both" for k in METRICS})
    out = run(d, "six-metrics", "running", options=opts, pinned=True)
    assert len(frames(out)) == 2
    assert all(any(t.startswith(HEADERS[k]) for t in headers(out)) for k in METRICS)
    assert all(t in bar_text(out) for t in ("C67°", "G56°", "M50", "V25"))
    for frame in frames(out):
        assert frame["width"] <= 156 and len(frame["nodes"]) <= 60

    run(d, "six-metrics-twenty-hosts", "running", options=opts, pinned=True,
        hosts=[dict(HOST, name="Node" + str(i)) for i in range(20)])
    opts["bar_style"] = "rings"
    out = run(d, "rings-six", "running", options=opts, pinned=True,
              hosts=[dict(HOST, name="Node" + str(i)) for i in range(3)])
    assert len(frames(out)) == 2
    for frame in frames(out):
        assert frame["width"] <= 156 and len(frame["nodes"]) <= 60
        assert any("arc" in n for n in frame["nodes"])

    opts = placements(cpu_temp="page", temp="page", ram="page", vram="page")
    missing = dict(HOST, sample=dict(HOST["sample"], cpu_temperature=None, memory_total=0))
    out = run(d, "missing-sensors", "running", hosts=[missing], options=opts)
    assert "无读数" in json.dumps(out, ensure_ascii=False)
    assert "67°" not in json.dumps(out, ensure_ascii=False)
    assert "56°" in json.dumps(out, ensure_ascii=False)

    high = dict(HOST, name="HIGH", sample=dict(HOST["sample"], gpu_load=98, cpu_temperature=90))
    low = dict(HOST, name="LOW", sample=dict(HOST["sample"], gpu_load=10, cpu_temperature=45,
                                             gpu_memory_used=1024))
    baseline = None
    for order, expected in (("list", "HIGH"), ("load", "LOW"), ("free", "LOW"),
                            ("hot", "HIGH"), ("cpu_hot", "HIGH")):
        opts = placements(**{k: "both" for k in METRICS})
        opts["order"] = order
        out = run(d, "sort-" + order, "running", hosts=[high, low], options=opts, pinned=True)
        group = out["canvas"]["nodes"][-1]["group"]
        assert texts(group)[0] == expected
        if baseline is None:
            baseline = out["pinned"]
        assert out["pinned"] == baseline, order

    multi = dict(HOST, sample=dict(HOST["sample"],
        cpus=[dict(index=i, cpu_load=20+i, cpu_temperature=None) for i in range(2)],
        gpus=[dict(index=i, gpu_load=35+i, gpu_temperature=56+i,
                   gpu_memory_used=1024,gpu_memory_total=4096) for i in range(2)]))
    out=run(d,"multi", "running",hosts=[multi],pinned=True)
    parts = headers(out)
    assert "设备明细 ›" in parts
    assert any(n.get("hit",{}).get("action")=="unit-0-0-0" for n in out["canvas"]["nodes"][-1]["group"])
    assert len(bar_text(out))==4
    assert sum(t.startswith("内存已用") for t in parts)==1
    out=run(d,"multi-twenty","running",hosts=[dict(multi,name="HW"+str(i)) for i in range(20)],pinned=True)
    assert "1 / 7 · 选设备" in headers(out) and out["canvas"]["height"]<=320
    assert "HW3" not in headers(out) and "HW2" in headers(out)
    assert any(n.get("hit",{}).get("action")=="home-1" for n in out["canvas"]["nodes"])
    last=run(d,"last-page","running",hosts=[dict(multi,name="HW"+str(i)) for i in range(20)],pinned=True,page=17)
    assert "7 / 7 · 选设备" in headers(last) and "HW19" in headers(last) and "HW17" not in headers(last)
    assert last["canvas"]["height"]==out["canvas"]["height"] and last["pinned"]==out["pinned"]
    run(d,"multi-expired","paused",hosts=[dict(multi,failed=True,age=120)],excludes="GPU 1")
    run(d,"multi-no-gpu","running",hosts=[multi],options=placements(cpu="both"),pinned=True,excludes="GPU 1")
    run(d,"all-stale","paused",hosts=[dict(FAILED,name="HW"+str(i)) for i in range(20)])
    manifest = json.loads(MANIFEST.read_text(encoding="utf8"))
    defaults = {f["key"]: f["default"] for f in manifest["settings"]}
    assert json.loads(defaults["hosts"])==[] and json.loads(defaults["ssh_options"])==[]
    assert manifest["settings"][0]["key"]=="hosts"
    assert [f["key"]for f in manifest["settings"][0]["item"]]==["target","name","enabled"]
    for k in METRICS:
        field = next(f for f in manifest["settings"] if f["key"] == "place_" + k)
        assert {c["value"] for c in field["choices"]} == {"both", "bar", "page", "off"}
    assert "mode" not in defaults and "collect_memory" not in defaults
    print("PASS manifest")
