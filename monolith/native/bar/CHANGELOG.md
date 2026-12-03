# Changelog

What changed in each version of Monolith, newest first. The shell shows this in
Settings → Updates & about.

## 7.0.2 (3 December 2026)
- Fixed: the lock screen froze with a song playing when a Media or Visualiser widget was on it. Those widgets move with the music, and each move drew the whole lock screen again at once on every screen, faster than the screens could show it: within seconds the shell held gigabytes of memory, kept a processor core busy (the fans) and stopped answering the keyboard, until Hyprland gave up on it ("the lockscreen app died"). The lock screen now draws one frame at a time, 60 a second at most.
- Fixed on Hyprland: when the shell is restarted while the screen is locked (an update), the screen stays locked and the lock screen comes back, instead of Hyprland's "lockscreen app died" page.
- Small screens: the control center, Settings, the launcher and the AppImages menu are shown smaller on a screen too small for them (under 1200 by 720 after scaling, such as a laptop's 1366 by 768 scaled up), where they went off the screen's edges with no way to reach the rest. Everything on them works as before, only smaller; on bigger screens nothing changes.
- Fixed: Settings → Appearance → Fastfetchlings showed the logos out of shape with any font but a fixed-width one (each line shifted against the next), and long lines ran out of their box. The previews are written as a terminal writes them, in the system's fixed-width font.
- The equaliser (Media menu): the bands can be dragged, not only clicked, and are heard while you drag; a change reaches EasyEffects at once (it took about a second, and quick changes could arrive out of order); the knobs stay inside their tracks at +12 and −12 instead of being cut off; picking a preset sends a wave through the bands. The volume and balance sliders there can be dragged too.
- The dock and the taskbar: right-click an app for its menu: Open or New window, the app's own actions (a new private window, Steam's Library…), Pin or Unpin, and Close window when it's open.
- Desktop mode: turning it on, the bar falls down and becomes the taskbar (the dock sinks away); turning it off, the taskbar rises back up as the bar.
- Fixed: the taskbar was too narrow for what's on it when the tray had icons: the network, sound and power buttons at its end were cut off. The "Pixels" length setting works again.
- Fixed: notifications from some apps (Discord's names and channels) showed empty boxes around words: marks that say which way text runs were drawn as missing letters.
- Fixed: the Christmas snow (and other styles' moving effects) stood still on the small menus: the notification list, the system, sound, colour picker and AppImages menus.
- The widget editor: after sizing or moving a widget, an outline could stay at the old size while the widget was drawn at the new one. Everything is drawn again when you let go.
- Fixed on Hyprland: Settings sliders that did nothing or jumped: blur size and passes, the monitor scale while dragging, and several input sliders' limits. The first change after login now reaches Hyprland too, and the title bar settings no longer put up an error when the hyprbars plugin isn't loaded.
- Hyprland, Desktop mode: after Hyprland had been built again (an update of its libraries), the title bars' plugin no longer fitted it and Monolith asked for it without end: red "[hyprbars] Failure in initialization" notices down the whole screen, the session hardly usable. It's asked for once now; if it doesn't fit you get one notice saying to build the title bars again, and Monolith knows beforehand when Hyprland's libraries have changed since the build.
- Mini bars couldn't be set up at all: tapping a module on a mini bar's card in Settings never added it, so every mini bar stayed empty and was never shown; and "Add a mini bar" and the bin changed nothing you could see until Settings was opened again. Both fixed.
- Mini bars work as they did before 7.0.0: several at one spot sit side by side instead of on top of each other; the ones on the left and right are upright, their modules one under the other; the music one shows at any spot; one along the bottom sits above the dock; the size setting moves it properly; and Notifications, Sound, the stats and the rest open from a mini bar, next to it.
- Mini bars can be moved by hand again: hold one for a moment (or Settings → Mini bars → Move them), drag it to one of the eight spots, Done.
- A mini bar is no longer taken away and brought back with every change of its settings: it stays, and glides to its new place. "Windows keep clear of it" works again. On Hyprland they no longer twitch when their size changes.
- Notifications thrown from anywhere but the top right no longer jump to the top right first: the card starts where it is, wherever notifications are set to appear and under a bar too.
- Notification cards no longer look cut off on the right when they leave: they slide off towards their own side of the screen (in the middle: they lift away), and a card you hold stays under the pointer.

## 7.0.1 (3 December 2026)
- Every widget can go on the lock screen again: Media (all its faces, lyrics too), Visualiser, Screen time, GitHub, Notes, Notifications and User could no longer be placed there. They show the song playing, its sound and your notifications live; nothing on them is pressed on the lock screen.
- Widget shadows and glows: every widget casts one now. One without a card (the greeting, the date, most clocks, one with a clear background, a turned one) glows or casts its shadow around what it draws, its letters, its rings. Each widget has a new "Shadow or glow colour" (any theme colour or your own); "Accent glow" is now "Glow", in the accent unless you pick a colour.
- Fixed: a widget's glow came out in the wrong colour (blue or purple on a red theme, pink for a lavender one), and round widgets (analog clock, the CPU, memory, temperature, disk and battery circles, the Media record) glowed as a rounded square around them. Widget shadows and glows now also show on the lock screen, as Settings says they do, and in the widget editor.
- The widget editor: widgets keep up while you arrange them, as they do once placed (the time, the song and its lyrics, the visualiser, stats, notifications…) instead of staying as they were when it opened.
- The changelog starts at 7.0.0, the rewrite; older versions' notes were removed.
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
