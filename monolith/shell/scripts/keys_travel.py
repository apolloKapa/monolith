#!/usr/bin/env python3
"""Your own keyboard shortcuts, taken along to the next desktop.

    keys_travel.py DESKTOP [--new]     DESKTOP: niri, hyprland, mango, driftwm, umbriel, sway, bedrock
                                       --new: Monolith's first start on this PC

The shell runs this when it starts. Every desktop keeps its shortcuts in a file of its own, so the ones
you added or changed stayed behind when you logged into another. On another desktop than last time, the
keys that are yours on the last one (not Monolith's as they come) are put here too:
  - your key wins over what Monolith has on it (that shortcut stays in the list, without keys), but
    Monolith never loses its last key for the launcher, Settings or the lock
  - a key you set here yourself stays, unless you changed it on the other desktop since
  - one that came along and that you took away here doesn't come back
  - what this desktop has no word for, or your own config here binds already, is left out
Kept in ~/.local/state/monolith/keys-travel.json: the last desktop, what came along to each, and what
was yours on each when you got there, and at any time you left it.
Prints JSON: {"n": how many came along, "from": the desktop's name} (and "error").
"""
import contextlib
import io
import json
import os
import re
import shlex
import shutil
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import keys as K  # noqa: E402

sys.path.insert(0, K.MODULES or "")
STATE = os.path.join(os.environ.get("XDG_STATE_HOME") or os.path.join(K.HOME, ".local", "state"), "monolith", "keys-travel.json")
CONF = K.CONF if os.path.isabs(K.CONF) else os.path.join(K.HOME, ".config")
MAPS = {"mango": os.path.join(K.MANGO_DIR, "monolith/keymap.kdl"), "driftwm": "driftwm/monolith/keymap.kdl", "umbriel": "umbriel/monolith/keymap.kdl",
        "sway": "sway/monolith/keymap.kdl", "bedrock": "bedrock/keymap.kdl"}
NAMES = {"hyprland": "Hyprland", "driftwm": "DriftWM", "umbriel": "Umbriel", "bedrock": "Bedrock"}
HEAD = "    // ── Your keys from another desktop " + "─" * 30
# (a desktop's own command: nothing on another)
ONLY = {"hyprland": r"\bhyprctl\b", "sway": r"\bswaymsg\b", "mango": r"\bmmsg\b", "niri": r"\bniri\b.{1,3}\bmsg\b",
        "bedrock": r"\bbedrock\b.{1,3}\bmsg\b", "umbriel": r"\bumbriel\b.{1,3}\bmsg\b", "driftwm": r"\bdriftwm\b"}


def here():
    """The desktop this runs on, as keys.py sees it."""
    if K.HYPR:
        return "hyprland"
    if K.MANGO:
        return "mango"
    if K.TOMLWM:
        return K.TOMLWM[0].lower()
    return "bedrock" if K.ROCK else "sway" if K.SWAY else "niri" if os.environ.get("NIRI_SOCKET") else None


def chord(key):
    pk = K.parse_key(key)
    return "+".join(pk[0] + [pk[1]]).lower() if pk and pk[1] else None


def act(raw):
    """What a shortcut does, to compare two: a program's key the same whichever way it's written."""
    said = K.norm(raw)
    m = re.match(r"spawn(?:-sh)?\s+(.*)$", said)
    return "run " + " ".join("monolith" if w.endswith("/monolith") else w for w in m.group(1).split()) if m else said


def binds(path, whole=False):
    """[(key, action, options)] in a keymap file."""
    try:
        lines = open(path, encoding="utf-8").read().split("\n")
    except (OSError, UnicodeDecodeError):
        return []
    was, K.WHOLE = K.WHOLE, whole
    rows = K.bind_rows(lines)
    K.WHOLE = was
    out = []
    for i, line in enumerate(lines):
        m = K.NIRI_BIND.match(line) if (rows is None or i in rows) and not line.strip().startswith("//") else None
        if m and chord(m.group(2)):
            out.append((m.group(2), m.group(4), m.group(3).strip()))
    return out


def shipped():
    text = K.shipped_keymap() or ""
    return [(m.group(2), m.group(4)) for line in text.split("\n") if not line.strip().startswith("//") for m in [K.NIRI_BIND.match(line)] if m]


def hypr_own():
    """Hyprland: the keys in your config, and those changed in Settings there (kept as changes)."""
    try:
        import keys_from_hypr as kh
    except ImportError:
        return []
    now, got = {chord(k): (k, raw) for k, raw in shipped()}, {}
    for op in K.load_over()["ops"]:
        key = chord(op.get("key") or "")
        if op.get("op") == "move":
            to, was = chord(op.get("to") or ""), now.pop(key, None)
            got.pop(key, None)
            if to and was:
                now[to] = got[to] = (op["to"], was[1])
        elif op.get("op") == "add":
            for k, raw in kh.theirs([(op.get("lua") or "", True), (op.get("conf") or "", False)]):
                now[key] = got[key] = (k, raw)
        else:
            now.pop(key, None)
            got.pop(key, None)
    # (your config's win over Monolith's file there)
    for k, raw in kh.theirs():
        got[chord(k)] = (k, raw)
    return [(k, raw, "") for k, raw in got.values()]


def own(desktop):
    """The keys that are yours on a desktop: {chord: (key, action, options)}."""
    if desktop == "hyprland":
        all_ = hypr_own()
    elif desktop == "niri":
        niri = K.NIRI_KEYS if here() == "niri" else None
        whole = K.WHOLE if niri else False
        if not niri:
            niri, whole = niri_file()
        all_ = binds(niri, whole)
    else:
        all_ = binds(os.path.join(CONF, MAPS[desktop]))
    ship = {(chord(k), act(raw)) for k, raw in shipped()}
    return {chord(k): (k, plain(raw), props) for k, raw, props in all_ if (chord(k), act(raw)) not in ship}


def niri_file():
    """niri's shortcuts, looked at from another desktop (keys.py's names mean this one's)."""
    was, K.NIRI_KEYS = K.NIRI_KEYS, os.path.join(K.CONF, "niri", "config", "keybinds.kdl")
    try:
        return K.niri_keys_file()
    finally:
        K.NIRI_KEYS = was


def plain(raw):
    """One of Monolith's commands as its own keys write it, so Settings knows it by its name."""
    m = re.match(r'spawn-sh\s+"((?:[^"\\\s]*/)?monolith(?: [\w./-]+)*)"$', raw.strip())
    if not m:
        return raw
    words = m.group(1).split()
    return "spawn " + " ".join('"%s"' % w for w in [K.MONOLITH] + words[1:])


def words_of(raw):
    try:
        return shlex.split(raw)
    except ValueError:
        return []


def ask(fn, *a):
    """One of keys.py's changes: it answers by printing and leaving. Its error, or None."""
    said = io.StringIO()
    try:
        with contextlib.redirect_stdout(said):
            fn(*a)
    except SystemExit:
        pass
    try:
        got = json.loads(said.getvalue().strip().split("\n")[-1] or "{}")
    except ValueError:
        return "no answer"
    return None if got.get("ok") else got.get("error") or "no answer"


def keeps_way_in(want, have):
    """`want` without what would take Monolith's last key for the launcher, Settings or the lock."""
    out = dict(want)
    while True:
        after = [act(raw) for c, (_, raw, _p) in {**have, **out}.items()]
        bad = [c for c in out if c in have and K.KEEP.search(act(have[c][1])) and act(have[c][1]) not in after]
        if not bad:
            return out
        for c in bad:
            del out[c]


def put_hypr(want, mine):
    import hypr_keys
    _, my_keys, lua = K.hypr_paths()
    taken = {chord(k) for k in K.user_bound(my_keys, lua)}
    have = {chord(k): (k, raw, "") for k, raw in shipped()}
    have.update(mine)
    ops, done = [], {}
    for c, (key, raw, props) in keeps_way_in({c: v for c, v in want.items() if c not in taken}, have).items():
        words = words_of(raw)
        cmd = words and hypr_keys.command_of(words, K.MONOLITH)
        got = K.hypr_action({"type": "app", "cmd": cmd}, lua) if cmd else words and (K.hypr_niri(words) or (None, None))[0 if lua else 1]
        if not got:
            continue
        if c in mine:
            ops.append({"op": "remove", "key": mine[c][0]})
        ops.append(K.hypr_add(key, got, "", lua))
        done[c] = want[c]
    err = ask(K.hypr_change, ops) if ops else None
    return ({}, err) if err else (done, None)


def put(want, mine, desktop):
    """The keys in this desktop's keymap: ({those that are there now}, error)."""
    can = K.can_do({v[1] for v in want.values()})
    want = {c: v for c, v in want.items() if v[1] in can and not K.refused(K.parse_key(v[0]))}
    if not want:
        return {}, None
    if K.ROCK:
        K.NIRI_KEYS = K.rock_keymap(True)
    path = K.NIRI_KEYS
    before = open(path, encoding="utf-8").read()
    want = keeps_way_in(want, {chord(k): (k, raw, p) for k, raw, p in binds(path, K.WHOLE)})

    def write(some):
        lines = before.split("\n")
        for c, (key, raw, props) in some.items():
            while True:
                i, _ = K.niri_find(lines, key)
                if i is None:
                    break
                if c in mine:
                    del lines[i]
                else:
                    K.turn_off(lines, key)
        new = ["    %s%s { %s; }" % (K.niri_key(*K.parse_key(key)), " " + props if props else "", raw.strip().rstrip(";")) for key, raw, props in some.values()]
        res = K.put_in_binds(lines, HEAD, new)
        if isinstance(res, str):
            return res
        with open(path + ".new", "w", encoding="utf-8") as f:
            f.write("\n".join(res))
        shutil.copymode(path, path + ".new")
        os.replace(path + ".new", os.path.realpath(path))
        return None

    # (one your own config here has already: it wouldn't work, so what was on it stays)
    err = write(want)
    works = None if err else K.in_force(path)
    if works is not None:
        want = {c: v for c, v in want.items() if (tuple(K.parse_key(v[0])[0]), K.parse_key(v[0])[1].lower()) in works}
        err = write(want) if want else None
    if not want:
        open(path, "w", encoding="utf-8").write(before)
        return {}, err
    err = err or K.keys_ok()
    if err and desktop == "niri" and len(want) > 1:
        # (one this niri doesn't take: the others all the same)
        took = {}
        for c, v in want.items():
            if not write({**took, c: v}) and not K.keys_ok():
                took[c] = v
        if took:
            want, err = took, write(took)
    if err:
        open(path, "w", encoding="utf-8").write(before)
        K.keys_ok()
        return {}, err
    if not os.path.exists(path + ".before-travel"):
        with open(path + ".before-travel", "w", encoding="utf-8") as f:
            f.write(before)
    return want, None


def chosen(theirs, mine, had, left, snap, free_only, taken):
    """Which of the last desktop's keys are to come along (see the top)."""
    out = {}
    for c, v in theirs.items():
        a = act(v[1])
        # (it came along before, or it went from here to there in the first place)
        if had.get(c) == a or left.get(c) == a or c in mine and act(mine[c][1]) == a:
            continue
        came = c in mine and had.get(c) == act(mine[c][1])
        changed = snap is not None and snap.get(c) != a
        if c in mine and not came and not changed or free_only and c in taken:
            continue
        out[c] = v
    return out


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    desk = args[0] if args else here()
    if desk != here() or desk is None:
        return {"n": 0, "error": "not on " + str(desk)}
    try:
        with open(STATE, encoding="utf-8") as f:
            st = json.load(f)
        if not isinstance(st, dict):
            st = {}
    except (OSError, ValueError):
        st = {}
    last = st.get("last")
    if last == desk:
        return {"n": 0}
    mine, free_only = own(desk), False
    if last not in NAMES and last not in ("niri", "mango", "sway"):
        # (never kept before: Hyprland's come along at Monolith's first start here. On a Bedrock used
        # already, where they never did until now, only on keys nothing has yet)
        last = "hyprland" if desk != "hyprland" and ("--new" in sys.argv or desk == "bedrock") else None
        free_only = "--new" not in sys.argv
    had, snaps = st.setdefault("came", {}).setdefault(desk, {}), st.setdefault("yours", {})
    gone = st.setdefault("left", {})
    n, err = 0, None
    if last:
        yours = own(last)
        gone.setdefault(last, {}).update({c: act(v[1]) for c, v in yours.items()})
        theirs = {c: v for c, v in yours.items() if not any(re.search(r, v[1]) for d, r in ONLY.items() if d != desk)}
        used = set(mine) | {chord(k) for k, _ in shipped()}
        want = chosen(theirs, mine, had, gone.get(desk, {}), snaps.get(last), free_only, used)
        if want:
            try:
                got, err = put_hypr(want, mine) if K.HYPR else put(want, mine, desk)
            except OSError as e:
                # (no file for them here, or one that can't be written: a config made by Nix)
                got, err = {}, "%s: %s" % (e.strerror, e.filename)
            n = len(got)
        # (seen: asked for once, not again at every login. After an error they're tried again)
        if not err:
            had.update({c: act(v[1]) for c, v in theirs.items()})
    st["last"] = desk
    snaps[desk] = {c: act(v[1]) for c, v in own(desk).items()}
    os.makedirs(os.path.dirname(STATE), exist_ok=True)
    with open(STATE + ".new", "w", encoding="utf-8") as f:
        json.dump(st, f, indent=1)
    os.replace(STATE + ".new", STATE)
    return {"n": n, "from": NAMES.get(last, last), **({"error": err} if err else {})}


if __name__ == "__main__":
    print(json.dumps(main()))
