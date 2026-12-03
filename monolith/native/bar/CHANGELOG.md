# Changelog

What changed in each version of Monolith, newest first. The shell shows this in
Settings → Updates & about.

## 7.0.1
- Settings → Keyboard shortcuts → Add a shortcut: type an app's name and pick it from the list under the box, or press All apps to see every app. A new dropdown, "Or one of Monolith's", lists all of Monolith's own shortcuts (control center, settings, screenshots, zoom…), with "used" beside the ones that already have keys.
- Fixed: game mode's "Performance overlay" (CPU and GPU in the top left corner) and "Tuck the island away" (the bar hides until you touch its edge) did nothing. "End the focused program" now works on Hyprland too.
- Settings → About: when an update is waiting, the changelog shows what it brings before you update (marked "in the update").
- Fixed on Hyprland: sliders for Hyprland settings (Gaps, Border width, Window corners, keyboard repeat, mouse speed…) lagged far behind the pointer. They now change Hyprland live while you drag and save once when you let go.
- Fixed: game mode's "Strip the shell down" did nothing. It now turns off the shell's animations, blur, transparency, shadows, textures and style effects (widgets too) and, on Hyprland, Hyprland's own animations, blur, shadows and see-through windows. Your settings aren't changed: turning game mode off puts everything back. Game mode also stays on when the shell restarts.
- Settings → Keyboard shortcuts: a new button next to the × takes a shortcut's keys away but keeps the shortcut, shown as "No keys"; click it later to give it keys again. The × still deletes the shortcut.
- Fixed on Hyprland: changing a shortcut in Settings could do what the keys you pressed already did instead of only recording them, and put up "Runtime error in lua: Unknown dwindle layoutmsg: consume". While Settings waits for the keys, Hyprland's (and niri's) own shortcuts are paused.
- Hyprland: the niri-style column keys (pull a window into the column, push it out, center, column widths) only act in Hyprland's scrolling layout; in the other layouts they no longer put up an error. Run `monolith install --update` to get the new keys file.

## 7.0.0 (3 December 2026)

### The whole shell, rewritten in Rust
- Monolith's shell was rewritten from scratch in Rust: the bar, the dock, every menu, Settings, the widgets, notifications, the lock screen and the rest are now one native program instead of Quickshell and QML. It starts faster, uses less memory and CPU, and moves at your screen's own refresh rate.
- Because so much changed at once, some bugs may show up. If you find one, please report it on the GitHub repo (github.com/apolloKapa/monolith/issues), with what you did and, if you can, the log in ~/.local/state/monolith/shell.log.

### New
- Fedora support: the installer sets Monolith up on Fedora with dnf, alongside Arch-based systems and Gentoo.
- Two new themes: Christmas (lights along the bar, snow, a knitted background on the menus) and Fluid (bubbles, waves and a lava lamp).

### Fixed
- Hyprland: dragging a menu with Super (Settings, the control center, the launcher's lists, AppImages) or a pinned screenshot no longer stutters and lags behind. The shell moved it once for every movement the mouse reported (up to a thousand times a second), and on Hyprland every move re-arranges the whole screen; it's now moved once per frame of the screen, ending exactly where you let go.
- Notifications could stop showing in Monolith's style and come up as plain boxes in the corner instead. When an app sent a notification at a moment the shell wasn't holding them (during a restart, or at login before it was up), D-Bus started another notification program (mako) to show it, and that program kept them for good: the shell gave up on them. The shell now waits for them instead of giving up, and stops a notification program that D-Bus started by itself, so they come back within a few seconds. One you start on purpose is left alone.
- Settings → Dock → "Its own roundness": the slider beside the switch couldn't be moved (it stayed at 24 px whatever you did). Its row lay under the switch's own row, which took the presses. The same went for a menu's "floating place" choice in Settings → Menus.

## 0.6.11 (3 December 2026)
- Widgets: a widget's right-click menu shows its Style as a drop-down box (the look in use, an arrow that turns over) with the list of looks dropping out of it, instead of the whole list down the menu. Picking a look keeps the menu open, as before the rewrite.
- The widget editor is animated again, at the screen's refresh rate: it fades in and out, its bars, settings panel, "Add widget" strip and drop-down lists pop in and out and glide when they move, buttons and rows light up softly, switches slide and arrows turn. The editor now redraws only what changed (a moved widget, one panel) instead of the whole screen on every frame.
- Wavy lines are back on widgets: the frame round each widget in the editor, the editor's sliders, the dividers in the right-click menus, the Wellbeing card's goal bar (which was missing altogether), the "Top apps" bars and the music card's progress line all wave when wavy lines are on.
- Fixed on Hyprland: Super + drag on a menu could move the window behind it instead of the menu, its border sliding about under the menu. Hyprland's own "drag a window" binding is switched off while a menu is open, but it came back whenever Hyprland read its config again (changing a setting in Settings is enough), and stayed until the menu closed. It's switched off again after a reload.
- Hyprland: one menu turning into another no longer goes pale half way. Hyprland faded the old menu out and the new one in on its own, over the shell's transform; the transform is now shown as it is.
- Fixed on Hyprland: shadows were out of place. The dock's, the bar's, the menus' and the widgets' shadows came out too small and pushed up and to the left of what cast them (Hyprland squeezes a surface's child that reaches past its right or bottom edge). There each shadow is now a surface of its own, kept right under what casts it.
- Fixed: after removing Monolith, a terminal saying "the shell keeps stopping" opened again and again until you logged out. The remover now stops the shell's keeper too, and the keeper ends quietly when the shell's program is gone.

## 0.6.10 (3 December 2026)
- The widget editor is back to what it was: every setting of every look, snapping guides, resizing from any edge, turning, the add strip and the presets.
- The widget looks that were missing are back: the text and hand clocks, date, system, battery, weather, calendar, notes, text, picture, notifications, the player card and cover, visualiser, wellbeing ring/week/apps, and the whole Dot and Cyberpunk families.
- The lock screen draws its widgets with the same looks as the desktop.
- Fixed: Sleep on the "You" widget did nothing (it shared its id with the lyrics picker).
- The lock screen animates again: your desktop blurs into it, the island drops in, the widgets rise one after another and the password box comes up last; unlocking plays it backwards. A wrong password shakes the box.
- Lock screen widgets are smooth: each is drawn on its own layer with the screen's frames (a clock's hand sweeps instead of jumping once a second), and only what changed is sent to the compositor.
- The lock screen's way in and out, the shake and the dots you type are drawn at the screen's own rate (240 a second on a 240 Hz screen): each frame is put together on several threads in about a millisecond instead of five to eight.
- The lock screen's sleep, restart and power-off buttons work: hold one for a second.
- The Fingerprint widget is back (Normal, Dot, Cyberpunk) for the lock screen: with a finger enrolled in fprintd, the right finger unlocks.
- Fixed: Sleep, Restart and Shut down did nothing on systemd distros (they used a command only elogind has). They now ask logind directly and fall back to the system's own commands.
- Fixed: widgets disappeared from a monitor that was turned off and on again.

### New
- A changelog: this list, in Settings → Updates & about.
- The desktop's right-click menu: Night light, Stay awake, Lock and Restart as a row of tiles, the rest with icons, and Displays to open the monitors' settings. Next wallpaper is gone from it (it's in Settings → Wallpaper).
- A right click on a desktop widget opens that widget's own menu: its looks to pick from, Move & resize (the editor, with it selected), Add a widget and Remove.
- The bar's flip clock flips: a digit that changes falls and lands like a split-flap display. The dial clock's hands turn to their new place.

### Fixed
- The welcome tour is laid out as it was before the rewrite, runs at your screen's own frame rate, and its bold text is bold in the Material and Fluid styles.
- A new install starts with a wallpaper: the first picture in your wallpaper folder.
- A menu's shadow stays under the menu: it no longer stands behind a window closing with a style's own effect, sits under a gap below the notifications list, or stays at full size while a menu zooms or slides.
- The notifications list reaches its full height after the last notification is cleared.
- The media controls widget moves smoothly: its wave runs and the knob and times go on between the player's answers.
- The media controls widget no longer sits at 0:00 with a player that doesn't tell its place or length (a video in a browser): the time is counted and the whole line runs while it plays.
- A bar icon clicked several times in a row keeps answering.
- The media controls widget's line can be pressed and dragged again to go to another place in the song (when the player tells the song's length).
- The desktop's menu stays as it is when you right-click the same place again, instead of closing and dropping in anew each time.
- Characters your font doesn't have are drawn from another font instead of being left out.
- The Christmas style no longer stripes the lit workspace mark.

## 0.6.9 (2 December 2026)

### Fixed
- No text with the Material and Fluid styles: their own font, Google Sans Flex, was read with every letter empty, so on a system where you hadn't picked a font the whole shell was drawn without a word.

### Login screen
- Your picture shows: the login screen gets the same picture the shell shows.
- No dark square behind the picture: your initial shows instead, and other users' pictures are cut round.
- Password dots move: each pops in as you type and shrinks away when deleted, and a caret glides after the last one.

## 0.6.8 (2 December 2026)

### Fixed
- No text on some systems: on a PC whose default font the shell can't read, every window came up with icons and switches but no words. The shell now checks that a font really has letters and falls back through common fonts. The installer installs JetBrains Mono and fontconfig.

### Settings
- Lines between each page's parts: a thin line above every heading, and round a switch together with the settings it controls.
- Switches above their settings: the Dock switch leads its page, and related switches sit together.

## 0.6.7 (2 December 2026)

### New
- Typed text moves: a letter you type rises into its place, one you delete lifts off and fades, a paste arrives letter after letter, the caret glides, and a field's hint fades out and back. In the launcher, the start menu, Settings, the pickers and the password fields. It follows Settings → Animations.

## 0.6.6 (2 December 2026)

### New
- `monolith install` opens the installer (`monolith install --update` updates) and `monolith remove` takes Monolith off the computer.
- New styles: Christmas (lights along the bar, snow, a knitted background on the menus) and Fluid (bubbles, waves, lava lamp).
- Liquid glass bends what's behind it, on menus, the bar, the dock and widgets.
- Menus turn into one another instead of closing and opening.
- Fedora support (dnf).
- GitHub widget, apps on the taskbar, visualiser options, workspace switching animation, Now playing peek.

### Fixed
- Menus dragged with Super no longer jump back to the middle after a couple of grabs.
- The control center's key works while its calendar, network or media page is open.
- Sound after logging out and in again without systemd.
- Installer: commands a minimal Fedora lacked, Monolith's own spare lock key left alone on updates, no 15-minute wait at the end of an update run without a session.
- Bars at an edge: the shadow of their real shape.
- The shell at rest uses a quarter of the CPU and 19 MB less memory.
