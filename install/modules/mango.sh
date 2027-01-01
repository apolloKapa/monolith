#!/usr/bin/env bash
# Monolith as the shell on mango (mangowm), only when chosen (the installer, or `monolith mango on`;
# `monolith mango off` undoes it). It never uninstalls or edits another shell's own files. In
# ~/.config/mango it backs everything up first, turns off (comments out) the keys and another
# shell's start-up lines, and keeps everything of its own in one labelled folder,
# ~/.config/mango/monolith/ (start, keybinds, rules, settings: what Settings changes, and my-keys:
# yours, never changed), loaded by monolith/init.conf with one line at the end of your config.conf.
# The first time, settings.conf starts from what you had on niri (gaps, borders, corners, keyboard
# languages, mouse) and the cursor in use, so mango looks and types the same.
#
# Keys: Monolith's own layout, the same as on niri (made from its niri keymap by mango_keys.py).
# mango counts two binds of one key as a conflict, so every other bind in your files is turned off,
# and a key you bind in monolith/my-keys.conf wins: Monolith leaves it out of its own file.

MANGO_DIR="$HOME/.config/mango"
MANGO_BACKUP="$HOME/.config/mango.before-monolith"
MANGO_MARK="monolith-off: "
MANGO_MODULES="$(cd "$(dirname "${BASH_SOURCE[0]:-$0}")" && pwd)"
. "$MANGO_MODULES/keepsafe.sh"

mango_present() { command -v mango >/dev/null 2>&1; }

# (Monolith's files are there, and a config of yours loads them: one put back from a copy may not)
mango_switched() { [ -f "$MANGO_DIR/monolith/init.conf" ] && grep -qsE '^[[:space:]]*source[[:space:]]*=.*monolith/init\.conf' "$MANGO_DIR"/*.conf; }

# Monolith's niri keymap: mango's own copy (shortcuts changed in Settings), the installed copy, or the repo's
_mango_keymap() {
    local f
    for f in "$MANGO_DIR/monolith/keymap.kdl" "$MANGO_MODULES/../niri-keybinds.kdl" "$HOME/.local/share/monolith/install/niri-keybinds.kdl" "$MANGO_MODULES/../../config/niri/config/keybinds.kdl"; do
        [ -f "$f" ] && { echo "$f"; return; }
    done
}

# mango's own default config (its keys turned off below), where this mango was installed
_mango_default() {
    local b d
    b="$(command -v mango 2>/dev/null)"
    for d in /etc/mango/config.conf /usr/local/etc/mango/config.conf ${b:+"$(dirname "$b")/../etc/mango/config.conf"}; do
        [ -f "$d" ] && { echo "$d"; return; }
    done
}

# Settings' script for mango (scripts/mango_conf.py): the repo's, or the installed copy
_mango_conf() {
    local f
    for f in "$MANGO_MODULES/../../monolith/shell/scripts/mango_conf.py" "$MANGO_MODULES/../../shell/scripts/mango_conf.py" "$HOME/.local/share/monolith/shell/scripts/mango_conf.py"; do
        [ -f "$f" ] && { echo "$f"; return; }
    done
}

# Monolith's files: start (at login, its environment, its menus' layer rules), keybinds, init
_mango_write() {
    local m="$HOME/.local/bin/monolith" d="$MANGO_DIR/monolith" src keys f yours=()
    # (a system package's, NixOS's: by its name, which is on every PATH there)
    [ -x "$m" ] || ! command -v monolith >/dev/null 2>&1 || m=monolith
    mkdir -p "$d" || return 1
    # (the keys first, and only when they could be made: yours are turned off by now)
    src="$(_mango_keymap)"
    [ -n "$src" ] || return 1
    while IFS= read -r -d '' f; do yours+=("$f"); done < <(find "$MANGO_DIR" -maxdepth 2 \( -name "*.conf" -o -name "*.toml" \) -not -path "$d/*" -print0 2>/dev/null)
    keys="$(python3 "$MANGO_MODULES/mango_keys.py" "$src" "$m" "$d/my-keys.conf" "${yours[@]}")" || return 1
    printf '%s\n' "$keys" | grep -q '^bind' || return 1
    cat > "$d/start.conf" <<EOF || return 1
# Monolith starting at login, and its environment. Rewritten on every update.
# Qt apps (and the shell) take their icons and colours from qt6ct
env=QT_QPA_PLATFORMTHEME,qt6ct
exec_once=$m start --login
EOF
    cat > "$d/rules.conf" <<'EOF'
# Monolith's menus, bar and dock come and go their own way: mango's own animation and shadow for
# layers would draw a second, stretched copy around them. Blur behind them is Settings' (shell.conf:
# mango takes the last rule that fits, so it isn't turned off here). Rewritten on every update.
layer_rule=no_animation:1,no_shadow:1,layer_name:^(monolith-.*|notifications)$
EOF
    [ -f "$d/my-keys.conf" ] || cat > "$d/my-keys.conf" <<'EOF'
# Your own keys and settings for mango, kept as they are by Monolith's updates. A key bound here
# wins: Monolith leaves it out of its keybinds. Same format as mango's config, e.g.
#   bind=SUPER,Return,spawn,foot
EOF
    {
        echo "# Monolith's keys, the same layout as on niri. Rewritten on every update: keys of your own go"
        echo "# in my-keys.conf (a key you set there wins, and Monolith leaves it out of this file)."
        echo ""
        printf '%s\n' "$keys"
    } > "$d/keybinds.conf.new" && mv "$d/keybinds.conf.new" "$d/keybinds.conf" || return 1
    # what Settings changes (Windows, Displays, Devices, the cursor): made once, from what niri had
    if [ ! -f "$d/settings.conf" ]; then
        src="$(_mango_conf)"
        [ -n "$src" ] && python3 "$src" seed "$HOME/.config/niri" >/dev/null 2>&1
        [ -f "$d/settings.conf" ] || echo "# Written by Monolith (Settings): what you set there for mango." > "$d/settings.conf"
    fi
    # what the shell writes from its own settings (blur behind its panels, Desktop mode's windows):
    # there from the start, so the line that loads it never points at nothing
    [ -f "$d/shell.conf" ] || printf '%s\n' "# Written by Monolith from its own settings (blur behind its panels, Desktop mode's" "# windows). Changes here are replaced." > "$d/shell.conf"
    cat > "$d/init.conf" <<EOF
# Monolith on mango: its files, in order (yours, my-keys.conf, last). Loaded by one line at the end
# of ~/.config/mango/config.conf; \`monolith mango off\` takes it out again.
source=$d/start.conf
source=$d/rules.conf
source=$d/shell.conf
source=$d/settings.conf
source=$d/keybinds.conf
source=$d/my-keys.conf
EOF
}

# the line that loads Monolith's files, at the end of config.conf
_mango_hook() {
    local c="$MANGO_DIR/config.conf" line="source=$MANGO_DIR/monolith/init.conf"
    grep -qxF "$line" "$c" 2>/dev/null && return
    # (a file not ending in a line break gets one, so the lines below start lines of their own)
    [ -s "$c" ] && [ -n "$(tail -c1 "$c")" ] && echo >> "$c"
    { echo "# Monolith (its files: monolith/; undo: monolith mango off)"; echo "$line"; } >> "$c"
}

# In your files (not Monolith's folder): every key bind (Monolith's keys take them all; mouse
# drags, gestures and switches stay) and another shell's start-up lines (its bar, notifications,
# wallpaper: Monolith has its own). Turned off with a mark, so `monolith mango off` can turn them on.
# Both of mango's formats: .conf (bind=…, exec_once=…) and .toml ([bind.default] tables,
# exec_once = "…" or a list of them; of a list the other shell's entries go and the rest stay,
# on a line of Monolith's own that the undo takes out again).
MANGO_ADDED="# monolith-added"
_mango_turn_off() {
    local f
    while IFS= read -r -d '' f; do
        case "$f" in "$MANGO_DIR/monolith/"*) continue ;; esac
        python3 - "$f" "$MANGO_MARK" "$MANGO_MODULES" "$MANGO_ADDED" <<'PY'
import json, os, re, sys
try:
    import tomllib
except ImportError:
    tomllib = None
path, mark, mods, added = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4]
sys.path.insert(0, mods)
from merge_keys import autostart_off, without_shells
lines = open(path, encoding="utf-8", errors="surrogateescape").read().split("\n")
out, changed = [], False

def off(line):
    ind = line[:len(line) - len(line.lstrip())]
    return "%s# %s%s" % (ind, mark, line[len(ind):])

def toml(text):
    """The text read as TOML, or None."""
    try:
        return tomllib.loads(text)
    except (tomllib.TOMLDecodeError, ValueError):
        return None

def commands(v):
    return [v] if isinstance(v, str) else [x for x in v if isinstance(x, str)] if isinstance(v, list) else []

def rest(conf):
    """What must be the same before and after: everything but the keys, and the start-up commands
    that aren't another shell's."""
    c = {k: v for k, v in conf.items() if k not in ("bind", "keybind", "axisbind")}
    for table in [c] + [v for v in c.values() if isinstance(v, dict)]:
        for k in ("exec_once", "exec"):
            if k in table:
                table[k] = [x for x in map(without_shells, commands(table[k])) if x]
                if not table[k]:
                    del table[k]
    return {k: v for k, v in c.items() if v != {}}

if path.endswith(".toml") and tomllib is None:
    sys.exit("mango: reading config.toml needs Python 3.11 or newer")
if path.endswith(".toml"):
    sec, i = "", 0
    while i < len(lines):
        line = lines[i]
        st = line.strip()
        i += 1
        if not st or st.startswith("#"):
            out.append(line)
            continue
        m = re.match(r"^\s*\[+\s*([^\]\s]+)\s*\]+\s*(#.*)?$", line)
        if m:
            sec = m.group(1)
            out.append(line)
            continue
        base = sec.split(".")[0]
        if base in ("bind", "keybind", "axisbind"):
            out.append(off(line))
            changed = True
            continue
        m = re.match(r"^(\s*)(exec_once|exec)\s*=\s*(.*)$", line)
        if not m:
            out.append(line)
            continue
        # (the statement: this line, and the ones after it that a list runs over. TOML's own reader
        # says where it ends and what the commands are: a # or a quote inside one was misread,
        # and the commands after it were lost)
        stmt, got = [line], toml(line.strip())
        while got is None and i < len(lines):
            stmt.append(lines[i])
            i += 1
            got = toml("\n".join(stmt))
        if got is None:
            out.append(line)
            i -= len(stmt) - 1
            continue
        vals = commands(got.get(m.group(2)))
        keep = [x for x in map(without_shells, vals) if x]
        if keep == vals:
            out.extend(stmt)
            continue
        out.extend(off(l) for l in stmt)
        if keep:
            out.append("%s%s = [%s]  %s" % (m.group(1), m.group(2), ", ".join(json.dumps(k, ensure_ascii=False) for k in keep), added))
        changed = True
else:
    for line in lines:
        m = re.match(r"^(\s*)(bind[a-z]*|axisbind|exec_once|exec)\s*=\s*(.*)$", line)
        if m and (m.group(2).startswith("bind") or m.group(2) == "axisbind" or autostart_off(m.group(3))):
            left = without_shells(m.group(3)) if m.group(2).startswith("exec") else ""
            line = off(line)
            changed = True
            # (what else it started; the shell that runs it takes the mark for a comment)
            if left:
                line += "\n%s%s=%s %s" % (m.group(1), m.group(2), left, added)
        out.append(line)
if changed:
    text = "\n".join(out)
    # (nothing else may have changed: read before and after)
    if path.endswith(".toml"):
        before, after = toml("\n".join(lines)), toml(text)
        if before is not None and (after is None or rest(before) != rest(after)):
            sys.exit("mango: %s couldn't be changed safely" % path)
    tmp = os.path.realpath(path) + ".monolith-new"
    with open(tmp, "w", encoding="utf-8", errors="surrogateescape") as f:
        f.write(text)
    os.chmod(tmp, os.stat(path).st_mode & 0o777)
    os.replace(tmp, os.path.realpath(path))
PY
        [ $? -eq 0 ] || return 1
    done < <(ks_files "$MANGO_DIR" \( -name "*.conf" -o -name "*.toml" \) -not -path "$MANGO_DIR/monolith/*")
}

# Options this mango doesn't know: a newer mango took one out (0.19.10: drag_tile_small) while its
# older default config, which most configs start from, still sets it. mango then puts an error
# bar across the top of the screen at every start. Found with mango's own check and turned off
# with the mark, in your files only (not Monolith's folder). Prints the names turned off.
mango_unknown_off() {
    mango_present && [ -f "$MANGO_DIR/config.conf" ] || return 0
    mango -p -c "$MANGO_DIR/config.conf" 2>&1 | python3 -c '
import os, re, sys
root, mark = os.path.realpath(sys.argv[1]), sys.argv[2]
text = re.sub(r"\x1b\[[0-9;]*m", "", sys.stdin.read())
found, name = {}, None
for line in text.split("\n"):
    m = re.search(r"Unknown keyword:\s*(\S+)", line)
    if m:
        name = m.group(1)
        continue
    m = re.search(r"\[Index\]\s+(.+):(\d+)\s*$", line)
    if m and name:
        found.setdefault(os.path.realpath(m.group(1)), []).append((int(m.group(2)), name))
        name = None
done = []
for path, hits in found.items():
    if not path.startswith(root + os.sep) or path.startswith(os.path.join(root, "monolith") + os.sep):
        continue
    try:
        lines = open(path, encoding="utf-8", errors="surrogateescape").read().split("\n")
    except OSError:
        continue
    changed = False
    for n, key in hits:
        if not 0 < n <= len(lines):
            continue
        line = lines[n - 1]
        # (the line mango means, still that option: the file as it was checked)
        if not re.match(r"^\s*[\"\x27]?%s[\"\x27]?\s*=" % re.escape(key), line):
            continue
        ind = line[:len(line) - len(line.lstrip())]
        lines[n - 1] = "%s# %s%s" % (ind, mark, line[len(ind):])
        changed = True
        if key not in done:
            done.append(key)
    if changed:
        # (path is the real file: beside it, then over it, so it is never half written)
        with open(path + ".monolith-new", "w", encoding="utf-8", errors="surrogateescape") as f:
            f.write("\n".join(lines))
        os.chmod(path + ".monolith-new", os.stat(path).st_mode & 0o777)
        os.replace(path + ".monolith-new", path)
print(" ".join(done))
' "$MANGO_DIR" "$MANGO_MARK"
}

# what `monolith start --login` runs on mango: the above, and when a line went, mango reads its
# config again (the error bar it had put up goes)
mango_tidy() {
    mango_switched || return 0
    local gone
    gone="$(mango_unknown_off)"
    [ -n "$gone" ] || return 0
    [ -n "${MANGO_INSTANCE_SIGNATURE:-}" ] && command -v mmsg >/dev/null 2>&1 && mmsg dispatch reload_config >/dev/null 2>&1
    echo "mango no longer knows: $gone. Turned off in your config (marked \"${MANGO_MARK% }\")."
}

_mango_said_unknown() {
    local gone
    gone="$(mango_unknown_off)"
    [ -n "$gone" ] && echo -e "  ${C_CYAN}mango:${RESET} options this mango no longer knows were turned off in your config: $gone"
    return 0
}

mango_switch() {
    if ! mango_present; then
        echo -e "  ${C_YELLOW}mango:${RESET} mango isn't installed, nothing changed"
        return 1
    fi
    ks_try "$MANGO_DIR" _mango_switch
}
_mango_switch() {
    mkdir -p "$MANGO_DIR" || return 1
    if mango_switched; then
        # (an update: Monolith's files written again, so they bring its fixes)
        _mango_turn_off && _mango_write && _mango_hook \
            || { ks_warn "{}: Monolith's files couldn't be written, so your config is as it was." mango; return 1; }
        _mango_said_unknown
        # (a config made from mango's default by an older Monolith: its bare middle click goes now,
        # and at once in a running mango)
        if [ -n "$(_mango_bare_click_off)" ]; then
            [ -n "${MANGO_INSTANCE_SIGNATURE:-}" ] && command -v mmsg >/dev/null 2>&1 && mmsg dispatch reload_config >/dev/null 2>&1
            echo -e "  ${C_CYAN}mango:${RESET} a middle click reaches your apps again (mango's default had it maximise the window; turned off in config.conf)"
        fi
        echo -e "  ${C_CYAN}mango:${RESET} Monolith's files are up to date (${MANGO_DIR/#$HOME/\~}/monolith/)"
        return 0
    fi
    # the whole folder first (an older backup is kept too)
    ks_backup "$MANGO_DIR" "$MANGO_BACKUP" \
        || { ks_warn "{} couldn't be backed up, so nothing was changed." "$(ks_short "$MANGO_DIR")"; return 1; }
    if [ ! -f "$MANGO_DIR/config.conf" ]; then
        if [ -f "$MANGO_DIR/config.toml" ]; then
            # (a TOML config: config.conf is read before it, so it loads yours, then Monolith's;
            # its keys are turned off below like a .conf file's)
            printf '# Made by Monolith: your config.toml, then Monolith'"'"'s files. `monolith mango off` removes it.\nsource=%s\n' "$MANGO_DIR/config.toml" > "$MANGO_DIR/config.conf"
        elif [ -n "$(_mango_default)" ]; then
            # (no config of your own: mango's default one, its keys turned off below)
            cp "$(_mango_default)" "$MANGO_DIR/config.conf"
        else
            : > "$MANGO_DIR/config.conf"
        fi
    fi
    _mango_bare_click_off >/dev/null
    _mango_turn_off && _mango_write && _mango_hook \
        || { ks_warn "{}: Monolith's files couldn't be written, so your config is as it was." mango; return 1; }
    _mango_said_unknown
    echo -e "  ${C_GREEN}mango:${RESET} Monolith starts there from your next login. Its files: ${MANGO_DIR/#$HOME/\~}/monolith/"
    echo -e "  (your own keys go in monolith/my-keys.conf). Backup: ${MANGO_BACKUP/#$HOME/\~}. Undo: monolith mango off"
}

# mango's default config binds a bare middle click to "maximise" (mousebind=NONE,btn_middle,…): the
# click then never reaches an app (no paste, no closing a browser tab, no link in a new tab) and
# the window under it jumps to full size and back. Turned off with the mark, but only in a config
# Monolith itself made from mango's default (nothing was there before: the backup says so). A
# config of your own keeps every mouse bind it has. Says "changed" when it turned one off.
_mango_bare_click_off() {
    local c="$MANGO_DIR/config.conf"
    [ -f "$MANGO_BACKUP/.was-empty" ] && [ -f "$c" ] || return 0
    grep -qiE '^[[:space:]]*mousebind[[:space:]]*=[[:space:]]*none[[:space:]]*,' "$c" || return 0
    sed -E "s/^([[:space:]]*mousebind[[:space:]]*=[[:space:]]*[Nn][Oo][Nn][Ee][[:space:]]*,.*)$/# ${MANGO_MARK}\\1/" "$c" > "$c.monolith-new" \
        && cat "$c.monolith-new" > "$c" && echo changed
    rm -f "$c.monolith-new"
}

# put mango's config back as it was before Monolith took over
mango_undo() {
    # (links to files kept elsewhere: Monolith's part comes out of the files themselves, as in hyprland.sh)
    if [ -d "$MANGO_BACKUP" ] && ! ks_linked "$MANGO_DIR"; then
        ks_undo "$MANGO_DIR" "$MANGO_BACKUP" "$HOME/.config/mango.with-monolith" || { echo "mango's config couldn't be put back; nothing was changed." >&2; return 1; }
        [ -n "$KS_KEPT" ] && echo "(the config as Monolith left it is in $(ks_short "$KS_KEPT"))"
    else
        [ -d "$MANGO_DIR/monolith" ] || { echo "Monolith isn't set up as the mango shell."; return 0; }
        # (your own keys are in Monolith's folder: a copy of them first, the folder goes)
        local keep=()
        ks_has_lines "$MANGO_DIR/monolith/my-keys.conf" '#' && keep=("$MANGO_DIR/monolith/my-keys.conf")
        ks_keep "$HOME/.config/mango.kept-from-monolith" "${keep[@]}" \
            || { ks_warn "Your own keys ({}) couldn't be copied out of Monolith's folder, so it stays." "$(ks_short "$MANGO_DIR")/monolith/my-keys.conf" >&2; return 1; }
        [ -n "$KS_KEPT" ] && echo "  mango: your own keys (my-keys.conf) are kept in $(ks_short "$KS_KEPT")" >&2
        rm -rf "$MANGO_DIR/monolith"
        sed -i "\|^source=$MANGO_DIR/monolith/init.conf$|d; /^# Monolith (its files: monolith\/; undo: monolith mango off)$/d" "$(readlink -f "$MANGO_DIR/config.conf")" 2>/dev/null
        while IFS= read -r -d '' f; do sed -i -E "/${MANGO_ADDED}\$/d; s/^([[:space:]]*)# ${MANGO_MARK}/\1/" "$f"; done < <(ks_files "$MANGO_DIR" \( -name "*.conf" -o -name "*.toml" \))
    fi
    echo "mango's config is back as it was: your old setup starts there again from your next login."
}
