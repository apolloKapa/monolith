#!/usr/bin/env python3
"""Monolith's translations: how complete each language is, and what's wrong.

    python3 tools/i18n_check.py              # a line a language: done, missing, problems
    python3 tools/i18n_check.py de           # German's missing entries and problems, in full
    python3 tools/i18n_check.py --extract    # the shell's words found in the code now, compared
                                             # with en.json (new ones, ones no longer used)
    python3 tools/i18n_check.py --sync       # en.json updated from the code, and every other
                                             # catalogue given the new entries (empty) and rid
                                             # of the old ones

Problems are: an entry en.json hasn't, a translation whose {} count differs from the English, a
translation more than three times as long as the English (it will likely be cut off).
"""
import glob
import json
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CAT = os.path.join(ROOT, "shell", "i18n")
SRC = os.path.join(ROOT, "native", "bar", "src")
# what shell/scripts/keys.py calls the shortcuts (it puts them together, so they're listed here)
KEY_NAMES = [
    "Open the launcher", "All the keys", "Side panel (notifications, calendar, weather, music)",
    "Hide or show the bar", "Power menu", "Close the window", "Fullscreen", "Float or tile the window",
    "Turn the screens off", "Show the keys", "Pull a window into the column (left)",
    "Pull a window into the column (right)", "Pull a window into the column",
    "Push the window out of the column", "Fill the free width", "Centre the columns", "Tabbed column",
    "Tabbed group", "Between floating and tiled windows", "Reset the height", "Previous width", "Next width",
    "Next height", "Cast the window (OBS)", "Stop casting (OBS)", "Switch windows",
    "Switch windows (backwards)", "Show the desktop (Desktop mode)", "Maximise (floating windows too)",
    "Lock the screen", "Restart the shell", "Brightness up", "Brightness down", "Screenshot of an area",
    "Screenshot of an area, edit it", "Screenshot of the whole screen",
    "Screenshot of the whole screen, edit it", "Zoom in", "Zoom out", "Zoom toggle", "Microphone on or off",
    "Sound on or off", "Volume up", "Volume down", "Play or pause", "Next track", "Previous track", "Wider",
    "Narrower", "Taller", "Shorter", "Next workspace", "Previous workspace",
    "Move the window to the next workspace", "Move the window to the previous workspace",
    "Move the window to the first", "Move the window to the last", "Drag the window with the mouse",
    "Resize the window with the mouse", "Workspace {}", "Move the window to workspace {}", "Focus left",
    "Focus right", "Focus up", "Focus down", "Move the window left", "Move the window right",
    "Move the window up", "Move the window down", "Focus the screen left", "Focus the screen right",
    "Focus the screen up", "Focus the screen down", "Move the window to the screen left",
    "Move the window to the screen right", "Move the window to the screen up",
    "Move the window to the screen down", "Focus first", "Focus last", "Your own actions", "Mouse",
    "Touchpad",
]


def load(code):
    with open(os.path.join(CAT, f"{code}.json"), encoding="utf-8") as f:
        return json.load(f)


def extract():
    """the shell's own words: string literals that read like something shown (a capital first,
    some lower case, not a path/key/command), outside tests and logging; plus the styles' and
    colour themes' names and descriptions"""
    lit = re.compile(r'(?<![A-Za-z0-9_#])"((?:[^"\\\n]|\\.)*)"')
    skip = re.compile(r'eprintln!|println!|panic!|assert|\.expect\(|Command::new|\.arg\(|\.args\(|font_note|note\(|log\(|#\[|unreachable!|env::var|include_|writeln!|write!\(|prof::|//')
    out = {}
    for f in sorted(glob.glob(os.path.join(SRC, "*.rs"))):
        # (what `#[cfg(test)]` marks is skipped: the item after it alone, to the brace that closes
        # it. Everything after the first one was skipped: main.rs has one near its top, and none
        # of the 16 000 lines after it were read)
        intest, depth, opened = False, 0, False
        for ln in open(f, encoding="utf-8"):
            if not intest and ln.strip().startswith("#[cfg(test)]"):
                intest, depth, opened = True, 0, False
                continue
            if intest:
                code = re.sub(r'"(?:[^"\\]|\\.)*"', '""', ln.split("//")[0])
                depth += code.count("{") - code.count("}")
                opened = opened or "{" in code
                if (opened and depth <= 0) or (not opened and code.rstrip().endswith(";")):
                    intest = False
                continue
            if skip.search(ln):
                continue
            for m in lit.finditer(ln):
                s = m.group(1)
                # (the text as the program has it: \" \\ and \u{…} written out; line breaks and tabs
                # are layout, not words)
                if "\\n" in s or "\\t" in s:
                    continue
                s = re.sub(r"\\u\{([0-9a-fA-F]+)\}", lambda x: chr(int(x.group(1), 16)), s).replace('\\"', '"').replace("\\'", "'").replace("\\\\", "\\")
                # (a heading or a note in Settings' order list: "#Look", "##Style", "~Point at…": its
                # words without the mark. They were never collected, and stayed English)
                if os.path.basename(f) == "prefs_order.rs":
                    s = re.sub(r"^(#+\^?|~)(?=[A-Z])", "", s)
                # (a sentence may start with its number: "{} notifications waiting")
                if "\\" in s or len(s) < 2 or not re.match(r"[A-Z0-9…↑←→]|\{\} [a-z]", s) or not re.search(r"[a-z]", s):
                    continue
                if re.search(r"[<>=_]|\S/\S*/|^/|^[A-Z_0-9]+$|\.(png|svg|json|conf|sh|py|so|desktop|txt|css|js|rs)\b|^[A-Z][a-z]+[A-Z]", s):
                    continue
                if re.search(r"\{[a-z_:0-9.?]+\}", s):
                    continue
                if s.startswith(("Mod", "Super", "Ctrl", "Alt", "Shift")) and "+" in s:
                    continue
                # (a colour's number)
                if re.match(r"0x[0-9a-fA-F]+$", s):
                    continue
                out[s] = s
    styles = open(os.path.join(ROOT, "shell", "core", "styles.js"), encoding="utf-8").read()
    for m in re.finditer(r'"(name|desc)":\s*"([^"]+)"', styles):
        out[m.group(2)] = m.group(2)
    for f in glob.glob(os.path.join(ROOT, "shell", "themes", "*.json")):
        try:
            v = json.load(open(f, encoding="utf-8"))
        except ValueError:
            continue
        for k in ("name", "desc"):
            if isinstance(v.get(k), str) and v[k]:
                out[v[k]] = v[k]
    # (a shortcut's name, put together in shell/scripts/keys.py)
    for w in KEY_NAMES:
        out[w] = w
    for w in ["minute", "minutes", "hour", "hours", "second", "seconds", "day", "days", "it", "{} next · {} back · {} skip"]:
        out[w] = w
    return out


def main():
    args = sys.argv[1:]
    en = {k: v for k, v in load("en").items() if not k.startswith("_")}
    codes = sorted(os.path.basename(f)[:-5] for f in glob.glob(os.path.join(CAT, "*.json")))
    if args[:1] in (["--extract"], ["--sync"]):
        now = extract()
        new = [k for k in now if k not in en]
        # (only what the code doesn't hold in any form: a short word ("top", "CPU"), or one that's
        # put together, isn't found as a text of its own but is asked for all the same)
        src = "".join(open(f, encoding="utf-8").read() for f in glob.glob(os.path.join(SRC, "*.rs")))
        held = [k for k in en if k not in now and json.dumps(k, ensure_ascii=False)[1:-1] in src]
        now.update((k, k) for k in held)
        old = [k for k in en if k not in now]
        print(f"{len(now)} in the code; {len(new)} not in en.json, {len(old)} in en.json no longer used")
        for k in new[:60]:
            print("  +", k)
        for k in old[:60]:
            print("  -", k)
        if args[0] == "--sync":
            for code in codes:
                c = load(code)
                meta = {k: v for k, v in c.items() if k.startswith("_")}
                body = {k: (k if code == "en" else c.get(k, "")) for k in now}
                with open(os.path.join(CAT, f"{code}.json"), "w", encoding="utf-8") as f:
                    json.dump({**meta, **body}, f, ensure_ascii=False, indent=1)
                    f.write("\n")
            print("synced", len(codes), "catalogues")
        return
    want = args[0] if args else None
    bad_total = 0
    for code in codes:
        if code == "en" or (want and code != want):
            continue
        c = load(code)
        done, missing, problems = 0, [], []
        for k in en:
            t = c.get(k, "")
            if not t:
                missing.append(k)
                continue
            done += 1
            if t.count("{}") != k.count("{}"):
                problems.append(f"{{}} differ: {k!r} → {t!r}")
            elif len(t) > max(14, 3 * len(k)):
                problems.append(f"long: {k!r} → {t!r}")
        for k in c:
            if not k.startswith("_") and k not in en:
                problems.append(f"not in en.json: {k!r}")
        bad_total += len(problems)
        print(f"{code:6} {c.get('_meta', {}).get('native', ''):14} {done:5}/{len(en)} ({100 * done / max(1, len(en)):5.1f} %)  missing {len(missing):4}  problems {len(problems)}")
        if want:
            for p in problems:
                print("  !", p)
            for k in missing:
                print("  ·", k)
    sys.exit(1 if bad_total and want else 0)


if __name__ == "__main__":
    main()
