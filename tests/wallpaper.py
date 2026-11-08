#!/usr/bin/env python3
"""No-shell tier: a plain wallpaper backend, matugen as the authority.

There is no shell and no system hook here. `dch-wall` sets the image through
the backend, lets matugen extract the palette, publishes it as the canonical
one and then runs `dch apply` itself - the same call a shell hook would make.
This tier checks that whole chain, and that a second run of the same image is
an echo: no new claim, no repaint.

    python3 tests/wallpaper.py                 # auto-detect awww/swww/swaybg
    python3 tests/wallpaper.py --backend swaybg
    python3 tests/wallpaper.py --keep          # leave the last wallpaper in place

Before it runs, it stops dms, skwd and noctalia so nothing else can claim the
palette, starts the backend daemon when the backend has one, and puts the
shells, the daemon and the original wallpaper back at the end.

Exit codes: 0 all checks passed, 1 a check failed, 2 the environment is not
ready for this tier.
"""
import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import time
from datetime import datetime, timezone
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import live  # noqa: E402  - the helpers and the file list live in the shell tier

ROOT = live.ROOT
HOME = live.HOME
OUTPUT = live.OUTPUT
DCH_WALL = shutil.which("dch-wall") or str(HOME / "bin/others/dch-wall")

# `dch-wall` sets the image, extracts with matugen and publishes. The echo case
# repeats the same image: same palette, so nothing may be repainted.
CASES = [
    {"id": "set", "image": "kuindzhi-village.jpg", "expect": "claim",
     "note": "no shell: the backend sets the image, matugen claims the palette"},
    {"id": "echo", "image": "kuindzhi-village.jpg", "expect": "echo",
     "note": "the same image again: the palette already describes it"},
    {"id": "change", "image": "wallhaven-k8ldjq.jpg", "expect": "claim",
     "note": "a second image: matugen extracts again and the scripts repaint"},
]

BACKENDS = ("hyprpaper", "awww", "swww", "swaybg", "wbg", "feh")
# auto order: daemons that dch-wall can start, then the plain ones. hyprpaper
# needs a running hyprland, so it is never picked on its own.
AUTO_ORDER = ("awww", "swww", "swaybg", "hyprpaper", "wbg", "feh")
DAEMONS = {
    "awww": ("awww-daemon", ["awww", "kill"]),
    "swww": ("swww-daemon", ["swww", "kill"]),
}
UNITS = ("dms.service", "skwd-walld.service")
SHELL_PROCS = ("dms", "qs", "noctalia", "skwd-walld", "skwd-wall-still",
               "skwd-helm")


def expand(path):
    return live.expand(path)


def run(cmd, timeout=180):
    return live.run(cmd, timeout=timeout)


def unit_active(unit):
    return run(["systemctl", "--user", "is-active", unit], timeout=10)[1].strip() == "active"


def shells_running():
    found = {}
    for name in SHELL_PROCS:
        rc, out, _, _ = run(["pgrep", "-x", name], timeout=5)
        if rc == 0 and out.split():
            found[name] = out.split()
    return found


def stop_shells():
    """Nothing but the backend may touch the wallpaper or the palette."""
    for unit in UNITS:
        if unit_active(unit):
            run(["systemctl", "--user", "stop", unit], timeout=60)
    run(["pkill", "-x", "noctalia"], timeout=10)
    deadline = time.time() + 30
    while time.time() < deadline:
        if not shells_running():
            return True
        for name in SHELL_PROCS:
            run(["pkill", "-x", name], timeout=10)
        time.sleep(1)
    return not shells_running()


def start_shells(units):
    for unit, was_active in units.items():
        if was_active:
            run(["systemctl", "--user", "start", unit], timeout=90)
    if units.get("dms.service"):
        deadline = time.time() + 60
        while time.time() < deadline:
            if run(["dms", "ipc", "call", "wallpaper", "get"], timeout=10)[0] == 0:
                break
            time.sleep(1)
    if units.get("skwd-walld.service"):
        deadline = time.time() + 60
        while time.time() < deadline:
            if run(["skwd-helm", "current", "--json"], timeout=15)[0] == 0:
                break
            time.sleep(1)


def nudge_wallpaper(state):
    """Ask the original producer for its image again."""
    producer = state.get("producer")
    target = str(expand(state["wallpaper"]))
    if producer == "skwd":
        return run(["skwd-helm", "apply", target, "-o", OUTPUT], timeout=120)
    if producer == "dux":
        return run(["dms", "ipc", "call", "wallpaper", "set", target], timeout=60)
    if live.noctalia_running():
        return run(["noctalia", "msg", "wallpaper-set", OUTPUT, target], timeout=30)
    return run([DCH_WALL, "-o", OUTPUT, target], timeout=120)


def restore_wallpaper(state):
    """The original image must win over a shell that just re-applied its own.

    A restarted dms reads its last wallpaper at boot; that can land after the
    restore call and overwrite it, so the result is verified and retried.
    """
    want = state.get("wallpaper")
    if not want:
        return True
    for _ in range(3):
        current = (live.canonical() or {}).get("source") or {}
        if current.get("wallpaper") == want:
            return True
        nudge_wallpaper(state)
        live.wait_quiet(timeout=120)
        time.sleep(2)
    return (live.canonical() or {}).get("source", {}).get("wallpaper") == want


def detect_backend(preferred):
    if preferred != "auto":
        return preferred
    for name in AUTO_ORDER:
        if shutil.which(name):
            return name
    return None


def backend_image(backend):
    """What the backend says it is showing, or None when it cannot tell."""
    if backend in ("awww", "swww"):
        rc, out, _, _ = run([backend, "query"], timeout=10)
        if rc != 0:
            return None
        match = re.search(r"currently displaying: image: (.+)$", out, re.M)
        return match.group(1).strip() if match else None
    if backend == "swaybg":
        rc, out, _, _ = run(["pgrep", "-af", r"^swaybg"], timeout=5)
        if rc != 0:
            return None
        for line in out.splitlines():
            match = re.search(r"-i (\S+)", line)
            if not match:
                continue
            if f"-o {OUTPUT}" in line or "--output " + OUTPUT in line:
                return match.group(1)
        return None
    return None


def ensure_backend(backend, log_dir):
    """Start the daemon a backend needs. Returns (ok, detail, started_by_us)."""
    if backend not in DAEMONS:
        return True, f"{backend} needs no daemon", False
    rc, _, _, _ = run([backend, "query"], timeout=10)
    if rc == 0:
        return True, f"{backend} daemon already running", False
    daemon = DAEMONS[backend][0]
    binary = shutil.which(daemon)
    if not binary:
        return False, f"{daemon} is not on PATH", False
    log = open(log_dir / f"{daemon}.log", "wb")
    subprocess.Popen([binary], stdout=log, stderr=subprocess.STDOUT,
                          stdin=live.subprocess.DEVNULL, start_new_session=True,
                          cwd=str(HOME))
    log.close()
    deadline = time.time() + 20
    while time.time() < deadline:
        if run([backend, "query"], timeout=10)[0] == 0:
            return True, f"started {daemon}", True
        time.sleep(0.5)
    return False, f"{daemon} did not answer", True


def stop_backend(backend, started):
    if not started or backend not in DAEMONS:
        return
    run(DAEMONS[backend][1], timeout=10)
    run(["pkill", "-x", DAEMONS[backend][0]], timeout=10)


def producer_file():
    try:
        config = json.loads(expand("~/.config/dch/config.json").read_text())
        path = config["producers"]["matugen"]["file"]
    except Exception:
        path = "~/.cache/dch/matugen-palette.json"
    return expand(path)


def producer_palette():
    try:
        return json.loads(producer_file().read_text())
    except Exception:
        return None


def stamp():
    path = expand("~/.local/state/dch/painted.stamp")
    return path.stat().st_mtime if path.exists() else None


def snapshot(tag, case_dir, backend):
    rc, out, _, _ = run(["gsettings", "get",
                         "org.gnome.desktop.interface", "icon-theme"], timeout=10)
    data = {
        "tag": tag,
        "at": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "time": time.time(),
        "canonical": live.canonical(),
        "producer": producer_palette(),
        "files": {path: live.sha(expand(path)) for path in live.FILES},
        "stamp": stamp(),
        "icon_theme": out.strip().strip("'") if rc == 0 else "",
        "shells": shells_running(),
        "backend": backend,
        "backend_image": backend_image(backend),
    }
    data["screens"], data["screen_error"] = live.screenshot(tag, case_dir)
    (case_dir / f"{tag}.json").write_text(json.dumps(data, indent=1))
    return data


def wait_settle(before, image, echo, backend, timeout=180):
    """The run is over when the palette, the backend image and dch all agree."""
    start = before["canonical"] or {}
    seq_before, hash_before = start.get("seq", -1), start.get("hash")
    deadline = time.time() + timeout
    quiet_since = None
    while time.time() < deadline:
        current = live.canonical() or {}
        source = current.get("source") or {}
        if echo:
            landed = (current.get("seq") == seq_before
                      and current.get("hash") == hash_before
                      and source.get("wallpaper") == str(image)
                      and source.get("producer") == "matugen")
        else:
            landed = (current.get("seq", -1) > seq_before
                      and source.get("wallpaper") == str(image)
                      and source.get("producer") == "matugen"
                      and source.get("engine") == "matugen-m3")
        if landed and backend_image(backend) == str(image) and not live.dch_busy():
            quiet_since = quiet_since or time.time()
            if time.time() - quiet_since >= 3:
                return True, time.time()
        else:
            quiet_since = None
        time.sleep(0.5)
    return False, time.time()


def check(case, before, after, image, backend, trigger, settled):
    checks = []

    def put(group, name, ok, detail=""):
        checks.append({"group": group, "name": name, "ok": bool(ok),
                       "detail": str(detail)})

    current = after["canonical"] or {}
    source = current.get("source") or {}
    start = before["canonical"] or {}
    claim = case["expect"] == "claim"

    running = after["shells"]
    put("env", "no shell running", not running,
        ", ".join(f"{name}:{' '.join(pids)}" for name, pids in running.items())
        or "dms, skwd, noctalia, qs are down")
    put("env", "backend", backend_image(backend) == str(image),
        f'{backend}: {after["backend_image"]} (want {image})')

    put("canonical", "settled", settled,
        "palette, backend image and the hook chain agree")
    if claim:
        put("canonical", "seq advanced", current.get("seq", -1) > start.get("seq", -1),
            f'{start.get("seq")} -> {current.get("seq")}')
        put("canonical", "hash changed", current.get("hash") != start.get("hash"),
            f'{str(start.get("hash"))[:16]} -> {str(current.get("hash"))[:16]}')
    else:
        put("canonical", "seq unchanged", current.get("seq") == start.get("seq"),
            f'{start.get("seq")} -> {current.get("seq")}')
        put("canonical", "hash unchanged", current.get("hash") == start.get("hash"),
            f'{str(start.get("hash"))[:16]} -> {str(current.get("hash"))[:16]}')
    put("canonical", "producer", source.get("producer") == "matugen",
        f'{source.get("producer")} (want matugen)')
    put("canonical", "engine", source.get("engine") == "matugen-m3",
        f'{source.get("engine")} (want matugen-m3)')
    put("canonical", "wallpaper", source.get("wallpaper") == str(image),
        source.get("wallpaper"))
    put("canonical", "roles", len(current.get("roles") or {}) > 0,
        f'{len(current.get("roles") or {})} roles')
    base16 = (current.get("base16") or {}).get("dark") or {}
    put("canonical", "base16 dark", bool(base16), f"{len(base16)} slots")

    # The producer file is the artifact matugen wrote: the canonical palette
    # must be exactly what it describes, not a stale copy of the last image.
    written = after["producer"] or {}
    colours = ((written.get("colors") or {}).get("primary") or {}).get("dark") or {}
    role = (current.get("roles") or {}).get("primary") or {}
    put("producer", "file written", bool(written), producer_file())
    put("producer", "image", written.get("image") == str(image),
        written.get("image"))
    put("producer", "primary matches", bool(role.get("dark"))
        and colours.get("color") == role.get("dark"),
        f'{colours.get("color")} vs {role.get("dark")}')

    live.put_artifact_checks(put)

    moved = [path for path, digest in after["files"].items()
             if before["files"].get(path) != digest]
    if claim:
        live.put_template_checks(put, before, after)
        put("templates", "paint stamp advanced",
            after["stamp"] is not None and before["stamp"] is not None
            and after["stamp"] > before["stamp"],
            f'{before["stamp"]} -> {after["stamp"]}')
    else:
        # An echo must not repaint: same palette hash means the hub does
        # nothing, so every template output keeps its bytes.
        put("templates", "outputs unchanged", not moved,
            f"{len(moved)} of {len(live.FILES)} changed"
            + (": " + ", ".join(sorted(Path(p).name for p in moved)[:8]) if moved else ""))
        put("templates", "paint stamp unchanged", after["stamp"] == before["stamp"],
            f'{before["stamp"]} -> {after["stamp"]}')
        out = (trigger.get("stdout") or "") + (trigger.get("stderr") or "")
        put("templates", "echo reported", "already describes it" in out,
            out.strip()[-160:])
    return checks


def preflight(backend, wallpapers):
    problems = []
    required = ["dch", "matugen", "jq", "grim", "gsettings", "pgrep", "systemctl"]
    required.append(backend)
    for name in required:
        if not shutil.which(name):
            problems.append(f"{name} is not on PATH")
    if not os.path.isfile(DCH_WALL) and not shutil.which("dch-wall"):
        problems.append("dch-wall is not installed")
    if not os.environ.get("WAYLAND_DISPLAY"):
        problems.append("WAYLAND_DISPLAY is not set; this tier needs the live session")
    if not expand("~/.local/state/dch/palette.json").exists():
        problems.append("no canonical palette; run `dch publish` or open a shell first")
    missing = [case["image"] for case in CASES
               if not (wallpapers / case["image"]).exists()]
    if missing:
        problems.append(f"missing wallpapers in {wallpapers}: " + ", ".join(missing))
    if problems:
        print("environment is not ready for the no-shell tier:", file=sys.stderr)
        for problem in problems:
            print(f"  - {problem}", file=sys.stderr)
        raise SystemExit(2)


def write_summary(out_dir, reports, binary, backend, daemon_detail, restored):
    def failed(report):
        return [item for item in report["checks"] if not item["ok"]]

    payload = {
        "at": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "tier": "no-shell",
        "binary": binary,
        "backend": backend,
        "daemon": daemon_detail,
        "restored": restored,
        "output": OUTPUT,
        "cases": reports,
        "passed": sum(1 for report in reports.values() if not failed(report)),
        "failed": [case_id for case_id, report in reports.items() if failed(report)],
    }
    (out_dir / "summary.json").write_text(json.dumps(payload, indent=1))

    rows = ["| case | step | producer | image | backend | settled | checks |",
            "| --- | --- | --- | --- | --- | --- | --- |"]
    for case_id, report in reports.items():
        total = len(report["checks"])
        ok = total - len(failed(report))
        producer = next(item["detail"].split(" ")[0]
                        for item in report["checks"] if item["name"] == "producer")
        verdict = "yes" if report["settled"] else "no"
        rows.append(
            f"| {case_id} | {report['case']['expect']} | {producer} | "
            f"{Path(report['image']).name} | {report['backend']} | "
            f"{verdict} {report['seconds']:.1f}s | {ok}/{total} |")
    table = "\n".join(rows)
    (out_dir / "summary.md").write_text(
        f"# DCH no-shell tier\n\n"
        f"- at: {payload['at']}\n"
        f"- binary: `{binary['path']}` `{binary['sha256'][:16]}`\n"
        f"- backend: `{backend}` ({daemon_detail})\n"
        f"- restored: {'yes' if restored else 'no - see the warning'}\n"
        f"- output: `{OUTPUT}`\n"
        f"- result: {payload['passed']}/{len(reports)} cases passed\n\n"
        f"{table}\n")
    return payload, table


def main():
    parser = argparse.ArgumentParser(description="DCH no-shell wallpaper cases")
    parser.add_argument("--backend", default="auto", choices=("auto",) + BACKENDS,
                        help="wallpaper backend (default: first installed)")
    parser.add_argument("--wallpapers", type=Path,
                        default=expand("~/Pictures/wallpapers"),
                        help="directory holding the case images")
    parser.add_argument("--out", type=Path,
                        help="result directory (default: target/live-tests/<UTC stamp>)")
    parser.add_argument("--keep", action="store_true",
                        help="do not restore the shells, backend and original wallpaper")
    args = parser.parse_args()

    backend = detect_backend(args.backend)
    if not backend:
        raise SystemExit("no supported wallpaper backend found")
    stamp_name = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    out_dir = args.out or (ROOT / "target" / "live-tests" / stamp_name)
    out_dir.mkdir(parents=True, exist_ok=True)

    live.OUTPUT = OUTPUT
    preflight(backend, args.wallpapers)
    binary = {"path": str(Path(live.DCH).resolve()),
              "sha256": live.sha(Path(live.DCH).resolve()) or ""}

    state = live.original_state()
    units = {unit: unit_active(unit) for unit in UNITS}
    ok, daemon_detail, daemon_started = ensure_backend(backend, out_dir)
    if not ok:
        raise SystemExit(daemon_detail)
    if not stop_shells():
        raise SystemExit("could not stop the shells: " + ", ".join(shells_running()))

    reports = {}
    restored = True
    try:
        print(f"backend: {backend} ({daemon_detail}); shells down; "
              f"original wallpaper: {state.get('wallpaper')}")
        for case in CASES:
            case_id = case["id"]
            image = (args.wallpapers / case["image"]).resolve()
            case_dir = out_dir / f"case-{case_id}"
            case_dir.mkdir(parents=True, exist_ok=True)
            print(f"\n=== case {case_id}: {case['note']} -> {image.name} ===")

            before = snapshot("before", case_dir, backend)
            rc, out, err, seconds = run([DCH_WALL, "-b", backend,
                                         "-o", OUTPUT, str(image)], timeout=180)
            print(f"dch-wall: rc={rc} {seconds:.1f}s {out.strip()[-160:]}")
            if rc == 0:
                settled, at = wait_settle(before, image,
                                          case["expect"] == "echo", backend)
            else:
                settled, at = False, time.time()
            print(f"settled={settled} in {at - before['time']:.1f}s")
            after = snapshot("after", case_dir, backend)

            checks = check(case, before, after, image, backend,
                           {"rc": rc, "stdout": out, "stderr": err}, settled)
            failed = [item for item in checks if not item["ok"]]
            report = {
                "case": case,
                "image": str(image),
                "backend": backend,
                "started": before["at"],
                "seconds": round(at - before["time"], 1),
                "settled": settled,
                "trigger": {"rc": rc, "stdout": out, "stderr": err,
                            "seconds": round(seconds, 1)},
                "checks": checks,
                "failed": [item["name"] for item in failed],
            }
            (case_dir / "report.json").write_text(json.dumps(report, indent=1))
            reports[case_id] = report

            total = len(checks)
            passed = total - len(failed)
            verdict = "PASS" if not failed else "FAIL"
            print(f"{verdict}  {passed}/{total} checks  {report['seconds']}s")
            for item in failed:
                print(f"  FAIL {item['group']}/{item['name']}: {item['detail']}")
    finally:
        if not args.keep:
            start_shells(units)
            live.wait_quiet(timeout=120)
            live.restore(state, out_dir)
            restored = restore_wallpaper(state)
            if backend == "swaybg" and restored:
                # dch-wall spawned its own swaybg; put the canonical image back
                # in it. This path only sets the wallpaper, it makes no claim.
                run([DCH_WALL, "-b", "swaybg", "--restore"], timeout=120)
            stop_backend(backend, daemon_started)
            if not restored:
                print("WARNING: could not restore the original wallpaper",
                      file=sys.stderr)

    payload, table = write_summary(out_dir, reports, binary, backend,
                                   daemon_detail, restored)
    print("\n" + table)
    print(f"\n{'passed' if not payload['failed'] else 'FAILED'}: "
          f"{payload['passed']}/{len(reports)} cases")
    print(f"summary: {out_dir / 'summary.json'}")
    return 0 if not payload["failed"] else 1


if __name__ == "__main__":
    sys.exit(main())
