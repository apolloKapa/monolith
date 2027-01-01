"""Everything a shortcut can do, for Settings → Keyboard shortcuts (keys.py): Monolith's own, the
window managers' in niri's words, and what each window manager has that niri has no word for. Data
only; keys.py leaves out what the desktop you're on can't do.

A new command of `monolith` worth a key goes in MONO, with its words; a new action of Bedrock in OWN.
"""

# ── Monolith's own: what `monolith` runs → (what it's called, where it's listed) ──
M, W, WS, MON, SZ, SHOT, MEDIA, ZOOM, SES, APPS = ("Monolith", "Windows", "Workspaces", "Monitors", "Sizes", "Screenshots",
                                                   "Media, volume and brightness", "Zoom", "Session", "Apps")
MONO = [
    ("terminal", "Open a Terminal", APPS), ("browser", "Web browser", APPS), ("files", "Files", APPS), ("tasks", "Task manager", APPS),
    ("vessel open", "Vessel (your games)", APPS),
    # (menus)
    ("msg toggle launcher", None, M), ("msg toggle system", None, M), ("msg toggle settings", None, M), ("msg toggle network", None, M),
    ("msg toggle sidebar", None, M), ("msg toggle volume", None, M), ("msg toggle music", None, M), ("msg toggle calendar", None, M),
    ("msg toggle notifications", None, M), ("msg toggle clipboard", None, M), ("msg toggle emoji", None, M), ("msg toggle wallpaper", None, M),
    ("msg toggle switcher", None, M), ("msg toggle cheatsheet", None, M), ("msg toggle wellbeing", None, M),
    ("msg toggle cc-overview", "Control center: overview", M), ("msg toggle monitor", "System monitor", M), ("msg toggle gaming", "Gaming", M), ("msg toggle tools", "Tools: timer, notes, converter", M),
    ("msg toggle convert", "Convert files", M), ("msg toggle download", "Download videos and music", M), ("msg toggle computer", "About this computer", M),
    ("appimages", None, M), ("welcome", "Welcome tour", M),
    # (the bar, the dock, the desktop)
    ("msg toggle autohide", None, M), ("toggle dock", "Dock on or off", M), ("dock", "Edit the dock", M),
    ("widgets", "Edit the desktop's widgets", M), ("widgets lock", "Edit the lock screen's widgets", M), ("widgets make", "Make a widget", M),
    ("wallpaper next", "Next wallpaper", M), ("point", None, M), ("whiteboard", None, M), ("whiteboard over", None, M),
    # (switches)
    ("toggle dnd", "Do not disturb on or off", M), ("toggle nightlight", "Night light on or off", M), ("toggle awake", "Stay awake on or off", M),
    ("toggle wifi", "Wi-Fi on or off", M), ("toggle bluetooth", "Bluetooth on or off", M), ("toggle airplane", "Airplane mode on or off", M),
    ("toggle game", "Game mode on or off", M), ("toggle dark", "Dark or light", M), ("toggle power-mode", "Next power mode", M),
    # (the timer, clips, the overlay, the rest)
    ("timer 5", "Timer: 5 minutes", M), ("timer 10", "Timer: 10 minutes", M), ("timer 25", "Timer: 25 minutes", M), ("timer 60", "Timer: 60 minutes", M), ("timer stop", "Stop the timer", M),
    ("clip", None, M), ("clip 15", None, M), ("clip 30", None, M), ("clip 60", None, M), ("clip mark", None, M), ("clip record", None, M), ("clips", None, M),
    ("overlay", None, M), ("overlay move", None, M), ("overlay keys", None, M), ("overlay keys reset", None, M),
    ("clicker toggle", None, M), ("clicker start", None, M), ("clicker stop", None, M), ("clicker", None, M),
    ("keyboard", None, M), ("phone", None, M),
    # (pictures of the screen, and recording it)
    ("screenshot", None, SHOT), ("screenshot --edit", None, SHOT), ("screenshot --full", None, SHOT), ("screenshot --full --edit", None, SHOT),
    ("capture-in 3", "Screenshot in 3 seconds", SHOT), ("capture-in 5", "Screenshot in 5 seconds", SHOT), ("capture-in 10", "Screenshot in 10 seconds", SHOT),
    ("record", "Record the screen, or stop", SHOT), ("record region", "Record an area, or stop", SHOT), ("record-menu", "Recording menu", SHOT),
    ("zoom in", None, ZOOM), ("zoom out", None, ZOOM), ("zoom toggle", None, ZOOM), ("zoom off", None, ZOOM),
    ("brightness up", None, MEDIA), ("brightness down", None, MEDIA),
    ("msg toggle power", None, SES), ("lock", None, SES), ("power sleep", "Sleep", SES), ("power restart", "Restart the computer", SES), ("power off", "Shut down", SES),
    ("restart", None, SES),
    ("desk maximize", None, W), ("desk show", None, W),
]

# ── what other programs do, in a command line ──
OTHER = [
    ("playerctl play-pause", "Play or pause", MEDIA), ("playerctl next", "Next track", MEDIA), ("playerctl previous", "Previous track", MEDIA), ("playerctl stop", "Stop", MEDIA),
    ("playerctl position 10+", "Skip 10 seconds ahead", MEDIA), ("playerctl position 10-", "Skip 10 seconds back", MEDIA),
    ("wpctl set-volume @DEFAULT_AUDIO_SOURCE@ 5%+", "Microphone louder", MEDIA), ("wpctl set-volume @DEFAULT_AUDIO_SOURCE@ 5%-", "Microphone quieter", MEDIA),
]

# ── the window managers', in niri's words ──
WAYS = ("left", "right", "up", "down")
WINDOW = (
    ["close-window", "fullscreen-window", "maximize-column", "toggle-window-floating", "toggle-overview", "toggle-windowed-fullscreen", "maximize-window-to-edges",
     "focus-column-left", "focus-column-right", "focus-window-up", "focus-window-down",
     "move-column-left", "move-column-right", "move-window-up", "move-window-down",
     "focus-column-first", "focus-column-last", "move-column-to-first", "move-column-to-last", "focus-window-previous",
     "focus-window-top", "focus-window-bottom", "focus-column-right-or-first", "focus-column-left-or-last", "focus-window-down-or-top", "focus-window-up-or-bottom",
     "focus-column-or-monitor-left", "focus-column-or-monitor-right", "focus-window-or-monitor-up", "focus-window-or-monitor-down",
     "focus-window-or-workspace-up", "focus-window-or-workspace-down",
     "move-column-left-or-to-monitor-left", "move-column-right-or-to-monitor-right", "move-window-up-or-to-workspace-up", "move-window-down-or-to-workspace-down",
     "swap-window-left", "swap-window-right",
     "center-column", "center-window", "center-visible-columns", "consume-or-expel-window-left", "consume-or-expel-window-right",
     "consume-window-into-column", "expel-window-from-column", "toggle-column-tabbed-display",
     "switch-focus-between-floating-and-tiling", "focus-floating", "focus-tiling", "move-window-to-floating", "move-window-to-tiling",
     "toggle-window-rule-opacity", "toggle-keyboard-shortcuts-inhibit", 'switch-layout "next"', 'switch-layout "prev"',
     "set-dynamic-cast-window", "set-dynamic-cast-monitor", "clear-dynamic-cast-target",
     "focus-workspace-down", "focus-workspace-up", "focus-workspace-previous", "move-column-to-workspace-down", "move-column-to-workspace-up",
     "move-workspace-down", "move-workspace-up"]
    + ["focus-workspace %d" % n for n in range(1, 11)] + ["move-column-to-workspace %d" % n for n in range(1, 11)]
    + ["%s-%s" % (a, d) for a in ("focus-monitor", "move-column-to-monitor", "move-workspace-to-monitor") for d in WAYS + ("next", "previous")]
    + ['set-column-width "+10%"', 'set-column-width "-10%"', 'set-window-height "+10%"', 'set-window-height "-10%"',
       "switch-preset-column-width", "switch-preset-column-width-back", "switch-preset-window-height", "switch-preset-window-height-back",
       "reset-window-height", "expand-column-to-available-width",
       "power-off-monitors", "show-hotkey-overlay", "quit"])

TITLES = {
    "toggle-windowed-fullscreen": "Fullscreen inside its window", "maximize-window-to-edges": "Maximise to the edges",
    "focus-window-previous": "Back to the window before", "focus-window-top": "Focus the top window", "focus-window-bottom": "Focus the bottom window",
    "focus-column-right-or-first": "Focus right, round to the first", "focus-column-left-or-last": "Focus left, round to the last",
    "focus-window-down-or-top": "Focus down, round to the top", "focus-window-up-or-bottom": "Focus up, round to the bottom",
    "focus-column-or-monitor-left": "Focus left, or the screen there", "focus-column-or-monitor-right": "Focus right, or the screen there",
    "focus-window-or-monitor-up": "Focus up, or the screen there", "focus-window-or-monitor-down": "Focus down, or the screen there",
    "focus-window-or-workspace-up": "Focus up, or the previous workspace", "focus-window-or-workspace-down": "Focus down, or the next workspace",
    "move-column-left-or-to-monitor-left": "Move the window left, or to the screen there", "move-column-right-or-to-monitor-right": "Move the window right, or to the screen there",
    "move-window-up-or-to-workspace-up": "Move the window up, or to the previous workspace", "move-window-down-or-to-workspace-down": "Move the window down, or to the next workspace",
    "swap-window-left": "Swap with the window on the left", "swap-window-right": "Swap with the window on the right", "center-window": "Centre the window",
    "expel-window-from-column": "Push the window out of the column", "focus-floating": "Focus the floating windows", "focus-tiling": "Focus the tiled windows",
    "move-window-to-floating": "Float the window", "move-window-to-tiling": "Tile the window", "toggle-window-rule-opacity": "The window's see-through rule on or off",
    "toggle-keyboard-shortcuts-inhibit": "Leave the shortcuts to this app, or take them back", "set-dynamic-cast-monitor": "Cast the screen (OBS)",
    "switch-layout": "Next keyboard language", "switch-layout prev": "Previous keyboard language", "switch-layout next": "Next keyboard language",
    "focus-workspace-previous": "Back to the workspace before", "move-workspace-down": "Move the workspace down", "move-workspace-up": "Move the workspace up",
    "focus-monitor-next": "Focus the next screen", "focus-monitor-previous": "Focus the previous screen",
    "move-column-to-monitor-next": "Move the window to the next screen", "move-column-to-monitor-previous": "Move the window to the previous screen",
    "move-window-to-monitor-next": "Move the window to the next screen", "move-window-to-monitor-previous": "Move the window to the previous screen",
    "move-workspace-to-monitor-next": "Move the workspace to the next screen", "move-workspace-to-monitor-previous": "Move the workspace to the previous screen",
    "switch-preset-window-height-back": "Previous height",
}
TITLES.update({"move-workspace-to-monitor-" + d: "Move the workspace to the screen " + d for d in WAYS})

# ── each window manager's own, which niri has no word for: its command → (called, where) ──
OWN = {
    "Bedrock": {
        "bedrock msg mode-next": ("Change how windows are arranged", W), "bedrock msg mode scrolling": ("Arrange windows: scrolling", W),
        "bedrock msg mode tiling": ("Arrange windows: tiling", W), "bedrock msg mode canvas": ("Arrange windows: canvas", W),
        "bedrock msg cycle-windows next": ("Switch windows, without the pictures", W), "bedrock msg cycle-windows prev": ("Switch windows back, without the pictures", W),
        "bedrock msg window-minimize": ("Minimise the window", W), "bedrock msg show-desktop": ("Show the desktop", W),
        "bedrock msg zoom-in": ("Canvas: zoom in", W), "bedrock msg zoom-out": ("Canvas: zoom out", W), "bedrock msg zoom-reset": ("Canvas: real size", W),
        "bedrock msg pan left": ("Canvas: move left", W), "bedrock msg pan right": ("Canvas: move right", W), "bedrock msg pan up": ("Canvas: move up", W),
        "bedrock msg pan down": ("Canvas: move down", W), "bedrock msg pan home": ("Canvas: back to the middle", W),
        "bedrock msg screens-again": ("Start the screens again", MON), "bedrock msg reload-config": ("Read the desktop's settings again", SES),
    },
    "mango": dict({
        "mmsg dispatch switch_layout": ("Change how windows are arranged", W), "mmsg dispatch minimized": ("Minimise the window", W),
        "mmsg dispatch restore_minimized": ("Bring a minimised window back", W), "mmsg dispatch toggle_scratchpad": ("Show or hide the scratchpad", W),
        "mmsg dispatch toggleglobal": ("Window on every workspace", W), "mmsg dispatch toggleoverlay": ("Window above the others", W),
        "mmsg dispatch toggle_all_floating": ("Float or tile every window", W),
        "mmsg dispatch focusstack,next": ("Next window", W), "mmsg dispatch focusstack,prev": ("Previous window", W),
        "mmsg dispatch zoom": ("Make it the main window", W), "mmsg dispatch incnmaster,+1": ("One more main window", W), "mmsg dispatch incnmaster,-1": ("One main window less", W),
        "mmsg dispatch smartmovewin,left": ("Move the floating window left", W), "mmsg dispatch smartmovewin,right": ("Move the floating window right", W),
        "mmsg dispatch smartmovewin,up": ("Move the floating window up", W), "mmsg dispatch smartmovewin,down": ("Move the floating window down", W),
        "mmsg dispatch scroller_stack,left": ("Pull a window into the column (left)", W), "mmsg dispatch scroller_stack,right": ("Pull a window into the column (right)", W),
        "mmsg dispatch groupleave": ("Take the window out of its group", W), "mmsg dispatch groupfocus,next": ("Next window of the group", W), "mmsg dispatch groupfocus,prev": ("Previous window of the group", W),
        "mmsg dispatch toggle_special_tag": ("Show or hide the special workspace", WS), "mmsg dispatch tag_special_tag": ("Move the window to the special workspace", WS),
        "mmsg dispatch viewtoright_have_client": ("Next workspace with windows", WS), "mmsg dispatch viewtoleft_have_client": ("Previous workspace with windows", WS),
        "mmsg dispatch toggleworkspaceoverview": ("Overview of the workspaces", WS),
        "mmsg dispatch togglegaps": ("Gaps on or off", SZ),
        "mmsg dispatch toggle_render_border": ("Borders on or off", W), "mmsg dispatch toggle_trackpad_enable": ("Touchpad on or off", SES),
        "mmsg dispatch reload_config": ("Read the desktop's settings again", SES),
    }, **{"mmsg dispatch setlayout,%s" % k: ("Arrange windows: " + t, W) for k, t in (
        ("scroller", "scrolling"), ("tile", "main window on the left"), ("right_tile", "main window on the right"), ("center_tile", "main window in the middle"),
        ("grid", "grid"), ("dwindle", "tiling"), ("monocle", "one at a time"), ("deck", "deck"), ("vertical_scroller", "scrolling up and down"))}),
    "sway": {
        "swaymsg splith": ("Next window beside this one", W), "swaymsg splitv": ("Next window under this one", W), "swaymsg layout toggle split": ("Change how windows are arranged", W),
        "swaymsg layout stacking": ("Arrange windows: stacked", W), "swaymsg layout tabbed": ("Arrange windows: tabs", W),
        "swaymsg focus parent": ("Focus the group around it", W), "swaymsg focus child": ("Focus the window in the group", W),
        "swaymsg sticky toggle": ("Window on every workspace", W), "swaymsg scratchpad show": ("Show or hide the scratchpad", W), "swaymsg move scratchpad": ("Move the window to the scratchpad", W),
        "swaymsg border toggle": ("Borders on or off", W), 
        "swaymsg reload": ("Read the desktop's settings again", SES),
    },
    "DriftWM": dict({
        "driftwm msg action home-toggle": ("Canvas: back to the middle", W), "driftwm msg action zoom-in": ("Canvas: zoom in", W), "driftwm msg action zoom-out": ("Canvas: zoom out", W),
        "driftwm msg action zoom-reset": ("Canvas: real size", W), "driftwm msg action focus-center": ("Focus the window in the middle", W),
        "driftwm msg action cycle-windows forward": ("Next window", W), "driftwm msg action cycle-windows backward": ("Previous window", W),
        "driftwm msg action toggle-pin-to-screen": ("Pin the window to the screen", W), "driftwm msg action suspend-window": ("Put the window to sleep", W),
        "driftwm msg action grow-window right": ("Wider", SZ), "driftwm msg action shrink-window right": ("Narrower", SZ),
        "driftwm msg action grow-window down": ("Taller", SZ), "driftwm msg action shrink-window down": ("Shorter", SZ),
        "driftwm msg action reload-config": ("Read the desktop's settings again", SES),
    }, **{"driftwm msg action %s %s" % (a, d): (t + d, W) for a, t in (("pan-viewport", "Canvas: move "), ("nudge-window", "Nudge the window ")) for d in WAYS}),
    "Umbriel": dict({
        "umbriel msg window-minimize": ("Minimise the window", W), "umbriel msg window-restore-minimized": ("Bring a minimised window back", W),
        "umbriel msg workspace-toggle-show-desktop": ("Show the desktop", W), "umbriel msg window-kill": ("Force the window to close", W),
        "umbriel msg window-focus-next": ("Next window", W), "umbriel msg window-focus-previous": ("Previous window", W), "umbriel msg window-toggle-pinned": ("Window above the others", W),
        "umbriel msg scratchpad-toggle": ("Show or hide the scratchpad", W), "umbriel msg window-move-to-scratchpad": ("Move the window to the scratchpad", W),
        "umbriel msg window-restore-from-scratchpad": ("Take the window out of the scratchpad", W), "umbriel msg scratchpad-focus-next": ("Next window of the scratchpad", W),
        "umbriel msg window-swap-up": ("Swap with the window above", W), "umbriel msg window-swap-down": ("Swap with the window below", W),
        "umbriel msg column-focus-tab-next": ("Next window of the group", W), "umbriel msg column-focus-tab-previous": ("Previous window of the group", W),
        "umbriel msg workspace-set-layout toggle": ("Change how windows are arranged", W), "umbriel msg workspace-set-layout scrolling": ("Arrange windows: scrolling", W),
        "umbriel msg workspace-set-layout dwindle": ("Arrange windows: tiling", W), "umbriel msg workspace-set-layout master": ("Arrange windows: main window on the left", W),
        "umbriel msg workspace-set-layout stacking": ("Arrange windows: stacked", W), "umbriel msg layout-toggle-split": ("Turn the split", W),
        "umbriel msg layout-master-count-increase": ("One more main window", W), "umbriel msg layout-master-count-decrease": ("One main window less", W),
        "umbriel msg zoom-in": ("Zoom in", ZOOM), "umbriel msg zoom-out": ("Zoom out", ZOOM), "umbriel msg zoom-reset": ("Zoom off", ZOOM),
        "umbriel msg config-reload": ("Read the desktop's settings again", SES),
    }),
}

# Hyprland's: (Lua, hyprland.conf, called, where)
HYPR = [
    ("hl.dsp.layout(\"togglesplit\")", "layoutmsg, togglesplit", "Turn the split", W), ("hl.dsp.window.pseudo()", "pseudo,", "Tiled at its own size, or not", W),
    ('hl.dsp.window.pin({ action = "toggle" })', "pin,", "Window on every workspace", W),
    ("hl.dsp.window.cycle_next()", "cyclenext,", "Next window", W), ("hl.dsp.window.cycle_next({ next = false })", "cyclenext, prev", "Previous window", W),
    ("hl.dsp.focus({ urgent_or_last = true })", "focusurgentorlast,", "Focus the window that asks for you", W),
    ('hl.dsp.window.swap({ direction = "u" })', "swapwindow, u", "Swap with the window above", W), ('hl.dsp.window.swap({ direction = "d" })', "swapwindow, d", "Swap with the window below", W),
    ("hl.dsp.group.next()", "changegroupactive, f", "Next window of the group", W), ("hl.dsp.group.prev()", "changegroupactive, b", "Previous window of the group", W),
    ("hl.dsp.window.move({ out_of_group = true })", "moveoutofgroup,", "Take the window out of its group", W),
    ("hl.dsp.window.kill()", "forcekillactive,", "Force the window to close", W),
    ('hl.dsp.window.alter_zorder({ mode = "top" })', "alterzorder, top", "Window to the front", W), ('hl.dsp.window.alter_zorder({ mode = "bottom" })', "alterzorder, bottom", "Window to the back", W),
    ('hl.dsp.workspace.toggle_special("magic")', "togglespecialworkspace, magic", "Show or hide the special workspace", WS),
    ('hl.dsp.window.move({ workspace = "special:magic" })', "movetoworkspace, special:magic", "Move the window to the special workspace", WS),
    ('hl.dsp.focus({ workspace = "empty" })', "workspace, empty", "First empty workspace", WS),
    ("hl.dsp.reload_config()", "exec, hyprctl reload", "Read the desktop's settings again", SES),
]
