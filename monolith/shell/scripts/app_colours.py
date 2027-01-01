#!/usr/bin/env python3
"""App colours (Settings -> App colours): apps take the shell's colours (as the shell shows them).

    app_colours.py apply TARGET...   write the colours for these targets: kitty gtk qt
    app_colours.py off TARGET...     take them away again (your own settings stay); `off mode`
                                     puts your dark/light settings back (see mode)
    app_colours.py mode dark|light [--palette-qt]
                                     dark or light for every app (Appearance → Apps follow dark or
                                     light), even with the colours above off: GTK 3 apps get
                                     adw-gtk3(-dark) and the prefer-dark flag, GTK 4 the colour
                                     scheme, Qt apps a plain dark or light qt6ct/qt5ct palette (with
                                     the accent for selections). --palette-qt: Qt has the shell's
                                     colours already (the qt target), so it's left alone.

kitty: ~/.config/kitty/colors.conf (kitty.conf includes it), reloaded in open windows; foot
       (where kitty can't run) the same in ~/.config/foot/colors.ini, when its foot.ini includes it.
gtk:   GTK 3 (Thunar, …): a theme of our own, adw-gtk3 in the shell's colours, in
       ~/.local/share/themes/Monolith-a and Monolith-b. Each change goes into the one not in use and
       the GTK theme is switched to it: GTK 3 apps re-read their theme when its name changes (they
       never re-read gtk.css), so open windows, and Thunar's daemon, recolour at once. (Plain
       Adwaita ignores most colour names: that's why Thunar stayed grey.)
       GTK 4 / libadwaita: a marked block in ~/.config/gtk-4.0/gtk.css (colour names and the CSS
       variables libadwaita 1.6+ reads); the rest of that file is yours. Apps read it as they start.
qt:    a qt6ct/qt5ct colour scheme, picked in their config (apps need QT_QPA_PLATFORMTHEME=qt6ct).
The palette is the shell's own (~/.local/state/monolith/shell-palette.json: the wallpaper's or a
colour theme's), else the wallpaper's (next-palette.json); the mode the shell's.
"""
import configparser
import json
import os
import re
import shutil
import subprocess
import sys

import whole

HOME = os.path.expanduser("~")
CONF = os.environ.get("XDG_CONFIG_HOME") or HOME + "/.config"
# (the shell's settings: always here, whatever XDG_CONFIG_HOME says)
NEXT_JSON = HOME + "/.config/monolith/next.json"
STATE = (os.environ.get("XDG_STATE_HOME") or HOME + "/.local/state") + "/monolith"
START, END = "/* monolith colours: start (Settings -> App colours writes this block) */", "/* monolith colours: end */"


def palette():
    try:
        mode = json.load(open(NEXT_JSON)).get("theme", {}).get("mode", "dark")
    except (OSError, ValueError):
        mode = "dark"
    src = STATE + "/shell-palette.json"
    data = json.load(open(src if os.path.exists(src) else STATE + "/next-palette.json"))
    roles = data.get("colors", {})
    # a colour theme's palette says itself whether it's dark or light (Twilight: light apps)
    if data.get("mode") in ("dark", "light"):
        mode = data["mode"]
    out = {}
    for k, v in roles.items():
        pick = v.get(mode) or v.get("default") or {}
        if isinstance(pick, dict) and pick.get("color"):
            out[k] = pick["color"]
    return out, mode


def mix(a, b, t):
    pa = [int(a[i:i + 2], 16) for i in (1, 3, 5)]
    pb = [int(b[i:i + 2], 16) for i in (1, 3, 5)]
    return "#%02x%02x%02x" % tuple(round(x + (y - x) * t) for x, y in zip(pa, pb))


def luminance(h):
    v = [int(h[i:i + 2], 16) / 255 for i in (1, 3, 5)]
    v = [x / 12.92 if x <= 0.04045 else ((x + 0.055) / 1.055) ** 2.4 for x in v]
    return 0.2126 * v[0] + 0.7152 * v[1] + 0.0722 * v[2]


def readable(col, bg, ratio=4.5):
    """col darkened just enough to be read on a light background (WCAG contrast ratio)."""
    lb = luminance(bg)
    for i in range(21):
        out = mix(col, "#000000", i * 0.05)
        if (lb + 0.05) / (luminance(out) + 0.05) >= ratio:
            return out
    return out


def kitty(c, mode):
    bg, fg = c["surface"], c["on_surface"]
    # the 16 terminal colours: tinted towards the palette, readable on its background
    base = ["#000000", "#e06c75", "#98c379", "#e5c07b", "#61afef", "#c678dd", "#56b6c2", "#dcdfe4"]
    norm = [mix(b, c["primary"], 0.25) for b in base]
    norm[0], norm[7] = c.get("surface_container_highest", bg), c.get("on_surface_variant", fg)
    bright = [mix(x, "#ffffff" if mode == "dark" else "#000000", 0.2) for x in norm]
    bright[0] = c.get("outline", bright[0])
    # white and bright white: near the text colour, and the text colour itself (a muted role made
    # them grey, so anything printed in white, like fastfetch in its own colours, came out grey).
    # (a light theme keeps them grey: white text wouldn't show on its background)
    if mode == "dark":
        norm[7] = mix(c.get("on_surface_variant", fg), fg, 0.65)
        bright[7] = fg
    else:
        # (the colours are made for dark terminals: on a light one they came out pale, a green
        # prompt at 2.3:1; each is darkened just until it reads)
        for i in range(1, 7):
            norm[i], bright[i] = readable(norm[i], bg), readable(bright[i], bg)
    lines = ["# Monolith: the shell's colours (Settings -> App colours). Rewritten on every change.",
             "background " + bg, "foreground " + fg, "cursor " + c["primary"], "cursor_text_color " + bg,
             "selection_background " + c["primary_container"], "selection_foreground " + c["on_primary_container"],
             "url_color " + c["tertiary"], "active_border_color " + c["primary"], "inactive_border_color " + c["outline_variant"],
             "active_tab_background " + c["primary"], "active_tab_foreground " + c["on_primary"],
             "inactive_tab_background " + c["surface_container"], "inactive_tab_foreground " + c["on_surface_variant"]]
    lines += ["color%d %s" % (i, v) for i, v in enumerate(norm + bright)]
    os.makedirs(CONF + "/kitty", exist_ok=True)
    yours_keep(CONF + "/kitty/colors.conf")
    whole.write(CONF + "/kitty/colors.conf", "\n".join(lines) + "\n")
    conf = CONF + "/kitty/kitty.conf"
    # (the whole name: "include colors.conf.old" is another file)
    if os.path.exists(conf) and not re.search(r"^[ \t]*include[ \t]+(\./|~/\.config/kitty/|%s/kitty/)?colors\.conf[ \t\r]*$" % re.escape(CONF), open(conf).read(), re.M):
        open(conf, "a").write("\n# Monolith's colours (Settings -> App colours)\ninclude colors.conf\n")
    subprocess.run(["pkill", "-USR1", "-x", "kitty"], stderr=subprocess.DEVNULL)
    foot(bg, fg, c, norm, bright)


def yours_keep(p):
    """a colours file of your own there (pywal's and matugen's have the same name): kept beside it"""
    try:
        t = open(p, errors="replace").read()
    except OSError:
        return
    if t.strip() and not t.startswith("# Monolith") and not os.path.exists(p + ".before-monolith"):
        shutil.copy2(p, p + ".before-monolith")


def yours_back(p):
    """Monolith's colours out: yours from before back, else an empty file (the config includes it)"""
    if os.path.exists(p + ".before-monolith"):
        os.replace(p + ".before-monolith", os.path.realpath(p))
    else:
        whole.write(p, "")


def foot_section():
    """foot 1.24 renamed [colors] to [colors-dark]; older ones only know [colors]"""
    try:
        out = subprocess.run(["foot", "--version"], capture_output=True, text=True, timeout=5).stdout
        m = re.search(r"(\d+)\.(\d+)", out)
        return "colors-dark" if m and (int(m.group(1)), int(m.group(2))) >= (1, 24) else "colors"
    except (OSError, subprocess.SubprocessError):
        return "colors"


def foot(bg, fg, c, norm, bright):
    """foot (OpenBSD's and FreeBSD's terminal: their kitty can't run on Wayland): the same colours
    as kitty, in ~/.config/foot/colors.ini (Monolith's foot.ini includes it). Read as a window opens.
    Only where foot is installed and its config is Monolith's or includes the file"""
    conf = CONF + "/foot/foot.ini"
    if not os.path.exists(conf) or "colors.ini" not in open(conf).read():
        return
    h = lambda v: v.lstrip("#")[:6]
    lines = ["# Monolith: the shell's colours (Settings -> App colours). Rewritten on every change.",
             "[" + foot_section() + "]", "background=" + h(bg), "foreground=" + h(fg),
             "cursor=%s %s" % (h(bg), h(c["primary"])),
             "selection-background=" + h(c["primary_container"]), "selection-foreground=" + h(c["on_primary_container"]),
             "urls=" + h(c["tertiary"])]
    lines += ["regular%d=%s" % (i, h(v)) for i, v in enumerate(norm)]
    lines += ["bright%d=%s" % (i, h(v)) for i, v in enumerate(bright)]
    yours_keep(CONF + "/foot/colors.ini")
    whole.write(CONF + "/foot/colors.ini", "\n".join(lines) + "\n")


def gtk_colours(c):
    """libadwaita's (and adw-gtk3's) colour names, and GTK 3's own, in the shell's colours"""
    dark = luminance(c["surface"]) < 0.2
    shade = "rgba(0,0,0,0.36)" if dark else "rgba(0,0,0,0.07)"
    border = c.get("outline_variant", c["surface_container_highest"])
    tint = mix(c["surface_container_low"], c["on_surface"], 0.5) if grey_selection() else c["primary"]
    sel = mix(c["surface_container_low"], tint, 0.32)
    sel_off = mix(c["surface_container_low"], tint, 0.2)
    return {
        "accent_color": c["primary"], "accent_bg_color": c["primary"], "accent_fg_color": c["on_primary"],
        "window_bg_color": c["surface"], "window_fg_color": c["on_surface"],
        "view_bg_color": c["surface_container_low"], "view_fg_color": c["on_surface"],
        "headerbar_bg_color": c["surface_container"], "headerbar_fg_color": c["on_surface"],
        "headerbar_border_color": border, "headerbar_backdrop_color": c["surface"],
        "headerbar_shade_color": shade, "headerbar_darker_shade_color": shade,
        "sidebar_bg_color": c["surface_container_low"], "sidebar_fg_color": c["on_surface"],
        "sidebar_backdrop_color": c["surface_container_lowest"], "sidebar_border_color": border, "sidebar_shade_color": shade,
        "secondary_sidebar_bg_color": c["surface_container"], "secondary_sidebar_fg_color": c["on_surface"],
        "card_bg_color": c["surface_container"], "card_fg_color": c["on_surface"], "card_shade_color": shade,
        "popover_bg_color": c["surface_container_high"], "popover_fg_color": c["on_surface"], "popover_shade_color": shade,
        "dialog_bg_color": c["surface_container_high"], "dialog_fg_color": c["on_surface"],
        "thumbnail_bg_color": c["surface_container_high"], "thumbnail_fg_color": c["on_surface"],
        "panel_bg_color": c["surface_container"], "panel_fg_color": c["on_surface"],
        "destructive_color": c["error"], "destructive_bg_color": c["error"], "destructive_fg_color": c["on_error"],
        "error_color": c["error"], "error_bg_color": c["error"], "error_fg_color": c["on_error"],
        "shade_color": shade, "scrollbar_outline_color": c["surface_container_lowest"],
        # GTK 3's own names (adw-gtk3 and Adwaita read these too)
        "theme_bg_color": c["surface"], "theme_fg_color": c["on_surface"], "theme_base_color": c["surface_container_low"],
        # (the selection apps paint themselves with this, keeping their own text colour: Thunar's
        # icons, with white names on it. The full accent made a white box with white text on a
        # light accent, so it's the accent tinted into the view instead, like libadwaita's own)
        "theme_text_color": c["on_surface"], "theme_selected_bg_color": sel, "theme_selected_fg_color": c["on_surface"],
        "theme_unfocused_bg_color": c["surface"], "theme_unfocused_fg_color": c["on_surface"],
        "theme_unfocused_base_color": c["surface_container_low"], "theme_unfocused_text_color": c["on_surface"],
        "theme_unfocused_selected_bg_color": sel_off, "theme_unfocused_selected_fg_color": c["on_surface"],
        "insensitive_bg_color": c["surface_container"], "insensitive_fg_color": c.get("on_surface_variant", c["on_surface"]),
        "insensitive_base_color": c["surface_container_low"], "borders": border, "unfocused_borders": border,
        "content_view_bg": c["surface_container_low"], "text_view_bg": c["surface_container_low"],
    }


def gtk_block(c):
    pairs = gtk_colours(c)
    lines = ["@define-color %s %s;" % kv for kv in pairs.items()]
    # (libadwaita 1.6+ styles from CSS variables, made from the names above inside its own sheet:
    # set them too, so it doesn't matter which one an app's libadwaita reads)
    lines.append(":root { " + " ".join("--%s: %s;" % (k.replace("_", "-"), v) for k, v in pairs.items()
                                      if not k.startswith(("theme_", "insensitive_", "borders", "unfocused_", "content_", "text_view"))) + " }")
    return START + "\n" + "\n".join(lines) + "\n" + END


THEMES = HOME + "/.local/share/themes"
SLOTS = ("Monolith-a", "Monolith-b")


def theme_dir(name):
    for d in (HOME + "/.local/share/themes", HOME + "/.themes", "/usr/local/share/themes", "/usr/share/themes"):
        if os.path.isdir(d + "/" + name):
            return d + "/" + name
    return None


def gtk_theme_now():
    try:
        return subprocess.run(["gsettings", "get", "org.gnome.desktop.interface", "gtk-theme"],
                              capture_output=True, text=True).stdout.strip().strip("'")
    except OSError:
        return ""


def set_gtk_theme(name):
    # (the theme before Monolith's own, the first time one of its slots goes on)
    if name in SLOTS and gtk_theme_now() not in SLOTS:
        before_note("gtk-theme", gtk_theme_now())
        for v in ("gtk-3.0", "gtk-4.0"):
            before_note("gtk-ini-" + v, ini_get(CONF + "/" + v + "/settings.ini", "Settings", "gtk-theme-name"))
    subprocess.run(["gsettings", "set", "org.gnome.desktop.interface", "gtk-theme", name], stderr=subprocess.DEVNULL)
    for v in ("gtk-3.0", "gtk-4.0"):
        ini_set(CONF + "/" + v + "/settings.ini", "Settings", "gtk-theme-name", name)


def gtk3_theme(c, mode):
    """adw-gtk3 in the shell's colours, as a theme of our own; switched to (see the top)"""
    dark = mode != "light"
    base = theme_dir("adw-gtk3-dark" if dark else "adw-gtk3")
    defs = "\n".join("@define-color %s %s;" % kv for kv in gtk_colours(c).items())
    files = {}
    for v in ("gtk-3.0", "gtk-4.0"):
        if base and os.path.exists(base + "/" + v + "/gtk.css"):
            imp = '@import url("file://%s/%s/gtk.css");' % (base, v)
        elif v == "gtk-3.0":
            # (no adw-gtk3: GTK's built-in Adwaita, which takes fewer of the colours)
            imp = '@import url("resource:///org/gtk/libgtk/theme/Adwaita/gtk-contained%s.css");' % ("-dark" if dark else "")
        else:
            continue
        files[v] = "/* Monolith: adw-gtk3 in the shell's colours (Settings -> App colours). Rewritten on every change. */\n" + imp + "\n" + defs + "\n"
    now = gtk_theme_now()
    # same colours as the theme in use: nothing to do (switching would only make apps redraw)
    if now in SLOTS:
        try:
            if all(open("%s/%s/%s/gtk.css" % (THEMES, now, v)).read() == t for v, t in files.items()):
                return
        except OSError:
            pass
    slot = SLOTS[1] if now == SLOTS[0] else SLOTS[0]
    d = THEMES + "/" + slot
    for v, text in files.items():
        os.makedirs(d + "/" + v, exist_ok=True)
        # (adw-gtk3's pictures: checkboxes, radio buttons… found next to the theme's gtk.css)
        if base and os.path.isdir(base + "/" + v + "/assets") and not os.path.exists(d + "/" + v + "/assets"):
            os.symlink(base + "/" + v + "/assets", d + "/" + v + "/assets")
        open(d + "/" + v + "/gtk.css", "w").write(text)
    open(d + "/index.theme", "w").write("[Desktop Entry]\nType=X-GNOME-Metatheme\nName=%s\nComment=Monolith: the shell's colours\n"
                                        "Encoding=UTF-8\n\n[X-GNOME-Metatheme]\nGtkTheme=%s\n" % (slot, slot))
    set_gtk_theme(slot)


def set_block(path, block):
    # (nothing to write and no file: none made)
    if not block and not os.path.exists(path):
        return
    os.makedirs(os.path.dirname(path), exist_ok=True)
    was = open(path).read() if os.path.exists(path) else ""
    text = re.sub(re.escape(START) + r".*?" + re.escape(END) + r"\n?", "", was, flags=re.S)
    # the block the earlier shell wrote, replaced the same way
    text = re.sub(r"/\* >>> Monolith colours.*?/\* <<< Monolith colours <<< \*/\n?", "", text, flags=re.S)
    if block:
        text = block + "\n" + text
    elif not text.strip() and text != was:
        # (only Monolith's block was in it: the file goes)
        os.remove(path)
        return
    if text != was:
        open(path, "w").write(text)


def gtk(c, mode, on=True):
    # GTK 3: the theme (the block that used to go in its gtk.css comes out: user CSS outranks the
    # theme, so it held the old colours over every new theme)
    set_block(CONF + "/gtk-3.0/gtk.css", "")
    set_block(CONF + "/gtk-4.0/gtk.css", gtk_block(c) if on else "")
    if on:
        gtk3_theme(c, mode)
    elif gtk_theme_now() in SLOTS:
        had, name = before_take("gtk-theme")
        if had and name and name not in SLOTS:
            # (yours from before, as it was: the desktop setting and each settings.ini)
            subprocess.run(["gsettings", "set", "org.gnome.desktop.interface", "gtk-theme", name], stderr=subprocess.DEVNULL)
            for v in ("gtk-3.0", "gtk-4.0"):
                had_ini, old = before_take("gtk-ini-" + v)
                path = CONF + "/" + v + "/settings.ini"
                if not had_ini:
                    continue
                if old is None:
                    ini_unset(path, "Settings", "gtk-theme-name")
                else:
                    ini_set(path, "Settings", "gtk-theme-name", old)
        else:
            # (none noted: set up before this was kept) back to plain adw-gtk3 (or Adwaita) in the mode
            base = "adw-gtk3" if theme_dir("adw-gtk3") else "Adwaita"
            set_gtk_theme(base + ("-dark" if mode != "light" else ""))


def grey_selection():
    """Settings → Colours → Grey selections: what's picked or under the pointer in apps a soft grey,
    not the accent (#35: a pink hover in Luciole)"""
    try:
        return json.load(open(NEXT_JSON)).get("apps", {}).get("greySelection") is True
    except (OSError, ValueError, AttributeError):
        return False


def qt(c, on=True):
    if not on:
        # (taking it away needs no colours: the palette may be gone by then)
        luciole_safe(c, False)
        for app in ("qt6ct", "qt5ct"):
            d = CONF + "/" + app
            scheme = d + "/colors/Monolith.conf"
            cfg_path = d + "/" + app + ".conf"
            if os.path.exists(scheme):
                os.remove(scheme)
            # (qt6ct's palette as it was before: it pointed at the file just deleted)
            if ini_get(cfg_path, "Appearance", "color_scheme_path") == scheme:
                for k in ("color_scheme_path", "custom_palette"):
                    had, old = before_take(app + ":" + k)
                    if had and old is not None:
                        ini_set(cfg_path, "Appearance", k, old)
                    else:
                        ini_unset(cfg_path, "Appearance", k)
        return
    luciole_safe(c)
    link = c["primary"]
    if grey_selection():
        c = dict(c)
        dark = luminance(c["surface"]) < 0.2
        c["primary"] = mix(c["surface_container_highest"], c["on_surface"], 0.12 if dark else 0.06)
        c["on_primary"] = c["on_surface"]
    # QPalette roles, in the order qt6ct/qt5ct expect
    roles = [c["on_surface"], c["surface_container_high"], c["surface_container_highest"], c["surface_container_high"],
             c["surface_container_lowest"], c["surface_container"], c["on_surface"], "#ffffff", c["on_surface"],
             c["surface_container_low"], c["surface"], "#000000", c["primary"], c["on_primary"], link,
             c["tertiary"], c["surface_container"], "#000000", c["surface_container_highest"], c["on_surface"], c["outline"]]
    disabled = [mix(x, c["surface"], 0.5) for x in roles]
    for app in ("qt6ct", "qt5ct"):
        d = CONF + "/" + app
        scheme = d + "/colors/Monolith.conf"
        cfg_path = d + "/" + app + ".conf"
        if os.path.exists(cfg_path) and ini_get(cfg_path, "Appearance", "color_scheme_path") != scheme:
            for k in ("color_scheme_path", "custom_palette"):
                before_note(app + ":" + k, ini_get(cfg_path, "Appearance", k))
        os.makedirs(d + "/colors", exist_ok=True)
        open(scheme, "w").write("[ColorScheme]\nactive_colors=%s\ndisabled_colors=%s\ninactive_colors=%s\n"
                                % (", ".join(roles), ", ".join(disabled), ", ".join(roles)))
        ini_set(cfg_path, "Appearance", "color_scheme_path", scheme)
        ini_set(cfg_path, "Appearance", "custom_palette", "true")


# Luciole (Noctalia's file manager): neither GTK nor Qt, it reads its own palette file and saves
# a change in it live. With none it used its built-in one, whose hover is a strong pink (#35, #46)
LUCIOLE_ROLES = ["primary", "on_primary", "primary_container", "on_primary_container", "secondary", "on_secondary",
                 "secondary_container", "on_secondary_container", "tertiary", "on_tertiary", "tertiary_container",
                 "on_tertiary_container", "error", "on_error", "error_container", "on_error_container", "surface",
                 "surface_container_low", "surface_container", "surface_container_high", "surface_container_highest",
                 "on_surface", "on_surface_variant", "outline_variant", "shadow", "scrim"]
LUCIOLE_MARK = "# Monolith: the shell's colours (Settings → Colours). Written again when they change."


def luciole_files():
    """the palette files of the Lucioles installed: the usual one, and a Snap's own config"""
    import shutil
    out = []
    if shutil.which("luciole") or os.path.isdir(CONF + "/luciole"):
        out.append(CONF + "/luciole/colors.toml")
    snap = HOME + "/snap/luciole/current/.config/luciole"
    if os.path.isdir(snap):
        out.append(snap + "/colors.toml")
    return out


def luciole_safe(c, on=True):
    """luciole(), its failure kept to itself: a folder it can't write (a read-only Nix or
    home-manager link) stopped every Qt app getting its colours, and turning them off too"""
    try:
        luciole(c, on)
    except Exception as e:
        print(f"Luciole colours not written: {e}", file=sys.stderr)


def luciole(c, on=True):
    """~/.config/luciole/colors.toml in the shell's colours; under the pointer a soft grey with Grey
    selections, else a light wash of the accent. A file of your own is kept beside it and put back
    when this goes"""
    for path in luciole_files():
        keep = path + ".before-monolith"
        mine = os.path.exists(path) and open(path, errors="replace").read().startswith(LUCIOLE_MARK)
        if not on:
            if mine:
                os.remove(path)
                if os.path.exists(keep):
                    os.rename(keep, path)
            continue
        if not c.get("surface") or not c.get("on_surface"):
            continue
        dark = luminance(c["surface"]) < 0.4
        acc = c.get("primary", c["on_surface"])
        full = dict(c)
        # (the roles a plain palette hasn't, from the ones it has)
        full.setdefault("on_primary", "#000000" if luminance(acc) > 0.4 else "#ffffff")
        for k in ("secondary", "tertiary"):
            full.setdefault(k, acc)
            full.setdefault("on_" + k, full["on_primary"])
        for k in ("primary", "secondary", "tertiary"):
            full.setdefault(k + "_container", mix(c["surface_container_high"], full[k], 0.35))
            full.setdefault("on_" + k + "_container", c["on_surface"])
        full.setdefault("error", "#ffb4ab" if dark else "#ba1a1a")
        full.setdefault("on_error", "#690005" if dark else "#ffffff")
        full.setdefault("error_container", "#93000a" if dark else "#ffdad6")
        full.setdefault("on_error_container", "#ffdad6" if dark else "#410002")
        full.setdefault("on_surface_variant", mix(c["on_surface"], c["surface"], 0.25))
        full.setdefault("outline_variant", mix(c.get("outline", c["on_surface"]), c["surface"], 0.5))
        full.setdefault("shadow", "#000000")
        full.setdefault("scrim", "#000000")
        if grey_selection():
            hover = mix(c["surface_container_highest"], c["on_surface"], 0.12 if dark else 0.06)
        else:
            hover = mix(c["surface_container_high"], acc, 0.22)
        lines = [LUCIOLE_MARK, "[colors]"] + ['%s = "%s"' % (k, full[k]) for k in LUCIOLE_ROLES if full.get(k)]
        lines += ['hover = "%s"' % hover, 'on_hover = "%s"' % c["on_surface"]]
        body = "\n".join(lines[2:]) + "\n"
        text = "\n".join(lines[:2]) + "\n" + body + "\n[dark]\n" + body + "\n[light]\n" + body
        os.makedirs(os.path.dirname(path), exist_ok=True)
        if os.path.exists(path) and not mine and not os.path.exists(keep):
            os.rename(path, keep)
        if not (mine and open(path).read() == text):
            tmp = path + ".monolith-tmp"
            open(tmp, "w").write(text)
            os.rename(tmp, path)


# plain greys for Qt in either mode (only the accent comes from the palette)
GREYS = {
    "dark": {"surface": "#1e1f22", "surface_container_lowest": "#141517", "surface_container_low": "#1a1b1e",
             "surface_container": "#232428", "surface_container_high": "#2b2c31", "surface_container_highest": "#36373d",
             "on_surface": "#e6e6e9", "outline": "#80828a"},
    # (light: the bevel's light edge white and its dark edge grey, the other way round from dark)
    "light": {"surface": "#fafafb", "surface_container_lowest": "#c4c4ca", "surface_container_low": "#f4f4f6",
              "surface_container": "#d9d9de", "surface_container_high": "#ececf0", "surface_container_highest": "#ffffff",
              "on_surface": "#1b1b1f", "outline": "#777981"},
}


# what was there before Monolith's colours took over (your GTK theme, qt6ct's palette): noted the
# first time, put back exactly when they're switched off (Settings, or `monolith remove`). They were
# set to plain adw-gtk3 / Adwaita instead, on every desktop (KDE's GTK apps too), and qt6ct was left
# pointing at a deleted colour file
BEFORE = STATE + "/colours-before.json"


def before_load():
    try:
        return json.load(open(BEFORE))
    except (OSError, ValueError):
        return {}


def before_note(key, value):
    b = before_load()
    if key in b:
        return
    b[key] = value
    os.makedirs(STATE, exist_ok=True)
    json.dump(b, open(BEFORE, "w"))


def before_take(key):
    """the value noted, and forgotten (absent: (False, None))"""
    b = before_load()
    if key not in b:
        return False, None
    v = b.pop(key)
    json.dump(b, open(BEFORE, "w"))
    return True, v


def ini_lines(path):
    try:
        with open(path, encoding="utf-8", errors="surrogateescape", newline="") as f:
            return f.read().split("\n")
    except OSError:
        return []


def ini_find(lines, section, key):
    """where a setting is: (the lines that set it, the section's header, the section's last line with
    something in it); -1: no such section. The file is changed line by line, not written anew: what
    configparser wrote back had none of your comments"""
    now, at, head, last = "", [], -1, -1
    for i, l in enumerate(lines):
        t = l.strip()
        if t.startswith("[") and t.endswith("]"):
            now = t[1:-1]
            if now == section and head < 0:
                head = last = i
        elif now == section and t:
            last = i
            if t[0] not in "#;" and re.split("[=:]", t, maxsplit=1)[0].strip() == key:
                at.append(i)
    return at, head, last


def ini_get(path, section, key):
    lines = ini_lines(path)
    at = ini_find(lines, section, key)[0]
    return re.split("[=:]", lines[at[-1]], maxsplit=1)[1].strip() if at and re.search("[=:]", lines[at[-1]]) else None


def ini_unset(path, section, key):
    lines = ini_lines(path)
    at = ini_find(lines, section, key)[0]
    if not at:
        return
    lines = [l for i, l in enumerate(lines) if i not in at]
    _, head, last = ini_find(lines, section, "")
    # (nothing left in the section: its header goes too, and nothing left at all: the file Monolith made)
    if head >= 0 and last == head:
        del lines[head]
    if not any(l.strip() for l in lines):
        os.remove(path)
        return
    whole.write(path, "\n".join(lines).rstrip("\r\n") + "\n")


def ini_set(path, section, key, value):
    lines = ini_lines(path)
    while lines and not lines[-1].strip():
        lines.pop()
    at, head, last = ini_find(lines, section, key)
    end = "\r" if lines and lines[0].endswith("\r") else ""
    new = "%s=%s%s" % (key, value, end)
    if at:
        lines[at[0]] = new
        lines = [l for i, l in enumerate(lines) if i not in at[1:]]
    elif head >= 0:
        lines.insert(last + 1, new)
    else:
        lines += ([end] if lines else []) + ["[%s]%s" % (section, end), new]
    whole.write(path, "\n".join(lines) + "\n")


def gs_get(key):
    try:
        return subprocess.run(["gsettings", "get", "org.gnome.desktop.interface", key], capture_output=True, text=True).stdout.strip().strip("'")
    except OSError:
        return ""


def mine_set(key, value):
    """what Monolith set last (always rewritten): `off mode` puts yours back only where it's still this"""
    b = before_load()
    b["mine-" + key] = value
    os.makedirs(STATE, exist_ok=True)
    json.dump(b, open(BEFORE, "w"))


def follow(mode, palette_qt, own_gtk=False):
    dark = mode != "light"
    gs = ["gsettings", "set", "org.gnome.desktop.interface"]
    # (yours from before, noted once: `monolith remove` and switching this off put them back.
    # GTK apps on every desktop read these, KDE Plasma's too)
    before_note("color-scheme", gs_get("color-scheme"))
    for v in ("gtk-3.0", "gtk-4.0"):
        before_note("gtk-dark-" + v, ini_get(CONF + "/" + v + "/settings.ini", "Settings", "gtk-application-prefer-dark-theme"))
    scheme = "prefer-dark" if dark else "prefer-light"
    subprocess.run(gs + ["color-scheme", scheme], stderr=subprocess.DEVNULL)
    mine_set("color-scheme", scheme)
    # GTK 3 only changes with its theme: adw-gtk3 / Adwaita in the right variant (a theme of
    # your own, anything else, is left as it is)
    cur = gtk_theme_now()
    # (the shell's own GTK colours on: its theme already follows the mode, and is left alone. Asked
    # right after `apply` switched to it, gsettings could still say the theme before (dconf writes
    # its file a moment later), and that was set back here: GTK 3 apps such as Thunar kept plain
    # adw-gtk3. settings.ini, written by `apply` at once, says which it is too)
    ini = configparser.ConfigParser()
    try:
        ini.read(CONF + "/gtk-3.0/settings.ini")
        ini_theme = ini.get("Settings", "gtk-theme-name", fallback="")
    except configparser.Error:
        ini_theme = ""
    if ini_theme in SLOTS and cur not in SLOTS:
        cur = ini_theme
    # (our own theme, Monolith-a/-b: App colours rewrites it in the new mode itself. Plain Adwaita
    # becomes adw-gtk3 when that's there: the same look, and it takes the colours)
    base = None if own_gtk else {"adw-gtk3": "adw-gtk3", "adw-gtk3-dark": "adw-gtk3", "Adwaita": "adw-gtk3", "Adwaita-dark": "adw-gtk3", "": "adw-gtk3"}.get(cur)
    if base:
        # (yours, noted before the first change; not one Monolith put there itself)
        if cur not in SLOTS and cur != before_load().get("mine-gtk-theme"):
            before_note("gtk-theme", gtk_theme_now())
            for v in ("gtk-3.0", "gtk-4.0"):
                before_note("gtk-ini-" + v, ini_get(CONF + "/" + v + "/settings.ini", "Settings", "gtk-theme-name"))
        if base == "adw-gtk3" and not any(os.path.isdir(d + "/adw-gtk3") for d in ("/usr/share/themes", HOME + "/.themes", HOME + "/.local/share/themes")):
            base = "Adwaita"
        set_gtk_theme(base + ("-dark" if dark else ""))
        mine_set("gtk-theme", base + ("-dark" if dark else ""))
    for v in ("gtk-3.0", "gtk-4.0"):
        ini_set(CONF + "/" + v + "/settings.ini", "Settings", "gtk-application-prefer-dark-theme", "1" if dark else "0")
    mine_set("gtk-dark", "1" if dark else "0")
    # Qt: a plain palette in the mode (unless the shell's own colours are already there)
    if not palette_qt:
        try:
            pal, _ = palette()
        except (OSError, ValueError):
            pal = {}
        c = dict(GREYS["dark" if dark else "light"])
        c["primary"] = pal.get("primary", "#7aa2f7" if dark else "#3b5bdb")
        c["on_primary"] = pal.get("on_primary", "#000000" if dark else "#ffffff")
        c["tertiary"] = pal.get("tertiary", c["primary"])
        qt(c)


def unfollow():
    """`off mode`: dark or light set back to yours, where it's still what Monolith set (a change you
    made since, in KDE Plasma's settings or anywhere, stays)"""
    b = before_load()
    def take(key):
        had, v = before_take(key)
        return had, v
    gs = ["gsettings", "set", "org.gnome.desktop.interface"]
    had, old = take("color-scheme")
    if had and old and gs_get("color-scheme") == b.get("mine-color-scheme"):
        subprocess.run(gs + ["color-scheme", old], stderr=subprocess.DEVNULL)
    mine_theme = b.get("mine-gtk-theme")
    if mine_theme and gtk_theme_now() == mine_theme:
        had, name = before_take("gtk-theme")
        if had and name and name not in SLOTS:
            subprocess.run(gs + ["gtk-theme", name], stderr=subprocess.DEVNULL)
            for v in ("gtk-3.0", "gtk-4.0"):
                had_ini, old = before_take("gtk-ini-" + v)
                if not had_ini:
                    continue
                path = CONF + "/" + v + "/settings.ini"
                if old is None:
                    ini_unset(path, "Settings", "gtk-theme-name")
                else:
                    ini_set(path, "Settings", "gtk-theme-name", old)
    for v in ("gtk-3.0", "gtk-4.0"):
        had, old = before_take("gtk-dark-" + v)
        path = CONF + "/" + v + "/settings.ini"
        if not had or ini_get(path, "Settings", "gtk-application-prefer-dark-theme") != b.get("mine-gtk-dark"):
            continue
        if old is None:
            ini_unset(path, "Settings", "gtk-application-prefer-dark-theme")
        else:
            ini_set(path, "Settings", "gtk-application-prefer-dark-theme", old)
    b = before_load()
    for k in [k for k in b if k.startswith("mine-")]:
        b.pop(k)
    json.dump(b, open(BEFORE, "w")) if os.path.exists(BEFORE) else None


def main():
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    cmd, targets = sys.argv[1], sys.argv[2:]
    if cmd == "mode":
        follow(targets[0], "--palette-qt" in targets, "--own-gtk" in targets)
        return
    if cmd == "off":
        # (the palette may be gone or broken by now: taking things away doesn't need it)
        try:
            c, mode = palette()
        except (OSError, ValueError, AttributeError):
            c, mode = {}, "dark"
    else:
        c, mode = palette()
    if cmd == "apply":
        for t in targets:
            {"kitty": lambda: kitty(c, mode), "gtk": lambda: gtk(c, mode), "qt": lambda: qt(c)}.get(t, lambda: None)()
    elif cmd == "off":
        for t in targets:
            if t == "gtk":
                gtk(c, mode, False)
            elif t == "qt":
                qt(c, False)
            elif t == "mode":
                unfollow()
            elif t == "kitty":
                fp = CONF + "/foot/colors.ini"
                if os.path.exists(fp) and open(fp).read().startswith("# Monolith"):
                    yours_back(fp)
                p = CONF + "/kitty/colors.conf"
                if os.path.exists(p) and open(p).read().startswith("# Monolith"):
                    yours_back(p)
                subprocess.run(["pkill", "-USR1", "-x", "kitty"], stderr=subprocess.DEVNULL)


if __name__ == "__main__":
    main()
