# Changelog

What changed in the newest versions of Monolith, newest first: the latest and the 4 before it
(older ones aren't kept). The shell shows this in Settings → Updates & about.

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

## 8.0.9 (19 December 2026)
- Scrolling Monolith's menus: faster by default (Menu scroll speed 1.6×, Settings → Menus), and the widget picker follows that setting now (it moved about 15 px a notch on Bedrock and niri). The rest of the desktop keeps Input → Mouse scroll speed.
- Keyboard shortcuts on Bedrock for a new user (no niri config): Settings listed only Monolith's own shortcuts, not the window ones like Close the window (Super + Q). Monolith's keymap is used there now, as Bedrock itself does.
- Desktop mode on niri (and the `monolith` command on niri, Hyprland and mango): when Bedrock's names were still around from a Bedrock session (niri or Hyprland started from it, or a user manager that kept them), the shell took itself to be on Bedrock: minimising from the taskbar, Show desktop and the rest went to Bedrock and did nothing. A desktop's own names come first now, unless that display's Bedrock really answers
- Installer, Packages page: Enter now changes the row it's on (picks an app, or switches how a package is installed) and never leaves the page; Esc goes back. Enter used to leave the page on most rows, so it seemed to do nothing.
- Bedrock: a black screen after logging in, when the login screen's PATH lacked ~/.local/bin (Arch and others): Bedrock found no Monolith to start. It looks there too now, and its start script puts it on PATH.
- Now playing on the bar: with a long song title on a bar too short for everything, the player's buttons sat over the next module (Updates could not be clicked, its click skipped the song). The title is now cut shorter until every module has its own room.
- The dock's player card: opening it from the dock on one screen brought out the dock on the other screens too (and a card from the bar brought out the dock). Only the dock it came out of stays out now.
