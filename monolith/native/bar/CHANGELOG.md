# Changelog

What changed in the newest versions of Monolith, newest first: the latest and the 4 before it
(older ones aren't kept). The shell shows this in Settings → Updates & about.

## 8.3.1 (1 January 2027)
### Widgets of your own
- **Save widget**, on the workbench: the widget you made hangs with the others under **Add widget → Your own**, to put on any desktop or the lock screen, as often as you like. The button says Saved until you change something.
- **Export** writes a widget to a file with its pictures in it, for somebody else. It's on the workbench, on a widget you picked in the editor, and on a saved one when you point at it. Where a picture was taken isn't in the file.
- **Import** brings one in: in the widget editor, on the workbench, in Settings → Desktop → Desktop → Widgets, or `monolith widgets import FILE`. If its buttons run commands you see them first, and choose whether they stay.
- A saved one is removed with the bin on it (it asks once more). Those on your desktop stay.

### Login screen
- **Slab**, a new design (Settings → Lock & login → Login screen → Design): your wallpaper breaks into bricks that pour together into a black slab standing in a night sea, with the time carved into it in light. What you type appears on it and twists its layers, a wrong password turns it red, and the right one splits it open onto your desktop. It takes the pointer, a click makes rings on the water, and now and then a star falls.
- It follows the login screen's other settings (Layout, Size, Clock, Date, Typed characters, Motion and the rest), and has three of its own: the bricks, the specks of light, and sunset colours or your accent.
- **Dunes**, another new design: a desert at night, drawn in real 3D. Dunes and far hills under a purple sky, a ringed planet, and stars falling behind it all. The time stands in the sand as tall numbers of glass that fill with glowing sand as the minute goes by, with the date written in the sand before them. Every character you type is a star that strikes the sand and sends a wave through it; while the password is checked the sky turns; a wrong one is a red storm; the right one blows it all away.
- **Two ways to have the Dunes** (What stands in the sand): *Clock*, the time as tall numbers of glass, or *Monolith*, the Slab's own slab standing in the desert with the time cut into it, throwing its shadow over the sand.
- With the clock, **the Monolith logo** floats over the dunes as a slab with one lit edge. It's a switch: with it or without it. So are your wallpaper turning to sand, the sand in the wind, the falling stars and the sunset colours.
- Both are drawn on the graphics card. A PC that can't, or is far too slow for them, gets the Monolith design by itself.
- Anyone using the login screen of an earlier version: `monolith login-theme` brings the new design in (it asks for your password).
- **No more on-screen keyboard over the login screen** (#138): where it runs on Weston's ordinary desktop, Weston put a keyboard of its own at the bottom of the screen. If you set one yourself in `weston.ini`, it stays.

### Lock screen
- **Dunes** is a lock screen too: your desktop crumbles to sand and blows off over the dunes when you lock, and the right password blows the desert away onto your desktop. The same switches, the logo included.
- **Slab** is a lock screen too (Settings → Lock & login → Lock screen → Design). When you lock, your desktop itself breaks into bricks and they build the slab, with the time carved into it; the right password splits it open and your desktop is there in the gap, live. What you type shows as strokes of light and twists its layers, a wrong password turns it red, a click makes rings on the water.
- It's drawn on the graphics card by a little process of its own, while the lock, your typing and the password stay where they were. If that process can't start, stops or doesn't answer, the same slab is drawn without the graphics card, and the screen is locked all the while.
- Switches for its bricks, its specks of light and its sunset colours (off: your accent), and everything the other designs have: its size and place, your own widgets on it, the time, the date, your picture and name, the power buttons, the arrow.
- Preview plays it over your desktop with nothing locked.
- **The lock screen's editor shows what the lock screen shows.** With several screens, a widget is on every one of them when you lock, but the editor only had it on the one you put it on: a clock could sit in the middle of your lock screen and be nowhere in the editor. It's on every screen there now, and can be moved or removed from any of them. (With "Each screen its own lock screen" on, each has its own, as before.)
- **Editing widgets over a fullscreen window** shows the widgets, not only their outlines.
- **Record works without a song.** It only showed while something was playing; the rest of the time picking it seemed to do nothing. With nothing playing, the record now rests in its sleeve with the time large beside it, and it slides out when a song starts.

### Animations
- **Windows & panels**, a new page in Settings → Look → Animations: how a window opens, closes and moves, how other programs' panels come and go, and how the border changes colour. Each has a style (Grow, Slide, Unroll, Fade, Off), a length and a curve, and a preview plays what you change. On Bedrock and Hyprland.
- **41 curves to pick from a list**, each one drawn: Hyprland's own, the well-known easing ones, and springs. Or type your own. Searching for `easeOutQuint` finds it too.
- **Ready-made sets** for all of them at once: Monolith, Dusk, Snappy, Smooth, Bouncy, Sliding, Unrolling and Hyprland's.
- **Bedrock animates panels**: launchers, notifications and bars of other programs grow, slide or fade in and out, and their blur goes with them. They appeared and vanished at once. Windows can slide, unroll or only fade too, and the border's colour glides from window to window.
- **Windows make room smoothly on Bedrock.** The ones already there jumped aside before the new window had even appeared. They now wait for it and move with it, place and size together, and so they do when a window closes or goes fullscreen. They set off gently with every curve instead of being a third of the way there in the first frame, and their new layout fades in over the old one.
- **Bedrock doesn't stretch a window while it changes size any more.** When another window opened, or one went fullscreen, its text was pulled tall and thin (or wide) until it got there. The text now stays at its own size and only the window's frame moves. Unroll uncovers a window or a panel like a blind, where it squeezed it flat.
- Hyprland has more of them there: fading, the special workspace, the turning border, zoom and a new screen.
- What you had set for Bedrock's windows in Speeds & windows moved to the new page as it was.
- The previews of the Animations pages are a purple and dark blue sunset.
- **The menu preview shows what you pick.** It played the same zoom whatever was chosen, only under the pointer, and rested empty. Now each way of opening, each speed and each way one menu turns into another plays as you change it, and while you point at it in the list: at your speed, then once in slow motion. The workspace preview plays your changes too.

### Shortcuts
- **"Monolith actions" and "Window actions"** are the new names of the two menus under Add a shortcut, and everything there is can be picked in them: about 200 actions. Some were missing, and more went missing when a key was in a config of your own or the keys weren't Monolith's.
- **New for a key:** Do not disturb, night light, stay awake, Wi-Fi, Bluetooth, airplane mode, game mode, dark or light, the dock, the next power mode, recording the screen or an area, a screenshot in 3, 5 or 10 seconds, the next wallpaper, timers, your profiles, sleep, restart and shut down. In a terminal: `monolith toggle NAME`, `monolith power sleep`, `monolith timer stop`.
- **Each window manager's own actions too:** Bedrock's Canvas and layouts, Hyprland's groups and special workspace, and what mango, sway, Umbriel, DriftWM and niri have.
- A key in your own mango, sway, Umbriel or DriftWM config has its action's name in Settings, not the config's word for it.
- **A shortcut for the notifications opens the notifications** (#137): the list under the bar's bell, and pressed again it closes. It opened the control center.
- **Ctrl's shortcuts with a Greek or Russian keyboard on:** Ctrl+Z works everywhere (in Greek it did nothing, and Ctrl+W undid instead), and so do Ctrl+Y, D, S and F, in the widget editor, the whiteboard, the notes, quick access's drawing, the screenshot editor and Settings.
- With Caps Lock on, Ctrl+Z undoes. In the drawing tools and the notes it did the last change again.
- **"Reset to Monolith's shortcuts" keeps the copy of yours** when it's pressed again. The second time wrote over it, and Undo brought back Monolith's.
- **Undo of the shortcuts puts back only the shortcuts** in a niri config of your own. The gaps, screens and window rules changed since went back with them.
- Hyprland: giving a shortcut that has no keys one that another uses gives it to that shortcut, not the one above it.
- Closing Chisel no longer deletes a shortcut of yours that has its key now.
- Changing, adding or resetting a shortcut no longer freezes the bar and menus for a moment.

### Text boxes
- Typing or deleting in the middle of a text moves only the letters you change. Everything after them faded out and came in again at every key.

### Menus
- **Desktop mode, Dynamic menus:** the start menu lands where it stands. It flew to a place over the taskbar, then jumped.
- Buttons that open a terminal (boot animation, login screen, clean up and others) say so when no terminal is found. They did nothing.

### Wallpapers
- **The wallpaper picker no longer takes the shell down** when it opens on a folder with far fewer pictures than before, or most of them go while it's open.
- A Workshop wallpaper or a video that arrives late no longer replaces the one you picked meanwhile, and goes on the screen it was picked for.
- After you move one to the Trash you're on the next one. The picker ran back to the wallpaper in use, and a video could play on in the next card.
- Your own Wallpaper Engine projects have no Move to Trash: it took only the project's file and left the rest broken.
- A video that didn't fit on the drive no longer stays as a broken wallpaper.
- Scrolling Wallhaven and the Workshop no longer reads the wallpapers folder again for each picture that arrives.
- A Workshop wallpaper you never subscribed to no longer says “Waiting for Steam…” until the shell restarts: it gives up after 15 minutes.
- Switching to a shared theme with a big wallpaper for the first time no longer freezes the shell while the wallpaper is prepared.

### Dock and bar
- **Notification badges in the dock** (Settings → Desktop → Dock → Notification badges, off until you switch it on): a bubble on an app's icon with how many of its notifications you haven't looked at. It goes up as they come and clears when you open the app or clear them in the list. It takes your accent, or a colour you pick, and you can leave apps out. An app that says its own unread number has that one shown.
- **The dock and the bar on the same edge stand side by side**, on the left and right too. On the sides one lay on the other, and a dock at the top hung lower than it should with the bar on the left.
- **Dock → Keep windows clear of it** works as soon as it's switched on, on every edge and beside the bar. It took a restart of the shell, and the two pushed each other away.

### Notes, editors, calendar
- **Undo after deleting a note** no longer puts the deleted note's text into the next one.
- **Widget editor:** the Undo arrow takes back one change (after typing in a box it took two), and undoes the settings all widgets share too, such as the visualiser's. What you're still typing is kept when you close the editor with its shortcut. Reset puts the lock screen's password box back on every screen.
- The widget editor and the mini bars' mover close, or go to another screen, when theirs is unplugged. They stayed on, unseen, with the keyboard.
- **Screenshot editor:** a click on another text finishes the one you're typing. A text left empty no longer costs a Ctrl+Z.
- **Calendar:** a day taken out of a repeating all-day event stays out.
- A note open in Quick access that's deleted somewhere else is closed, and no longer keeps the keyboard.

### Apps, settings and backups
- **Apps start in the folder their entry names**, which some games need to find their files, and entries with backslashes in them (Wine's) start with the right words.
- **Bringing back a backup keeps your notes from before it**, in a dated copy next to your settings (`~/.config/monolith/next.json.before-backup-…`). Switching profiles keeps the lyrics you picked, the apps you starred, hid or muted, your app limits and your phone's address.
- A shortcut or script that uses `monolith set` and the shell no longer undo each other's change when both write at once.
- **Desktop mode on niri, Sway and mango:** turned off after the shell was restarted, it puts your windows back into tiles. They all stayed floating, and on niri minimised ones stayed away.
- **Going from one full profile to another keeps your own shortcuts and desktop settings.** The only copy of them was written over with the first profile's.
- mango and Hyprland: several settings changed at the same moment (a profile does that) are all kept.
- **Desktop icons keep their places when a screen is off for a while.** Moving or renaming one icon on the smaller screen bunched them all up for good.
- Restart Monolith in the desktop's menu, and changing the icon pack, can no longer leave you without the bar.
- A wrong Wi-Fi password is forgotten and said, also when you closed the page before it failed.
- Choosing what to share: the wheel scrolls the windows, and an Enter typed as it opens no longer shares the whole screen.
- A wrong new password for a saved Wi-Fi network no longer loses the password that was saved.
- Startup apps, icon packs, mirrored screens and HDR no longer hold up the shell while they change.
- **Bring back a fastfetch preset you deleted.** Settings → Apps → Terminal → Fastfetchlings shows **Deleted presets** when one of Monolith's own is missing (Pokes, say), with a button that puts it back. Your own presets aren't touched.

### Media, sound and notifications
- **The sound bars' helper ends with the shell.** Each restart of the shell (an update, `monolith restart`) left one more `cava` running and listening to the sound until you logged out.
- **The PC no longer locks or sleeps while a video plays** when another player is open and paused. Only the player shown was asked.
- A player you picked and then closed is let go of: the next one that plays is shown again.
- **Notifications an app marks as passing** (a volume step, "connected") aren't kept in the list. One whose time ran out can still be closed by its app, and a button pressed on the pop-up is gone from the list too.
- **A screen recording is finished properly if the shell stops.** It went on recording, with nothing left to stop it.
- Screenshots as JPEG or WebP without ImageMagick installed are saved as PNG. Nothing was saved.
- **Night light with hours of your own after midnight** (01:00 to 07:00) is on for those hours. It was on all day.
- The brightness keys start from the brightness there is now, also when something else changed it.
- Sound works on systems that run PulseAudio with PipeWire installed beside it.
- The notification list, sound and player menus close when their screen is unplugged.
- **The player card closes when its player does.** It stayed on the screen, stuck, and took the clicks round it.
- Saving a clip isn't cut short by locking the screen meanwhile.
- A long keyboard name fits the pop-up that shows it, and the upright one tells English (US) from English (UK).
- Clips: a recording ended by locking the screen is saved under its own name. Unlocking quickly gave "couldn't be saved".
- **Keys on screen with Monolith's own cat and only one key** no longer takes the shell down at the first press.
- Clips can be saved again after the screen was locked while one was being saved.

### Clipboard, tools, power
- **Pinned clipboard entries aren't lost** when their file can't be read (it was written anew with only the next one), and one you unpin stays pinned if the history can't take it back.
- Clipboard search: the entry you chose stays chosen when the words of a newer picture come in. Enter could paste another one.
- The calculator and the converters show 1234567.89 as it is, not 1234567.8899999999, and small results (1 mm in km) instead of 0.
- Pasting a very big picture into a drawing no longer holds up the bar and the menus.
- Shut down, restart and sleep: Cancel at the password means cancel. It asked again, then said it couldn't.
- Pinning or removing something big in the clipboard menu no longer freezes it.

### Installing, updating and removing
- **A program of yours called `vessel`, `strata` or `chisel` is kept** when Monolith installs its own, as `….before-monolith`, and put back when it's removed. It was overwritten, and `monolith remove` could delete a `strata` that wasn't Monolith's.
- **`monolith remove` no longer runs a script from `/tmp`** that someone else on the same computer could have put there.
- **Your config files keep their comments.** App colours wrote GTK's and Qt's settings anew without them. Kitty's and foot's own colour files, and your own fastfetch config, are kept beside Monolith's and put back.
- A home folder kept in git is no longer taken for Monolith's own: your commits showed up as updates.
- Updating keeps Hyprland's title bars. They had to be built again after every update.
- Config files that are links (dotfiles) stay links, and mango's with letters in an older encoding keep them.
- Uninstall an app on Gentoo finds packages with a number in their name, like gnome-2048.
- **Boot animation: the copies of your start-up files are never deleted before a new image is made.** Running it again after one that was cut short did, and they could be the only good ones.
- **A lock screen password file you changed yourself** (`/etc/pam.d/monolith`, for a security key) stays as you have it. Every update wrote over it.
- A switch of Hyprland or sway that goes wrong also puts back config files that are links (dotfiles). They stayed changed, with your keys turned off, and `monolith hyprland off` did nothing.

### Strata and Vessel
- **Moving two big files of the same name to one drive at the same time keeps both.** The second one could delete the first, already moved.
- **Moving a link to a folder over a folder of that name puts the link there.** It emptied the folder the link points to into the other one, over the files in it.
- **Numbering files one higher** (Photo 1, 2, 3 to 2, 3, 4) works. It stopped part way with the names mixed up.
- Undo of a renaming goes on past a file that's gone or whose old name is taken. The rest kept their new names for good.
- Settings and bookmarks files that are links (dotfiles) stay links.
- Vessel no longer closes on a cut-off style file of the shell's.
- **Dolphin's stars, tags and comments stay** on a song whose tags you edit and a picture you turn or make smaller. "Clean" still takes them off.
- Files dropped from a slow app go to the folder you dropped them on, or nowhere. Another one opened meanwhile got them.
- "A PDF for each page" works on names with a % in them.

### Bedrock
- **Lock screen: only the lock screen can unlock.** Another program could ask to lock while the screen was locked, be refused, and then unlock it all the same, or leave the screen black in place of the real lock screen. Please update if you use Bedrock.
- The lock screen fits when a screen is turned or scaled while it's locked.
- **Touch and pen:** a pen works on title bars, the bar, the menus and apps that only know a mouse. A finger lifted while you move or resize a window by touch no longer stays pressed for the app. A tap or the pen outside a menu closes it.
- A video on another workspace or behind the lock screen no longer keeps the screen on.
- **Games and videos go on while the screens are off** or you're on another console. Those that wait for each frame to be shown stood still, some till they were restarted.
- Coming back from another console turns the screens on if they went off meanwhile. They stayed dark till a key was pressed.
- Changing a screen's settings while the screens are off leaves them off.
- A mirrored screen left on its own (the other one unplugged) takes its scale and rotation.
- **Sandboxed apps (Flatpak) can't read the clipboard unasked, type for you or change your screens.**
- If Xwayland has to start again, X11 apps can paste what you copied before, and what one of them had copied is no longer offered as an empty paste.
- **Windows no longer get lost when two screens go and come back in turn** (or a laptop's own screen comes on as the monitor is unplugged). The other screen's windows ran on, on no screen and in no list.
- Games in a virtual machine that hold the pointer turn their camera. The pointer wandered off instead.
- **Canvas:** the view stays on the window you just opened. A slower app that was still finding its size could take it away.
- **A maximised window no longer stays under the ones you open after it.** In Scrolling it's now a column as wide as the screen: it slides along with the others and stays maximised. It was left where it was, and new windows slid over it. In Tiling it goes back to its tile when you open or go to another one.
- **Scrolling:** a window that leaves the screen slides off with the others, and slides back in with them. It vanished at once and popped back up.
- **What you type goes to the window you went to.** Going to an X11 app (Steam, Discord, Wine) on another workspace, or quickly from one to the next, could leave your typing in the one before.
- **A maximised window makes way for the one you go to**, a floating one and one on the Canvas too. The other had the keys, unseen behind it.
- A maximised window stays maximised when it opens a dialog ("Open file"), and stays wholly on the screen in Scrolling.
- Alt+Tab past a maximised window and back leaves it maximised.
- **A screen unplugged or turned off:** the window you were typing in is in sight on the other screen. It could be off the end of the strip or behind a fullscreen game, still getting your keys, and closing it left no window with them.
- A screen that's back on: the other screens show the workspace they did before.
- Show Desktop while a window is being dragged puts that one away too. It came back, minimised as far as the taskbar knew.
- The Canvas no longer takes a maximised window's size for its own when you change to it.
- The keys for a window's width work on a maximised one, from the whole screen's width. They changed it out of sight.
- Maximised and back in Scrolling, the strip is where it was. It stayed one window over.
- Floating a maximised window floats it at its own size. It looked as if nothing had happened.
- The mouse picture an app draws itself, and the picture under the mouse while you drag something out of it, move. They stood still.
- `left_handed` in `input.toml` works.
- Pressing Super in the middle of a two-finger scroll: the app is told the scroll ended, so it doesn't keep waiting for the rest.
- **Blur no longer costs you frames.** With blur or Liquid Glass anywhere on the screen, a game or video near it made the graphics card do up to six times the work for each frame, and smaller graphics chips couldn't keep up. What blur adds is now a tenth of that or less, and it looks the same.
- **Less work at rest:** Bedrock reads Monolith's settings only when they change. It read and worked through the whole file twice a second, also while nothing happened.

## 8.3.0 (31 December 2026)
### Boot animation
- **Your computer starts with an animation of its own.** Settings → Lock & login → Boot animation has eight to choose from: Rise, Stack, Still water, Gates, Prism, Comets and Console take any logo, and **The logo's own** plays an animation made for the one you pick, 31 of them: Gentoo's is compiled out of flying source code, Fedora's is drawn by a point of light, Linux's Tux slides in on his belly, and modOS's is built from its blocks. They show while the computer starts and shuts down, and when it asks for your disk's password. Each plays right there in Settings before you decide.
- **With the logo you like**: your own system's, one of the window managers', Bedrock's or Monolith's, 31 in all.
- **Put in place when you say so.** They're shown by Plymouth. The button there (or `monolith boot-animation`) says what it will do and asks first, then for your password; Take it out (`monolith boot-animation off`) brings back what was there before. It works on Arch, Debian, Ubuntu, Fedora, openSUSE, Gentoo and Void systems and their relatives; on NixOS it's set in your own configuration.
- **Plymouth on or off with a switch**, at the top of that page (or `monolith boot-animation disable` / `enable`). Off: this computer starts and shuts down with plain text, nothing is uninstalled, and your animation stays ready for when you turn it on again. If the boot menu can't be changed, or has to be signed and wasn't, it's put back as it was.
- **Several screens:** Plymouth shows one picture on every screen, each screen its middle. The logo is whole on all of them, and Console, which reads from side to side, is made for the smallest one.
- **Whole and fluid.** Each plays in its own time, about three seconds, and then rests, so a computer that's up in a few seconds still shows all of it. Plymouth draws without the graphics card, once for every screen: they're made to be light to draw, and a slower computer shows fewer pictures, never a slower film.
- **Limine and rEFInd.** The boot animation and its switch work with GRUB and systemd-boot, and where Limine starts the computer: on CachyOS, Omarchy and Arch with `limine-entry-tool` the word goes into its settings (`/etc/default/limine` or its drop-ins) and the menu is written again by its own command, so nothing is written over later; a `limine.conf` you keep by hand is changed in place, for this system's entries only (not a fallback one, not another system's). rEFInd's `refind_linux.conf` too. Which menu it is, is told from the entry the firmware started and from the options this start used.
- **All of it or nothing.** Copies of everything that's about to change (the start-up images, the boot menu, their signatures, your settings) are made first, and anything that fails, or Ctrl+C half way, puts them all back: this computer starts as before.
- **The start-up image is made by the tool that made yours.** With two of them installed (mkinitcpio and dracut, or booster, genkernel, ugrd) Monolith looks into the one you run now, and leaves it alone when it can't tell.
- **It says no when it would stop your computer from starting:** Secure Boot with one-file images nothing signs, a checksum of the image in a Limine menu kept by hand, too little room on any of the places the images are in.
- **Taking it out takes out what was put in**, the word "splash" and mkinitcpio's hook too, when they weren't there before. A computer that started with plain text does so again.
- **More set-ups understood:** kernel options over several lines or with quotes in them are left whole, mkinitcpio's hooks over several lines and presets with a file of their own get theirs, systemd-boot beside an old GRUB file is seen for what it is, and settings files that are links stay links.
### Widgets
- **Turn a widget in 3D.** Choose a widget in the editor and press the cube on its bar: each of its four corners can then be pulled where you want it, and a side moves both of its corners. Its settings have two sliders as well, turned to the side and leaned back or forward, and Make it flat again. It works for every widget, on the lock screen's too, and its buttons still work where you see them.
- **Undo and redo in the widget editor** (the two arrows at the top, or Ctrl+Z and Ctrl+Shift+Z): moved, sized, turned, removed, a new look or setting, up to 100 steps back.
- **Lyrics translated in every lyrics widget.** Translation under each line was only in the lyrics widget's Mask style and the player's menu. It's in the settings of every lyrics look now, with the language to translate to.
### Wallpapers
- **Wallpapers with your own system's logo.** Five of them, drawn on your computer in the logo's own colours: Glow, Horizon, Waves, Close up and Paper. The installer puts them in your wallpapers folder; Settings → Look → Wallpaper → Wallpapers with your system's logo makes them any time, and so does `monolith wallpaper logo`.
### modOS
- **modOS's logo for the start button and the power button**, and a modOS fastfetch (Settings → Apps → Terminal → Fastfetchlings).
### Memory
- **Bedrock shows about 40 MB less.** Starting up runs the graphics driver's code and its compiler's once, and all of it stayed counted as Bedrock's memory for as long as it ran: two thirds of what a task manager showed. Half a minute after the start, and whenever that has grown again, the program code that isn't running is let go of: in a test session 91 MB became 50. What's needed again comes back by itself, nothing is drawn differently, and no frame waits for it. From your next login.
- **The shell does the same**, half a minute after it starts and after each look into a menu: about 8 MB less at rest.
- **Settings' style and theme cards go ten seconds after you leave their page.** With a glossy style on the bar they stayed, 15 MB of them, until Settings was closed.
- **The side panel's picture and the menus' light go with their glass**, 75 seconds after the last menu closed. They stayed for the rest of the session: 3 MB after one look.
- **Little pictures of your wallpaper in Settings and the welcome tour are read a few at a time.** Asked for at many sizes at once, as while a window is resized, each was begun again and again, which could take gigabytes of memory for a moment.
### Screenshots
- **The card after a screenshot always goes.** It counted down and closed only as the screen answered each of its pictures: when one answer went missing it stood there for good, and its × did nothing.
### Bar and Frame
- **The bar's shadow goes with it.** Hiding the bar with its key (Super+A) left its shadow standing at the edge of the screen, with a hole in the shape of the bar. It slides out and back with the bar now, in every bar style, mini bars too.
- **The Frame stays whole while the bar hides and comes back.** Its sides were cut for a moment at the bar's end of the screen each time, and with quick presses a thin line could open between them and the bar. They meet to the pixel all the way now.
- **Windows make room for the Frame's bar as it comes in**, not once it's there: a window stayed where it was until the end, and showed through a see-through bar sliding over it (not on mango).
- **A window going fullscreen keeps its round corners until it reaches the edges** (Bedrock). They were square from the start and stuck out over the Frame's round ones on the way.
- **Mini bars: how far from the edge.** Each mini bar has two sliders in Settings → Bar → Mini bars: its distance from the top (or the bottom) and from the side. Picking another place for it puts it back where it sits there by itself.
- **A mini bar's shadow goes with it** when it slides out of the way or back, instead of waiting where it was.
- **The bar keeps its look while you change its height.** Moving the slider stretched a picture of it: the ears of the Island look were cut off and its words showed twice. It's drawn at every size on the way now, and in the Frame look the sides stay joined to it.
### Menus
- **Right-click menus grow out of the pointer.** The desktop's menu, an app's menu in the bar or the dock, a window's and the power button's open out of the place you clicked and go back into it. They used to drop 40 px into place, and the top of the menu was cut off while it came and went.
- **Dynamic opens the right menus from the right place.** With How menus open on Dynamic, the control center always grew out of the first icon that opens it, not the one you clicked, and by a key it didn't at all. The launcher, the notifications, the network, the sound, the system monitor and the player never did. They all come out of their module on the bar now, and go back into it. Under Liquid Glass on Bedrock they bring their glass along: it only appeared once they had arrived.
- **Settings unfold.** Switching something on that has settings of its own (Lava lamp, a glow, a sound…) opened its card in one jump, and pushed what's under it away. Now the new rows unfold and the rest moves along, and they fold up again when it's off. A page whose cards change is drawn once for each picture, not two to four times.
- **Round corners that suit what they're on.** With Roundness turned up, the control center's cards, Settings' pieces, the calendar and the widget editor's cards turned into blobs: titles, "Paused", the lyrics' line and names stood outside them, and an arc ran across the song's cover. How round a card gets now follows its size, and its words keep clear of the curve. At the usual Roundness nothing changes.
- **Every text box works as you'd expect.** Ctrl+Backspace and Ctrl+Delete take a word, Ctrl+A selects all, Shift with the arrows selects, Ctrl+C, X and V copy, cut and paste, and the mouse places the caret, drags over a part, takes a word with a double press and all with a third. It was missing in the control center's search, the desktop map, the calculator and converter, the clips, the widget editor, the whiteboard, notes on a screenshot, icon names and more. A text longer than its box can be gone through to its start, and pressing a box in Settings again no longer throws away what you had typed. (A password is never copied.)
- **No hard strip of shadow beside a piece of Settings** that scrolls away under the top: its shadow follows the round corners it has there.
- **The converter lights the right units.** From and To showed the same one, whichever was picked last.
### Notes
- **Erase a note from the list.** Quick access → Notes has a bin at the end of each note. It asks first (Delete or Keep it), and then the note is gone for good, not kept anywhere.
### Notifications
- **On top, and clear of what's open.** Over the widget editor, the lock screen editor, Make a widget, the whiteboard, your desktop's map, the wallpaper picker and the welcome tour a notification hung in the air as if joined to the bar, over their buttons or under them. It's a card of its own there now, beside the buttons, and joins the bar again after.
- **A notification you drag shows what's behind it where it is.** With Liquid Glass it kept the piece of wallpaper from where you picked it up.
- **Not over the notifications' list.** With the list open a new one goes straight into it: its popup lay on top of the very row.
- **The list fits a short bar.** Under a bar that's about its size (up to 520 wide) the notifications' list is as wide as the bar and stands exactly under it, so the two are one column; under a shorter one still, it's centred on the bar. It was always 420 wide and centred under the bell, so it stood out past a short bar to one side. The other small menus (sound, song, system, network) stay inside the bar's ends too, or centred on a bar shorter than they are. A bar from side to side: all as before.
### Strata
- **Pictures in JPEG XL get their small picture and open in Quick look** (#131), and so do AVIF and HEIC ones Strata couldn't read by itself. It asks ffmpeg, `djxl`, `heif-convert` or ImageMagick, whichever your system has.
- **An icon you pick for a folder is the one you see** (#123). An icon that only the set under your icon set has was passed over for your set's plain folder.
- **Empty the trash**, a button at the bottom right while you're in the Trash and something is in it (#123). It asks first.
- **The window opens at the size you left it** (#125), and the file chooser keeps a size of its own.
- **How much is here, in the status bar** (#130): with nothing chosen it adds up the files on show. Settings → Status bar → The open folder's size counts everything in the folder instead, all the way down.
- **Closing the window while something is copied asks first**: close when it's done, stop it and close, or stay. It used to end part way without a word.
- **Safer copying and moving.** A big file is written under another name and gets its own only once it's whole, so one cut short is never taken for the real one. A file that ends early while it's read is noticed, and then nothing is deleted. Files moved to another drive are really on it before the originals go.
- **A folder with a drive or a server connected inside it isn't deleted or moved**: what's on the drive would have gone with it. Strata says which one to disconnect first.
- **Replacing keeps the old one in the trash, or tells you it can't.** Where the trash refused, the old file was deleted without a word. Only where a drive has no trash at all is it gone for good, and the question says so.
- **Joining folders on one drive is instant**, whatever their size: files change place instead of being copied.
- **The trash works inside linked folders, and files with names in old encodings can be converted.**
- **Renaming many files stays quick** on slow drives and servers: the list isn't asked for again at every frame.
### Bongo cat
- **The real Bongo Cat, in four versions**: it **follows your mouse** with one paw and types with the other, sits at a **full keyboard**, at **4 keys** or at **7** (#132). For the bar, the dock and the mini bars: drag **Bongo cat** onto the bar in Settings → Bar → Layout & modules; which one it is stands under the bar's picture there. The bar's cat is told that a key was pressed, never which one.
- **And over Keys on screen**: Settings → Gaming → Keys on screen → Bongo cat, then **Which cat**. It hits the very key you press. With 4 and 7 keys those are the ones you picked, from left to right. **Only the cat** leaves the keys under it out. The full keyboard and the one that follows the mouse show every key you press, so whoever sees your screen can read along: they're off until you pick them.
- On Bedrock the whole keyboard is told after you log out and in once; till then the letters, the space bar, Enter, Backspace, Shift and Ctrl.
- **Monolith's own cat** is one of the choices too, with six furs, a keyboard, drums or nothing in front of it, and naps when you're away.
- The cat was drawn by StrayRogue and became Bongo Cat through DitzyFlama. The pictures come from [bongocat-osu](https://github.com/kuroni/bongocat-osu), [Bongo-Cat-Mver](https://github.com/MMmmmoko/Bongo-Cat-Mver) and [BongoCat](https://github.com/ayangweb/BongoCat); their licences are in `shell/assets/bongocat`.
- **Light on the processor**: the cat's picture is put together once for each way it sits, not again for every step of the keys fading beside it.
### From your reports
- **The login screen works with Qt 6.10** (#126). It showed SDDM's own grey screen there: one name in it is a word that Qt version keeps for itself. Put the corrected one in place with `monolith login-theme`.
- **Holidays in the control center's month** (#124). The Overview's calendar shows a ring round each holiday, in the holidays' colour, as the calendar's own menu does.
- **Screenshots, recordings, clips and drawings go to your Pictures and Videos folders as your system names them** (#123). They went to folders named in English beside yours. What you already have stays where it is, and a folder you chose yourself is kept.
- **The password prompt speaks your language** (#129): "…'s password" was always English, and the system's own sentence is now asked for in the language the shell speaks. A program that ships no translation of its sentence still shows it in English.
- **Fluid shows the logo you picked** (#135). In Settings → Desktop → Bar → Start button logo, the picked logo was a hole you saw the wallpaper through. The other pages where you pick a picture had it too.
- **Words never go blank when a style or font changes** (#135). With a font that lacks your language's letters (Fluid's lacks Cyrillic, say), every title was gone for a moment, a second or more on a slower computer.
- **Strata stays your file picker on Umbriel** (#134). "Apps open and save files in Strata" (Strata's Settings → Files) was switched off by every update there, so attaching a file went back to the plain window without icons or thumbnails. If it is off for you now, switch it on once more. A desktop you set up later has it on too, if you had it on before.
- **The wheel over a clip moves through it evenly** (#128). A notch started from where the player still said it was, the place before the last jump, so the head went back and forth and sometimes stayed.
### Fixed
- **A notification under a see-through bar has the bar's bright edge all the way round.** The edge stopped at both sides of it, so it looked cut into the bar.
- **The shell no longer goes down with turned or sized widgets over a moving wallpaper.** One of the wallpaper's pixels was looked for just past its end.
- **The wallpaper picker, clips, and the Wallpapers and Clips icons on the desktop look in your Pictures and Videos folders by the name your system gives them.** The installer put Monolith's wallpapers there while the picker looked in "Pictures", so on a computer in another language it could be empty.
- **Mini bars you haven't made yet don't move things out of their way**, and pressing Make them twice makes them once.
- **A translation of the words that arrives while a song is paused shows on the lock screen at once.**
- **Download and Convert keep their title clear of the buttons** in a narrow card and in languages with long words.
- **Settings speaks your language in more places**: 30 names and explanations of settings were always in English.

### Installing, updating and removing
- **An update from anywhere brings the shell back.** Run over ssh, in a text console or in a tmux from an earlier login, it stopped the shell and couldn't start it again. One stopped half way with Ctrl+C starts it again too.
- **`monolith rollback` and the look for updates agree.** After going back, Settings said you were up to date; the newer version is offered again. Your settings from that version are kept, and rollback says where.
- **An update that fails leaves the version kept for `monolith rollback` alone.**
- **Removing Monolith leaves a desktop you can use.** On niri with Monolith's own config every key that opens something was gone; the ones for a terminal, the browser, files, a launcher and locking run the apps you have. A login screen on Wayland goes on working where there's no X server.
- **Lines of your own in Monolith's login screen settings** (an automatic login, say) are kept in a copy when it's installed again, and the installer says where.
- **Another setup's bar, wallpaper or notifications aren't carried into Monolith's niri config**, where they ran beside Monolith's.
- **On Gentoo an overlay that didn't download is tried again** instead of being taken for there.
### Vessel
- **Deleting a prefix is refused when the folder holds anything that isn't Wine's or Proton's**, and Vessel says when the game itself is in there and goes too.
- **A double click on Play starts the game**, and doesn't stop it again.
- **Playtime is counted while you play**, every five minutes and when you log out. A crash or a power cut took all of it.
- **What an installer put in isn't forgotten** when you quit before adding it: Vessel asks again, and says so with a notification while it's in the tray.
- **Moving a game's folder into your games folder** takes the game that's in your library along.
- **A full or read-only drive no longer keeps games from starting**, and a game whose prefix is on a drive that isn't connected says so instead of starting without its saves. It can be edited meanwhile.
- **Saves aren't put back under a game that was started from the menu.**
- **Files with names that can't be read are named**, instead of Vessel ending or doing nothing.

## 8.2.8 (30 December 2026)
### Control center
- **Record starts on the whole screen, and remembers.** The Record tile (and `monolith record-menu`) asked for an area each time. It starts on the whole screen now: Enter records it. Pick Area instead and the next recording starts on an area, until you pick Screen again; the tile says which. Screenshots are as they were, and `monolith record region` is always an area.
- **A new song's colours come in smoothly.** The Media page takes its colours from the cover: at the next song the card's tint, the buttons, the bars, the record and the waves behind it jumped to the new ones. They go over to them now, in a little under a second (at once with animations off). In the older layout the blurred cover behind the whole page comes in over the one before as well.
- **A big record rolls over the player card when the song changes** (the Vinyl look: Settings → Bar → Now playing → Look). What it has passed is the new song: Next rolls to the right, Back to the left. Skip through songs and it stays on the sleeve and spins, faster with each press, the cover you're on in its middle; stop, and it rolls off. With Animations off the new song is simply there.
- **The record is wound back when a song starts over.** Press back to restart the song, or let it play again: the record spins backwards for a second and then plays on, everywhere there is one (the player card and the bar with the Record look, Controls, the Media page, the record widget, the lock screen). Not with Reduce motion on.
- With no song on, the control center only says so: the line under it ("Play something and it shows up here") is gone from Controls, the Media page and the song cards, and in the two newer layouts Controls and the Media page have their words in the middle of the card.
- **Memory as a percentage in the two newer layouts** (#122): Overview's "This PC" shows it as it does the processor, with the amount under it, and so does the dial on the Monitor page.
### Frame and Liquid Glass
- **A see-through Frame is see-through all round.** Bar → Background → See-through cleared the bar alone: the sides, the corners, the dock and the menus that come out of the Frame stayed solid. They're one piece again, with what's behind them blurred, or frosted under Liquid Glass.
- **The curves where the island bar meets the screen's edge are glass too** (Liquid Glass on Bedrock): they were clear beside a frosted bar.
- **Liquid Glass shows a fullscreen window while its workspace slides past.** With a menu open over it, the glass showed only the wallpaper until the slide was over (Bedrock).
- **One menu turning into another, to or from glass**: the new menu's glass was there from the start, a pale box beside the one on its way, and a dark band stood round Settings as it arrived. The glass goes with the box now and comes in as the menu does.
- **Shadows begin right at the edge of what casts them.** On a light wallpaper a pale line two or three pixels wide stood between a menu, the dock or a card and its shadow, widest at the corners. The shadow is cut along the very shape now, its eased corners too.
- **A notification out of the bar is one piece with it.** With a see-through bar, the bar's bright lower edge ran on across the top of the notification, and what was behind the notification showed sharp through it. The bar's glass goes on in it now, frosted the same, with no line between them, and it keeps that while you drag it. Dragged to the end of the bar it stops before the bar's round corner: the outline broke in two there. On a quick drag the outline no longer comes apart and the shadow follows the card. The bar's shadow no longer shows through it either, in every style.
- **Notifications over a fullscreen window stand by themselves.** The bar is out of sight under the window, and they still hung from it, curves and all, with nothing there. They are cards of their own near the top now, and join the bar again when the window leaves fullscreen.
- **Liquid Glass menus no longer flash as they open.** On Bedrock the whole pane of glass often stood there for one frame before the menu's opening animation began.
### DriftWM
- **Monolith's fixes for DriftWM fit DriftWM 0.25.** Where Monolith builds DriftWM itself, its fixes no longer went on the new version, and without them DriftWM closes an app that gets too many mouse movements at once.
- `monolith doctor --report` says which version of the desktop runs, and what crashed in the last two days: a desktop that crashed left nothing in it before.
### Wallpaper menu
- **The Grid view scrolls smoothly**, with any number of wallpapers. The whole screen was drawn again for each step; now only the rows move, about twenty times quicker, and a wallpaper is drawn once when it comes into view. A hovered wallpaper's video sends its own card, not the whole menu.
- The Wallpaper Engine tab scrolled a third of the way at each turn of the wheel and stopped there. Scrolling takes the same time on every screen now, 60 Hz or 240.
### niri
- **Monolith's niri patches fit niri 26.12** (minimise buttons, dragging across screens and to an edge, HDMI scaling). Two of the five no longer fitted it, and the build stops at the first that doesn't: after the update to 26.12 all of them were gone. The same patches still fit 26.04. This update builds niri with them again.
- **A patch that doesn't fit a new niri no longer takes the others with it.** The installer tries each one on that version's source before the long build, leaves out only what doesn't fit, and says which that is.
### Chisel
- **Chisel is an app of its own.** The autoclicker isn't part of Monolith's shell any more: it's a program you install and remove like Strata and Vessel (Settings → Apps → Extras, or `monolith chisel install` and `monolith chisel remove`), with a window of its own in your taskbar and your app menu. If you used the one that was built in, the update installs the app once and carries what you had set (the time between clicks, the button, the place, the key) over to it. Its key works on every desktop Monolith runs on, and `monolith clicker toggle` in a shortcut you made keeps working.
### Memory
- **Monolith gives back what Settings used ten seconds after you close it.** It kept the pages' pictures for two minutes, about 30 MB after a look through Settings and more on a big screen, and part of that stayed in its keeping until something else freed memory. Opened again within ten seconds, Settings is there at once as before; later its first picture is made again, as the first time.
- **Desktop widgets keep only the buffers they're drawn with.** A widget's buffers grew whenever the screen was busy for a moment (a menu opening over it) and never got smaller: a Visualiser across a 1440p screen held 18 MB where 9 do. They're back to what's needed half a minute later. Nothing is drawn differently, or less often.
- What some styles lay on menus (Manga's tone, Frutiger Aero's gloss) is handed back to the system when it's let go, not only set free inside Monolith.
### Bedrock
- **A graphics card that runs out of memory doesn't log you out any more.** A game or a program that filled the card's memory made the driver refuse Bedrock's drawing and then stop Bedrock itself: every open app gone, the login screen there. Bedrock now asks the driver to tell it, sets its drawing up anew and draws every screen again; a window's picture is back as soon as its app draws. Memory still full: it tries again, a little later each time.
- **A game that hangs the graphics card for a moment doesn't log you out any more.** Bedrock ended itself when it couldn't draw for ten seconds, whatever the reason: and ten seconds is how long the system itself gives a hung graphics card before it resets it. So a game that froze the card, screens slow to come back after sleep, or a disk or memory held up for a while ended the session with every open app, though it would have carried on a moment later. Now Bedrock looks at what it is waiting for: for the system (the graphics driver, a disk) it waits two minutes, and only a real deadlock inside Bedrock is given up on after half a minute. When it is an X11 app's side that hangs, only that side is ended, not the session.
- **A screen that refuses its pictures for a while doesn't end the session either.** Ten seconds of refused pictures on every screen (the card's memory full, a monitor that takes long to wake, a driver in trouble after sleep) and Bedrock stopped on purpose. It keeps trying now, every five seconds once it has taken long, for as long as it takes.
- **A bug in Bedrock closes one app, not the session.** A mistake in Bedrock while it handled one app's request ended everything that was open. Now only that app is closed and the rest goes on; a mistake in Bedrock's own drawing sets the screens up again and goes on too. Only when it keeps happening (five times in half a minute) does Bedrock end, as before.
- **When Bedrock does stop, it says so and keeps the evidence.** After some kinds of stop the login screen just came back with nothing said, and the log was gone two logins later. Every stop is now told on the screen, and the end of its log is kept in `~/.local/state/bedrock/stopped` (the ten newest) to send with a report.
- **Safe mode starts.** When Bedrock can't start with the graphics card it tries once more drawn by the processor, so there is a desktop to fix things from. That second try stopped with an error of its own on nearly every graphics card, and the login screen just came back. It works now.
- **A hung fullscreen game doesn't leave you with nothing.** Ctrl+Alt+F3 (another console) works over a game that asked for every key, as it does over the lock screen. Before, every key went to the game that had stopped answering, and the PC looked frozen.
- **A click on another window after an X11 app's menu had closed gives that window the keyboard**, at the first click, not the second. And when you switch away (Alt+Tab, a workspace) from an X11 app that holds the keyboard, a remote desktop or a virtual machine, what you type goes to the window you chose.
- **An X11 app can't take the keyboard while the screen is locked.** One that did got what was typed, and the screen couldn't be unlocked while it held on.
- A pointer picture larger than it says (shown through a cut-out, or with rows longer than the pointer's own) wrote past the end of the pointer's memory: an app could end the session with it. And one mistake of Bedrock's while it read an app's picture no longer breaks every other app's pictures after it.
- Dragging over an X11 window while the X11 server is stuck can't hold up the whole desktop.
- A program that sent Bedrock a flood of very short commands froze every screen for seconds (a megabyte of them: nearly five seconds; now a hundredth of one).
- **A mistake that was caught could still end the session a moment later.** Bedrock goes on after one (an app closed, a moment lost), but whatever it held locked just then stayed marked as broken, and each later use of it was a mistake of its own: at every move of the mouse, every key or every frame, five in a row, and back to the login screen. Such a lock is simply used again now.
- After such a caught mistake a monitor could stay frozen on its last picture, and the look Bedrock takes at the screens every few seconds could stop: whatever else was due at that moment was dropped with it. All of it is set going again.
- **A monitor that stood still while everything else went on.** When the graphics driver never said that a picture had reached the screen (after a driver hiccup or a card that was reset), Bedrock waited for that word for good: the monitor kept its last picture until you switched it off and on. After three seconds the picture is taken as shown and the screen is drawn again.
- **A laptop's own screen that is switched off in the settings** (it stands beside a monitor) left you with no picture at all once the monitor was unplugged, or when the laptop was started away from its dock, and with no way to switch it back on. It comes on while no other screen is there and goes off again when one is; your setting stays as it is.
- A TV or monitor that is slow to wake no longer makes every screen go dark for a moment (that second look is for the first half minute of a session, when the login screen may still hold the screens).
- A graphics driver that shows no picture at all: on a slow computer the second try and safe mode could be skipped, so the login screen simply came back. They're tried now.
- After you dropped something from an X11 app onto an app that didn't take it at once, clicks in X11 apps and games could do nothing for up to a quarter of a minute.
- Pasting from an X11 app that hangs no longer leaves something behind with every try, and Bedrock lets go of the records of apps asking to come forward (they stayed for the whole session).
- Desktop mode: looking up the title bars' font can't freeze the desktop any more (it waited for as long as the font system took, which with fonts on a network drive can be for ever).
- Something dropped from an X11 app onto an app that never reads it no longer leaves a piece of Bedrock waiting for the rest of the session, and screen tools (wlr-randr and the like) no longer leave a record behind with every run.
- The graphics card taken away while another is still there (a driver loaded anew, a dock), the seat service started anew, and a pointer picture the card couldn't take ended the session: they're waited out or skipped.
- **One badly behaved app can't end your whole session.** Six ways it could: a layer placed above itself, a window or a layer with a size, place or scale far out of range, a program that closed while it was connecting, a colour for the title bars that isn't letters and digits, and more programs open than Bedrock had room for (it takes more room now, and the apps it starts get the usual amount).
- **X11 apps on a screen scaled by a fraction: their menus opened in the wrong place.** At 150 % a menu that belongs at 400 came up at 600: every right-click menu and drop-down. 100 % and 200 % were right.
- Desktop mode: an X11 window that says it has no smallest or largest size (or the largest there is) collapsed when you dragged its edge.
### Strata
- **Compressed files are known by what's in them, not by their name**: one with the wrong ending, or none, opens.
- **Copies keep more**: a folder's dates, a file's extra attributes, and the empty stretches of a sparse file (a disk image stays as small as it was).
- **Put back** from the bin works onto another drive.
- A copy of a folder beside itself is numbered as folders are ("name 2"), not as a file with an ending.
- **One file that can't be read or written no longer stops the whole job.** A copy, moving to the trash, deleting, emptying the trash, putting back and Undo ended at the first thing that failed, and what came after it was left undone (an Undo was used up with it). The rest goes on now, and what couldn't be done is said at the end.
- **One broken archive, song or picture no longer stops the ones after it** when you unpack several archives, change what kind they are, convert several files or a whole folder, or install several fonts.
- A folder in the trash that nothing may be taken out of (Go's downloads are such) can be emptied out of it.
### Fixed
- **On a narrow screen the workspaces ran into the music player on the bar.** The bar makes room by shortening the song's title, but only a long title was shortened: with a short one the two overlapped. Any title gives way now, down to none at all.
- **The weather said "-0°"** a little under zero: the bar, the widgets and the lock screen.
- **Without a connection the weather went on showing how it was when the connection was lost**, for days. It goes by the forecast for the present hour now, and after a day it says nothing.
- **Two of the lock screen designs took over a second to show on a very large screen** (Porthole, Tuner): the wallpaper was read twice for them. It's read once now, and large wallpapers are made ready on several processor cores.
- **The back button did nothing on the first song of a list** (and wherever else a player has no song before this one): it starts the song over now, on the bar, in the player card, Controls, the Media page, the widgets, the Dock's player and the lock screen.
- **Settings opens faster.** With Islands, its look out of the box, a page was drawn three times over for its first picture, to find out how tall its pieces are: that's remembered now. And the forest behind it is drawn on several processor cores.
- In the widget editor an icon or a word could stand a pixel off for a moment while a widget was sized.
- The Material clock's shadow was cut off at the foot of its widget, and the clock stood a little low in it.
- Wi-Fi with a login (802.1X): a login that was refused left the old saved one changed, and a connection to the system open for good.
- The shell stopped at a screen scale of 2 with some widths of the menu tabs (their row was a pixel too wide for its scale), at a graphics card's name cut short, and at a line of keys in niri's config with its brackets the wrong way round (the keys menu).
- A terminal widget: wide letters (Chinese, emoji) put in, taken out or cut by the edge never leave half a letter behind, and scrolled back while more is written, the same lines stay in view.
- A cursor theme packed as .tar.zst installs on a Python without zstd, and an archive with a link pointing outside its folder is refused.
- `monolith msg debug mem` says what the shell's memory is used for, as the help for reports asks.
- Numbers typed by hand into the settings file that make no sense (a gap of a billion) are held to what can be drawn.

## 8.2.7 (30 December 2026)
### Control center
- **Two new layouts for the control center, designed anew**, after a design by Alexbyxd (#120): Settings → Menus & launcher → Control center. **List at the side** has its eight pages by name down the left, **List on top** has them along the top. Every page is in the one menu, Calendar, Network, Media and Wellbeing too, and the list stays where it is while the page slides over to the next, card by card. The wheel over the list goes through the pages, and so do Tab, Shift+Tab and the numbers; type and the list shows only the pages of that name. Classic, as it always was, is still what you get until you pick another.
- **What's on their pages**: **Controls** has you, the time and the power buttons, nine buttons with their name and state, your speakers, microphone and brightness as tall sliders you drag up and down, the weather with the next days and its sky (a turning moon or sun, stars, clouds, rain or snow; the pin shows the place for three seconds), and the song with its record out of the cover, a line you can drag, its sound and the words being sung, each one lighting up as it's sung. **Overview** is the weather, the month, your clipboard as tiles that look like what you copied (a click copies it again) and this computer, its CPU and memory as water in two glass tanks. **Monitor** has the processor as a chip with a column for each thread, the graphics card, memory and temperature over the last minute, every disk, and how quick the internet answers. **Network** shows how good the signal is, with a Connect button on each network, and everything on it glides when you switch, join or look again, Ethernet and Bluetooth too. **Media** has the song with its record sliding out of the cover, waves that roll with the sound off the card's edges, and the equaliser, sound, apps and lyrics under it. **Wellbeing** has your day hour by hour, and once it knows a few of your days, about how much more to expect. **Day / Week** on it is back: the week a bar a day with its hours beside the apps (click a day to open it), and in Week a map of when you were at the screen, a square an hour, with the whole week's apps.
- Each can be made calmer or changed there: how wide the list is, sliding or fading from page to page, which side the song is on, and plain bars in place of the chip, the glass tanks and the waves. With Animations off nothing moves.
### Clipboard
- **Pictures in the clipboard menu are pictures now**, side by side in their own shape with their name under them, not a small square in a row. Text stays as it was. A click copies a picture again, the X on it takes it out, the pin keeps it. All of them show as you scroll, not only the newest 24. The control center's clipboard has the X too.
- The clipboard menu is wider and a little shorter, so more fits beside each other. **The X at its top right clears the whole history**: press it twice, the first time it asks. What you pinned stays.
### Styles and widgets
- **Dark Aero, a new style:** Frutiger Aero in black glass. True black in dark mode, charcoal with a band of light across it in light mode, silver edges and a little cyan. It's the third piece of the Frutiger / Aqua card in Settings → Look → Style & colours. Strata and Vessel wear it too. Light rays and floating bubbles are off until you turn them on under the style's own settings.
- **Four new looks for the widgets:** **Frutiger Aero** (a blue sky, clouds and glossy hills), **Aqua Aero** (the sea floor, seaweed, bubbles and a fish), **Dark Aero** and **Paper** (ink, fine rules and pen strokes on a cream sheet). Clock, date, weather, music, visualiser, calendar, system usage, CPU, memory, temperature, disk, battery, GitHub, notes, text, picture, you, greeting, notifications, screen time, and the lock screen's fingerprint. Picking the style gives your widgets its look and leaving it gives them theirs back; or pick one by hand in any style (right-click the desktop → Edit widgets). Levels flow, or are drawn stroke by stroke, to each new reading.
- **A tilted widget's sides are smooth.** They had steps like a staircase, whatever its look, on the desktop, the lock screen and in the editor.
- The music widget in these looks (and in Manga with Wavy lines off) is drawn only as often as its knob is seen to move, about ten times a second instead of 60.
- Fixed: a widget drawn again and again (a clock's seconds, a song playing) could keep some of its words in the old language or font after you changed it.
### Music
- **A song's line runs back to the start** when you press the back button (or another song begins) instead of jumping there, and the times with it. Everywhere the song shows: the widgets, the bar, the dock, the menus and the lock screen.
- **The record slows down to a stop when you pause, and gets up to speed when you play**, as a real one does: the record widget (the lock screen's too) and the one on the Media page. Pressed again while it's still slowing down, it goes on from there.
- **The visualizers sink slowly when you pause**, in the time the record takes to stop, instead of dropping at once: the dots round the record, the Visualiser widget, the bars behind the music card, the bar's, the dock's and the lock screen's. Played again on their way down, they pick up from there. With Animations off they drop quickly, as before.
### Settings
- **Clean up** (Settings → Updates & about) says what can really be cleaned. It counted everything there is: all Flatpak runtimes instead of the unused ones, every source download though those of installed packages are kept, so the numbers stayed after you had cleaned it all. With nothing left it says so, without a Clean… button. It looks again by itself when a cleaning is over; Check again is at the top right of the list now, and you see it looking.
- **Cross** (Settings → Appearance → Settings window): the wheel or a touchpad over the row of icons on top opens the next part, as the arrow keys do. With Liquid glass it's real glass: what's behind the window shows through, bent and frosted. It had a picture of the wallpaper there instead. The list of pages is further to the left, so the page itself is wider, and the clock is in the corner.
### Network
- **Your addresses are dots until you want to see them.** In the network menu, Address, Gateway, DNS, MAC and IPv6 each have an eye in their box: press it to see that one, again to hide it. Hidden again each time the menu opens. A click on the box still copies the address, seen or not. The control center's Network page has the same eye beside your address.
- Fixed: MAC and IPv6 showed only their first two or four letters, and that's what a click copied. A long IPv6 address stands on two lines now.
### Chisel
- **Update and Remove on its card** (Settings → Apps → Extras → Monolith's apps), as Strata and Vessel have them. Remove takes Chisel out of the launcher, the desktop's menu and your shortcuts, and Install has it back at once with its settings and its key. It's a part of Monolith, so Update looks for a new Monolith and says when there's none. In a terminal: `monolith chisel remove` and `monolith chisel install`.
- Chisel for other desktops is public: [github.com/apolloKapa/chisel](https://github.com/apolloKapa/chisel).
- **A single key can start and stop it**, such as Z. Hotkey setting, then the key: Start and Stop say it, "Start (Z)". It's Chisel's only while Chisel is open, minimised or clicking; closed, Z is a Z everywhere again. While you type a number in Chisel, a digit that is the key goes into the number. Keys with Super, Ctrl or Alt work at all times, as before.
- **It can be minimised.** With Desktop mode's taskbar, or a dock that shows open apps, Chisel is on it with its logo as an app is: the new button beside the X puts it away, a click on its icon brings it back or puts it away, and a right click has Close window. It goes on clicking meanwhile, and its key works.
### Fixed
- **Monolith stopped each time you opened Settings, and started in safe mode after the third**, on Hyprland with Settings opening as an app window (#121). Nothing changed in safe mode is kept, so there was no way out of it but a terminal.
- **Umbriel from before 29 October 2026: the installer said "the new config wasn't accepted" and left Monolith out of it.** It checked the config with an option those versions don't have (`--json`) and took their answer for a refusal. They're asked their own way now, and a real mistake in a config is said with its line.
- **The bar went half off the screen when you changed the screen's scale**, and stayed so until Monolith was started again. It takes its new width at once now.
- **Settings and the bar are one piece when Settings comes out of the bar.** There was a seam between them and Settings had a colour of its own, most of all in Manga: a black line or a pale row across the join, and Islands' grey picture ending straight at the white bar. The page runs into the bar's own colour now, in every look of Settings, on scaled screens too, and Index cards has the bar's colour all over.
- **Picking the start button's logo closed Settings and nothing changed**, on Bedrock with Liquid glass (#115). The page has about ninety logos, each on glass of its own, and the shell told Bedrock about all of them in one message, longer than a message may be: it was thrown out and had to start again. It says it in parts now, and leaves out what's scrolled away. Any other page with that much glass had the same.
- **The microphone on the bar showed as muted after every login** until you opened the sound menu, though it wasn't. The bar is there before the sound server is, took "no answer yet" for muted, and wasn't told when the answer came. It follows from the first answer on now, and when another microphone becomes the one in use.
- **No pointer on the login screen with some AMD cards** (seen on an RX 9070 XT, with the login screen on X11): clicks landed, but nothing was seen. The login screen draws the pointer itself there now. An update sets it up; `monolith login-theme` does it by hand. An X desktop of yours, and an xorg.conf you wrote, stay as they are.
- **Two screens lay over each other after a change of scale.** At 100 % instead of 150 % a laptop's screen is wider on the desktop, and the one beside it stayed where it was: the pointer was on both, and a screenshot had one laid over the other. The screens beside it move along now, also for another resolution or a turned screen, and no gap is left at a bigger scale. On Bedrock, and from Settings → Displays on niri, Hyprland, sway and Umbriel. Bedrock also puts screens right that were already kept over each other.
- **A notification that comes out of the bar takes the bar's outline with it.** The line ran straight across the card's top, and the edges of windows behind it ended at nothing. It goes round the card now, as it does round a menu, also while you pull the card along the bar. With a see-through bar too, and with every bar style that has an outline.
- **A notification over an open menu** hung from a bar edge that isn't there while the menu is out, its two curves ending in the air. It's a card of its own a little under the bar then, with the outline all round, and slides back into the bar when the menu closes.
- **The Island bar at full length** was a little wider than the screen, so its right end was cut off, and switching to it from the Frame style left the bar looking as before.
- A notification on screen while you changed the bar's settings kept the old colour, and showed twice when it was pulled.
- **Title bars were cut off on a scaled screen**, on Bedrock (Desktop mode at 125 %, 150 % and so on): the title sat too far to the right, and the buttons were missing.
### Strata
- **Liquid glass is real glass in Strata too.** On Bedrock you see what's behind its window, bent at the edges and frosted as in the shell's menus, clear or tinted as you have it, and under its title bar as well. On desktops that can blur what's behind a window, Strata asks for that. It was only a see-through colour before. Bedrock needs a log out and in after the update for it; until then it's the blur.
- The right-click menu says Copy path, for several files Copy paths.
### Vessel
- **DWProton can keep itself up to date, as GE-Proton does.** Settings → Running Windows programs → Get new DWProton releases by themselves: Vessel looks when you turn it on, a little after it starts and every six hours, and installs the newest one when you don't have it. Off until you turn it on: each is about 340 MB to download and 1.4 GB on the disk, and the older ones stay until you delete them.
- New: **Newest DWProton** as the default Proton, or as one game's version, and Newest GE-Proton as a game's version too. The game starts with whichever is newest then, so it moves on by itself.
- **Minimise and close buttons of its own** in Desktop mode with title bars off (or with Vessel among the apps without one): there was no way to minimise it with the mouse.

## 8.2.6 (29 December 2026)
### Widgets
- New: **Terminal**, a widget that is a terminal on your desktop with a command of yours always running in it: btop, fastfetch, a log, cava, anything. Right-click the desktop → Edit widgets → Add widget → Terminal, then type the command in its settings. Without one it's your own shell, ready to type in. Click it to type (its cursor turns solid); the pointer and the wheel reach programs that use them; the wheel goes back through what a command wrote; Ctrl+Shift+V pastes. A command that ends leaves what it wrote (a click runs it again, and so does a new size) or runs again every so often, from 2 seconds to an hour. The letters size themselves so a program has the 80 by 24 it needs, or pick the size and the font; the colours follow your theme, a terminal's usual ones or one colour, and the card shows through a program's own background. A command runs only if you typed it on this computer: one that comes with a profile or a backup is shown with a button and waits for you, and themes shared with the community never carry the widget.
- Fixed: **a button of your own widget that runs a command did nothing for btop, fastfetch and everything else that lives in a terminal.** It was started without one and ended at once. Such a command opens in your terminal now (one that only prints something waits for Enter); under Command there's Where it runs, to always have a terminal or never a window. Your own shell's aliases and functions work too, and a command that isn't there says so in a notification.
### Settings
- New: **Plain** behind Islands' pieces. Settings → Look → Appearance → Settings window → Behind the pieces has the forest, the desert, nothing, and now Plain: your style's own menu background. Material's colour, Liquid glass's glass, Cyberpunk's panel with its cut corners and moving lines, each as every other menu of that style has it. Blur behind the pieces isn't offered there: nothing is behind them to blur.
- Fixed: **Settings stood still for a moment every three seconds.** Your picture (top right in Islands, and on the Bar page) was read from its file and made small again every three seconds, in the middle of drawing the window: 60 to 130 ms each time, on every page, for as long as Settings was open. It's read once, and again only when the file is another one or was changed.
- **Your profiles show their desktops big.** Settings → General → Profiles & backup → Your profiles: each profile's two previews (the desktop and the lock screen) lie side by side across the whole card, up to 640 wide each, with the name, the date and Switch / Update / Publish in a row under them. They were 192 wide beside the buttons, too small to tell one look from another.
- Fixed: with **Plain** behind the pieces and a style you see through (Liquid glass, or Transparency), the last piece of a page ended in a straight line above an empty band: the lowest 90 px of the window showed nothing of the page. The page is cut to the window's corners there, not by how solid the window is.
- Fixed: the first scroll down Look → Style & colours stopped for a tenth of a second when "From your wallpaper" came into view: the wallpaper was read right then. It's read ahead, from the moment the page opens.
- Settings draws faster, with not a pixel changed. Measured in Material with Islands over the forest, per picture: scrolling Style & colours 5.6 → 3.4 ms (its worst picture 137 → 21 ms), the pointer over its cards 5.0 → 3.2 ms, the pointer over the Bar page 5.4 → 3.1 ms, scrolling it 4.8 → 2.9 ms, scrolling General 4.1 → 2.1 ms. A 240 Hz screen leaves 4.2 ms for each. A piece's shadow is worked out once and kept, also while it scrolls, and isn't laid where the piece covers it; a style card's little preview is drawn once and laid from then on; the Bar page's pictures are copied row by row, only their round corners drawn; letters are found faster.
- A page that glides after a wheel's notch moves by whole pixels: its words stay sharp while it moves, and what was drawn for one picture serves the next. Where it comes to rest is where it did.
- Fixed: What's new (Updates & about) showed a commit's credit lines ("Co-Authored-By: …") as if they were a change. Such lines are left out.
### Fixed
- Arabic, Hebrew, Persian and Urdu read right everywhere, not only in the lyrics: a song's title in the bar, a notification, a window's or an app's name came out backwards with every letter standing alone. The words stand where they're read, Arabic's letters are joined, and a name too long for its place keeps its beginning.
- Frutiger Aero: cards, buttons and Settings' pieces had a light rim that didn't follow their corners: squarer than the card, standing out past it as a pale crescent at each corner, the more the higher Roundness was set. The gloss measured its own corner, a plain round one without Roundness; it takes the card's now, continuous corners too.
- Index cards under Liquid glass: the open tab was a solid block standing on a see-through card. It's glass like the card it runs into (#118).
- Making a widget: holding the scroll bar of the settings at the side made the whole panel go away for as long as it was held, the bar with it. It stays (an open list's scroll bar too) (#119).

### Liquid glass
- Settings under Liquid glass draws much faster, with not a pixel changed: a picture while you hover takes about 30 % less time, the shortcuts page scrolls in less than half of what it took, and a page's first picture comes in half the time. The light on a glass card's rim was worked out again for every card of every picture once the window was big (the place it's kept in was too small for a large Settings window, and forgot each card as the next came); it's kept for as long as the page shows it now. That light is worked out once for each depth of a straight edge, not for every pixel of it, and laid without a call into the maths library for each pixel. And the soft shadow under a solid piece isn't drawn where the piece covers it.
- **Scrolling Settings under Liquid glass takes about 40 % less of the processor**, with not a pixel changed. Measured with a Settings window on a 2560x1440 screen: a scrolled picture of Look → Style & colours took 5.4 ms and takes 3.2, one of General 3.4 and 2.2 (a 240 Hz screen leaves 4.2 ms for each, so it kept up with neither that page nor a busy desktop before). Every glass card's rim was worked out pixel by pixel for each picture of the page, two fifths of the time; it's kept, one for each tint, and copied in. Every colour theme's whole list of colours was copied for each picture; the index cards' tabs and each theme card's little picture were drawn from scratch each time, and are kept now and used where what's under them is the very same.
- Settings gives memory back once it's closed: the drawing behind Islands' pieces and the light on its glass cards stayed for good (about 6 MB with a middle-sized window, more with a big one). The light goes ten seconds after it's closed, the drawing two minutes after (opened again sooner, Settings is there at once: drawing it is most of what its first picture takes); never while it's open.

### Bedrock
- New: **Real resolution for games**. On a scaled screen (a 2560x1600 laptop screen at 150 %) a game or any other X11 app was told the screen is 1707x1067, drew at that and was stretched: blurred, with no way to pick the screen's own resolution. Settings → Display → Real resolution for games tells them the real size, so they draw sharp, one pixel to one. They're told the scale as well (Xft.dpi, the pointer's size), so text in GTK, Qt and Wine apps stays as big as it was; a few old X11 apps that read neither get small, which is why it's a switch and off until you turn it on. For apps opened after the change. With screens at different scales the biggest one counts.
- NVIDIA: Bedrock held near a gigabyte of memory with NVIDIA's own driver, which keeps the memory of every buffer that was let go in a pool of its own. The driver has a switch against that, one small file by a program's name: Bedrock writes it for itself the first time it starts on such a card (`~/.nv/nvidia-application-profiles-rc.d/50-bedrock-free-buffer-pool`; put `{}` in it to turn it off for good). In use from the login after that one. `bedrock ipc mem` names the graphics driver now.
- Fixed: `bedrock` typed in a terminal ended screen sharing for the whole desktop until the next login. With no argument it opens a second Bedrock in a window, and that one acted like a new login: it told your session that the display was its own, and stopped the programs that share your screen. When you closed the window, nothing could find your screens any more ("no screens" in Discord, OBS and browsers). The same happened to any other desktop you tried Bedrock in a window on. A Bedrock in a window is a guest now: it leaves your session's names and its screen-sharing programs alone, and doesn't start your startup apps a second time.
- Fixed: **Bedrock ended with "Lost track of cursor device: Cannot allocate memory" during a screen share** (a user's log: ten minutes into a share, back at the login screen). For every frame a share took, Bedrock made a picture of the whole screen on the graphics card and a buffer to read it back with, and let both go after it: 30 MB for a 1440p screen, forty to fifty times a second. A driver that keeps what's let go in a pool of its own (NVIDIA's) grew with each of them until the card had no memory left, and the first thing that needed some, the pointer's picture, ended the session. One picture and one buffer are used again for every frame now, and let go two seconds after the share ends.
- And if the pointer's picture can't be written for any reason, Bedrock no longer stops: the pointer is drawn with the rest of the screen, and its own layer is tried again later.
- Fixed: Bedrock stopped, and you were back at the login screen, when a program died while its window had the keyboard and its window was newer than what it was drawn on, as a game that crashed and was started again can be. Bedrock told the dying program that its window lost the keyboard, and the library that carries such messages gave up on a program already half gone ("called `Result::unwrap()` on an `Err` value: InvalidId" at the end of `bedrock.log`). Such a message is dropped now. It was in every Bedrock so far.

## 8.2.5 (28 December 2026)
### A widget of your own
- New: make your own widgets, without code. The workbench puts one big in the middle of the screen, and you build it from pieces: text, icons, pictures, shapes, rings, bars, graphs and buttons. Drag a piece, pull its edges (they catch on the widget and on the other pieces), put it over or under the others, hide it, copy it, and undo any of it with Ctrl+Z. It stays smooth with a big widget full of pieces: only what you move is drawn again.
- Each piece shows what you like: the time, a countdown, the processor, memory and temperatures, the battery, the song, the weather, your notifications and more, or words of yours with any of it in between ("CPU {cpu} at {cpuTemp}"). Font, size, colours that blend, outline, angle, opacity: all of it is yours, and what you leave alone follows your colours and style.
- A piece can do something when it's pressed: play or skip the song, open an app, a link or one of Monolith's menus, lock the screen, or run a command.
- And it can change by itself: red once the processor passes 80 degrees, there only while a song plays, or only at night.
- It begins with something ready-made if you want (a clock with weather, a player, your computer, a countdown, buttons), or with nothing. It's in Settings → Desktop → A widget of your own, in the widget editor under Your own, and at `monolith widgets make`. On the lock screen such a widget shows, but nothing on it can be pressed. A theme you share leaves it out.
### Settings, a new look
- New: Islands. Settings is loose pieces over a drawn forest: along the top the groups (General, Look, Desktop, Hardware, Sound & alerts, Tools, Apps), the parts of the open one and its pages, and under it every group of a page on a piece of its own, in two columns. The forest takes a hint of your colours, and the pieces follow your style, Roundness and opacity. It's what Settings opens as unless you picked another look: Settings → Look → Appearance → Settings window. Pages on top is gone; if you had it, you get Islands.
- Islands is yours to change, right under Settings window: **Behind the pieces** (the forest, a desert at night, or nothing: only the pieces, floating over your desktop), **How solid the pieces are** (from solid to invisible, where only the words and buttons are left) and **Blur behind the pieces** (the drawing, or with nothing behind them your desktop, goes soft behind each piece).
- **The sky behind the pieces can move.** With the desert, **Desert sky** gives you stars that shine and dim, and now and then one that falls. With the forest, **Forest sky** has the same stars, or rain falling in front of the trees. They sit right under Behind the pieces, and nothing moves until you pick one. It goes on while you hold the window and carry it around. It's light on your computer too: only the spots that change are drawn, and it stands still with animations off.
- Four other ways to lay Settings out, picked from small pictures in Settings → Look → Appearance → Settings window: **Index cards** (a box of cards: a tab brings its row to the front, the open card stands out a tone lighter than the tabs behind it), **List at the side** (as it was), **Terminal** (three framed boxes, `[x]` for a switch, bars of blocks for a number, a page by its number, `/` to search, `r` as it came, `u` undo, `q` closes) and **Cross** (parts go sideways and pages down, as on a game console, over your wallpaper, and the arrow keys do all of it).
- The forest and the desert aren't only for Islands: with any of the others, **Behind it** puts one of them there, with the same moving stars or rain, and **How solid it is** and **Blur the background** say how much of it you see. Until you pick one, each keeps what it has of its own.
- With Terminal and Index cards one more button there gives the whole shell the style that goes with it (Terminal, Paper). The layout never changes your style by itself.
- New: Settings can be an app of its own (#114). Settings → Look → Appearance → Settings window → **Opens as**: Menu, as it was, or **App window**. As an app it's in Alt+Tab and the dock, tiles, floats and goes fullscreen like any window, stays while you open other menus, and closes when you close it. Its key brings it to the front, and pressed again closes it. Drag it by its empty top, size it by its sides.
- New: your desktop is the menu. `monolith point` puts a label on your bar, dock, mini bars, widgets, windows and the rest, right where they are on your screen, also when one is off or hidden, with the other parts of Settings down one side. Press one (or the thing itself), or type to search, and Settings opens there. For a key of your own: Settings → Tools → Keyboard shortcuts → Monolith shortcut, "Settings from your desktop". Try it with Show in Settings → Look → Appearance → Settings window.
- Settings is sorted anew, so things are where you'd look for them: **Updates & system** (updates, the system check, this computer, other desktops), **Lock & login** (the lock screen, when you're away and the login screen, each its own page), the start button's logo beside the power button in Bar, the terminal app in Default apps, the terminal greeting in Terminal, the shutdown animation under its own heading, and window corners beside the gaps. The search finds everything under its old name.
- Settings works by the keyboard alone, in every look: up and down go from setting to setting, left and right change it, Enter does what a click does (and picks from an open list), Tab turns to the next page (Ctrl+Tab to the next part), Page Up and Page Down go through a long one.
- Fixed: System check said "0 things looked at, 499561 h ago" while it was still looking for the first time.
- Fixed: after a click in Settings' search box, the rain, the stars and Cyberpunk's lines behind Settings stood still, and moved only when you did something. They were part of a picture of the page that search keeps ready.
- Settings is lighter to draw, with not a pixel changed: what it copied whole for every picture (the window without its page, for the cut where a page scrolls under its head) is a hundred rows now, and the memory for it is kept and used again. A moving sky, the pointer over the rows, scrolling and turning pages all take less of the processor. On Bedrock the Displays page opens without a script it didn't need.
- Settings' search knows your language: it finds a setting by the name you see ("Schatten", "σκιά") as well as by its English one, accents or not. A setting that isn't on its page at the moment, because it goes with another one that's off, says so in the list. Enter closes the list and shows what was found.
- The colour picker has square corners in styles without round ones, and offers each colour once. The font preview and the icon packs' pictures stay inside their cards on narrow pages and with wide fonts.
- Page and group names in Settings are translated in all 17 languages.
- Updates & about begins with what you came for: whether Monolith is up to date, big and across the top, beside a badge that turns slowly. While it looks, its tick bends into an arrow that goes round, slows down and bends back into the tick (with Reduce motion or Animations off nothing moves). System check begins the same way. A long line there no longer runs into its button.
- Tidier pages: a page's main switch goes across the top, words about a page no longer run into what's beside them, no more boxes in boxes, and choices too wide for a column are a list.
- Another layout for Settings, or something else behind Islands, opens in a soft circle out of the place you press, over the one before (with Reduce motion it fades).
- Fixed: a held slider ran behind your hand, by seconds with a fast mouse. It's where your hand is now, and what it changes follows.
- Fixed: System check said "Looking…" for good when its command couldn't run. It says so now.
- Settings, AppImages and Clips can be made bigger or smaller: drag a corner or a side, and the window stays that size. What's in it rearranges as you drag, also while it hangs out of the bar. A double click on a corner puts it back; all three at once: Settings → Look → Appearance → Settings window → **Size of the windows**.
- Settings → Apps → Apps & startup → Default apps: the Terminal app clears and comes back with the others when you refresh.
- The wallpaper transition that takes another one each time is called Shuffle.
### Chisel, an autoclicker
- New: Chisel, an autoclicker of Monolith's own (`monolith chisel`, or "Chisel" or "autoclicker" in the launcher). Its window is drawn by the shell itself, so it follows your style, colours, Roundness, Transparency, font and language like every other part, and floats over everything. It takes the keyboard only while you type a number or set its key. Hold it anywhere that isn't a button to move it; it remembers where you put it.
- **Click interval**: the time between two clicks in hours, minutes, seconds and milliseconds, typed or turned with the wheel, down to one millisecond. **Uneven timing** makes each gap a little shorter or longer, as a hand does.
- **Click options** and **Click repeat**: the left, middle or right button, as single clicks, double clicks or the button held down, until you stop it or for as many clicks as you say. **Start after** counts down first.
- **Cursor position**: it clicks where the pointer is, or at a place you pick on the screen (any of your screens; its X and Y can be typed too). At a picked place the pointer is put back with every click, so it asks for a hotkey first: that's how you stop it.
- Started from its window to click where the pointer is, it counts down three seconds, so you can put the pointer there. While it clicks, only its Stop button takes the mouse: the clicks go through the rest of the window.
- **Hotkey setting** gives it a key in the window itself: press the keys, done. It starts and stops it with the window shut too, and is said on Start and Stop. A key another shortcut has is never taken. It's in Settings → Tools → Keyboard shortcuts → Monolith as well ("Chisel (autoclicker): start or stop"). A small pop-up says when it goes on and off.
- It stops when the screen locks. It works on every desktop that lets programs click (Hyprland, niri, sway, mango and the like), and through the kernel's own input where that is open to you (as with Steam installed; there it can't click at a picked place).
- It can sit in the desktop's right-click menu too (Settings → Desktop → Right-click menu: Chisel).
- Chisel has a logo and its own card (Settings → Apps → Extras → Monolith's apps), and its window moves: it opens and closes like your menus do, its lists fold out, numbers roll, Start and Stop turn into each other, and what you press gives a little.
### Lock screen
- Seven designs to choose from, next to the lock screen you arrange yourself (which stays as it is, and stays the one you get): Tuner (the day as a radio dial), Outline (the hour filled, the minutes an outline), Record (what's playing as a turning record, with its lyrics), Rail (a strip of tabs down the side: you, what came, the song, today, the weather), Dots (everything in lit dots, your password too), Porthole (the wallpaper sharp through a round window, a ring of ticks that fills as you type) and While you were away (which apps wrote to you, how many times and when: never what they said). Settings → General → Lock & login → Lock screen, as pictures of your own wallpaper and colours.
- Every design follows your style, colours, Roundness, Transparency and fonts, and every one can be changed: each of its parts has a switch right under the pictures (the time, the date, the weather, today's events, the three power buttons, battery and network, your picture, your name, the arrow button, the lyrics, the song and its buttons, what came, the fingerprint line, the seconds: only the ones the chosen design has are shown), Design size makes it bigger or smaller, Design across and Design down move it, and Your widgets on the design puts the widgets from Arrange the lock screen over it.
- Every design can be arranged by hand: Settings → General → Lock & login → Lock screen → Arrange the lock screen (or `monolith widgets lock`) shows the design you picked as it really looks, and you drag its parts where you want them, pull a corner to make one bigger or smaller, click one for its switches, take one away or bring it back with **Parts**, and add widgets of your own on top. Each design keeps its own arrangement, the pictures in Settings follow it, and Reset puts everything back.
- Arrange the lock screen stays in Settings with Each screen its own lock screen on (it was hidden with two screens).
- In every design: a wrong password shakes the box and says so, Caps Lock is told, a fingerprint works, the power buttons are held as before, and with several screens the password is asked on the one picked in Password box on while the others stay quiet. Record with nothing playing is your own lock screen until a song starts.
- A lock screen with something moving on it (a song's line, a turning record, a clock's hand) is lighter: only the boxes that changed are drawn again. Every piece touching a change used to be drawn whole, and what touched that one too.
- Very big digits and letters (a clock several hundred pixels tall) are round: their curves were cut for a small letter and showed corners.
- Every lock screen moves when you use it: buttons light up and give as you press them, play turns into pause, the arrow turns into an hourglass while your password is checked, and another song, another minute or a message fades in. In Rail, the highlight glides from part to part and its page turns into the next. With Animations off, all of it is at once.
- Record: the backdrop was the old one in places when a song began while the screen was locked.
### Login screen
- Six more designs, next to Plain, Orbit, Split, Poster, Card and Terminal (Plain stays the one you get): Everyone (a card for each account, yours in the middle), Where to? (pick the desktop first, each with a small picture of how it lays windows out), Monolith (a dark slab in a desert under the moon, the time and your password on it), Three panels (the time, you, and the desktops with the power buttons), Ticket (a boarding pass: from Login to your desktop, with a stub that tears off as you log in) and Plan (the screen as a technical drawing). Settings → General → Lock & login → Login screen → Design.
- Every choice of the login screen works in each of them (background, blur, shade, where it sits, clock, date, your own line, the password box's corners, your picture, accent, Press Enter for me, power buttons, session), and each design's own parts have switches right under the designs while it's picked: the other accounts and the line under a name; the question, the desktops' pictures and their lines; the desert and the moon, the slab, the line under the password; the dark ground and the words on the power buttons; the ticket's stub, barcode, dark band and small print; the plan's sheet, grid, frame and measuring lines.
- An update brings the designs' pictures along with their files (it copied the designs only).
- More to set on the login screen, each working in all twelve designs (Settings → General → Lock & login → Login screen):
  - **Size**: everything on it bigger or smaller, 70 to 130 %.
  - **Font**: a font for the login screen alone, by its name.
  - **Date's style**: written out, short (Sun 27 Dec), or in numbers as your language writes them.
  - **Typed characters**: dots, stars, squares, or nothing at all (not even how many you've typed).
  - **Your name**: your account's full name, or the name you log in with.
  - **Shade's colour** (the theme's, your accent, black), **Darker edges** and **Grain**, under Behind it.
  - **Coming in**: the clock, the password box and the corners arrive one after another, or are there at once.
  - **Clear when idle**: left alone for as long as you say, everything but the background fades away; a key or the mouse brings it back, and what you type goes into the password box as before.
  - **Sleep button**, **Restart button**, **Power off button**: each of the three on its own.
  - **Where the power buttons sit**: at the right, or in the middle along the bottom (#109).
- The six older designs got switches for their own parts too: Orbit's rings and second marks, Split's word and accent line, Poster's minutes in your accent, Card's line along the top, Terminal's screen lines and first line.
- Buttons on the login screen give a little when pressed, and the picture pops in when you change to another account.
- Left idle, a design with a scene of its own keeps it: the desert with its blank slab, the three panels, the drawing's sheet. Only what's written on them fades.
- Size: a design that fills the screen can get smaller but not bigger (Settings says how far each one goes), so nothing ever leaves the screen.
- Poster: its digits stay on the screen at any size.
- Settings' big preview of the login screen shows the shade's colour and the darker edges, and the sketches follow the size, the date's style, the typed characters and the power buttons you picked.
- Ryoku's login screen stayed after Ryoku was removed or replaced: its settings files are read after Monolith's and kept the last word, with its picture and its own program to show it. Left over a login screen that was Monolith's, or by a Ryoku that's gone, they are moved out of the way (copies kept beside sddm.conf.d as NAME.before-monolith) and Monolith's login screen takes their place: with an update, with an install whose Login screen switch is on, and with `monolith login-theme`.
### Bar
- Switching workspaces looks smooth: the lit mark sets off gently instead of at full speed and stays a small block with one whole number in it, the old one fading into the new (it was a long slab, empty till it stopped). Switching again while it's moving goes on from where it is instead of jumping.
- **A ring for the volume** (#100): Settings → Desktop → Bar → Modules → Sound → Ring around the icon. The volume as a ring round the sound icon, in your accent; with Volume number off, the ring alone.
- **Microphone**, a module of its own (#100): its level as a ring or a number, a click mutes it and again brings it back, the wheel changes its level. Drag it onto the bar in Settings → Desktop → Bar → Modules.
### Wi-Fi
- New: campus and office networks (WPA-Enterprise, eduroam). Networks that ask who you are had the same single password field as your home Wi-Fi, so there was no way in. Now you get a username, a password and the certificate to trust: your system's, a file from your school, or none (with a warning about what that means). What few schools need, another way of logging in or an anonymous outer name, is under More. Click the network's icon in the bar, then the network.
- A login that doesn't work says what's wrong when it can: the username or password, the certificate, the server's name, or another way of logging in. What you typed stays.
- A saved login that stopped working opens its form filled in, only the password is missing. Change login, under the network's arrow, does it whenever you like; if the new one doesn't work, the old one is kept.
- Fixed: after joining a network, the page said "Not connected" for some seconds more.

### Sound
- Your volume and microphone level come back as you left them (#113). The sound server saves a level only about a second after you change it, so one set right before you log out, restart or shut down was lost, and the one before it came back. Monolith writes it down at once and puts it back at the next start. A level changed on another desktop stays as it is there, and a microphone or an output found muted stays muted.
- **The equalizer is Monolith's own now, and light.** It ran through EasyEffects, a whole effects studio: over 100 MB of memory while it was on, and closed, it came back by itself. It runs on PipeWire's own filters now, some 4 MB, and nothing at all while it's off, which it is on a new computer until you turn it on. Your bands and preset stay as they are (Media → Equaliser), a band you drag is heard at once, and it follows whatever output is in use.
- EasyEffects isn't installed with Monolith any more, nor are its plugins. One you have stays, for its other effects: Monolith's preset is taken out of it once, so nothing is equalized twice. If you don't use it, you can remove it. The equalizer needs PipeWire with WirePlumber 0.5 or newer; its page says so where that's missing.
- Alpine: left/right balance does something now (its tool is in a package of its own, which the installer leaves out no more).
### Dock
- Fixed: with more than one screen, the app under the pointer lit up and grew in the dock of every screen. Now only in the one you're pointing at, and so do the start button, the player's buttons and the taskbar's apps.
- **Tinted, open in colour** (#108): Settings → Desktop → Dock → Icons. Every icon in shades of one colour, and the apps you have open in their own colours, so they stand out. No icon has a tile there.
### Notes
- A note in Quick access has a title you write yourself: the line at the top, beside the back arrow. A new note begins there, Enter goes on to the note, and a click (or Up from the note's very start) goes back to it. Without one the note goes by its first line, as before.
- A key held down goes on in the widget editor too: letters and Backspace where you type, the arrows, and undo.
- Notes (in Quick access and on the Control center's Tools page) are written in as in any text box (#111): a click puts the cursor where you press; a drag, Shift, a double or triple click or Ctrl+A selects; Ctrl+C, X and V copy, cut and paste, line breaks too; Ctrl+Z and Ctrl+Y undo and redo; Ctrl with Backspace, Delete or the arrows goes by whole words; Up, Down, Home and End go by the lines you see, a key held down repeats, and a long note scrolls.
- The back button's highlight in Quick access is whole again (it was cut off at the left).
- Pasting twice in quick succession pastes twice, in every text box.
- Notes in Quick access move: a note opens out of the list and goes back into it, letters come in as you type them, a saved note glows for a moment, and a new or deleted one finds its place smoothly.
- The Timer in Quick access too: its ring fills as you start it, the digits roll, Pause, Stop and the +minutes come in, and laps slide into the list. Pausing it no longer puts a second back on, and its Stop button has the right icon.
### Game mode
- The performance overlay and Keys on screen can wait for Game mode (#112): Settings → Tools → Gaming → Performance overlay (or Keys on screen) → Shown: Always, or While game mode is on. Switched on under While playing in the Control center they now wait for it; what you had on already stays on always.
### Cursors
- **More cursors** (#101), there from the start in Settings → Look → Appearance → Dark mode, font & icons → Cursor: Bibata Modern Ice, Layan, Layan White, Layan Border, WhiteSur and Future. They come with Monolith, as its icon pack does, so there's nothing to download; one your system has already isn't added twice. All GPL-3.0, unchanged, each with its license.
- **From a downloaded file**: a cursor theme as a site hands it out (.tar.gz, .tar.xz, .zip) is added without unpacking it yourself. This is the way for packs that are only on gnome-look.org, such as Future-cyan.
### Live wallpapers
- Less memory: about 55 MB less ordinary memory for a 1440p video on a Radeon card (more for 4K), with the same picture. The player's working pictures are kept as 16-bit whole numbers where the card can do that; as 16-bit fractions the driver held that much more beside the card's own memory.
- The wallpaper picker's Video shows only your own videos. Wallpaper Engine's have their own filter beside it. (With that one turned off in Settings → Wallpaper, they're in Video as before.)
- New: a Refresh button beside Add video and Open folder. The other filters have it at the end of the filter row, where an empty ring stood that nobody could guess the meaning of.
- Fixed: a wallpaper whose file was moved, for example out of Downloads, stood still after the next start with nothing said. The one with the same name in your wallpapers folder now takes over, and if there's none you're told once.

### Widgets
- New: **Duplicate**. A second one of a widget, with its look, size, turn and all its settings, a step beside the first: in the menu you get by right-clicking a widget, and while you arrange them by a right click too, on the copy button of the chosen widget's bar, and with Ctrl+D. Your own widgets too.
- Add widget: moving the pointer off the raised card onto the next one did nothing until it was well past the card's edge (the raised card kept the room it takes when it's raised). The next card rises as soon as the pointer is on what you see of it.
### Bedrock
- Switching desktops quickly, over one on the way to the next, slides cleanly. The windows of the one you passed stopped half way over the screen for a moment and then vanished. The desktops now move as one column, and turning back in the middle picks up from where they are.
- Tap to click on a touchpad works on Bedrock, and is on unless you switch it off. It was off, and its switch was hidden there. With it come the touchpad's natural scrolling and "Off while typing", and natural scrolling for the mouse: Settings → Hardware → Devices → Keyboard & mouse. The touchpad's settings now come right after the mouse's.
- Playing with two screens, a game could stop hearing its clicks and keys after a while (Geometry Dash). It hides the pointer while you play and doesn't hold it, so small moves took it over to the other screen without you seeing, and the clicks and the keyboard went there with it. In a fullscreen game that hides the pointer, it now stops at the edge of the game's screen. Push firmly and it still goes over, and in a menu that shows the pointer nothing changes.
- A Liquid glass menu (Settings, the control center, the app list) follows the pointer while you move it with Super and a drag. On Bedrock it stood where it was until you let go, and then jumped there: its new place was held back to go with a new picture, which Bedrock's own glass never needs.
- Sharing your screen while you play no longer makes everything lag. For each picture it gave, Bedrock waited for the graphics card, and a game keeps the card busy: with the card at about 75 % it stood still for a quarter of the time, up to 22 milliseconds at once, and every click and frame waited with it. It asks for the picture and fetches it when it's there now, and stands still no more than with nothing shared. Screenshots go the same way.
- The log says how long each picture of a screen share takes, and what it goes on.
- A click always goes to what is under the pointer at that moment. After the pointer had moved with a button held, or when a window opened, closed or let clicks through under a resting pointer, the next click could still go to what was there before.
- Smoother, in games most of all. Bedrock waited more than half of every frame before it drew, and on a 240 Hz screen that left it under two milliseconds: about one picture in ten reached the screen a refresh late (9 to 12 in 100 measured on a 240 Hz screen, 6 to 7 on a second one), which is the stutter niri and Hyprland don't have. It draws right after each refresh now, as they do: once per refresh, and never while the last picture is still on its way to the screen.
- A screen was looked at up to 2,000 times a second while anything moved on another screen, and apps were told to draw their next picture several times per refresh. Each screen is looked at once per refresh, and each app is told once.
- `bedrock msg repaint-delay N` (0 to 900, thousandths of a frame) sets how long Bedrock waits after a refresh before it draws, while it runs: 0 is the new way, 600 the old one. `BEDROCK_REPAINT_DELAY` sets it from the start. The frame log (`bedrock msg debug-frames`) also counts the pictures shown and the refreshes missed.
- Bedrock lets programs press the mouse's buttons, move it and turn its wheel (the virtual pointer other desktops have): Chisel, remote-desktop servers and tools like wlrctl work there. Not for sandboxed apps; a button such a program still holds when it closes is let go.
### Desktop icons
- An icon that ended up under a widget couldn't be taken hold of again: the widget lies over it and took the click. Icons no longer go under a widget: one dropped there lands in the nearest free place beside it, and one a widget is put over moves out by itself.
- The box you drag to select several icons has round corners like everything else, following Roundness, and fades in and out.
- Dragging one of several selected icons shows all of them moving with the pointer (up to 48), not only the one you hold.
### Strata
- New: compress videos, songs and pictures. Right-click one or several → Compress this video… Pick Light, Balanced or Small, or Fit a size: 10, 25, 50, 100, or your own. A video's size (1080p, 720p, 480p) is yours to choose too, or worked out for you.
- The small file goes beside the original, or takes its place: then the original goes to the trash, and Undo brings it back. At the end it says how much smaller it got. A file that wouldn't get smaller is left as it is.
- MP4, MOV, MKV, WebM, MP3, M4A, OGG, Opus and JPG stay what they are. WAV and FLAC become MP3, AVI and the like MP4, and PNG WebP, because those kinds can't be small.
### Installer
- `monolith rollback` goes both ways (#115): back to the version before, and the same command again brings the newer one back, also when the version before is one that didn't know the command yet.
- A password asked for halfway through an install or update (a sudo that doesn't remember the one given at the start: some systems keep it per program, or not at all) was asked on the terminal under the progress page: its prompt sat somewhere on the picture, the keys were shared with the page, and the step was given up as failed after a wait. sudo now asks the installer itself: it answers with the password you gave at the start, and shows its own password page if that one isn't taken. A wrong password there says so and can be typed again; Esc leaves it, and the steps that needed it say they couldn't run.
- Where sudo never remembers a password the installer fell back to its plain look for the whole install. It keeps its full-screen pages there too.
### Umbriel
- OnlyOffice as a floating window had a blue outline well outside what's seen of the app: it draws its own frame and shadow inside its window, and Umbriel's border went round all of it. It gets no border and no shadow from Umbriel (#106).
### About this computer
- The card's big title is the system's name, with the computer's model under it (#107).
