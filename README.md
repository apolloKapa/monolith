# Monolith
MONOLITH IS IN BETA AT THE MOMENT!
# MONOLITHS OFFICIAL WEBSITE: https://monolith-shell.apollonkapa.workers.dev/

**Pick your distro. Pick your window manager. Keep your desktop :3**

![The desktop: the bar, widgets and the dock](docs/media/desktop.jpg)

| | |
|---|---|
| ![The control center](docs/media/control-center.jpg) | ![The calendar, with public holidays and the weather](docs/media/calendar.jpg) |
| ![The wallpaper picker](docs/media/wallpapers.jpg) | ![Settings: the modules on the dock](docs/media/dock-modules.jpg) |

![The virtual keyboard, in the Liquid Glass style](docs/media/virtual-keyboard.jpg)

> **What Monolith is:** a desktop shell, one program written from scratch in Rust (`monolith-bar`) that draws the bar, the dock, every menu, Settings, the desktop widgets, notifications, the lock screen and the wallpaper itself, straight to Wayland. It runs on top of a compositor: **Bedrock**, its own (the installer's default), or niri, Hyprland, sway, mango, DriftWM or Umbriel.
>
> **What it isn't:** the shell itself is **not a window manager** (windows are Bedrock's, niri's, Hyprland's and so on), and it is **not a Quickshell config**. Versions before 7.0.0 (2026) were a Quickshell/QML shell; that was replaced completely, and Monolith now needs neither Quickshell nor Qt. Anything describing it as a Quickshell shell is about the old version.

My Linux desktop (Arch, Artix, Gentoo, Fedora, openSUSE, Debian, Ubuntu 26.04, Void, Alpine, Chimera or NixOS; OpenBSD and FreeBSD too): [Bedrock](monolith/native/bedrock), Monolith's own compositor, or [niri](https://github.com/YaLTeR/niri) or [Hyprland](https://hyprland.org) (sway, mango, DriftWM and Umbriel too) running **Monolith**, my desktop shell, plus my niri config, keybinds and helper scripts.

The shell is one Rust program, `monolith-bar`: the bar, the dock, every menu, Settings, the desktop widgets, notifications, the lock screen and the wallpaper. Since 7.0.0 it's written from scratch in Rust (it draws everything itself, straight to Wayland); it replaced the earlier Quickshell/QML shell, and needs neither Quickshell nor Qt. What changed in each version is in [the changelog](monolith/native/bar/CHANGELOG.md), which Settings → General → Updates & about shows too.

---

## Install

One command, on Arch or an Arch-based distro (CachyOS, EndeavourOS, Artix, ...), on Gentoo, on Fedora (Workstation or another
Fedora with dnf; not the image-based Silverblue/Kinoite/Bazzite), on openSUSE Tumbleweed or Slowroll, on Debian 13 or newer, on Ubuntu 26.04, on Void Linux (glibc or musl), on Alpine Linux, on Chimera Linux or on FreeBSD, as your normal user:

```sh
curl -fsSL https://raw.githubusercontent.com/apolloKapa/monolith/main/install/get.sh | bash
```

**Alpine** needs bash and curl for that command first: `doas apk add bash curl`. The installer turns on the community repository, uses doas when there's no sudo, puts GNU's coreutils, grep, sed and findutils in place of busybox's, sets up D-Bus, elogind and NetworkManager with OpenRC (if Alpine's own `networking` service is on, it says how to take it out, so the two don't fight), and builds the shell (musl) and what Alpine doesn't package (matugen, cliphist, wl-clip-persist, cava, qt6ct, wooz) from source.

**Artix Linux** (OpenRC, runit, dinit or s6) takes the same command. The installer adds Arch Linux's [extra] repository the way Artix's wiki says to (`artix-archlinux-support`, after Artix's own repositories: matugen, songrec, wmctrl and Mission Center are only there), installs each service's start script for your init (`networkmanager-openrc`, `sddm-runit`, ...) and switches the services on with it.

**openSUSE**: Tumbleweed and Slowroll. Leap (16.1 too) and SUSE Linux Enterprise are too old for it (their niri is 0.1.9, and there's no Hyprland), and the image-based ones (Aeon, Kalpa, MicroOS) can't take packages this way: the installer says so and stops. openSUSE's `sudo` asks for **root's** password unless you've changed that, and so does the installer's password page. If your network is run by wicked, it's left running, and the installer says how to change over to NetworkManager (Monolith's network menu needs it).

**Debian**: 13 (trixie), testing and unstable; Debian 12 and older are too old for it. Ubuntu 26.04 works the same way, with Bedrock, sway or Hyprland; other Ubuntu versions and the distros made from Debian or Ubuntu (Mint, Pop!_OS, Zorin, LMDE, Kali, ...) aren't tried, so the installer says so and stops there. It needs curl first: `sudo apt install curl`. A Debian installed with a password for root has no `sudo` for you: as root (`su -`), `apt install sudo` and `/usr/sbin/usermod -aG sudo YOU`, then log out and in again. The desktops there are Bedrock, niri, sway and DriftWM; testing and unstable have Hyprland, mango and Umbriel too (Debian 13's libraries are too old for those three). A connection set up in `/etc/network/interfaces` (Debian's installer writes it there when no desktop was picked) stays as it is, and the installer says how to hand it to NetworkManager, which Monolith's network menu needs. Graphics cards may need Debian's `non-free-firmware` (AMD: `firmware-amd-graphics`); Debian's own installer adds it by itself.

**Chimera Linux** needs bash and curl first too: `doas apk add bash curl` (you need to be in the wheel group, which Chimera's doas lets in). The installer turns on Chimera's user repository (`chimera-repo-user`), puts GNU sed in front of Chimera's own (its other tools are FreeBSD's, with the GNU options the scripts use), enables NetworkManager and the login screen with dinit (D-Bus, elogind and PipeWire already run there), and builds the shell (musl) and matugen from source. Chimera has niri and sway (as SwayFX); it has no Hyprland or mango packages, so the installer offers those only when they're already installed.

**FreeBSD** (15 or later, amd64) needs bash, curl, git and sudo first. Become root with `su -`, then run this one line (it adds the user who logged in to `wheel`, which it lets use sudo):

```sh
pkg install -y bash curl git sudo && echo "%wheel ALL=(ALL:ALL) ALL" > /usr/local/etc/sudoers.d/wheel && pw groupmod wheel -m "$(logname)"
```

Then `exit`, log out and back in (so the group counts), and run the command above as your normal user. FreeBSD has niri, Hyprland, mango, sway (as SwayFX) and sddm. The installer links GNU's coreutils, sed, grep, find and awk under their usual names for Monolith's scripts (FreeBSD's own stay as they are for everything else), turns on D-Bus, seatd and powerd, adds your graphics card's driver (amdgpu or i915kms from drm-kmod; NVIDIA's you add yourself) to `kld_list`, adds you to the `video` group (the screen and the backlight) and the `operator` group (shutting down and restarting from Monolith's menus), and builds the shell with the rust package. Sound is FreeBSD's own (OSS): the volume, mute and the volume keys use `mixer`, and Monolith's sounds play with sndio's `aucat`. The lock screen checks your password through a small set-user-ID helper (`/usr/local/libexec/monolith-auth`, built from `monolith/native/freebsd/monolith-auth.c`), since FreeBSD's PAM can only read passwords as root; it only ever checks the password of the user who runs it. The network menu shows what `ifconfig` says (joining a network is root's there, in `rc.conf`), Bluetooth isn't there (FreeBSD's is its own), and brightness is `backlight`'s.

**OpenBSD** (8.0 or later, amd64) uses the same installer, from a clone: see [Install on OpenBSD](#install-on-openbsd) below.

**NixOS** doesn't use that command: Monolith is a flake with a NixOS module there. See [Install on NixOS](#install-on-nixos) below.

Once it's installed, **`monolith install`** opens the installer again to update, reinstall or change options. Settings → About → Update does the same, and the bar shows when there's an update.

### What the installer does

It opens full screen and walks you through a few pages (arrow keys or h/j/k/l, Enter, Esc to go back, q to quit; a choice with more than two options shows `‹ ›`, and Left and Right go back and forth through them): **Language**, Welcome, Desktop, Extras, Packages, a review of everything it's about to do, your password, then the install with its steps and what it's doing, and a finish page. The language you pick (16 of them) is the installer's and becomes Monolith's too. Nothing on the PC is changed before the review page's Install.

It needs python3 (it installs it when it's missing) and a terminal that isn't tiny. Without them, or with `MONOLITH_CLASSIC_UI=1`, you get the older one-page menu with the same options; `MONOLITH_PLAIN=1` gives plain text. `bash install/preview.sh` shows the pages with made-up data and installs nothing.

The choices:

| Option | Default | What it is |
|---|---|---|
| Desktop | niri (Hyprland when you run it from Hyprland) | Monolith on niri, with its own keybinds and layout, or as the shell of Hyprland, sway, mango, DriftWM or Umbriel (see [Running on Hyprland](#running-on-hyprland), [sway](#running-on-sway), [DriftWM](#running-on-driftwm), [Umbriel](#running-on-umbriel)); the page says which are installed, and installs the one you pick when it isn't |
| niri config / Keybinds | Monolith's | on niri: Monolith's niri config below (yours is backed up to `~/.config/niri_backup/`), or "keep mine". On Hyprland: Monolith's keys or "keep mine" |
| Packages | kitty, LibreWolf, Strata, Mission Center | the apps Monolith's keys open, one of each kind: **Terminal** (Mod+C: kitty, foot, Alacritty, Ghostty, WezTerm, Konsole), **Web browser** (Mod+B and links: LibreWolf, Firefox, Brave, Brave Origin, Chromium, Zen, Vivaldi), **File manager** (Mod+E and folders: Strata, Monolith's own (`monolith/native/strata`: your colours and icon set, and it converts files: MP3, MP4, FLAC, ZIP, 7z, …), Thunar, Dolphin, Nautilus, Nemo, PCManFM-Qt), **Task manager** (Mod+Escape: Mission Center, GNOME's or KDE's System Monitor, btop), or None (the one you have stays). Then everything else it installs, in groups by what it's for: **Needed** (the shell can't start without them, always installed), the apps' helpers, desktop, sound, screenshots and clipboard, network and power, fonts and looks, tools, login screen. Each of those can be left out (on Gentoo also compiled or Gentoo's binary). Only what your distro has is offered (Flathub where it doesn't package an app) |
| Install Strata | ON | Strata, Monolith's own file manager, at the top of the Extras page (the same choice as Packages → File manager). Without Monolith: `curl -fsSL https://raw.githubusercontent.com/apolloKapa/monolith/main/monolith/native/strata/get.sh \| sh` |
| Install Vessel | off | Vessel, the launcher for the games and apps you have outside Steam (`monolith/native/vessel`: Proton, Wine or native), in your theme's colours. Later: Settings → Extras → Software, or `monolith vessel install`. Without Monolith: `curl -fsSL https://raw.githubusercontent.com/apolloKapa/monolith/main/monolith/native/vessel/get.sh \| sh` |
| Login screen | ON | Monolith's SDDM theme, with options to replace your current display manager and use Wayland for SDDM |
| Wallpapers | 10 + 2 live | 10 random pictures and 2 live wallpapers (about 80 MB) / 20 and 5 (about 200 MB) / all of them (about 1.1 GB) / none, from the [wallpapers](https://github.com/apolloKapa/wallpapers) repo (live ones go into `Wallpapers/Live`; `WALLPAPER_REPO=` to use another) |
| Other shells | Remove (shown when one is found) | another shell on this PC (Noctalia, Caelestia, Waybar, ...) is uninstalled, its files backed up to `~/.local/share/monolith/replaced/`, and its keybinds become Monolith's; or "Keep": it stays installed, kept out of Monolith's sessions |
| HDMI scaling for TVs | OFF | for a TV that cuts off the picture's edges: rebuilds niri (or Hyprland's aquamarine) with Monolith's patch, then Settings → Displays can shrink the picture to fit. Bedrock can without it |
| niri extras | OFF | what niri lacks for Desktop mode: minimise buttons, windows tiled when dragged to a screen's edge, shown on both screens while dragged across. Rebuilds niri and xwayland-satellite with Monolith's patches (10+ minutes) |
| Install / Update / Reinstall | | Update keeps your settings; Reinstall starts them fresh (yours are backed up) |

Then it:

1. installs the packages, plus the Iosevka Nerd Font:
   - **Arch**: official repos via pacman, AUR via yay/paru (it builds yay if you have neither)
   - **Gentoo**: Portage, all built from source. It enables the `::guru` overlay (niri, matugen, ...) and `::librewolf`, and keeps its Portage settings in `/etc/portage/package.use/monolith`, `package.accept_keywords/monolith` and `zz-monolith-autounmask` files. Those `monolith` files are rewritten on every update, so put your own lines in other files. Installed packages whose USE flags Monolith changes are rebuilt (util-linux gets `caps` for `setpriv`), and LibreWolf is pinned to the LLVM your Rust was built with, so it doesn't drag in a chain of older Rust versions. wooz and wl-gammarelay-rs have no ebuild, so they're built from source into `~/.local`. A fresh install syncs Portage but doesn't run a full `@world` update; run `sudo emerge -avuDN @world` yourself when you like.
   - **Fedora**: dnf, from Fedora's own repositories (no COPRs). What Fedora doesn't package comes the way its project offers it: matugen, satty, wl-gammarelay-rs and wl-clip-persist are built from their Rust source, cliphist from its Go source and wooz from its C source, all into `/usr/local/bin`; LibreWolf comes from its own repository (repo.librewolf.net) and Mission Center from Flathub. The login screen gets Fedora's small Weston (Wayland) or Xorg greeter package, never the KWin one; another login manager is only switched off, not uninstalled, when something else needs it (GDM on Fedora Workstation is part of GNOME). HDMI scaling and the niri extras rebuild Fedora's own niri package with the patches (rpmbuild; the patched one's release ends in `.monolith`).
   - **openSUSE**: zypper, from openSUSE's own repositories; none are added (no OBS projects, no Packman; if you have Packman for its codecs, it stays as it is). What openSUSE doesn't package is built from source into `/usr/local/bin` (matugen, satty, wl-gammarelay-rs, wl-clip-persist, wooz; mango and DriftWM if you pick them) or comes from Flathub (LibreWolf, Brave, Zen, Vivaldi, Mission Center). The compositors go in without the bars and notification daemons openSUSE recommends with them. There's no HDMI scaling or niri extras rebuild there yet. A new installation starts with `zypper dup`
   - **Debian**: apt, from the repositories your Debian already has; none are added, no backports are switched on, and nothing is installed that would take another package out (it's asked first, and said). Packages that are only recommended aren't brought in, and settings files you changed stay yours. What Debian doesn't package is built from its source into `/usr/local` (matugen, satty, wl-gammarelay-rs, wl-clip-persist, wooz; niri, mango, DriftWM and Umbriel if you pick them; Bedrock comes ready-made, and is built here only when that one doesn't run, with the newer Rust Debian 13 has as `rustc-web`) or comes from Flathub (LibreWolf, Brave, Zen, Vivaldi, Mission Center). With another login manager there (GDM, LightDM), SDDM takes its place in `/etc/X11/default-display-manager`, and `monolith remove` puts that one back. There's no HDMI scaling or niri extras rebuild there yet (Bedrock can shrink the picture by itself)
   - **Void Linux**: xbps, glibc and musl. What Void doesn't package is built from its source or comes from Flathub. On musl the shell's program is built on your PC (the ready-made build is for glibc)
2. replaces other shells, if that's picked (see the table)
3. installs the shell's program, `~/.local/bin/monolith-bar`: the build that comes with the release (x86_64, checked against its checksum, and tried once to see that it runs here), else it's built from source with cargo (a few minutes; Rust is installed for it). The shell you have keeps running until the new one is in place
4. installs the shell's scripts and data into `~/.local/share/monolith` and links `monolith` into `~/.local/bin` (an older install's Quickshell or classic shell is replaced)
5. puts the bundled icon packs (YAMIS) into `~/.local/share/icons`, keeping any of the same name you added yourself
6. adds `/etc/pam.d/monolith`, so the lock screen can check your password
7. on niri: writes the niri config (old one backed up) and generates the display and workspace setup from the monitors it finds. On Hyprland: backs up `~/.config/hypr` and adds Monolith's part to it
8. sets up SDDM and wallpapers, if picked (the SDDM theme is off by default when you already use another one)
9. creates `~/.config/monolith/settings.json` from the defaults in `config/monolith/settings.json` (an existing one is kept); the shell reads its dock apps, terminal, font and wallpaper folder from it until you change them in Settings
10. enables PipeWire, NetworkManager and power-profiles-daemon (systemd, OpenRC, runit, dinit or s6)
11. **starts Monolith right away** if you run it from inside niri or Hyprland (from any other session it waits until you log in there), so no reboot is needed

fastfetch always gets Monolith's look; the config that was there before is kept as `~/.config/fastfetch/config.jsonc.pre-monolith`. The installer also makes kitty show it when it opens: fish gets `~/.config/fish/conf.d/monolith-fastfetch.fish`, bash/zsh a marked block at the end of `~/.bashrc`/`~/.zshrc` (skipped if your shell already runs fastfetch; remove it and updates won't add it back).

There's no telemetry in the installer or the shell.

### Install on OpenBSD

OpenBSD packages niri and mango (not Hyprland), so Monolith runs on those two there. It needs a few things done as root first, since OpenBSD ships without them:

1. doas set up for your user: as root (`su -`), `echo "permit persist :wheel" > /etc/doas.conf`, and your user in the `wheel` group.
2. bash and git: `doas pkg_add bash git`
3. then, as your user: `git clone https://github.com/apolloKapa/monolith ~/monolith && ~/monolith/install.sh`

What's different from Linux:
- **Packages** come from `pkg_add`. Apps OpenBSD doesn't package (Mission Center, cava, matugen, SongRec, Bluetooth, NetworkManager) are left out and said so. Screen sharing isn't there either: OpenBSD has no package for the part it needs. The network menu shows your cards, the Wi-Fi network you're on and your addresses (from `ifconfig`); joining a network is root's there (`doas ifconfig iwm0 join NAME wpakey KEY`, or `/etc/hostname.iwm0`). OpenBSD has no Bluetooth, and no GPU readings for the stats.
- **The shell's program is built on your PC** with the `rust` package (a few minutes): the ready-made build is Linux's.
- **The lock screen** checks your password with BSD Auth through a small helper, `/usr/local/libexec/monolith-auth` (set-group-ID `auth`, as OpenBSD's own screen lockers are; it only checks the password of the user who runs it).
- **Services**: D-Bus (`messagebus`), `apmd` (battery, sleep) and `seatd` are turned on with rcctl, and you're added to the `_seatd` group and the `_shutdown` group (for Shut down and Restart in the menus; it allows nothing else). Both count from your next login.
- **Your password** is asked in the terminal after the review page, not on the installer's own page: doas only takes it from the terminal.
- **No login screen**: Monolith starts when you log in on the first text console (the installer adds a few lines to `~/.profile` for it; `monolith remove` takes them out). The other consoles (Ctrl+Alt+F2 and on) stay plain, a way in if the desktop won't start; `monolith session` starts it by hand there. Stop xenodm first if it runs (`doas rcctl disable xenodm`).
- **Brightness** of a laptop's screen (keys, control center, Settings → Displays) goes through `wsconsctl display.brightness`, which works for the user logged in on the console.
- **Sound** is sndio's or PipeWire's, whichever runs. The GNU tools the scripts use come as packages and are linked under their usual names in `~/.local/share/monolith-gnubin`.

### Install on NixOS

NixOS is set up from its configuration, so there Monolith is a flake with a module, and the installer isn't used (it stops on NixOS and points here).

1. Flakes have to be on. If they aren't yet, add this to your `configuration.nix` and rebuild once:

   ```nix
   nix.settings.experimental-features = [ "nix-command" "flakes" ];
   ```

2. Add Monolith to the `flake.nix` of your system, and switch it on:

   ```nix
   {
     inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
     inputs.monolith.url = "github:apolloKapa/monolith";
     inputs.monolith.inputs.nixpkgs.follows = "nixpkgs";

     outputs = { nixpkgs, monolith, ... }: {
       nixosConfigurations.my-pc = nixpkgs.lib.nixosSystem {
         system = "x86_64-linux";
         modules = [
           ./configuration.nix
           monolith.nixosModules.default
           { programs.monolith.enable = true; }
         ];
       };
     };
   }
   ```

   `my-pc` is your machine's name (what `hostname` prints).

3. Rebuild and restart. Monolith's login screen comes up; log in to **niri** there:

   ```sh
   sudo nixos-rebuild switch --flake /etc/nixos#my-pc
   ```

   The shell is compiled on your PC the first time (a few minutes).

4. To update later: `nix flake update monolith` in the folder with your `flake.nix`, then the same rebuild. Settings → Updates doesn't update it on NixOS.

What `programs.monolith.enable` does: it installs the shell, the `monolith` command and every program the shell runs; switches niri on with Monolith's niri setup as the system default (with your system's keyboard layout); sets up a login screen (SDDM with Monolith's theme, unless you have GDM, greetd, ly or COSMIC's); brings starter wallpapers; and turns on PipeWire, NetworkManager, Bluetooth, UPower, power-profiles-daemon, polkit, the portals, fonts and the lock screen's PAM service, each in a way your own settings override.

At your first login Monolith sets your home up, as the installer does on other distros: its niri config goes to `~/.config/niri` (where Settings → Displays and → Keybinds can change it), the wallpapers to `~/Pictures/Wallpapers`, and kitty gets its config.

**If niri ran on this PC before**, you have a `~/.config/niri/config.kdl` already (niri writes one the first time it runs with none), and niri uses that: no Monolith keys, and the shell doesn't start. Run `monolith niri-config` once: it puts Monolith's niri config there and keeps yours in `~/.config/niri_backup/`. Or add `spawn-at-startup "monolith" "start" "--login"` to your own.

Options: `programs.monolith.niriConfig = false;` keeps your own niri setup as it is, `programs.monolith.loginScreen = false;` leaves the login screen alone, `programs.monolith.wallpapers = false;` brings no wallpapers, `programs.monolith.browser = false;` leaves LibreWolf out, `programs.monolith.fileManager = "thunar";` (or `"none"`) takes Thunar instead of Strata, `programs.monolith.hyprland = true;` adds Hyprland (run `monolith hyprland on` there once), `programs.monolith.package` takes another build.

To have a look first without changing your system, `nix build github:apolloKapa/monolith` builds the shell into `./result`.

Different from the other distros: mango isn't set up by the module, and the patched builds of niri (HDMI scaling, niri extras) aren't offered. A whole NixOS with the module is booted in a virtual machine as a test (`nix build .#checks.x86_64-linux.vm`): the login, niri with Monolith's keys, the shell starting by itself, the wallpapers and the `monolith` command. More in [nix/README.md](nix/README.md).

### Uninstall

**`monolith remove`** takes Monolith off your computer. It lists what it's about to do and asks
before anything is touched, then:

- removes the shell (`monolith-bar`) and the `monolith` command, its state, caches, fonts, icon
  packs and launcher entries, and the lines it added to your shell's startup files
- takes its colours out of GTK, Qt and kitty, and puts back fastfetch's config from before it
- keeps your niri and Hyprland configs as they are now: only Monolith's startup line and keybinds
  come out (on Hyprland, its part, and the lines it turned off are turned on again); the backups
  from before Monolith stay in `~/.config/niri_backup/` and `~/.config/hypr.before-monolith`
- asks for your password to remove the login screen theme and `/etc/pam.d/monolith` (SDDM goes
  back to its own theme)

It asks whether to delete your settings (`~/.config/monolith`) too; they're kept unless you say
yes. Your wallpapers, AppImages and the packages Monolith installed stay (remove the ones you
don't want with your package manager). If niri or Hyprland were patched (niri extras, HDMI
scaling), it tells you the command that puts your distribution's own build back. Log out
afterwards and pick another desktop at the login screen. `monolith remove --yes` does the same
without questions (settings kept).

No `monolith` command any more (a broken install)? Run `bash install/uninstall.sh` from a copy of
this repository.

---

## Where to change things

Most things are in **Settings** (`Mod+S`, with a search box). Its Windows, Displays, Devices, Animations and Keyboard shortcuts pages write niri's (or Hyprland's) own config for you, so you rarely need the files. niri reloads its config as soon as you save, so edits apply right away. The files below are in `~/.config/niri/config/`; the repo copies are in `config/niri/config/` (edit those too if you want the change on every machine).

| What | Where |
|---|---|
| **Keybinds** | Settings → Keyboard shortcuts (change, add, remove; press the new keys to record them), or `keybinds.kdl` (`Mod+P` lists them all) |
| **Monitors**: resolution, refresh rate, position, scale, rotation, on/off | Settings → Displays, or `output.kdl` (`niri msg outputs` shows names and modes); `monolith install` regenerates this file from your current setup |
| **Workspaces** (and which monitor they live on) | Settings → Windows → Workspaces, or `workspaces.kdl` |
| **Keyboard layouts, mouse, touchpad, cursor** | Settings → Devices → Keyboard & mouse / Appearance, or `input.kdl` |
| **Apps that start with you** | Settings → Apps & startup, or `autostart.kdl` |
| **Gaps, column widths, window borders, animations** | Settings → Windows / Animations, or `layout.kdl` |
| **Window rules** (floating, sizes, rounded corners) | `rules.kdl` |
| **Environment variables** | `env.kdl` |
| **The shell**: styles, colours, bar, dock, widgets, lock screen, notifications, sounds, idle | Settings, saved in `~/.config/monolith/next.json`; profiles in `~/.config/monolith/profiles/` |
| **Wallpapers** | `~/Pictures/Wallpapers` (live ones in `Live/`), pick with `Mod+W` |
| **Helper scripts** (focuswin, snap, ...) | `~/.local/bin` (repo: `bin/`) |

After editing a niri file, `niri validate` tells you if something's wrong.

## The shell

**The bar** sits on an edge of each screen you pick (top, bottom, left or right) and has five styles: Island (a pill hanging from the edge), Fill, Frame (the bar and a border round the screen), Solid (one floating bar) and Modular (each section on its own pill). Its modules can be dragged around in Settings → Bar: the control center button, search, the clock and weather, workspaces, now playing (or the window title), what's running (a recording, the timer, an update, game mode), the tray, system stats, notifications, network, volume and power. **Mini bars** are extra small pills (the workspaces, the clock, the media, ...) at eight spots round the screen. Click a module and its menu opens.

### The menus

| Menu | What's on it |
|---|---|
| Launcher (`Mod+Z` / `Mod+Space`) | your apps (the ones you open most come first, favourites, an optional grid and category tabs), `>` a command in your terminal, `:` emojis, `/` or `~` files, a calculator. The same kind of list: the **clipboard** history (text and pictures), **emojis**, the **power** menu, every **keybind**, every open **window**. Two looks to pick from, Classic and Riel (Settings → Menus & launcher → Launcher). |
| Control center (`Mod+D`) | tabs: **Controls** (volume, mic and brightness, tiles for Wi-Fi, Bluetooth, do not disturb, night light, stay awake, airplane mode, power mode, keyboard layout and recording, now playing, lock / suspend / log out / restart / power off), **Overview** (weather, this month, the clipboard, this PC), **Monitor** (CPU, memory, GPU and temperatures, disks, ping), **Gaming**, **Calendar**, **Network**, **Media**, **Wellbeing**, **Tools** |
| Gaming | game mode: performance power profile, do not disturb, screen kept awake, and optionally the shell stripped down (its animations, blur, transparency, shadows and effects off; on Hyprland, Hyprland's own too), and the bar tucked away. It survives a shell restart and puts everything back when it's off. With or without it: a performance overlay (frame rate, CPU, GPU, memory… what you pick, where you drag it) and your keys on screen with keys a second. Also ending a stuck program, LACT and Steam. Beside it in the same tab, every page of Settings → Gaming: the performance overlay, keys on screen and clips |
| Calendar | the month, the weather now, by hour and by day |
| Network (`Mod+N`) | Wi-Fi (connect, forget, passwords), Ethernet, Bluetooth devices (connect, pair, forget) |
| Media (`Mod+X`) | the player, synced lyrics, an equaliser (PipeWire's own filters), the output, volume and left/right balance |
| Wellbeing (`Mod+G`) | screen time for a day (against the day before, the busiest hour, the weekly average), hour by hour, and each app's share |
| Tools | timer, notes, unit converter |
| Clips (`monolith clips`) | the last moments of your screen, saved with a key (off until Settings → Gaming → Clips is on; needs gpu-screen-recorder, the graphics card does the work): watch, cut, join, star and find them, mark moments, record a whole session, make a version to share (tall, square, under 10 MB, GIF, slower, with words) or get a link that's gone by itself after up to 3 days |
| Wallpaper (`Mod+W`) | your pictures and live wallpapers as a coverflow or a grid; set one for every screen or just one ("Set on"), star favourites and find them on the Favourites tab. The colours come from the wallpaper (matugen) |
| Settings (`Mod+S`) | everything below, with a search box that jumps straight to a setting |

Small drop-downs also come out of the bar: **notifications** (the list, do not disturb, clear), **sound** (outputs, the microphone, each app's volume), the tray's menus, and **the system monitor** (click the stats): CPU, GPU, memory, video memory and both temperatures with the last minute as a graph.

How menus open is yours to pick (Settings → Menus & launcher, Animations → Menu opening): out of the bar module they belong to ("Dynamic"), out of a screen edge (also by resting the pointer there), floating; each on its own or all in one window with a tab for each (Tab / Shift+Tab switch). Esc closes.

### Desktop mode

Settings → Desktop → Desktop mode turns Monolith into a classic desktop: the bar and the dock join into one taskbar, the launcher becomes a start menu, and windows float with their own title bars (minimise, maximise, close). It's still being worked on. On niri the minimise buttons and edge tiling need the installer's "niri extras".

### Settings

| Section | What's in it |
|---|---|
| General | you and the weather (your city or your connection's location), **profiles & backup** (save all settings under a name and switch, e.g. `monolith profile Gaming`; back up to a file and bring it back), community themes |
| Updates & system | updates and about (the changelog, and what a waiting update brings before you install it), the system check, this computer, and Monolith on your other desktops |
| Lock & login | **the lock screen**, what happens when you're away (lock, dim, screens off, sleep), and the login screen |
| Appearance | 15 styles that restyle the whole shell (Material, Liquid glass, Frutiger Aero, Aqua Aero, Terminal, Paper, Fjord, Doodle, Cyberpunk, Concrete, Industrial, Fluid, Christmas, Luxe, Manga) and 124 colour themes, or colours from the wallpaper; dark or light (apps can follow), font, icons, cursor, effects (blur, opacity, shadows, grain, panel finishes), other apps' colours (kitty, GTK, Qt), the Settings window itself (seven layouts, or your desktop as its menu: `monolith point`), accessibility |
| Language | the whole shell in 17 languages: English, Čeština, Deutsch, Ελληνικά, Español, Français, Italiano, 日本語, 한국어, Nederlands, Polski, Português, Română, Русский, Türkçe, Українська and 简体中文 (General → Language, or the welcome tour) |
| Wallpaper | the wallpaper and the **playlist** |
| Animations | overall speed, windows, how menus open, how workspaces switch |
| Bar | style, position, layout and modules, auto-hide, mini bars, the start and power buttons, which screens have the bar and dock |
| Menus & launcher | the launcher and its apps, where each menu opens |
| Dock | position, size, auto-hide, magnify, pinned apps |
| Desktop | Desktop mode, widgets (arranged in a full-screen editor) and quick access (a tool strip on a screen edge) |
| Windows | gaps, borders, corners, workspaces per screen (the compositor's config) |
| Displays | arrange, resolution, refresh rate and scale; night light |
| Devices | keyboard layouts, repeat, mouse and touchpad; microphone and camera |
| Keyboard shortcuts | every key by purpose: change it by pressing the new keys, take its keys away, delete it, or add one for an app (type its name) or for something of Monolith's |
| Notifications | how long they stay, style, where they pop up, **what happens while an app is fullscreen** (show on another screen, hold them for one summary afterwards, or show over it), what a swipe does |
| Sound | sound effects, notification tones, the volume and brightness pop-up |
| Screenshots | folder, file type, the editor, the preview card, which tools the capture menu has |
| System monitor | what clicking the bar's stats opens, warnings when video memory, memory or a temperature stays too high |
| Apps & startup | default apps, startup apps, AppImages, and another icon for any app (from a pack or a picture of yours) |
| Terminal | how see-through your terminal is, blur, background, font, size, cursor, scrollback and more, for kitty, foot, Ghostty and Alacritty; Fastfetchlings (the greeting: fastfetch presets with live previews) |
| Extras | Strata, Vessel and Chisel (the autoclicker), and fonts |

Every setting shows a dot when it's changed from the default, and ↺ puts it back.

### Wallpapers

Pictures and live wallpapers (videos and GIFs) from `~/Pictures/Wallpapers` (live ones in `Wallpapers/Live`). A live wallpaper plays a copy made at each screen's size and goes to sleep on the screen with a fullscreen app (or everywhere in game mode), so it costs about as much as a picture. Each screen can have its own. The **playlist** changes the wallpaper every few minutes (from pictures, live wallpapers or your favourites, shuffled or in order, one per screen if you like) or at times of day you set. `monolith wallpaper next` skips ahead.

### Capture

**The capture menu** (Print): the screens freeze and dim; drag an area (move it, resize it by the corners) or pick a whole screen (F), then:

| Key | |
|---|---|
| Enter | save (and copy) |
| Ctrl+C | copy |
| E | edit |
| P | pin it on screen |
| T | copy the text in the picture |
| L | translate it, drawn over the picture |
| Q | scan a QR code |
| Tab | switch to video and record the area |
| Esc | cancel |

**Text and Translate** read Latin letters, Chinese, Japanese, Korean, Cyrillic, Greek, Arabic, Hindi and Thai. The reader is downloaded the first time it's used (31 MB, and about 8 to 13 MB for each further script) and runs on your PC. Translate sends the text it read, never the picture, to Google's translator; with Ollama picked in Settings → Screenshots a model on your PC translates instead and nothing leaves it.

After a shot a **preview card** comes up in a corner (edit, copy, pin, open the folder, delete). **The editor** is Monolith's own (pen, highlighter, line, arrow, box, oval, text, numbered steps, pixelate, crop, undo and redo; saved at full size), or Satty / Swappy if you prefer. **Pinned shots** float over your windows: drag to move, scroll to make them see-through, double-click to let go. Which tools the menu shows, the file type (PNG, JPEG, WebP) and copying on save are in Settings → Screenshots.

### Lock screen

The compositor's own secure lock (nothing else can show or take input until it's unlocked): the wallpaper blurred, a small island with the date and weather, your widgets and the password box with your picture and the sleep / restart / power off buttons (restart and power off are held for a second). Arrange it in the widget editor's Lock screen tab: every widget can go there, and the widgets **and the password box** can be dragged anywhere. The Fingerprint widget unlocks with a finger (fprintd). With more than one screen, each screen can have its own lock screen (say the clock on one, the password and news on the other), and the password box can be on every screen or just one; you can type on any screen either way.

### Widgets

On the desktop and the lock screen: Clock, Date, Weather, Music (a card, a record, lyrics, controls), Visualiser, Calendar, System usage, CPU, Memory, Temperature, Disk, Battery, GitHub contributions, Notes, Text, Picture, You, Greeting, Notifications and Wellbeing, in several looks each. `monolith widgets` (or Settings → Desktop → Widgets) opens the editor: drag to move, an edge or corner to resize, the round handle to turn; the widgets keep running while you arrange them. Each has its own settings (opacity, background, rounding, colours, a shadow or glow in any colour).

### Notifications and sounds

Notifications pop up out of the bar or stack at a screen corner, can be swiped (or thrown) away, and stay in the list. While a fullscreen app (a game) covers the screen they'd appear on, they go to another screen, or wait and come back as one summary. **Interface sounds** (off by default) come in four packs (Soft, Glass, Pop, Wood) or your own folder, for clicks, switches, menus, typing, windows, volume steps, workspaces, screenshots, locking and wallpaper changes, each kind on or off.

### Also

The dock (pinned and open apps, right-click menu, a drag-and-drop editor), the volume and brightness pop-up, quick access on the screen edges (a calculator, a drawing pad, a converter, notes, a timer, usage), night light, idle lock and screens off, a polkit agent (the password box when an app needs admin rights), the system tray, Alt+Tab with window previews on Hyprland, sway and Umbriel, and the AppImages window (`Mod+I`: drop an AppImage on it and it becomes a normal app). The first start shows a short welcome tour (`monolith welcome` shows it again).

---

## niri config

Modular config in `~/.config/niri/` (source: `config/niri/`):

| File | Contents |
|---|---|
| `config.kdl` | includes the files below |
| `config/env.kdl` | `prefer-no-csd`, environment variables (qt6ct, Niri session vars) |
| `config/input.kdl` | keyboard (your layout, set by the installer; Alt+Shift switches between layouts), numlock, flat mouse accel, focus follows mouse, Breeze cursor |
| `config/output.kdl` | **generated**: each monitor's current mode, position, scale, rotation; disabled monitors set to `off` |
| `config/workspaces.kdl` | **generated**: workspaces 1 to 10 on the main monitor, `d2-1` to `d2-10` on a second one, each pinned to its monitor so they return there after it was off |
| `config/layout.kdl` | 10px gaps, column presets, 2px white/grey borders, no focus ring, no hot corners, snappy spring animations |
| `config/autostart.kdl` | only what Monolith needs: clipboard history + `monolith start --login` (the shell, and your startup apps from Settings → Software). Add your own apps here; when the installer replaces the niri config it keeps the startup apps you had |
| `config/keybinds.kdl` | the keybinds below |
| `config/rules.kdl` | rounded window corners, Steam toasts as notifications |

The installer reads displays from the running niri. If you install from a TTY, nothing is pinned and niri picks each monitor's preferred mode; run `monolith install` from inside niri later to pin the layout. Settings → Displays can also change resolution, refresh rate and scale, and saves them.

## Running on Hyprland

The shell also runs on [Hyprland](https://hyprland.org). It notices by itself (Hyprland sets `HYPRLAND_INSTANCE_SIGNATURE`) and reads workspaces, windows, the focused screen and the keyboard layout from Hyprland's sockets instead of niri. Window switching and closing, workspaces, layout switching, turning screens off when idle and logging out use Hyprland's dispatchers, and Alt+Tab is Monolith's own switcher.

The installer's first menu line, **Desktop**, picks niri or Hyprland (it starts on Hyprland when you run it from a Hyprland session). With Hyprland it doesn't install or set up niri; instead Monolith becomes Hyprland's shell. On niri you can still do that later with `monolith hyprland on`. Either way it:

- backs up `~/.config/hypr` to `~/.config/hypr.before-monolith`
- turns off (comments out, marked `monolith-off:`) only the lines that start another shell or call it
- keeps everything of its own in one folder, `~/.config/hypr/monolith/` (start, keybinds, workspaces, borders, cursor, and `my-keys`: yours, never changed), loaded with one line at the end of your main config (`hyprland.lua` when there is one, else `hyprland.conf`)

With Hyprland chosen, the menu's **Keybinds** line picks the keys: **keep mine** (see below) or **Monolith's**: the same key layout as Monolith's niri setup, made from its niri keymap (your other keys are turned off; mouse drags and gestures stay). The niri-style column keys only act in Hyprland's scrolling layout.

**Keeping your own config** (niri's "keep mine", or Hyprland keys "keep mine"), whatever shell it was made for (inir, Serpantinum, Noctalia, Caelestia, end-4, Waybar…): your keys for apps, windows (focus, move, maximise, fullscreen, close), workspaces and media stay as they are. Keys that ran another shell or its tools (its launcher, lock, screenshots, clipboard, wallpapers, panels, notifications, logout menu) do Monolith's version of the same thing on the same key; volume and brightness keys keep changing the volume and brightness. A shell's key with no Monolith counterpart is turned off, and that shell's start-up lines (its bar, notification and wallpaper daemons) too, so there aren't two of each. Monolith's own keys then go on the keys that are still free. A backup is kept, and a config that already runs Monolith is left exactly as it is.

Log in to Hyprland again and Monolith starts. `monolith hyprland off` puts the backed-up config back.

Settings works on Hyprland too: Displays, Keyboard & mouse, Windows (gaps, borders, corners), Animations and Keyboard shortcuts change Hyprland's config, and sliders change it live while you drag. Settings Hyprland has no equivalent for aren't shown. Zoom (`Mod+Ctrl+scroll`) uses Hyprland's own.

## Running on sway

The shell also runs on [sway](https://swaywm.org). It notices by itself (sway sets `SWAYSOCK`) and talks to sway's IPC socket: the bar shows sway's workspaces, and window lists, focusing and closing windows, Show desktop (an empty workspace of its own; pressed again, back), keyboard layouts, turning screens off when idle and the keyboard shortcuts list (from sway's config as it read it) all work.

Pick **sway** on the installer's desktop page, or run `monolith sway on` later. Your config stays yours:

- `~/.config/sway` is backed up to `~/.config/sway.before-monolith` (with no config of your own, sway's `/etc/sway/config` is the start)
- the bars and other shells it started (`bar { … }` blocks, `exec waybar` and the like) and sway's own wallpaper line are turned off: commented out, marked `# monolith-off:`
- one line at the end loads Monolith's folder, `~/.config/sway/monolith/` (start, keys, look, settings), and sway checks the result before it's kept
- with Monolith's keys, the lines of your config for keys Monolith binds too are turned off (marked `# monolith-key-off:`): sway shows every key bound twice on its red "errors in your config" bar
- windows get the look Monolith has on niri, as you set it there (gaps, the border on or off, its width and colours), with no title bars. Plain sway can't round window corners; [SwayFX](https://github.com/WillPower3309/swayfx), sway's fork that can, is noticed by itself and gets your corner radius too (Settings → Windows → Window corners shows there only)
- keys: **Monolith's** (the same layout as on niri; your other keys stay) or **keep mine** (Monolith adds its shell's keys where they're free, and your menu key opens its launcher): `monolith sway keys monolith|own`

Settings works on sway too: Displays, Keyboard & mouse, Windows (gaps, borders, border colours, corners on SwayFX) and the cursor change sway at once and are kept in `~/.config/sway/monolith/settings.conf`. **HDR** (sway 1.12 and later): Displays has its switch for a screen sway can show it on, which takes sway's Vulkan renderer (start sway with `WLR_RENDERER=vulkan`, in its login entry); a screen that has HDR while sway runs on OpenGL says so. Settings sway has no equivalent for (animations) aren't shown. Keyboard shortcuts are changed in sway's config: Settings → Keyboard shortcuts lists the ones sway has, opens the file, and reloads sway. `monolith sway off` takes Monolith's part out again; `monolith session sway` starts sway from a text console. Without systemd (Gentoo with OpenRC, Void, Alpine), the login screen starts sway with no D-Bus session, so screen sharing can't work: the installer says so and gives the one line that fixes it (`Exec=dbus-run-session -- sway` in sway's `.desktop` file).

## Running on DriftWM

The shell also runs on [DriftWM](https://github.com/malbiruk/driftwm), an endless canvas you pan and zoom around. It notices by itself (DriftWM sets `XDG_CURRENT_DESKTOP=driftwm`) and talks to DriftWM's socket. DriftWM has no workspaces, so the bar's workspaces are its **bookmarks** (four places on the canvas, `Mod+1`…`4`): the one you're at is lit, and a window counts as on the bookmark it's nearest. Window lists, focusing and closing windows, Show desktop (the view goes far off and comes back), switching keyboard layout, turning screens off when idle and the keyboard shortcuts list (DriftWM's own keys, as it has them) all work.

Pick **DriftWM** on the installer's desktop page (on Arch it's installed from the AUR; elsewhere install it first, then run the installer), or run `monolith driftwm on` later. It:

- backs up `~/.config/driftwm` to `~/.config/driftwm.before-monolith`
- moves your `config.toml` to `~/.config/driftwm/monolith/my-config.toml`: that's the one you edit from now on. DriftWM reads one file only, so `config.toml` is made from yours plus Monolith's start line and keys, and checked with `driftwm --check-config` before it's written
- keys: **Monolith's** (the same layout as on niri; DriftWM's own stay where Monolith has none) or **DriftWM's** (Monolith adds its shell's keys where they're free): `monolith driftwm keys monolith|own`. Keys in your config always win

Settings works on DriftWM too: Displays (kept in its `[[outputs]]`), Keyboard & mouse, Windows (gaps, borders) and the cursor change DriftWM's config, which it reads again by itself; sliders write when you let go. Settings DriftWM has no equivalent for aren't shown. Keyboard shortcuts are changed in `my-config.toml` (`[keybindings]`): Settings → Keyboard shortcuts lists the ones DriftWM has, opens the file, and Apply makes DriftWM's config again from it. `monolith driftwm off` puts your own config back as `config.toml`.

## Running on Umbriel

The shell also runs on [Umbriel](https://github.com/noctalia-dev/umbriel), a compositor with scrolling, tiling and floating layouts in one. It notices by itself (Umbriel sets `UMBRIEL_SOCKET` and `XDG_CURRENT_DESKTOP=Umbriel`) and talks to Umbriel's socket. The bar shows Umbriel's own workspaces, each screen's; window lists, focusing and closing windows, Show desktop, switching keyboard layout, turning screens off when idle, window opacity and the keyboard shortcuts list all work. Umbriel's own key cheatsheet no longer opens at every start (Monolith's is `Mod+Shift+/`); `show_cheatsheet = true` in your config brings it back.

Pick **Umbriel** on the installer's desktop page (on Arch it's installed from the official repositories, with its own screen-sharing portal; elsewhere install it first, then run the installer), or run `monolith umbriel on` later. It:

- backs up `~/.config/umbriel` to `~/.config/umbriel.before-monolith`
- moves your `config.toml` to `~/.config/umbriel/monolith/my-config.toml`: that's the one you edit from now on. A config of yours replaces the one Umbriel comes with as a whole, so `config.toml` is made from yours (or Umbriel's own, while you have none) plus Monolith's start line and keys, and checked with `umbriel config validate` before it's written. Noctalia's start line and its keys are left out
- keys: **Monolith's** (the same layout as on niri; Umbriel's own stay where Monolith has none) or **Umbriel's** (Monolith adds its shell's keys where they're free, and takes over the ones that started Noctalia): `monolith umbriel keys monolith|own`. Keys in your config always win

Settings works on Umbriel too: Displays (kept as `[output.NAME]` tables), Keyboard & mouse, Windows (gaps, borders, border colours, corners, opacity), animations on or off and the cursor change Umbriel's config, which it reads again by itself. Settings Umbriel has no equivalent for aren't shown. Settings → Keyboard shortcuts changes Monolith's keys there as on niri, and lists your own and Umbriel's. `monolith umbriel off` puts your own config back as `config.toml`; `monolith session umbriel` starts it from a text console.

## Keybinds

`Mod` is the Super/Windows key. These are Monolith's niri keys (and Hyprland's, with "Monolith's" keys picked). `Mod+P` lists them all, Settings → Keyboard shortcuts changes them, and `Mod+Shift+/` shows niri's own list.

**Apps**

| Key | Action |
|---|---|
| `Mod+C` | terminal (the one picked, or Settings → Search → Terminal app) |
| `Mod+B` | web browser (the one links open in: Settings → Default apps) |
| `Mod+E` | files (Strata, or the file manager folders open in) |
| `Mod+Escape` | task manager (the one picked; Mission Center by default) |
| `Mod+Z` / `Mod+Space` | the launcher: search apps, files (`/`, `~`), emojis (`:`), commands (`>`) |
| `Mod+.` | emojis |
| `Mod+Tab` | windows (the switcher) |
| `Mod+Alt+V` / `Mod+Alt+C` | clipboard history |
| `Mod+Ctrl+scroll` | zoom around the mouse (wooz): up zooms in a step, down zooms out, the last step out closes it (`Mod+Ctrl+Z` turns it on or off; Esc closes it) |
| `Mod+I` | the AppImages window |

**Monolith**

| Key | Action |
|---|---|
| `Mod+D` | the control center (volume, toggles, power) |
| `Mod+S` / `Mod+Alt+H` | Settings |
| `Mod+N` | Network |
| `Mod+V` | Media, on its Audio tab (the output, the volume, the balance) |
| `Mod+A` | bar auto-hide |
| `Mod+X` / `Mod+Alt+M` | Media |
| `Mod+P` | Keys (every keybind) |
| `Mod+W` / `Mod+Alt+W` | Wallpaper |
| `Mod+L` | lock |
| `Mod+H` | restart the shell |
| `Mod+G` | Wellbeing (screen time) |

**Windows**

| Key | Action |
|---|---|
| `Mod+Q` | close |
| `Mod+Arrows` | focus column left/right, window up/down |
| `Mod+J` / `K` | focus window down / up (`Mod+Left` focuses the column to the left) |
| `Mod+Shift+Arrows` | focus monitor |
| `Mod+Ctrl+Arrows` | move column left/right, window up/down |
| `Mod+Ctrl+H/J/K/L` | move column / window |
| `Mod+R` | float / tile the focused window |
| `Mod+T` | maximize (fills the screen, keeps border and gaps; press again to restore; in Desktop mode a floating window floats again after) |
| `Mod+F` / `Mod+Shift+F` | fullscreen / maximize column |
| `Mod+Ctrl+F` | expand column to available width |
| `Mod+Ctrl+C` | center visible columns |
| `Mod+-` / `Mod+=` | column width -/+ 10% |
| `Mod+Shift+-` / `Mod+Shift+=` | window height -/+ 10% |
| `Mod+Shift+R` / `Mod+Ctrl+Shift+R` / `Mod+Ctrl+R` | preset widths back / preset heights / reset height |
| `Mod+[` / `Mod+]` | consume or expel window left / right |
| `Mod+,` | consume the window into the column |
| `Mod+Shift+W` | tabbed column |
| `Mod+Shift+V` | switch focus floating ↔ tiling |
| `Mod+Home` / `Mod+End` | first / last column (`+Ctrl` moves it) |

**Workspaces and monitors**

| Key | Action |
|---|---|
| `Mod+1` to `Mod+0` | workspace 1 to 10 |
| `Mod+Ctrl+1-0` / `Mod+Shift+1-0` | move column to workspace |
| `Mod+Page Up/Down`, `Mod+U` | workspace up / down (`+Ctrl` moves the column, `Mod+Ctrl+I` up) |
| `Mod+Scroll` | workspace up / down; sideways scroll = columns (`+Ctrl` moves the column) |
| `Mod+O` | overview |
| `Mod+Alt+Arrows`, `Mod+Shift+H/J/K/L` | focus monitor |
| `Mod+Shift+Ctrl+Arrows` / `H/J/K/L` | move column to monitor |
| `Mod+Shift+P` | turn monitors off |

**System**

| Key | Action |
|---|---|
| `Print` / `Mod+Shift+S` | screenshot: pick a region (or window) |
| `Shift+Print` | screenshot a region and open it in the editor |
| `Ctrl+Print` / `Mod+Print` | screenshot the whole screen |
| `Alt+Print` | whole screen, then the editor |
| media / volume / mic / brightness keys | work as labelled (media, volume and mic also on the lock screen) |
| `Mod+M`, `Mod+Shift+E`, `Ctrl+Alt+Delete` | quit niri |

## Commands

| Command | What it does |
|---|---|
| `monolith install` | open the installer (update, reinstall, change options) |
| `monolith install --update` | update without the menu (what Settings → About → Update runs) |
| `monolith remove` | take Monolith off this computer (asks first; see [Uninstall](#uninstall)) |
| `monolith installer`, `monolith uninstall` | the two above under their older names, which still work |
| `monolith start` / `stop` / `restart` | run / stop / restart the shell |
| `monolith msg toggle <menu>` | open/close a menu (what the keybinds call): `launcher`, `system` (control center), `settings`, `network`, `volume`, `music`, `clipboard`, `wallpaper`, `calendar`, `switcher`, `cheatsheet`, `tools`, `wellbeing`, `emoji`, `power`, `autohide` |
| `monolith settings [section]` | open Settings (e.g. `monolith settings display`) |
| `monolith search` | open the launcher |
| `monolith lock` | lock the screen |
| `monolith screenshot [--full] [--edit]` | the capture menu (`--full` alone: the whole screen at once; `--edit`: Enter opens the editor) |
| `monolith capture-in <seconds> [screen]` | the capture menu after a countdown |
| `monolith edit-image <file>` / `pin-image <file>` | a picture in the screenshot editor / pinned over the windows |
| `monolith record-menu` | the capture menu, set to video |
| `monolith point` | a label on everything on your desktop: press one, or type, and Settings opens there |
| `monolith clip [SECONDS\|mark\|record]`, `monolith clips` | save what just happened, mark this moment, record until it's run again; the window with your clips |
| `monolith overlay [show\|hide\|move]` | the performance overlay over any game; move: drag it where you want it |
| `monolith overlay keys [show\|hide\|reset]` | your keys on screen, with keys a second; reset: count from zero |
| `monolith keyboard [show\|hide]` | the virtual keyboard, for a mouse or a finger |
| `monolith wallpaper [next]` | the next wallpaper (the playlist's, else a random picture) |
| `monolith wallpaper set <file>` | that picture or video as the wallpaper (Strata's *Use as wallpaper* does the same) |
| `monolith profile [name]` | switch to a saved profile (no name: list them) |
| `monolith widgets [lock]` / `dock` | arrange the desktop's (or lock screen's) widgets / edit the dock |
| `monolith appimages` / `welcome` | the AppImages window / the welcome tour |
| `monolith zoom in\|out\|toggle\|off` | zoom in steps around the mouse |
| `monolith brightness up\|down\|<0-100>` | screen brightness (a laptop's backlight, or monitors over DDC/CI) |
| `monolith timer <minutes>` / `record [region]` | start a timer / start or stop recording |
| `monolith set <setting> <json>` / `get <setting>` | change or read a setting, e.g. `monolith set bar.position '"bottom"'` |
| `monolith hyprland on\|off` | use Monolith as Hyprland's shell (backs up `~/.config/hypr`) / put Hyprland's config back |
| `monolith fastfetch` | fastfetch in Monolith's look, sized to the terminal |
| `monolith sound-check` | on a system without systemd: check PipeWire as at login, and fix it if it's broken |
| `monolith migrate` | move an older niri config (the classic shell's `monolithd`) over to this shell |

Helper scripts in `bin/` (installed to `~/.local/bin`):

- `focuswin`, `swapwin`, `snap`, `tilehalf`, `maxtoggle`: desktop-style window focus, swapping, half-screen snapping and maximizing for floating windows (not bound by default since Monolith uses normal niri tiling; bind them in `keybinds.kdl` if you want them)

## Repo layout

| Path | Contents |
|---|---|
| `install/` | the installer: `get.sh` (one-command), `install.sh`, `uninstall.sh`, `modules/`, `strings.json` |
| `install.sh` | runs `install/install.sh` from a clone |
| `monolith/native/bar/` | **the shell**: the Rust program `monolith-bar` (`src/`, its `CHANGELOG.md`, the Wayland protocol files, its fonts). `cargo build --release` builds it |
| `monolith/bin/monolith` | the command |
| `monolith/shell/` | what the shell uses at run time: `scripts/` (helpers it runs), `themes/` (the colour themes), `core/styles.js` (the styles) and `core/emoji.js`, `sounds/`, `fonts/`, `assets/` |
| `monolith/patches/` | the niri, xwayland-satellite and aquamarine patches for HDMI scaling and the niri extras (see its README) |
| `monolith/dev/nested.sh` | runs the shell in a nested niri window, for trying changes |
| `monolith/SPEC.md` | the original design notes (from before the Rust rewrite) |
| `config/niri/` | the niri config |
| `sddm/` | the SDDM login theme |
| `config/monolith/settings.json` | default settings |
| `config/icons/` | the bundled icon pack |
| `config/cursors/` | the bundled cursor packs, in one archive |
| `bin/` | helper scripts |
| `monolith/tools/` | generators: the interface sounds (`make_sounds.py`), the emoji list (`make_emoji.py`) |
| `.github/workflows/native.yml` | builds `monolith-bar` for each release and attaches it |

Installed files: the program in `~/.local/bin/monolith-bar`; its scripts and data in `~/.local/share/monolith`; settings in `~/.config/monolith` (`next.json`); state and the log (`shell.log`) in `~/.local/state/monolith`.

## Updating the repo

**Publishing a Monolith update** (shell or installer changes):

1. edit the files under `monolith/` or `install/`
2. bump the version in `monolith/version.txt` and add its section to `monolith/native/bar/CHANGELOG.md`
3. commit and push to `main` (each machine's repo and branch are in `~/.local/share/monolith/install/source.env`)
4. publish a GitHub release tagged `v<version>`: the workflow builds `monolith-bar` and attaches it (with its checksum) a few minutes later. Without a release build for the version, every machine builds the shell from source when it updates

Every machine checks for updates (every hour by default). When GitHub has a newer commit, the bar says so and Settings → General → Updates & about shows what the update brings; **Update** runs `monolith install --update`, which installs the new shell, any new dependencies, keeps your settings, niri config, login screen and wallpapers, and restarts the shell.

If you install from a private fork, the update check goes through the GitHub CLI (`gh auth login` once per machine).

**Your own config changes**: niri files live in `config/niri/config/` (don't commit `output.kdl` / `workspaces.kdl`, they're generated per machine); helper scripts in `bin/`.

## Troubleshooting

- **Nothing on screen:** look at the end of `~/.local/state/monolith/shell.log`, or run `monolith-bar` in a terminal to see what it says (`monolith stop` first if it's half running). Not installed: `monolith install --update`.
- **Found a bug:** report it at [github.com/apolloKapa/monolith/issues](https://github.com/apolloKapa/monolith/issues) with what you did and, if you can, that log.
- **No weather:** set your city in Settings → General → You & weather (or use your connection's location there).
- **A setting you can't find:** the search box at the top of Settings.
- **Wrong monitor layout:** Settings → Displays, or run `monolith install` from inside niri, or edit `~/.config/niri/config/output.kdl`, then `niri validate`.
- **Lock screen won't accept your password:** check `/etc/pam.d/monolith` exists (the installer adds it). If you're ever stuck, switch to a TTY (Ctrl+Alt+F3), log in, and run `monolith stop`.
- **Stuck in game mode's power profile after a crash:** turn game mode on and off again (it remembers what to put back), or `powerprofilesctl set balanced`.

## Support

Monolith is free and stays free. If you like it, you can [leave a tip on Ko-fi](https://ko-fi.com/apollokappa). Thank you!

## License

Copyright (C) 2026 apolloKapa

**The shell** (`monolith/`, the Rust program and what it uses) is written from scratch and licensed under the [GNU GPL-3.0](monolith/LICENSE).

Monolith's earlier versions were a fork of [Serpantinum](https://github.com/ilyamiro/serpantinum) by [@ilyamiro](https://github.com/ilyamiro) (GNU AGPL-3.0). That shell is gone; the installer and the rest of this repo grew out of that version and stay under the [GNU AGPL-3.0](LICENSE).

The YAMIS icon pack (`config/icons/YAMIS`, "yet another monochrome icon set") is by [Dirn](https://bitbucket.org/dirn-typo/yet-another-monochrome-icon-set), licensed under the GNU GPL-3.0, and ships unchanged.

The cursor packs (`config/cursors/cursors.tar.xz`) ship unchanged, each with its license and where it's from: [Bibata Modern Ice](https://github.com/ful1e5/Bibata_Cursor) by ful1e5, [Layan](https://github.com/vinceliuice/Layan-cursors) (three kinds) and [WhiteSur](https://github.com/vinceliuice/WhiteSur-cursors) by vinceliuice, and [Future](https://github.com/yeyushengfan258/Future-cursors) by yeyushengfan258, all licensed under the GNU GPL-3.0.

The emoji search's short names and tags (`:sob:`, `:thumbsup:`) come from GitHub's [gemoji](https://github.com/github/gemoji) (MIT license); the emoji list itself is generated from Unicode's `emoji-test.txt` (`tools/make_emoji.py`).

The capture menu's text reader uses the [PP-OCR](https://github.com/PaddlePaddle/PaddleOCR) models by the PaddlePaddle authors (Apache License 2.0), downloaded from their Hugging Face pages at first use; their letter lists are in `monolith/native/bar/src/ocr`.

Bongo Cat was drawn by StrayRogue and became a meme through DitzyFlama; it isn't Monolith's, and neither of them endorses it. Its pictures (`monolith/shell/assets/bongocat`) are from [bongocat-osu](https://github.com/kuroni/bongocat-osu) by kuroni and [Bongo-Cat-Mver](https://github.com/MMmmmoko/Bongo-Cat-Mver) by MMmmmoko (MIT), and [BongoCat](https://github.com/ayangweb/BongoCat) by ayangweb (Apache License 2.0), each with its license beside them.

The login screen theme is based on [Qylock](https://github.com/Darkkal44/qylock) by Darkkal44, licensed under the GNU GPL-3.0.
