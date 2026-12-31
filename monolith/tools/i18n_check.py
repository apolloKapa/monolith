#!/usr/bin/env python3
"""Monolith's translations: how complete each language is, and what's wrong.

    python3 tools/i18n_check.py              # a line a language: done, missing, problems
    python3 tools/i18n_check.py de           # German's missing entries and problems, in full
    python3 tools/i18n_check.py --extract    # the shell's words found in the code now, compared
                                             # with en.json (new ones, ones no longer used)
    python3 tools/i18n_check.py --sync       # en.json updated from the code, and every other
                                             # catalogue given the new entries (empty) and rid
                                             # of the old ones

Strata (the file manager, native/strata) has catalogues of its own in native/strata/i18n, built
into it. Its texts are the ones the code puts in tr()/trf()/count()/words!():

    python3 tools/i18n_check.py strata           # a line a language; fails on missing entries or on
                                                 # texts drawn without tr() (#63)
    python3 tools/i18n_check.py strata es        # Spanish's missing entries, in full
    python3 tools/i18n_check.py strata --bare    # texts that look drawn but aren't in tr() (a line
                                                 # that really isn't words says `// (not words)`)
    python3 tools/i18n_check.py strata --sync    # en.json made from the code; the others given the
                                                 # new entries (empty) and rid of the unused ones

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
    "Touchpad", "Centre the window", "Change how windows are arranged", "Keys on screen: count from zero",
    "Open a Terminal", "Switch windows, without the pictures", "Task manager", "Wellbeing (screen time)",
    "Chisel (autoclicker)", "Chisel (autoclicker): start or stop", "Chisel (autoclicker): start", "Chisel (autoclicker): stop",
    "Whiteboard over your apps", "Your phone's screen", "Your mango config (config.conf)",
    "Your sway config", "Your Bedrock config (config.toml)",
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
    # (Settings' rows: all of them, whatever else is on the line. The test
    # settings_rows_are_in_the_catalogue looks the same way)
    for m in re.finditer(r'(?:title|desc|label): "((?:[^"\\]|\\.)*)"', open(os.path.join(SRC, "prefs.rs"), encoding="utf-8").read()):
        t = m.group(1).replace('\\"', '"')
        if "\\" in t or len(re.findall("[a-z]", t)) < 3 or all(c.startswith("monolith ") and "(" not in c for c in t.split("  ·  ")):
            continue
        out[t] = t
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


# ---- Strata ----------------------------------------------------------------------------------

STRATA = os.path.join(ROOT, "native", "strata")
STRATA_CAT = os.path.join(STRATA, "i18n")
STRATA_LANGS = ["cs", "de", "el", "es", "fr", "it", "ja", "ko", "nl", "pl", "pt", "ro", "ru", "tr", "uk", "zh-CN"]


def _lex(src):
    """Rust string literals: (start, end, body); comments, chars, byte and raw strings passed over"""
    i, n, out = 0, len(src), []
    while i < n:
        c = src[i]
        if src.startswith("//", i):
            j = src.find("\n", i)
            i = n if j < 0 else j
            continue
        if src.startswith("/*", i):
            j = src.find("*/", i)
            i = n if j < 0 else j + 2
            continue
        prev_word = i > 0 and (src[i - 1].isalnum() or src[i - 1] == "_")
        m = re.match(r'b?r(#*)"', src[i:i + 40])
        if m and not prev_word:
            close = '"' + m.group(1)
            j = src.find(close, i + len(m.group(0)))
            i = n if j < 0 else j + len(close)
            continue
        if src.startswith('b"', i) and not prev_word:
            j = i + 2
            while j < n and src[j] != '"':
                j += 2 if src[j] == "\\" else 1
            i = j + 1
            continue
        if c == "'":
            m = re.match(r"'(\\u\{[0-9a-fA-F]+\}|\\.|[^\\'])'", src[i:i + 12])
            i += len(m.group(0)) if m else 1
            continue
        if c == '"':
            j = i + 1
            while j < n and src[j] != '"':
                j += 2 if src[j] == "\\" else 1
            out.append((i, j + 1, src[i + 1:j]))
            i = j + 1
            continue
        i += 1
    return out


def _unescape(b):
    b = re.sub(r"\\u\{([0-9a-fA-F]+)\}", lambda x: chr(int(x.group(1), 16)), b)
    return re.sub(r"\\(.)", lambda m: {"n": "\n", "t": "\t", "r": "\r", "0": "\0"}.get(m.group(1), m.group(1)), b)


def _test_spans(src, lits):
    """where `#[cfg(test)]` items are (they're never drawn)"""
    starts = {s: e for s, e, _ in lits}
    spans = []
    for m in re.finditer(r"#\[cfg\(test\)\]", src):
        j, depth, opened = m.end(), 0, False
        while j < len(src):
            if j in starts:
                j = starts[j]
                continue
            if src.startswith("//", j):
                j = src.find("\n", j)
                continue
            ch = src[j]
            if ch == "{":
                depth += 1
                opened = True
            elif ch == "}":
                depth -= 1
                if opened and depth == 0:
                    break
            elif ch == ";" and not opened:
                break
            j += 1
        spans.append((m.start(), j + 1))
    return spans


def _close(src, open_at, starts):
    """the ) that closes the ( at open_at, and where each top-level argument starts and ends"""
    depth, j, start, parts = 0, open_at, open_at + 1, []
    while j < len(src):
        if j in starts:
            j = starts[j]
            continue
        if src.startswith("//", j):
            j = src.find("\n", j)
            continue
        ch = src[j]
        if ch == "'":
            m = re.match(r"'(\\u\{[0-9a-fA-F]+\}|\\.|[^\\'])'", src[j:j + 12])
            if m:
                j += len(m.group(0))
                continue
        if ch in "([{":
            depth += 1
        elif ch in ")]}":
            depth -= 1
            if depth == 0:
                parts.append((start, j))
                return parts
        elif ch == "," and depth == 1:
            parts.append((start, j))
            start = j + 1
        j += 1
    return parts


_PH = re.compile(r"\{\{|\}\}|\{[^{}]*\}")


def _wordy(s):
    """whether a text reads like words for someone to read"""
    bare = _PH.sub("", s)
    if len(bare.strip()) < 2 or not re.search(r"[a-z]{2}", bare):
        return False
    # (a sentence, whatever is in it: "✗ It matches none…", "%Y year, %m month…"; a command line isn't)
    if re.search(r"[A-Za-z]{2,}[,:]? [a-z]{2,}", bare) and not re.search(r"(^| )--?[A-Za-z]|\$\{|\$\(|&&|\|\||^(sh|bash|ffmpeg|gio|git|pkexec|env) |^\s*<", bare):
        return True
    if re.match(r"[A-Z0-9…↑←→“\"(]", s) or s.startswith("{"):
        if re.search(r"[<>=_]|\S/\S*/|^/|^[A-Z_0-9]+$|\.(png|svg|json|conf|sh|py|so|desktop|txt|css|js|rs|xbel)\b|^[A-Z][a-z]+[A-Z]|^org\.|://|^\{\}[-./]|%[a-zA-Z]|^[A-Za-z]+:[A-Za-z]+$|^[0-9a-fA-F-]{8,}$|^0x[0-9a-fA-F]+$|^(Strata|Monolith)$", s):
            return False
        return True
    # (lower case: two words or more, letters only: "one place", "looking inside {} of {}…")
    plain = re.sub(r"[…,;!?()“”]|[.:](?=\s|$)", " ", bare).strip()
    return bool(re.fullmatch(r"[a-z][a-z' ]*[a-z]", plain)) and " " in plain and not s.startswith(" ")


# (where a text is a name the code compares or hands on, not words someone reads)
_NOT_DRAWN = re.compile(
    r"(==|!=|\.contains\(|starts_with\(|ends_with\(|strip_prefix\(|strip_suffix\(|trim_start_matches\(|trim_end_matches\(|matches!\(|\.join\(|\.env\(|\.arg\(|\.args\(|"
    r"Command::new\(|\.get\(|\.find\(|\.split\(|\.replace\(|\.replacen\(|eprintln!\(|println!\(|print!\(|eprint!\(|panic!\(|assert[a-z_]*!\(|\.expect\(|write!\(|writeln!\(|"
    r"unreachable!\(|env::var\(|var_os\(|include_str!\(|Id::new\(|Id::unique\(|id_salt\(|\.with\(|user_dir\(|with_file_name\(|with_extension\(|call_method\(|\.call::<[^>]*>\(|"
    r"ini_get\(|\.call\(|get_temp\(|insert_temp\(|Some\(|\bcase\b)\s*(\[\s*)?$"
)


def strata_scan():
    """(keys asked for: {text: first place}, texts drawn outside tr(): [(place, text)])"""
    keys, bare = {}, []
    src_dir = os.path.join(STRATA, "src")
    for f in sorted(glob.glob(os.path.join(src_dir, "**", "*.rs"), recursive=True)):
        rel = os.path.relpath(f, src_dir)
        if rel in ("shots.rs", "i18n.rs") or rel.startswith("skin" + os.sep):
            continue
        src = open(f, encoding="utf-8").read()
        lits = _lex(src)
        starts = {s: e for s, e, _ in lits}
        tests = _test_spans(src, lits)
        inside = set()
        for m in re.finditer(r"(?<![A-Za-z0-9_])(tr|trf|count|words!)\(", src):
            if any(a <= m.start() < b for a, b in tests):
                continue
            parts = _close(src, m.end() - 1, starts)
            want = parts[1:3] if m.group(1) == "count" else parts[:1]
            for a, b in want:
                for s, e, body in lits:
                    if a <= s and e <= b:
                        k = _unescape(body)
                        keys.setdefault(k, f"{rel}:{src.count(chr(10), 0, s) + 1}")
                        inside.add(s)
        for s, e, body in lits:
            if s in inside or any(a <= s < b for a, b in tests):
                continue
            text = _unescape(body)
            if not _wordy(text):
                continue
            # (the keys' own names: "Ctrl+Shift+Z, Ctrl+Y")
            if rel == "keys.rs" and re.fullmatch(r"[A-Z][A-Za-z0-9]*(\+[A-Za-z0-9]*)*(, [A-Z][A-Za-z0-9]*(\+[A-Za-z0-9]*)*)*", text):
                continue
            ls = src.rfind("\n", 0, s) + 1
            le = src.find("\n", e)
            line = src[ls:le]
            prev = src[max(0, ls - 400):max(0, ls - 1)].split("\n")[-1]
            if "// (not words)" in line or "// (not words" in prev:
                continue
            before = src[ls:s]
            if _NOT_DRAWN.search(before) or re.match(r"\s*(=>|\||==|!=|\)\s*=>)", src[e:e + 40]):
                continue
            if re.search(r"(eprintln|println|print|eprint|panic|assert|assert_eq|write|writeln|unreachable)!\(", before):
                continue
            # (a format! with specs ({:02}) is a number's layout; anything else is a sentence)
            bare.append((f"{rel}:{src.count(chr(10), 0, s) + 1}", text))
    return keys, bare


def strata_load(code):
    p = os.path.join(STRATA_CAT, f"{code}.json")
    try:
        with open(p, encoding="utf-8") as f:
            return json.load(f)
    except (OSError, ValueError):
        return {}


def strata_main(args):
    keys, bare = strata_scan()
    if args[:1] == ["--list"]:
        for k in keys:
            print("K\t" + k.replace("\n", "⏎"))
        for at, t in bare:
            print(f"B\t{at}: {t}")
        return
    if args[:1] == ["--bare"]:
        for at, t in bare:
            print(f"{at}\t{t}")
        print(f"{len(bare)} texts drawn without tr()", file=sys.stderr)
        sys.exit(1 if bare else 0)
    if args[:1] == ["--sync"]:
        for code in ["en"] + STRATA_LANGS:
            c = strata_load(code)
            meta = {k: v for k, v in c.items() if k.startswith("_")}
            body = {k: (k if code == "en" else c.get(k, "")) for k in sorted(keys, key=str.lower)}
            with open(os.path.join(STRATA_CAT, f"{code}.json"), "w", encoding="utf-8") as f:
                json.dump({**meta, **body}, f, ensure_ascii=False, indent=1)
                f.write("\n")
        print(f"synced {len(STRATA_LANGS) + 1} catalogues, {len(keys)} texts")
        return
    want = args[0] if args else None
    en = strata_load("en")
    bad = 0
    no_en = [k for k in keys if k not in en]
    if no_en:
        bad += len(no_en)
        print(f"en     {len(no_en)} texts the code asks for aren't in en.json (run with --sync)")
    for code in STRATA_LANGS:
        if want and code != want:
            continue
        c = strata_load(code)
        missing = [k for k in keys if not c.get(k)]
        holes = lambda t: t.count("{}") + len(set(re.findall(r"\{\d\}", t)))
        problems = [f"{{}} differ: {k!r} → {c[k]!r}" for k in keys if c.get(k) and holes(c[k]) != k.count("{}")]
        problems += [f"not used: {k!r}" for k in c if not k.startswith("_") and k not in keys]
        bad += len(missing) + len([p for p in problems if not p.startswith("not used")])
        print(f"{code:6} {len(keys) - len(missing):5}/{len(keys)}  missing {len(missing):4}  problems {len(problems)}")
        if want:
            for p in problems:
                print("  !", p)
            for k in missing:
                print("  ·", k)
    if bare:
        print(f"{len(bare)} texts drawn without tr() (--bare lists them)")
    sys.exit(1 if bad or bare else 0)


if __name__ == "__main__":
    if sys.argv[1:2] == ["strata"]:
        strata_main(sys.argv[2:])
    else:
        main()
