# Bedrock

Monolith's own Wayland compositor. One compositor, three ways to work, switched with **Super+Alt+P**:

| Mode | How windows open |
|---|---|
| **Tiling** (default) | The first window fills the screen; the next ones open beside it as columns on a scrolling strip, which slides to the focused one |
| **Hyprland** | A dwindle tree: each new window splits the focused one; Super+V (or Monolith's float key) floats a window; dialogs float |
| **Drift** | An endless canvas: windows stay where you put them at their own size; Super+Ctrl+arrows or Super+wheel move the view |

Switching into Drift keeps every window where it is on screen.

### Desktop mode

With Monolith's **Desktop mode** on (Settings → Desktop), Bedrock works as a classic desktop, KDE
Plasma's way: every window floats and stacks at its own size (the size it opens at, or the one you
last left that app at), in the middle of the screen. Windows that let Bedrock decorate them get its
title bars in Monolith's colours and font (GTK apps keep their own): drag to move, double-click to
maximise, middle-click to send a window back, minimise / maximise / close buttons. Drag a window's
edge to resize it. Maximised windows fill the screen up to the bar. The keys stay as they are.
Turned off, the windows go back into the mode's layout.

Dragged to a screen's left or right edge a window takes that half, to a corner a quarter, to the top
the whole screen (a box in the accent colour shows where first); dragged away it gets its size back
(`desktop.snap`). The title bars come in six styles (`desktop.titlebarStyle`: monolith, square,
dots, round, pill, minimal), and a double click maximises only within `desktop.doubleClickMs`.

In Desktop mode a tap of **Super** on its own opens Monolith's start menu (on the tiling layouts
Super is only held for shortcuts: the launcher has its own key there). Super with any other key, click or wheel
is a shortcut as before. Set `"Super" = "…"` in `[keybinds]` for
another action, `"none"` for nothing.

## Running

    bedrock                 # in a window inside another desktop, or on the screens from a TTY / login manager
    bedrock msg mode-next   # any action: mode drift, workspace 2, spawn kitty, float, fullscreen…
    bedrock ipc windows     # requests: outputs, workspaces, windows, mode, layers, subscribe

With Monolith installed, Bedrock starts it by itself (`monolith start --login`), and Monolith makes
its keys for Bedrock from its keymap (`~/.config/bedrock/monolith.toml`). The IPC speaks Umbriel's
protocol, so Monolith's shell works on it as it does on Umbriel.

## Settings

`~/.config/bedrock/config.toml`: `[general]` mode / terminal / autostart, `[look]` gaps, border and
colours, animation time, `[input]` keyboard layout, `[keybinds]` (yours win over Monolith's and
Bedrock's own; `"none"` removes one). `bedrock msg reload-config` reads it again. `bedrock msg planes all|normal|none` sets what may go
straight to the screens' hardware planes (normal: fullscreen windows and the pointer).

## Installing

Monolith's installer offers Bedrock first (`monolith install`, the Desktop page). It downloads the
release's build, or builds it from this folder when the download doesn't run on the system, adds
Bedrock to the login screen, and leaves every other desktop where it was. `monolith remove` takes it
out again; your `~/.config/bedrock/config.toml` stays.

From the source: `cargo build --release`, then `target/release/bedrock` into `~/.local/bin` and
`session/bedrock.desktop` (its `Exec=` pointing at `session/start-bedrock`) into
`/usr/share/wayland-sessions`. It needs libseat, libinput, libdisplay-info, gbm (Mesa), pixman,
libxkbcommon, libudev and libwayland, and Xwayland for X11 apps. Linux only.

## Still to come

A virtual pointer (remote input tools), zoom in Drift.

## Licence

GPL-3.0-or-later. Built on [Smithay](https://github.com/Smithay/smithay); started from its Anvil
example (MIT, see `LICENSE-ANVIL-MIT.txt`).
