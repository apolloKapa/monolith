# Vessel

A launcher for the games and apps you have outside Steam, for Linux.

*Vessel 3.0 is written in Rust (it was Python and PyQt6 until 2.0.0): one small binary that needs nothing but glibc. It reads the same `library.json` and `settings.json`, so updating keeps everything.*

*Vessel was called **Hangar** until 2.0.0. The first start moves `~/.config/hangar` and `~/.local/share/hangar` to the new folders (leaving links behind) and rewrites its menu and desktop shortcuts; the old Hangar's "Check for updates" finds Vessel too.*

- **Anything runs:** Windows `.exe`/`.msi`/`.bat` files through **Proton** (the newest GE-Proton by default) or **Wine**, and native programs, AppImages, scripts or plain commands (`flatpak run …`) as they are.
- **Pick the version per game:** every Proton on the PC is found (Steam's own, GE-Proton in `compatibilitytools.d`, Heroic's, Vessel's), and every Wine (system, Lutris, Heroic, Bottles runners). Settings has buttons that download the newest GE-Proton or DWProton (An Anime Team's Proton-CachyOS fork with fixes for anime games), checksum-checked. New GE-Proton releases install by themselves (a little after Vessel starts and every 6 hours while it runs, the tray included; up to 5 at a time, once you have a GE-Proton), and the default Proton "Newest GE-Proton" moves to each one (Settings names the one the next start uses and the one before it; a version you pick yourself stays); turn it off in Settings → "Get new GE-Proton releases by themselves". DWProton can do the same: turn on "Get new DWProton releases by themselves" (off at first; only the newest is downloaded, about 340 MB), and pick "Newest DWProton" as the default or as one game's version.
- **Games and Apps tabs,** each with **Library, Favourites, NSFW and Hidden** lists. NSFW entries only show in their own tab (unless you turn that off), and their covers are blurred everywhere until you point at one. The NSFW tab never shows how many entries it has, can ask for a **password** (Settings → Content; stored only as a salted scrypt hash), locks again when you leave it or hide Vessel, and can be **hidden** entirely, shown only with a key combination (Ctrl+Shift+N, changeable). While it's locked or hidden, NSFW entries are left out of every other list and count. Hidden entries only show under Hidden.
- **Grid of covers or a list.** Covers come from the Steam store or SteamGridDB (free API key, for games that aren't on Steam), or any image: pick one or drop it on the tile. Windows programs get their `.exe` icon automatically.
- **Wears Monolith's look.** Under [Monolith](https://github.com/apolloKapa/monolith) Vessel takes the shell's colours (the wallpaper's or a colour theme's, dark or light), its style (Material, Terminal, Concrete, Cyberpunk, Frutiger Aero and the rest: corners, frame lines, hard shadows, the painted background), its Roundness and its font, and changes with them the moment you change them, the way Strata, Monolith's file manager, does. Settings → Appearance has "Follow Monolith / Vessel's own" for the look and for the corners. Without Monolith nothing changes.
- **Themes:** Midnight, Gold, Tokyo Night, Catppuccin, Dracula, Rosé Pine, Nord, Gruvbox, Emerald, Crimson, OLED and Light, with any accent colour, and a Roundness slider (square to fully round). Three grid sizes.
- **Launch options like Steam's:** `-windowed`, or `VAR=1 gamescope -f -- %command% -novid` (variables before `%command%` go into the environment, other words run in front of the game, words after it are arguments).
- **VR games:** tick "VR game" (ticked automatically when a game ships OpenVR/OpenXR libraries). Vessel points it at WiVRn's OpenXR runtime and xrizer/OpenComposite for OpenVR games when WiVRn hasn't set them yet, adds what Steam's container needs (`PRESSURE_VESSEL_IMPORT_OPENXR_1_RUNTIMES=1`, WiVRn's socket), starts the WiVRn server if it isn't running, and adds the VR launch options from Settings. VR games have their own tab.
- **Wayland windows:** Settings → Proton games as Wayland windows: Automatic (the default) uses GE-Proton's Wayland mode on niri, where X11 windows can get lost on a monitor above or left of the main one, and X11 elsewhere, where the compositor can resize any window (a Wayland window only resizes if the program allows it). Always and Never are there too; VR games stay on X11 (Proton's VR bridge needs it), and one game can choose with `PROTON_ENABLE_WAYLAND=0` or `1` in its Environment.
- **Starting:** Run and Play show a loading ring until the program's window appears (on Hyprland and niri, which can say when it does); a program that closes right away says so, with its log. Anything still running in a game's prefix (it's open already, or its last run crashed or hung) would keep it from starting, since Proton waits for it: Vessel asks to stop that first.
- **Anti-cheat:** per-game EasyAntiCheat and BattlEye toggles load Steam's free Proton EasyAntiCheat / BattlEye Runtime (from any Steam library, or Heroic's), for games whose anti-cheat allows Linux. Vessel ticks them when the game's folder ships EAC or BattlEye.
- **The window** opens through XWayland on Wayland desktops, because its toolkit (egui/winit) only takes dropped files from X11. `VESSEL_WAYLAND=1` makes it a native Wayland window, without drag and drop.
- **Stays in the tray:** closing the window hides Vessel to the system tray (click the icon to bring it back, right-click → Quit Vessel); Settings → Appearance turns it off. Starting Vessel again shows the running one instead of opening a second.
- **Per game:** its own prefix, start folder, environment variables, a command prefix (`gamescope -f --`), MangoHud and GameMode. Prefix tools: winecfg, regedit, winetricks (downloadable from Settings), running another `.exe` in the prefix, stopping it.
- **Drop to add:** drop a `.zip`/`.rar`/`.7z`/`.tar` archive and it's unpacked into your games folder (`~/Games/<Name>`, changeable) and the Add dialog opens with the main program already picked. Drop a folder to copy or move it there (or use it in place). A move to another drive only deletes what is still as it was copied: a file that changes meanwhile, such as a save, stays where it was, and Vessel names it. Drop an installer (`setup.exe`) to run it in a new prefix; when it finishes, Vessel finds what it installed. Drop files on a game to put them in its folder (mods, patches), unpacking archives into it if you like; a single image sets the cover. RAR, 7z and the rest unpack with the bundled bsdtar, or the system's unrar/7z when it has them.
- **Open an `.exe` with Vessel,** like PortProton: double-click a Windows program in your file manager (turn on "Open .exe files with Vessel" in Settings) or run `vessel game.exe`, and a small window shows its icon and name, lets you pick Proton/Wine (or native), MangoHud and GameMode, and runs it, adding it to the library if you tick that. A program that's already in the library runs with its own settings. `vessel --run game.exe` runs it straight away with no window.
- Playtime and last played, sorting, search, the last launch log, app-menu and desktop shortcuts (⋯ menu, or Make shortcut in the edit window), and drag and drop of program files to add them.

## Get it

With Monolith: Settings → Extras → Vessel, or `monolith vessel install` (and `monolith vessel remove`; your library, settings and prefixes stay). Monolith's installer offers it too. This is where Vessel's source lives now: `monolith/native/vessel`.

On its own:

Download `Vessel-x86_64.AppImage` from the latest release, `chmod +x` it and run it. Without the AppImage: `cargo build --release` and run `target/release/vessel`. To update later, click the ⟳ button at the top (it turns into "Update to X" when a new version is out) or **Check for updates** at the bottom of Settings: it downloads the newest release over the AppImage and restarts Vessel.

`vessel --check` prints the Proton/Wine versions and tools Vessel finds. `vessel --launch ID` runs one entry without the window (menu and desktop shortcuts use it). `vessel FILE.exe` opens the run window for a program; `vessel --run FILE` runs it without one.

## How Proton runs

With [umu-launcher](https://github.com/Open-Wine-Components/umu-launcher) installed (and the setting on), Proton runs through `umu-run` inside Steam's runtime. Otherwise Vessel runs Proton's own script directly (`proton waitforexitandrun`) with the `STEAM_COMPAT_*` variables set, which works for most games and needs nothing extra. Games that ship Steam's `steam_api.dll` always run this way even with umu on: umu doesn't give Proton the Steam folder, so such games can't reach the running Steam client and many close right after starting. A game's prefix is a folder with Proton's layout (`<prefix>/pfx` is the Wine prefix), so switching a game between Proton and Wine keeps its saves.

## Files

- `~/.config/vessel/library.json` and `settings.json`
- `~/.local/share/vessel/`: covers, icons, launch logs (only you can read them; ones older than 30 days are deleted when Vessel starts), downloaded tools
- `~/Games/Vessel/prefixes/` (changeable): prefixes of new Windows entries
- GE-Proton and DWProton downloads go into Steam's `compatibilitytools.d`, so Steam can use them too

## Building

`./build_appimage.sh` (needs Rust's `cargo`, `bsdtar` and `appimagetool`; `--appdir` stops before appimagetool). `cargo test` runs the tests. GitHub Actions builds the AppImage on every `v*` tag and attaches it to the release.

MIT licensed.
