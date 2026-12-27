#!/usr/bin/env python3
"""The installer's translations, checked: every text of en.json (the list of what the full-screen
installer shows) has a translation in each language's file here or, failing that, in the shell's
own (monolith/shell/i18n), with the same {} places.

    python3 install/i18n/check.py           what's missing, per language
    MONOLITH_TUI_MISSES=/tmp/misses.txt bash install/preview.sh --lang de
                                            records what a run showed untranslated
"""
import json, os, re, sys
here = os.path.dirname(os.path.abspath(__file__))
shell = os.path.join(here, "..", "..", "monolith", "shell", "i18n")
keys = json.load(open(os.path.join(here, "en.json"), encoding="utf-8"))
bad = 0

# The pages' own texts (modules/wizard.sh) that en.json doesn't list: such a text is shown in English
# in every language and nothing above notices (Bedrock's texts and the Welcome page's first paragraph
# were, until 8.2.1). Names that are the same everywhere are let through.
NAMES = {"Portage", "DriftWM", "Hyprland", "Bedrock", "Umbriel", "Monolith", "Strata", "Vessel"}
try:
    shell_en = set(json.load(open(os.path.join(shell, "de.json"), encoding="utf-8")))
except (OSError, ValueError):
    shell_en = set()
unlisted = []
for n, line in enumerate(open(os.path.join(here, "..", "modules", "wizard.sh"), encoding="utf-8"), 1):
    if line.lstrip().startswith("#"):
        continue
    # (every quoted text, and the ones handed to T inside a $( ), which the plain pairing of quotes skips)
    for m in list(re.finditer(r'"((?:[^"\\]|\\.)*)"', line)) + list(re.finditer(r'\bT "((?:[^"\\]|\\.)*)"', line)):
        # (what comes after $A fills the {} places: only the text before it is looked up)
        t = re.split(r"\$\{?A\}?", m.group(1))[0].replace('\\"', '"').replace("\\`", "`").replace("\\\\", "\\")
        if "$" in t or "%s" in t or "\\e" in t or not re.search(r"[A-Za-z]{3,}", t):
            continue
        if not (re.match(r"[A-Z]|\{\} ", t) and (" " in t or len(t) > 3)) or re.fullmatch(r"[A-Z_0-9]+", t):
            continue
        if t not in keys and t not in shell_en and t not in NAMES and t not in unlisted:
            unlisted.append(t)
            print("wizard.sh:%d  not in en.json: %r" % (n, t))
bad += len(unlisted)
for f in sorted(os.listdir(here)):
    if not f.endswith(".json") or f == "en.json":
        continue
    lang = f[:-5]
    own = json.load(open(os.path.join(here, f), encoding="utf-8"))
    try:
        other = json.load(open(os.path.join(shell, f), encoding="utf-8"))
    except (OSError, ValueError):
        other = {}
    missing = [k for k in keys if not (own.get(k) or (isinstance(other.get(k), str) and other.get(k)))]
    wrong = [k for k in keys if own.get(k) and own[k].count("{}") != k.count("{}")]
    extra = [k for k in own if k not in keys]
    print("%-6s %3d of %d%s%s%s" % (lang, len(keys) - len(missing), len(keys),
          "  missing: %r" % missing[:5] if missing else "", "  {} differ: %r" % wrong[:5] if wrong else "",
          "  not used any more: %r" % extra[:5] if extra else ""))
    bad += len(missing) + len(wrong)
sys.exit(1 if bad else 0)
