#!/usr/bin/env python3
"""The installer's translations, checked: every text of en.json (the list of what the full-screen
installer shows) has a translation in each language's file here or, failing that, in the shell's
own (monolith/shell/i18n), with the same {} places.

    python3 install/i18n/check.py           what's missing, per language
    MONOLITH_TUI_MISSES=/tmp/misses.txt bash install/preview.sh --lang de
                                            records what a run showed untranslated
"""
import json, os, sys
here = os.path.dirname(os.path.abspath(__file__))
shell = os.path.join(here, "..", "..", "monolith", "shell", "i18n")
keys = json.load(open(os.path.join(here, "en.json"), encoding="utf-8"))
bad = 0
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
