#!/usr/bin/env python3
"""Live tier: six authority/consumer cases on this machine's real desktop.

This tier breaks the `cargo test` rules on purpose, like `functional.sh`: it
drives the real skwd, dux and noctalia, reads their state under `$HOME`, paints
through the real matugen and takes screenshots. It is the only place the
end-to-end claim -> publish -> apply -> paint chain is checked.

    python3 tests/live.py                  # all six cases
    python3 tests/live.py --cases 1 5      # a subset
    python3 tests/live.py --wallpapers DIR # another image directory
    python3 tests/live.py --keep           # leave the last wallpaper in place

What it does by itself:

- checks the prerequisites and stops with a readable message when one is absent;
- stops noctalia for the dux/skwd pair and starts it for the pairs that need it;
- waits until the canonical palette, every participant's wallpaper and the dch
  processes have all settled before it looks at the result;
- puts the original wallpaper and the original noctalia state back at the end;
- writes one JSON report per case plus `summary.json` and `summary.md`, prints a
  table and exits non-zero when a check fails.

Exit codes: 0 all checks passed, 1 a check failed, 2 the environment is not
ready for this tier.
"""
import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import time
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
HOME = Path.home()
DCH = os.environ.get("DCH") or shutil.which("dch") or "dch"
OUTPUT = os.environ.get("DCH_LIVE_OUTPUT", "LVDS-1")

# The six cases. `producer` is what the hub must credit: skwd and dux produce
# their own palettes, while noctalia's wallpaper hook goes through dch-wall, so
# the canonical producer there is matugen.
CASES = [
    {"id": "1", "authority": "skwd", "consumer": "dux", "producer": "skwd",
     "noctalia": False, "wallpaper": "tokyonight-landscape-mountains-blue.jpg",
     "note": "skwd changes the wallpaper, dux consumes"},
    {"id": "2", "authority": "dux", "consumer": "skwd", "producer": "dux",
     "noctalia": False, "wallpaper": "sunset-dark-orange.jpg",
     "note": "dux changes the wallpaper, skwd consumes"},
    {"id": "3", "authority": "skwd", "consumer": "noctalia", "producer": "skwd",
     "noctalia": True, "wallpaper": "kali-dark-red.webp",
     "note": "skwd changes the wallpaper, noctalia consumes"},
    {"id": "4", "authority": "noctalia", "consumer": "skwd", "producer": "matugen",
     "noctalia": True, "wallpaper": "kuindzhi-village.jpg",
     "note": "noctalia changes the wallpaper via dch-wall, skwd consumes"},
    {"id": "5", "authority": "dux", "consumer": "noctalia", "producer": "dux",
     "noctalia": True, "wallpaper": "dark-violet-abstract.jpg",
     "note": "dux changes the wallpaper, noctalia consumes"},
    {"id": "6", "authority": "noctalia", "consumer": "dux", "producer": "matugen",
     "noctalia": True, "wallpaper": "wallhaven-k8ldjq.jpg",
     "note": "noctalia changes the wallpaper via dch-wall, dux consumes"},
]

# Template output files the hub owns. At least three must change with the
# palette, or the paint path silently stopped reaching the scripts.
FILES = [
    "~/.config/gtk-3.0/dch.css",
    "~/.config/gtk-4.0/dch.css",
    "~/.config/alacritty/themes/dch.toml",
    "~/.config/foot/themes/dch",
    "~/.config/btop/themes/dch.theme",
    "~/.config/cava/themes/dch",
    "~/.config/bat/themes/dch.tmTheme",
    "~/.config/hypr/dch/dch-colors-extended.lua",
    "~/.config/fastfetch/themes/dch.jsonc",
    "~/.config/hypr/dch.lua",
    "~/.config/qt5ct/colors/dch.conf",
    "~/.config/dch/templates/tahoe-icons/colors-final",
]

# Participant artifacts and the render target each one must equal. A consumer
# that kept its own palette is what this catches.
ARTIFACTS = {
    "skwd_scheme": ("~/.cache/skwd-wall-v2/scheme.json", "skwd"),
    "skwd_colors": ("~/.cache/skwd-wall-v2/skwd-colors.json", "skwd-colors"),
    "skwd_colors2": ("~/.cache/skwd-wall-v2/colors.json", "skwd-colors"),
    "dux_live": ("~/.cache/dms/dms-colors.json", "dux"),
    "dux_applied": ("~/.local/state/dch/applied/dux/dch-theme.json", "dux-theme"),
    "noctalia": ("~/.config/noctalia/palettes/dch.json", "noctalia-custom"),
    "capsule": ("~/.config/capsule/palettes/dch.json", "capsule"),
}

STAMPS = [
    "~/.local/state/dch/painted.stamp",
    "~/.config/skwd-wall-v2/applied.stamp",
    "~/.local/state/dch/applied/dux/applied.stamp",
    "~/.config/noctalia/palettes/applied.stamp",
]

REQUIRED = ["dch", "skwd-helm", "dms", "noctalia", "grim",
            "gsettings", "pgrep"]


def expand(path):
    return Path(os.path.expanduser(path))


def run(cmd, timeout=180, check=False):
    started = time.time()
    try:
        done = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout)
        rc, out, err = done.returncode, done.stdout, done.stderr
    except FileNotFoundError:
        rc, out, err = 127, "", f"{cmd[0]}: not found"
    except subprocess.TimeoutExpired:
        rc, out, err = -9, "", "timeout"
    if check and rc != 0:
        raise SystemExit(f"{' '.join(cmd)}: {err.strip() or rc}")
    return rc, out, err, time.time() - started


def sha(path):
    try:
        return hashlib.sha256(Path(path).read_bytes()).hexdigest()
    except OSError:
        return None


def canonical():
    try:
        return json.loads(expand("~/.local/state/dch/palette.json").read_text())
    except Exception:
        return None


def render(target):
    rc, out, err, _ = run([DCH, "render", target], timeout=30)
    if rc != 0:
        return None, err.strip() or f"exit {rc}"
    try:
        return json.loads(out), None
    except Exception as e:
        return None, f"{e}: {out[:120]}"


def dch_busy():
    rc, out, _, _ = run(["pgrep", "-x", "dch"], timeout=5)
    return [pid for pid in out.split() if pid]


def wait_quiet(seconds=4, timeout=120):
    """Wait until no dch process is running, so a hook chain is not cut in half."""
    deadline = time.time() + timeout
    quiet_since = None
    while time.time() < deadline:
        if dch_busy():
            quiet_since = None
        else:
            quiet_since = quiet_since or time.time()
            if time.time() - quiet_since >= seconds:
                return True
        time.sleep(0.5)
    return False


def noctalia_running():
    rc, out, _, _ = run(["noctalia", "msg", "color-scheme-get"], timeout=10)
    return rc == 0 and out.strip() != ""


def stop_noctalia():
    run(["pkill", "-x", "noctalia"], timeout=10)
    deadline = time.time() + 15
    while time.time() < deadline:
        if not noctalia_running():
            return True
        time.sleep(0.3)
    return False


def start_noctalia(log_path):
    if noctalia_running():
        return True
    with open(log_path, "wb") as log:
        subprocess.Popen(["noctalia", "-d"], stdout=log, stderr=subprocess.STDOUT,
                         stdin=subprocess.DEVNULL, start_new_session=True,
                         cwd=str(HOME))
    deadline = time.time() + 45
    while time.time() < deadline:
        if noctalia_running():
            # Its start hook applies the canonical palette; let it finish.
            wait_quiet(timeout=90)
            return True
        time.sleep(0.5)
    return False


def ensure_noctalia(wanted, log_dir):
    """Put noctalia in the state a case needs. Returns True when it is there."""
    if wanted:
        return start_noctalia(log_dir / "noctalia.log")
    if not stop_noctalia():
        return False
    # Its last hook may still be applying; do not snapshot a moving target.
    wait_quiet(timeout=90)
    return True


def wallpaper_paths():
    """What each participant currently shows on the tested output."""
    paths = {}
    rc, out, _, _ = run(["dms", "ipc", "call", "wallpaper", "get"], timeout=15)
    paths["dms"] = out.strip().splitlines()[-1] if rc == 0 and out.strip() else None
    try:
        state = json.loads(expand("~/.cache/skwd-wall-v2/outputs.json").read_text())
        paths["skwd"] = state.get(OUTPUT, {}).get("path")
    except Exception:
        paths["skwd"] = None
    rc, out, _, _ = run(["noctalia", "msg", "wallpaper-get", OUTPUT], timeout=10)
    paths["noctalia"] = out.strip() if rc == 0 and out.strip() else None
    return paths


def screenshot(tag, case_dir):
    """One full frame per snapshot; evidence for a failed case, not a gate."""
    png = case_dir / f"{tag}.png"
    rc, _, err, _ = run(["grim", str(png)], timeout=20)
    if rc != 0:
        return None, err.strip()
    return {"full": str(png)}, None


def hexes(path):
    try:
        text = Path(path).read_text(errors="ignore")
    except OSError:
        return []
    return sorted({m.group(0).lower()
                   for m in re.finditer(r"#[0-9a-fA-F]{6}", text)})


def snapshot(tag, case_dir):
    """Everything a check compares later, written next to the screenshots."""
    rc, out, _, _ = run(["gsettings", "get",
                         "org.gnome.desktop.interface", "icon-theme"], timeout=10)
    data = {
        "tag": tag,
        "at": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "time": time.time(),
        "canonical": canonical(),
        "files": {path: sha(expand(path)) for path in FILES},
        "artifacts": {name: sha(expand(path)) for name, (path, _) in ARTIFACTS.items()},
        "stamps": {path: (os.stat(expand(path)).st_mtime
                          if expand(path).exists() else None) for path in STAMPS},
        "wallpapers": wallpaper_paths(),
        "icon_theme": out.strip().strip("'") if rc == 0 else "",
    }
    data["screens"], data["screen_error"] = screenshot(tag, case_dir)
    (case_dir / f"{tag}.json").write_text(json.dumps(data, indent=1))
    return data


def trigger(authority, image):
    path = str(image)
    if authority == "skwd":
        # skwd's transition renderer can lose the race on a cold start; its
        # adapter says the same apply succeeds a moment later, and the failure
        # can come back as a non-zero exit with no message at all.
        last = (1, "", "not attempted", 0.0)
        for attempt in range(1, 4):
            rc, out, err, seconds = run(["skwd-helm", "apply", path, "-o", OUTPUT],
                                        timeout=120)
            last = (rc, out, f"attempt {attempt}; {err}".strip(), seconds)
            if rc == 0:
                return last
            time.sleep(1.5)
        return last
    if authority == "dux":
        return run(["dms", "ipc", "call", "wallpaper", "set", path], timeout=60)
    if authority == "noctalia":
        return run(["noctalia", "msg", "wallpaper-set", OUTPUT, path], timeout=30)
    raise SystemExit(f"unknown authority {authority}")


def wait_settle(before, case, image, timeout=300):
    """The case is over only when the hub and every consumer agree.

    Waiting for the canonical palette alone is not enough: skwd's daemon writes
    its own wallpaper state seconds after dch exits, and a consumer that never
    caught up would otherwise be reported as settled.
    """
    image = str(image)
    seq_before = (before["canonical"] or {}).get("seq", -1)
    deadline = time.time() + timeout
    seen = False
    quiet_since = None
    last = None
    while time.time() < deadline:
        current = canonical() or {}
        source = current.get("source") or {}
        if (current.get("seq", -1) > seq_before
                and source.get("wallpaper") == image
                and source.get("producer") == case["producer"]):
            seen = True
            last = current
        paths = wallpaper_paths() if seen else {}
        carried = (paths.get("dms") == image and paths.get("skwd") == image
                   and (not case["noctalia"] or paths.get("noctalia") == image))
        if seen and carried and not dch_busy():
            quiet_since = quiet_since or time.time()
            if time.time() - quiet_since >= 4:
                return True, time.time(), last
        else:
            quiet_since = None
        time.sleep(0.5)
    return False, time.time(), last


def check(case, before, after, image, settled):
    """Every assertion for one case, grouped for the summary."""
    checks = []

    def put(group, name, ok, detail=""):
        checks.append({"group": group, "name": name, "ok": bool(ok),
                       "detail": str(detail)})

    current = after["canonical"] or {}
    source = current.get("source") or {}
    start = before["canonical"] or {}

    put("canonical", "settled", settled,
        "palette, every consumer wallpaper and the hook chain agree")
    put("canonical", "seq advanced", current.get("seq", -1) > start.get("seq", -1),
        f'{start.get("seq")} -> {current.get("seq")}')
    put("canonical", "producer", source.get("producer") == case["producer"],
        f'{source.get("producer")} (want {case["producer"]})')
    put("canonical", "wallpaper", source.get("wallpaper") == str(image),
        source.get("wallpaper"))
    put("canonical", "hash changed", current.get("hash") != start.get("hash"),
        f'{str(start.get("hash"))[:16]} -> {str(current.get("hash"))[:16]}')
    put("canonical", "roles", len(current.get("roles") or {}) > 0,
        f'{len(current.get("roles") or {})} roles')
    base16 = (current.get("base16") or {}).get("dark") or {}
    put("canonical", "base16 dark", bool(base16), f"{len(base16)} slots")

    # The terminal ramp is derived from base16 by the base16-shell mapping, not
    # by slot index: a surface colour must never land on the shell's red.
    rendered, error = render("noctalia-custom")
    term = ((rendered or {}).get("dark") or {}).get("terminal") or {}
    normal = term.get("normal") or {}
    put("terminal", "red = base08", normal.get("red") == base16.get("base08"),
        f'{normal.get("red")} vs {base16.get("base08")} {error or ""}'.strip())
    put("terminal", "yellow = base0A", normal.get("yellow") == base16.get("base0A"),
        f'{normal.get("yellow")} vs {base16.get("base0A")}'.strip())

    put_artifact_checks(put)
    put_template_checks(put, before, after)

    paths = after["wallpapers"]
    put("wallpapers", "dms", paths.get("dms") == str(image), paths.get("dms"))
    put("wallpapers", "skwd", paths.get("skwd") == str(image), paths.get("skwd"))
    if case["noctalia"]:
        put("wallpapers", "noctalia", paths.get("noctalia") == str(image),
            paths.get("noctalia"))

    return checks


def put_artifact_checks(put):
    """Every participant artifact must equal what the hub renders for it."""
    for name, (path, target) in ARTIFACTS.items():
        expected, error = render(target)
        try:
            actual = json.loads(expand(path).read_text())
        except Exception:
            actual = None
        if actual is None:
            detail = f"missing {path}"
        elif actual == expected:
            detail = "match"
        else:
            detail = f"differs {error or ''}".strip()
        put("artifacts", name, actual is not None and actual == expected, detail)


def put_template_checks(put, before, after):
    """The templates ran: their outputs moved and the folder SVGs follow."""
    changed = [path for path, digest in after["files"].items()
               if before["files"].get(path) != digest]
    put("templates", "outputs changed", len(changed) >= 3,
        f"{len(changed)} of {len(FILES)}: "
        + ", ".join(sorted(Path(path).name for path in changed)[:8]))

    # The folder SVGs must carry the colour the template selected. The active
    # icon theme is whatever macos_icons picked for this palette.
    target = None
    try:
        first = expand("~/.config/dch/templates/tahoe-icons/colors-final").read_text()
        target = first.splitlines()[0].replace("#", "").strip()[:6].lower()
    except Exception:
        pass
    theme = after.get("icon_theme") or ""
    svg = expand(f"~/.local/share/icons/{theme}/places/scalable/folder.svg")
    got = [value[1:] for value in hexes(svg)]
    put("templates", "tahoe folder recolored", target is not None and target in got,
        f"theme {theme}; target #{target}; svg has {got[:8]}")


def preflight(cases, wallpapers):
    """Fail before touching the desktop, not in the middle of a case."""
    problems = []
    for name in REQUIRED:
        if not shutil.which(name):
            problems.append(f"{name} is not on PATH")
    if not os.environ.get("WAYLAND_DISPLAY"):
        problems.append("WAYLAND_DISPLAY is not set; this tier needs the live session")
    if not expand("~/.local/state/dch/palette.json").exists():
        problems.append("no canonical palette; run `dch publish` or open a shell first")
    for name, run_it in (("dms", ["dms", "ipc", "call", "wallpaper", "get"]),
                         ("skwd", ["skwd-helm", "current", "--json"])):
        if shutil.which(name):
            rc, _, err, _ = run(run_it, timeout=20)
            if rc != 0:
                problems.append(f"{name} is not answering: {err.strip() or rc}")
    missing = [case["wallpaper"] for case in cases
               if not (wallpapers / case["wallpaper"]).exists()]
    if missing:
        problems.append(f"missing wallpapers in {wallpapers}: " + ", ".join(missing))
    if problems:
        print("environment is not ready for the live tier:", file=sys.stderr)
        for problem in problems:
            print(f"  - {problem}", file=sys.stderr)
        raise SystemExit(2)


def original_state():
    current = canonical() or {}
    return {
        "wallpaper": (current.get("source") or {}).get("wallpaper"),
        "producer": (current.get("source") or {}).get("producer"),
        "noctalia": noctalia_running(),
    }


def restore(state, log_dir):
    """Put the desktop back. Best effort, after the results are already written."""
    if state["noctalia"]:
        start_noctalia(log_dir / "noctalia-restore.log")
    else:
        stop_noctalia()
    wallpaper = state.get("wallpaper")
    if not wallpaper:
        return
    current = (canonical() or {}).get("source") or {}
    if current.get("wallpaper") == wallpaper:
        return
    producer = state.get("producer")
    target = str(expand(wallpaper))
    if producer == "skwd":
        run(["skwd-helm", "apply", target, "-o", OUTPUT], timeout=120)
    elif producer == "dux":
        run(["dms", "ipc", "call", "wallpaper", "set", target], timeout=60)
    elif noctalia_running():
        run(["noctalia", "msg", "wallpaper-set", OUTPUT, target], timeout=30)
    else:
        dch_wall = shutil.which("dch-wall")
        if dch_wall:
            run([dch_wall, "-o", OUTPUT, target], timeout=120)
    wait_quiet(timeout=120)


def write_summary(out_dir, reports, binary):
    def failed(report):
        return [item for item in report["checks"] if not item["ok"]]

    payload = {
        "at": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "binary": binary,
        "output": OUTPUT,
        "cases": reports,
        "passed": sum(1 for report in reports.values() if not failed(report)),
        "failed": [case_id for case_id, report in reports.items() if failed(report)],
    }
    (out_dir / "summary.json").write_text(json.dumps(payload, indent=1))

    rows = ["| case | authority | consumer | producer | wallpaper | settled | checks |",
            "| --- | --- | --- | --- | --- | --- | --- |"]
    for case_id, report in reports.items():
        case = report["case"]
        total = len(report["checks"])
        ok = total - len(failed(report))
        producer = next(item["detail"].split(" ")[0]
                        for item in report["checks"] if item["name"] == "producer")
        verdict = "yes" if report["settled"] else "no"
        rows.append(
            f"| {case_id} | {case['authority']} | {case['consumer']} | {producer} | "
            f"{Path(report['image']).name} | {verdict} {report['seconds']:.1f}s | "
            f"{ok}/{total} |")
    table = "\n".join(rows)
    (out_dir / "summary.md").write_text(
        f"# DCH live tier\n\n"
        f"- at: {payload['at']}\n"
        f"- binary: `{binary['path']}` `{binary['sha256'][:16]}`\n"
        f"- output: `{OUTPUT}`\n"
        f"- result: {payload['passed']}/{len(reports)} cases passed\n\n"
        f"{table}\n")
    return payload, table


def main():
    parser = argparse.ArgumentParser(description="DCH live authority/consumer cases")
    parser.add_argument("--cases", nargs="+", metavar="ID",
                        help="case ids to run (default: all)")
    parser.add_argument("--wallpapers", type=Path,
                        default=expand("~/Pictures/wallpapers"),
                        help="directory holding the case images")
    parser.add_argument("--out", type=Path,
                        help="result directory (default: target/live-tests/<UTC stamp>)")
    parser.add_argument("--keep", action="store_true",
                        help="do not restore the original wallpaper and noctalia state")
    args = parser.parse_args()

    only = set(args.cases or [case["id"] for case in CASES])
    unknown = only - {case["id"] for case in CASES}
    if unknown:
        raise SystemExit(f"unknown case ids: {', '.join(sorted(unknown))}")
    cases = [case for case in CASES if case["id"] in only]
    stamp = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    out_dir = args.out or (ROOT / "target" / "live-tests" / stamp)
    out_dir.mkdir(parents=True, exist_ok=True)

    preflight(cases, args.wallpapers)
    binary = {"path": str(Path(DCH).resolve()), "sha256": sha(Path(DCH).resolve()) or ""}

    state = original_state()
    reports = {}
    try:
        for wanted in (False, True):
            phase = [case for case in cases if case["noctalia"] == wanted]
            if not phase:
                continue
            if not ensure_noctalia(wanted, out_dir):
                name = "running" if wanted else "stopped"
                raise SystemExit(f"could not get noctalia {name}")
            for case in phase:
                case_id = case["id"]
                image = args.wallpapers / case["wallpaper"]
                case_dir = out_dir / f"case-{case_id}"
                case_dir.mkdir(parents=True, exist_ok=True)
                print(f"\n=== case {case_id}: {case['note']} -> {image.name} ===")

                before = snapshot("before", case_dir)
                log_path = expand("~/.local/state/dch/claim.log")
                log_before = len(log_path.read_text().splitlines()) if log_path.exists() else 0
                rc, out, err, seconds = trigger(case["authority"], image)
                print(f"trigger {case['authority']}: rc={rc} {seconds:.1f}s "
                      f"{out.strip()[-160:]}")
                if rc == 0:
                    settled, at, _ = wait_settle(before, case, image)
                else:
                    # A trigger that never landed has nothing to settle.
                    settled, at = False, time.time()
                print(f"settled={settled} in {at - before['time']:.1f}s")
                time.sleep(2)
                after = snapshot("after", case_dir)
                checks = check(case, before, after, image, settled)
                log_after = log_path.read_text().splitlines() if log_path.exists() else []
                failed = [item for item in checks if not item["ok"]]
                report = {
                    "case": case,
                    "image": str(image),
                    "started": before["at"],
                    "seconds": round(at - before["time"], 1),
                    "settled": settled,
                    "trigger": {"rc": rc, "stdout": out, "stderr": err,
                                "seconds": round(seconds, 1)},
                    "checks": checks,
                    "failed": [item["name"] for item in failed],
                    "claim_log": log_after[log_before:],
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
            restore(state, out_dir)

    payload, table = write_summary(out_dir, reports, binary)
    print("\n" + table)
    print(f"\n{'passed' if not payload['failed'] else 'FAILED'}: "
          f"{payload['passed']}/{len(reports)} cases")
    print(f"summary: {out_dir / 'summary.json'}")
    return 0 if not payload["failed"] else 1


if __name__ == "__main__":
    sys.exit(main())
