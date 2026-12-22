# Changelog

What changed in the newest versions of Monolith, newest first: the latest and the 4 before it
(older ones aren't kept). The shell shows this in Settings → Updates & about.

## 8.1.0 (22 December 2026)
### Looks and themes
- Themes from the gallery now bring the whole look: widgets, wallpaper, borders and gaps, transparency, fonts, bar, dock and lock screen. Widgets land in the right place on a screen of another size or shape.
- Before you switch, Monolith says what your PC doesn't have; one click brings your old look back.
- The theme website has clearer publishing, pictures that load, and better phone pages.
- Settings → Profiles & backup shows each profile's own home and lock screen; click one to see it large. Publish works for a profile you're not on, without switching to it.
- Dark and light can switch by themselves: Settings → Appearance → Dark mode, font & icons → Switch by itself. At sunrise and sunset where you are, or at hours of yours. From an idea by tqe0 (#74).
- New: No animations (Settings → Animations). Menus, windows, workspaces, the lock screen, Strata and Vessel go straight to where they end. Colours, blur, glass and shadows stay, and your own animation choices are kept for when you turn it off.
- With animations off, the auto-hiding bar in the Frame style could leave the frame's line across it, and Liquid Glass could show the wallpaper shifted in a menu. Both are fixed.
### Wallpapers
- The wallpaper picker is new: Gallery, Classic and Grid views, with cards you can drag and throw (#76).
- Find wallpapers by colour, name, favourites or the ones you had on before. A details panel shows size, palette and which screen it goes on.
- Optional: try wallpapers on the desktop while you browse.
- Making previews of videos no longer slows the PC down, and the picker says when ffmpeg is missing (#77).
- Downloaded wallpapers never replace a picture or video of yours with the same name, and go to the folder set in Monolith. The ones that failed are fetched by the next update.
- If your wallpaper's file is gone, switching between dark and light still changes the colours.
### Shell
- Calendar: an Orbit look, events from .ics files, and moving between months with the wheel, the keys or Today (#78).
- The 12-hour clock is used everywhere (#72).
- Lyrics: a Mask look, a list that glides, an optional translation under each line, and Hebrew and Arabic in the right order (#79).
- An app pinned to the dock shows its windows on its own icon (#65).
- Stay awake can be on from login (#71), and one switch turns off every lookup on the internet (#70).
- Your Android phone's screen can be shown on the desktop, with scrcpy (#69).
- On the first start the volume card no longer lies over the welcome tour's buttons.
- A settings file that's a link into a dotfiles folder stays a link when Settings saves.
### Bedrock and Umbriel
- Bedrock can share one window instead of the whole screen, and apps can ask for global shortcuts, which you approve and can change first (#66).
- Bedrock has HDMI scaling, without patching anything: Settings → Displays, on an HDMI screen (AMD, and nouveau).
- Bedrock builds on Arch again: a library it no longer needs had changed there (libdisplay-info 0.4).
- Umbriel: Settings shows the layout and title bars, and Floating turns title bars on (#64).
### Strata
- Strata is in Spanish, and its main menus and settings are in every other language (#63).
- A Lines style for the side bar's icons (#73), a close button you can turn off (#75), and the window can be dragged by its top bar (#64).
### New distros
- Monolith installs on Debian 13, testing and unstable, with Bedrock, niri, sway or DriftWM; testing and unstable also have Hyprland, mango and Umbriel. Ubuntu 26.04 works too, with Bedrock, sway or Hyprland.
- On Debian and Ubuntu nothing is installed that would remove another package, no repositories are added, and settings files you changed stay yours. If you had GDM or LightDM on Debian, `monolith remove` brings it back.
- Monolith installs on openSUSE Tumbleweed and Slowroll (#68).
- Settings → Updates & about can clean up after apt and zypper.
### Installing and updating
- Hyprland installed from Monolith's Settings came up with its own stock config and no Monolith. It's now set up before your first login there.
- Each desktop's config is copied and checked before Monolith changes it. If a step fails, or the desktop refuses the result, yours goes back as it was, and the last page says which desktop couldn't be set up, why, and how to try again.
- A full disk, a failed download or a failed build during an update could leave you without a working Monolith, or say the update worked. The new files are now copied and checked first, and the Monolith you have stays if anything fails.
- An update could empty your settings when jq was missing or broken, and a settings file that couldn't be read was replaced by an almost empty one. Both are left alone now. Reinstall keeps a dated copy of your settings and says where it is.
- An update without internet installed an old copy and said "up to date". It now stops or asks; `monolith install --offline` installs the copy from last time.
- Things that went wrong without stopping the install (a service that didn't start, a package left out, a font) are listed on the last page, with what to do about them.
- HDMI scaling and niri's extras (minimising, dragging windows across screens) stopped working on Arch and CachyOS after an update: Arch changed how its niri package is made on 20 December, and patching it again failed. It works again, and the last page says so if it ever fails.
- Turning off HDMI scaling or niri's extras lasts past the next update.
### Login screen
- Your old login manager is switched off only once SDDM is installed, set up and switched on; it stays if anything goes wrong, its package is never removed, and saying No to replacing it is respected everywhere.
- On X11 the login screen no longer goes dark when a monitor can't be switched on.
- Bedrock's entry on the login screen works for every account on the PC, not just the last one to install it. If Bedrock couldn't be installed, the installer says so and tries again next time.
### Other shells and other desktops
- Replacing another shell only touches what really belongs to it, never a service or startup entry that only mentions it. It stops when the backup can't be made, and your old shell goes only once Monolith is in its place. The backups are in ~/.local/share/monolith-replaced and survive updates.
- `monolith new wm` asks about each shell once, keeps it unless you say otherwise, says which other desktops would lose it, and says what couldn't be installed.
- Update in the installer keeps your niri config and your other shells.
### Removing
- Removing Monolith deletes only what it made itself and you haven't changed. It could take files of yours before (foot, fish, the session's PATH, other apps' default settings, the backups of replaced shells).
- Removing it from niri gives back your old bar and the keys it had taken over; your own changes on Hyprland, mango, DriftWM and Umbriel are kept in a folder beside the config.
- Removing Strata or Vessel leaves your other default apps alone and brings your earlier folder app back. A Vessel you installed yourself is no longer deleted.
### Distros
- Arch: when the system upgrade fails, no new packages are put on top of a half-updated system, and you're told what went wrong.
- sway is only replaced once SwayFX can be had, and comes back if SwayFX fails or you stop the installer.
- The installer uses your distro's own package manager even with another one installed, and says so when a distro isn't supported. Apps from Flathub are installed for you only.
- Gentoo: ImageMagick and pavucontrol install on a plain profile too; Hyprland's overlay is added when you pick Hyprland, a package missing a USE flag is named with the fix, and a patch of your own is put back when a build fails.
- Void: NetworkManager is no longer started next to dhcpcd, which could cut your connection.
- FreeBSD: with NVIDIA next to Intel or AMD graphics, the Intel or AMD driver is set up. FreeBSD and Void: packages your system doesn't have are listed once, not as failures on every update.
- NixOS: your own niri config stays at the first login. `monolith niri-config` changes to Monolith's and `monolith niri-config restore` brings yours back. The shell starts even when the session folder is full.

## 8.0.13 (21 December 2026)
### Widgets and wallpapers
- Each profile now remembers where you put your desktop and lock screen widgets, including their sizes and which monitor they’re on. Close the widget editor to save your layout. You no longer need to press Update for these changes.
- Community themes remember widgets you add or remove, even if the author shared no layout. Installing the same theme again through Direct or importing the same file again brings back your local arrangement.
- Applying a widget preset now replaces the widgets visible on the selected screen, including ones moved there from a disconnected monitor.
- If a community theme comes without a wallpaper, Monolith keeps your current background. Pick an image in Wallpapers to save it for that theme. Monolith restores it the next time you switch back, including any separate choices for each monitor.

## 8.0.12 (20 December 2026)
- Community themes are in Settings → General → Community. Browse the gallery or save a local preview with your desktop, lock screen and optional wallpaper. Review the images before publishing.
- Choose Direct in the gallery and confirm Switch theme, or import a downloaded .monolith.json through Profiles & backup. Monolith saves your previous look before switching.
- Shared widget layouts carry positions, sizes, supported fonts and colours. Moving a widget in an imported layout saves its position locally. Themes with missing or empty layouts keep your existing widgets.
- On Hyprland, the touchpad tap-to-click setting now uses tap_to_click in Lua and keeps its original spelling in hyprland.conf.

## 8.0.11 (19 December 2026)
- Bedrock: changing a shortcut in Settings to keys Bedrock already had a shortcut on didn't work: Bedrock ran that shortcut instead. It now lets Monolith's menus hold the keys while Settings records them.
- Bedrock: minimising a window animates: it shrinks and fades into the bar (towards its spot on the taskbar), and brought back (taskbar, Alt+Tab, Show Desktop) it grows out of the same spot to its place. Fullscreen and maximised windows too; follows Settings → Animations (closing's time and curve to put away, opening's to bring back; animations off: at once as before).
- Notifications: one that went by itself (or was closed) just as the others' surface was changing size vanished at once, the cards under it jumping up, instead of sliding off.

## 8.0.10 (19 December 2026)
- Settings → Keyboard shortcuts: "Use my old shortcuts" puts back your keys from before Monolith (the niri config the installer kept in ~/.config/niri_backup or ~/.config/niri.before-monolith-keys). Where Monolith uses the same keys, your old shortcut gets them (Monolith's keeps its place with no keys), except the launcher, Settings and lock keys; Undo puts the keymap back as it was. Not on Hyprland.
- Settings → Keyboard shortcuts → Add: "Or a window action" lists the desktop's own actions (close the window, fullscreen, maximise, float or tile, overview, focus and move left/right/up/down, workspaces, screens, log out…); picking one records its keys at once. On Hyprland only close, fullscreen, maximise and float.
- Settings → Keyboard shortcuts: "Reset to Monolith's shortcuts" (asks first) puts Monolith's own keymap back in place of yours, with Monolith's keys pointing at its full path (a copy of the shipped file left Super+Z and every other Monolith key dead where niri has no ~/.local/bin on its PATH); your own whole niri config keeps everything but its binds; Undo brings yours back. Not on Hyprland.
- Settings → Keyboard shortcuts: Replace no longer deletes the shortcut that had the keys: it stays in the list with "No keys" (dimmed), to be given other keys later.
- Installer, niri: your old keys are kept even when they weren't in ~/.config/niri (NIRI_CONFIG, the system's /etc/niri/config.kdl, or niri's own default keys): copied to ~/.config/niri_backup before Monolith's config goes in. Nothing was saved there before.
- Desktop widgets with Widget shadows on (lyrics, clocks, any without a card) no longer lag while they move: their soft shadow is worked out at a quarter of the size and stretched, cut by the words at full sharpness (it looks the same). A big Simple lyrics widget went from 13 ms a frame to under 2; three of them playing took a quarter of a CPU core since 8.0.6, now about 6 %.
