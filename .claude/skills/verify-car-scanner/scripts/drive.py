#!/usr/bin/env python3
"""Drives the Car Scanner app on an emulator of its own, by the texts on its screen. See ../SKILL.md.

Python 3.9+ standard library only. Exit codes: 0 done, 1 expectation not met, 2 the app crashed or stopped.
"""
import argparse
import datetime
import hashlib
import json
import os
import pathlib
import re
import shlex
import shutil
import socket
import subprocess
import sys
import time
import xml.etree.ElementTree as ET

ROOT = pathlib.Path(__file__).resolve().parents[4]
APP = "io.github.al0new0lf.carscanner"
DEBUG_APK = ROOT / "apps/android/app/build/outputs/apk/debug/app-debug.apk"
TESTS_APK = ROOT / "apps/android/screen-tests/build/outputs/apk/debug/screen-tests-debug.apk"
BUILD_STAMP = ROOT / "build/verify/build.json"
TABS = ["Connect", "Live", "Codes", "Modules", "Check", "Car data", "Trips", "Console"]
WINDOWS = os.name == "nt"
# Marks that keep the direction of names in right-to-left languages. They are invisible, and in the way of a match.
BIDI = dict.fromkeys(map(ord, "\u200e\u200f\u2066\u2067\u2068\u2069"))


class Unmet(Exception):
    """The app doesn't show or do what was expected."""


class Crashed(Exception):
    """The app's process is gone, or its crash is in the log."""


def sdk():
    candidates = [os.environ.get("ANDROID_HOME"), os.environ.get("ANDROID_SDK_ROOT")]
    properties = ROOT / "local.properties"
    if properties.exists():
        for line in properties.read_text(encoding="utf-8").splitlines():
            if line.startswith("sdk.dir="):
                candidates.append(re.sub(r"\\(.)", r"\1", line.split("=", 1)[1].strip()))
    candidates += [os.path.expandvars(r"%LOCALAPPDATA%\Android\Sdk"), "~/Library/Android/sdk", "~/Android/Sdk"]
    for path in filter(None, candidates):
        path = pathlib.Path(path).expanduser()
        if (path / "platform-tools").is_dir() and (path / "emulator").is_dir():
            return path
    raise Unmet("no Android SDK with platform-tools and emulator: set ANDROID_HOME")


def executable(folder, name):
    return str(sdk() / folder / (name + (".exe" if WINDOWS else "")))


said = []


def say(text):
    """Prints a result, and keeps it for the transcript."""
    said.append(str(text))
    print(text)


class Instance:
    """One emulator that this script started, with its own AVD. Its port tells it from the others."""

    def __init__(self, port):
        self.port = port
        self.serial = f"emulator-{port}"
        self.name = f"carscanner-verify-{port}"
        self.folder = ROOT / "build/verify" / str(port)
        self.state_file = self.folder / "state.json"
        self.state = json.loads(self.state_file.read_text()) if self.state_file.exists() else {}

    def save(self, **values):
        self.state.update(values)
        self.folder.mkdir(parents=True, exist_ok=True)
        self.state_file.write_text(json.dumps(self.state, indent=2))

    @property
    def evidence(self):
        path = pathlib.Path(self.state["evidence"])
        path.mkdir(parents=True, exist_ok=True)
        return path

    def adb(self, *args, timeout=60, check=False, raw=False):
        done = subprocess.run([executable("platform-tools", "adb"), "-s", self.serial, *args],
                              capture_output=True, timeout=timeout, stdin=subprocess.DEVNULL)
        if check and done.returncode:
            raise Unmet(f"adb {' '.join(args)}: {(done.stdout + done.stderr).decode(errors='replace').strip()}")
        return done.stdout if raw else done.stdout.decode("utf-8", "replace").replace("\r\n", "\n").strip()

    def shell(self, command, **options):
        return self.adb("shell", command, **options)

    def is_ours(self):
        """Whether the device behind the serial is the emulator that `up` made, not one the user started."""
        return bool(self.state) and self.adb("emu", "avd", "name", timeout=10).split("\n")[0].strip() == self.name

    def require_ours(self):
        if not self.state:
            raise Unmet(f"nothing was started on port {self.port}: run `up` first")
        if not self.is_ours():
            raise Unmet(f"{self.serial} is not the emulator this script started: not touching it")

    # What the app shows

    def tree(self):
        path = "/data/local/tmp/verify.xml"
        for _ in range(4):
            try:
                return ET.fromstring(self.adb("exec-out", f"rm -f {path}; uiautomator dump {path} >/dev/null 2>&1; cat {path} 2>/dev/null",
                                              raw=True, timeout=20))
            except subprocess.TimeoutExpired:
                self.shell("pkill -f uiautomator")  # it hangs now and then, and would block the next one
            except ET.ParseError:
                time.sleep(0.3)  # the screen never came to rest, or was being replaced
        raise Unmet("uiautomator could not read the screen (is an instrumentation, like the screen tests, running?)")

    def alive(self):
        pid = self.shell(f"pidof {APP}")
        crash = self.shell("logcat -d -b crash -v raw -t 200")
        if APP in crash or pid != self.state.get("pid"):
            raise Crashed(f"the app stopped (pid {self.state.get('pid')} -> {pid or 'none'})\n{crash[:3000]}")

    def wait_for(self, what, find, timeout):
        deadline = time.monotonic() + timeout
        while True:
            root = self.tree()
            found = find(root)
            if found is not None:
                return found
            self.alive()
            if time.monotonic() > deadline:
                raise Unmet(f"no {what} after {timeout} s. On the screen:\n" + "\n".join(lines(root)))


def label(node):
    return (node.get("text") or node.get("content-desc") or "").translate(BIDI)


def bounds(node):
    return tuple(map(int, re.findall(r"-?\d+", node.get("bounds"))))


def centre(node):
    x1, y1, x2, y2 = bounds(node)
    return (x1 + x2) // 2, (y1 + y2) // 2


def matching(root, regex):
    pattern = re.compile(regex, re.DOTALL)
    return [n for n in root.iter("node") if label(n) and pattern.fullmatch(label(n))]


def reachable(root, node):
    """Whether a tap on it lands on it, not on the navigation bar over the bottom of the screen."""
    return centre(node)[1] <= bounds(root[0])[3] - 63


def lines(root):
    """The screen as text, one line per label, with what a screenshot shows but a label doesn't."""
    out = []

    def walk(node, disabled, selected, checked):
        disabled = disabled or node.get("enabled") == "false"
        selected = selected or node.get("selected") == "true"
        checked = checked or node.get("checked") == "true"  # a switch's row holds the state, its texts are inside
        if label(node).strip():
            other = "" if node.get("package") in (APP, None) else f" [{node.get('package')}]"
            out.append(label(node) + (" [on]" if checked else "") + (" [selected]" if selected else "") + (" [disabled]" if disabled else "") + other)
        for child in node:
            walk(child, disabled, selected, checked)

    walk(root, False, False, False)
    return out


def ancestors(root, node):
    parents = {child: parent for parent in root.iter() for child in parent}
    while node is not None:
        yield node
        node = parents.get(node)


def port_in_use(port):
    with socket.socket() as probe:
        probe.settimeout(0.5)
        return probe.connect_ex(("127.0.0.1", port)) == 0


def digest(data):
    return hashlib.sha256(data).hexdigest()


def sources_digest():
    """Of everything the app is built from, as it is now, committed or not."""
    listed = subprocess.run(["git", "ls-files", "-co", "--exclude-standard", "-z", "--",
                             "app", "obd", "gradle", "gradle.properties", "*.gradle.kts"], cwd=ROOT, capture_output=True, check=True)
    total = hashlib.sha256()
    for name in sorted(set(listed.stdout.split(b"\0")) - {b""}):
        path = ROOT / name.decode()
        total.update(name + b"\0" + (digest(path.read_bytes()) if path.is_file() else "deleted").encode())
    return total.hexdigest()


def stale(apk):
    """Why [apk] isn't what the sources give, or None. Only `build` can tell: file times and Gradle's own can't."""
    if apk != DEBUG_APK:
        return None
    built = json.loads(BUILD_STAMP.read_text()) if BUILD_STAMP.exists() else {}
    if not apk.exists() or built.get("apk") != digest(apk.read_bytes()):
        return "it doesn't come from `build`: its sources are unknown"
    return None if built["sources"] == sources_digest() else "the sources changed since it was built"


def java_home():
    if os.environ.get("JAVA_HOME") or shutil.which("java"):
        return {}
    for path in (r"C:\Program Files\Android\Android Studio\jbr", "/Applications/Android Studio.app/Contents/jbr/Contents/Home",
                 "/opt/android-studio/jbr", "~/android-studio/jbr"):
        if pathlib.Path(path).expanduser().is_dir():
            return {"JAVA_HOME": str(pathlib.Path(path).expanduser())}
    raise Unmet("no Java: set JAVA_HOME (the Gradle wrapper needs any JDK 17 or later to start)")


# Commands


def build(it, args):
    """Builds the app and the screen tests, and notes which sources they come from."""
    sources = sources_digest()
    BUILD_STAMP.parent.mkdir(parents=True, exist_ok=True)
    BUILD_STAMP.unlink(missing_ok=True)
    log = BUILD_STAMP.parent / "gradle.log"
    with open(log, "wb") as out:
        done = subprocess.run([str(ROOT / ("gradlew.bat" if WINDOWS else "gradlew")), ":app:assembleDebug", ":screen-tests:assembleDebug", "--console=plain"],
                              cwd=ROOT, env={**os.environ, **java_home()}, stdout=out, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL)
    if done.returncode:
        raise Unmet(f"Gradle failed, exit {done.returncode}: {log}\n" + "\n".join(log.read_text(errors="replace").splitlines()[-30:]))
    BUILD_STAMP.write_text(json.dumps({"sources": sources, "apk": digest(DEBUG_APK.read_bytes())}))
    say(f"Built {DEBUG_APK}\nand {TESTS_APK}")


def install(it, args):
    """Puts a new build on the running emulator, over the app's data, and starts it."""
    apk = pathlib.Path(it.state["apk"])
    if why := stale(apk):
        raise Unmet(f"{apk}: {why}. Run `build`")
    it.adb("install", "-r", str(apk), check=True, timeout=180)
    start(it, argparse.Namespace(clear=False, language="en"))


def up(it, args):
    apk = pathlib.Path(args.apk).resolve()
    if not apk.exists():
        raise Unmet(f"{apk} doesn't exist: run `build` first")
    if why := stale(apk):
        raise Unmet(f"{apk}: {why}. Run `build` first")
    if it.state or port_in_use(it.port):
        raise Unmet(f"port {it.port} is taken: use another even --port, or `down` if this run started it")
    images = sorted((sdk() / "system-images").glob("android-*/*/*/system.img"))
    images = [i.parent for i in images if args.image in i.as_posix()]
    if not images:
        raise Unmet(f"no system image matches \"{args.image}\" in {sdk() / 'system-images'}")
    image = images[-1]
    api, tag, abi = image.parts[-3:]

    run = datetime.datetime.now().strftime("%Y-%m-%d_%H-%M-%S") + f"_{it.port}"
    it.save(evidence=str(ROOT / "build/verify-evidence" / run), apk=str(apk), image=f"{api}/{tag}/{abi}")
    avd = it.folder / "avd" / f"{it.name}.avd"
    avd.mkdir(parents=True)
    (avd.parent / f"{it.name}.ini").write_text(f"avd.ini.encoding=UTF-8\npath={avd}\ntarget={api}\n")
    (avd / "config.ini").write_text("\n".join([
        "avd.ini.encoding=UTF-8", f"AvdId={it.name}", f"abi.type={abi}", f"tag.id={tag}",
        f"image.sysdir.1=system-images/{api}/{tag}/{abi}/",
        f"hw.cpu.arch={'arm64' if abi.startswith('arm') else 'x86_64'}", "hw.cpu.ncore=4", "hw.ramSize=2048",
        "hw.lcd.width=1080", "hw.lcd.height=2400", "hw.lcd.density=420", "hw.keyboard=yes", "hw.gpu.enabled=yes",
        "disk.dataPartition.size=6G", "",
    ]))
    command = [executable("emulator", "emulator"), "-avd", it.name, "-port", str(it.port), "-no-audio",
               "-no-boot-anim", "-no-snapshot", "-gpu", args.gpu] + ([] if args.window else ["-no-window"])
    detached = {"creationflags": subprocess.CREATE_NEW_PROCESS_GROUP | subprocess.CREATE_NO_WINDOW} if WINDOWS else {"start_new_session": True}
    with open(it.folder / "emulator.log", "wb") as log:
        process = subprocess.Popen(command, stdout=log, stderr=log, stdin=subprocess.DEVNULL,
                                   env={**os.environ, "ANDROID_AVD_HOME": str(avd.parent)}, **detached)
    it.save(emulator_pid=process.pid)

    started = time.monotonic()
    while it.shell("getprop sys.boot_completed; pm path android 2>/dev/null | head -1").split("\n")[0] != "1" \
            or not it.shell("pm path android"):
        if process.poll() is not None or time.monotonic() - started > 300:
            raise Unmet(f"the emulator didn't boot: see {it.folder / 'emulator.log'}, then run `down`")
        time.sleep(2)
    # A slow emulator's "System UI isn't responding" would cover the app. This script notices crashes itself.
    it.shell("settings put global hide_error_dialogs 1")
    it.adb("install", "-r", str(apk), check=True, timeout=180)
    start(it, argparse.Namespace(clear=False, language="en"))
    print(f"Ready after {time.monotonic() - started:.0f} s on {it.serial} ({it.state['image']})")
    print(f"Evidence goes to {it.evidence}")


def start(it, args):
    """Starts the app afresh, and waits until its first screen is there."""
    it.shell(f"am force-stop {APP}")
    if args.clear:
        it.shell(f"pm clear {APP}")
    if int(it.shell("getprop ro.build.version.sdk")) >= 33:
        it.shell(f"pm grant {APP} android.permission.POST_NOTIFICATIONS")  # asked for when a trip starts
        it.shell(f"cmd locale set-app-locales {APP} --locales {args.language}")
    elif args.language != "en":
        raise Unmet("before Android 13 the app follows the phone's language")
    it.shell("logcat -c -b crash")
    out = it.shell(f"am start -W -n {APP}/.MainActivity")
    it.save(pid=it.shell(f"pidof {APP}"))
    if not it.state["pid"]:
        raise Crashed(f"the app didn't start: {out}")
    first = "Not connected" if args.language == "en" else ".+"
    it.wait_for("first screen", lambda r: next((n for n in matching(r, first) if n.get("package") == APP), None), 60)
    say("The app shows its first screen")


def doctor(it, args):
    """Read-only: whether this instance is worth driving."""
    it.require_ours()
    problems = []

    def report(ok, text):
        print(("ok    " if ok else "WRONG ") + text)
        if not ok:
            problems.append(text)

    report(it.shell("getprop sys.boot_completed") == "1", f"{it.serial} is ours and booted ({it.state['image']})")
    apk = pathlib.Path(it.state["apk"])
    path = it.shell(f"pm path {APP}").removeprefix("package:")
    installed = it.shell(f"sha256sum {path}").split(" ")[0] if path else "nothing"
    version = it.shell(f"dumpsys package {APP} | grep -m1 versionName").strip()
    report(apk.exists() and installed == digest(apk.read_bytes()), f"the installed app is {apk.name} ({version})")
    why = stale(apk)
    report(not why, f"it is built from the sources as they are now{': ' + why if why else ''}" if apk == DEBUG_APK
           else "not the debug APK of this checkout: its sources aren't checked, and `files` and `pull` may not work")
    try:
        it.alive()
        report(True, f"the app runs (pid {it.state['pid']}) and has not crashed")
    except Crashed as e:
        report(False, str(e))
    focus = it.shell("dumpsys window | grep -m1 mCurrentFocus")
    report(APP in focus, f"the app is in front: {focus.strip()}")
    print(f"Evidence: {it.evidence}")
    if problems:
        raise Unmet(f"{len(problems)} problem(s): see SKILL.md, Doctor")


def ui(it, args):
    print("\n".join(line for line in lines(it.tree()) if re.search(args.regex, line)))


def wait(it, args):
    say(label(it.wait_for(f'"{args.regex}"', lambda r: next(iter(matching(r, args.regex)), None), args.timeout)))


def gone(it, args):
    it.wait_for(f'end of "{args.regex}"', lambda r: None if matching(r, args.regex) else True, args.timeout)
    say("Gone")


def tap(it, args):
    def target(root):
        for node in matching(root, args.regex)[args.nth:]:
            if not reachable(root, node):
                continue
            button = next((a for a in ancestors(root, node) if a.get("clickable") == "true"), None)
            if button is not None and button.get("enabled") == "false":
                continue
            return node
        return None

    node = it.wait_for(f'enabled "{args.regex}" to tap', target, args.timeout)
    x, y = centre(node)
    it.shell(f"input tap {x} {y}")
    say(f"Tapped {label(node)!r} at {x},{y}")


def type_text(it, args):
    def field(root):
        fields = [n for n in root.iter("node") if n.get("class") == "android.widget.EditText"]
        return fields[args.field] if len(fields) > args.field else None

    node = it.wait_for("text field", field, 15)
    x, y = centre(node)
    it.shell(f"input tap {x} {y}")
    it.shell("input keyevent KEYCODE_MOVE_END")
    if node.get("text"):
        it.shell("input keyevent " + " ".join(["KEYCODE_DEL"] * len(node.get("text"))))
    it.shell("input text " + shlex.quote(args.text.replace(" ", "%s")))
    it.wait_for(f"typed {args.text!r}", lambda r: True if (n := field(r)) is not None and args.text in n.get("text") else None, 10)
    say(f"Typed {args.text!r}")


def scroll_to(it, args):
    def step(root):
        found = [n for n in matching(root, args.regex) if reachable(root, n)]
        if found:
            return found[0]
        areas = [n for n in root.iter("node") if n.get("scrollable") == "true"]
        if areas:
            x1, y1, x2, y2 = bounds(max(areas, key=lambda n: bounds(n)[3] - bounds(n)[1]))
            low, high = y1 + (y2 - y1) * 3 // 4, y1 + (y2 - y1) // 4
            if args.up:
                low, high = high, low
            it.shell(f"input swipe {(x1 + x2) // 2} {low} {(x1 + x2) // 2} {high} 500")
        return None

    say(label(it.wait_for(f'"{args.regex}" further {"up" if args.up else "down"}', step, args.timeout)))


def tab(it, args):
    def step(root):
        row = next((n for n in root.iter("node") if n.get("scrollable") == "true"
                    and sum(label(c) in TABS for c in n.iter()) >= 2), None)
        scrolls = row is not None
        if not scrolls:
            row = root  # in landscape all of them fit
        inside = [label(n) for n in row.iter() if label(n) in TABS]
        if args.name in inside:
            node = next(n for n in row.iter() if label(n) == args.name)
            holders = list(ancestors(root, node))
            if any(a.get("selected") == "true" for a in holders):
                return True
            if any(a.get("enabled") == "false" for a in holders):
                raise Unmet(f"the tab {args.name!r} is disabled: it needs a connection")
            x, y = centre(node)
            it.shell(f"input tap {x} {y}")
        elif scrolls:
            x1, y1, x2, y2 = bounds(row)
            left, right = x1 + (x2 - x1) // 5, x1 + (x2 - x1) * 4 // 5
            forward = TABS.index(args.name) > TABS.index(inside[0])
            a, b = (right, left) if forward else (left, right)
            it.shell(f"input swipe {a} {(y1 + y2) // 2} {b} {(y1 + y2) // 2} 400")
        return None

    it.wait_for(f"selected tab {args.name!r}", step, 45)
    say(f"On the tab {args.name}")


def shot(it, args):
    """A screenshot and the texts of the same screen, in the evidence folder."""
    picture = it.adb("exec-out", "screencap", "-p", raw=True)
    if not picture.startswith(b"\x89PNG"):
        raise Unmet("screencap returned no picture")
    (it.evidence / f"{args.name}.png").write_bytes(picture)
    (it.evidence / f"{args.name}.txt").write_text("\n".join(lines(it.tree())) + "\n", encoding="utf-8")
    say(it.evidence / f"{args.name}.png")


def files(it, args):
    print(it.adb("shell", "run-as", APP, "find", "files", "shared_prefs", "-type", "f", check=True))


def pull(it, args):
    """Copies a file of the app's private storage to the evidence folder (debug APK only)."""
    data = it.adb("exec-out", "run-as", APP, "cat", shlex.quote(args.path), raw=True)
    if not data or data.startswith((b"cat:", b"run-as:")):
        raise Unmet(f"can't read {args.path}: {data.decode(errors='replace').strip() or 'empty or missing'}")
    target = it.evidence / pathlib.PurePosixPath(args.path).name
    target.write_bytes(data)
    say(target)


def raw_adb(it, args):
    print(it.adb(*args.args, check=True, timeout=300))


def env(it, args):
    """For the repository's own scripts: `eval "$(drive.py env)"`."""
    tools = (sdk() / "platform-tools").as_posix()
    if WINDOWS:
        tools = re.sub(r"^(\w):", lambda m: "/" + m[1].lower(), tools)
    print(f"export ANDROID_SERIAL={it.serial}; export PATH={shlex.quote(tools)}:\"$PATH\"")


def down(it, args):
    """Stops the emulator that `up` started and deletes its AVD. The evidence stays."""
    if not it.state:
        print(f"Nothing was started on port {it.port}")
        return
    if port_in_use(it.port):
        it.require_ours()
        it.save(evidence=str(it.evidence))
        it.adb("emu", "kill", timeout=20)
        deadline = time.monotonic() + 60
        while port_in_use(it.port):
            if time.monotonic() > deadline:
                raise Unmet(f"the emulator (pid {it.state.get('emulator_pid')}) didn't stop: stop that pid, then run `down` again")
            time.sleep(0.5)
    evidence = it.evidence
    for _ in range(40):  # its files stay locked for a moment on Windows
        shutil.rmtree(it.folder, ignore_errors=True)
        if not it.folder.exists():
            break
        time.sleep(0.5)
    else:
        raise Unmet(f"couldn't delete {it.folder}")
    print(f"Stopped. Evidence is still in {evidence}")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--port", type=int, default=int(os.environ.get("VERIFY_PORT", 5580)), help="which instance: an even port (default: $VERIFY_PORT or 5580)")
    commands = parser.add_subparsers(dest="command", required=True)

    def add(name, run, help, *arguments):
        command = commands.add_parser(name, help=help)
        for flags, options in arguments:
            command.add_argument(*flags, **options)
        command.set_defaults(run=run)

    regex = (["regex"], {"help": "matches the whole of a text or content description"})

    def timeout(seconds):
        return ["--timeout"], {"type": int, "default": seconds}

    add("build", build, "build the app and the screen tests with Gradle")
    add("install", install, "after another `build`: replace the app on the running emulator")
    add("up", up, "boot a fresh emulator, install the app and start it",
        (["--apk"], {"default": str(DEBUG_APK)}), (["--image"], {"default": "", "help": "part of a system image's path, like android-31"}),
        (["--gpu"], {"default": "auto"}), (["--window"], {"action": "store_true"}))
    add("doctor", doctor, "read-only: is this instance worth driving?")
    add("start", start, "restart the app", (["--clear"], {"action": "store_true", "help": "delete its data first"}), (["--language"], {"default": "en"}))
    add("ui", ui, "print the texts on the screen", (["regex"], {"nargs": "?", "default": "", "help": "only lines that contain this"}))
    add("wait", wait, "wait for a text", regex, timeout(15))
    add("gone", gone, "wait until a text is gone", regex, timeout(15))
    add("tap", tap, "tap a text or icon once it is enabled", regex, (["--nth"], {"type": int, "default": 0}), timeout(15))
    add("type", type_text, "replace what is in a text field", (["text"], {}), (["--field"], {"type": int, "default": 0}))
    add("scroll-to", scroll_to, "scroll until a text shows", regex, (["--up"], {"action": "store_true"}), timeout(45))
    add("tab", tab, "open a tab, wherever the row is scrolled", (["name"], {"choices": TABS}))
    add("shot", shot, "save a screenshot and the screen's texts as evidence", (["name"], {}))
    add("files", files, "list the app's private files")
    add("pull", pull, "copy one of them to the evidence", (["path"], {}))
    add("adb", raw_adb, "adb on this emulator only", (["args"], {"nargs": argparse.REMAINDER}))
    add("env", env, "print exports for the repository's scripts")
    add("down", down, "stop the emulator and delete its AVD, keep the evidence")
    args = parser.parse_args()

    for stream in (sys.stdout, sys.stderr):
        stream.reconfigure(encoding="utf-8")
    it = Instance(args.port)
    code, error = 0, ""
    try:
        if args.command not in ("build", "up", "down", "doctor"):
            it.require_ours()
        args.run(it, args)
        if args.command in ("tap", "type", "tab", "wait", "shot"):
            it.alive()
    except Crashed as e:
        code, error = 2, str(e)
    except (Unmet, subprocess.TimeoutExpired) as e:
        code, error = 1, str(e)
    if error:
        print(error, file=sys.stderr)
    if it.state and args.command not in ("build", "up", "down", "env", "ui", "files") and it.folder.exists():
        with open(it.evidence / "transcript.log", "a", encoding="utf-8") as log:
            stamp = datetime.datetime.now().strftime("%H:%M:%S")
            log.write(f"{stamp} exit {code}: {shlex.join(sys.argv[1:])}{' -> ' + ' | '.join(said + error.splitlines()[:1]) if said or error else ''}\n")
    sys.exit(code)


if __name__ == "__main__":
    main()
