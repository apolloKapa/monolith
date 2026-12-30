<p align="center"><img src="chisel.svg" width="112" alt=""></p>
<h1 align="center">Chisel</h1>
<p align="center">An autoclicker for Linux, on Wayland and X11.</p>

Chisel presses a mouse button for you, as often as you like, until you stop it.

- **How often**: hours, minutes, seconds and milliseconds between two clicks, down to one millisecond. *Uneven timing* makes each gap a little shorter or longer, as a hand clicks.
- **What**: the left, middle or right button; a click, a double click, or held down.
- **How long**: until you stop it, or after as many clicks as you set.
- **Where**: at the pointer, or at a place on a screen (where the desktop allows it, see below).
- **A key for it**: any key, also a single one such as Z. It's written beside Start and Stop. `chisel toggle` does the same from a shortcut or a script, with or without its window.

It's an app of its own, for any Linux desktop. On [Monolith](https://github.com/apolloKapa/monolith) it's one of the extras: Settings → Apps → Extras installs it, or `monolith chisel install`.

## Install

You need Rust (`cargo`).

```sh
git clone https://github.com/apolloKapa/chisel
cd chisel
./install.sh
```

That builds it and puts it in your apps, in your own home folder. `./install.sh remove` takes it out again.

## A key that starts and stops it

On **Hyprland**, **sway**, **X11** and every desktop **Monolith** runs on: press *Hotkey setting* in the window, then the key. It works while Chisel is open, minimised too, and other apps don't get that key then. When Chisel closes, they have it back. A key your desktop already uses is left alone.

On the other Wayland desktops an app can't take a key while another one is in front, so it's set in your desktop there. Put this command on a shortcut (it works with Chisel closed too, on every desktop):

```sh
chisel toggle
```

- **GNOME**: Settings → Keyboard → View and Customize Shortcuts → Custom Shortcuts
- **KDE Plasma**: System Settings → Keyboard → Shortcuts → Add New → Command
- **Hyprland**: `bind = SUPER, F6, exec, chisel toggle`
- **niri**: `Mod+F6 { spawn "chisel" "toggle"; }`
- **sway**: `bindsym $mod+F6 exec chisel toggle`

If the desktop can't find it, write the whole path: `~/.local/bin/chisel toggle`.

## Clicks don't go out

Chisel clicks in one of two ways, whichever there is:

1. **The desktop's virtual pointer** (Hyprland, sway, niri, Bedrock and other desktops with `wlr-virtual-pointer`). Nothing to set up, and it can click at a set place.
2. **The kernel** (`/dev/uinput`), everywhere else: GNOME, KDE Plasma, X11. It clicks where the pointer is. Your user has to be allowed to use `/dev/uinput`; with Steam's device rules installed (`steam-devices`) you already are. Otherwise, as root:

   ```sh
   echo 'KERNEL=="uinput", SUBSYSTEM=="misc", TAG+="uaccess", OPTIONS+="static_node=uinput"' > /etc/udev/rules.d/60-chisel.rules
   ```

   then restart the computer. This lets programs you run press keys and buttons for you, so only do it if that's fine with you.

## Commands

| | |
|---|---|
| `chisel` | opens the window |
| `chisel toggle` | starts clicking, or stops |
| `chisel start`, `chisel stop` | just that |
| `chisel status` | what it's doing |

What you set is in `~/.config/chisel/settings.json`.

Some games don't allow autoclickers. Look at their rules first.

## License

AGPL-3.0, like Monolith.
