# Changelog

What changed in the newest versions of Monolith, newest first: the latest and the 4 before it
(older ones aren't kept). The shell shows this in Settings → Updates & about.

## 8.1.3 (24 December 2026)
### Login screen
- "Press Enter for me" (Settings → Lock & idle → Login screen): you're logged in as soon as your whole password is typed. The first time you press Enter yourself, and the login screen remembers how long the password is, never the password. After a wrong one, Enter is yours again.
- "Log in without a password", in the same place: Enter is enough at the login screen. It says first what that means: anyone who can get to your computer can get into it. The lock screen, sudo and the console still ask. Also as a command: `monolith login-password off` and `on`.
### Bar and menus
- The menu under the bar's stats is new, after a design by Alexbyxd (#89): the processor and graphics card with their names, load and heat, memory, the last minute as lines with average and peak, storage and network. Press a card for its details; the menu keeps its size. Its More button opens the control center's Monitor page (it opened Controls).
- The line under a song is a string now: it waves while the song plays, draws out flat with a last quiver when you pause, and pulls itself together again when you play. In the player card of the bar and the dock, the control center, the Media page, the dock's preview, the widgets and the lock screen (the Cyberpunk and Dot widgets keep their own bars). Pressing play or pause in one of them moves all of them at once.
- In the wallpaper picker, everything under the filters stands together in the middle: how many there are, the live wallpapers' buttons, "Preview on the desktop" and the three views. They were at the two ends of the screen. The settings of live wallpapers drop down right under their gear.
- "Switch by itself" (Settings → Appearance) has a sunset beside it.
- The player card closes when another menu opens, instead of staying behind it.

## 8.1.2 (24 December 2026)
### Debian and Ubuntu
- Installing on Debian with Hyprland from backports: Satty and Bedrock failed to build, and sound (PipeWire) and the screen-sharing portal weren't installed, because Debian offered libraries that don't fit the newer ones from backports. With no Bedrock there, the login screen had nothing of Monolith's to log in to. The installer now takes the matching ones.
- Hyprland no longer says that hyprland-guiutils isn't installed: the installer adds it.
- When Debian can't give a package, the installer says why.
- Bedrock comes ready-made on Debian too. The ready-made one needed a newer system than Debian 13, so it was built on your PC, which took minutes.
### Desktop mode on Hyprland
- With Hyprland's older config (hyprland.conf: Ubuntu 26.04's Hyprland, and any setup not moved to hyprland.lua) Desktop mode gave you the taskbar and nothing else. Windows float now, with title bars, their remembered sizes, minimising and Show desktop. Tiling by dragging to an edge and the title bar's right-click menu need hyprland.lua.
- Title bars couldn't be built on Debian: the parts for it weren't installed, and Debian's libraries are newer than the ones its Hyprland was made with. The installer adds the parts (Fedora and openSUSE too), and the build uses what fits your Hyprland.
- Title bars had no buttons on Hyprland 0.55, and red errors showed.
- Turning Desktop mode off after the shell had started again left windows floating.
### Bedrock
- On a PC with no graphics driver that draws (a virtual machine without 3D, or a card whose driver or firmware is missing), logging in to Bedrock threw you straight back to the login screen. It draws on the processor there now: slower, but a desktop, and a notification says so.
- When Bedrock stops as soon as it starts, it tries once more in safe mode (drawn by the processor), and a notification says what went wrong. If that fails too, the reason stays on the screen for 20 seconds before the login screen comes back. Before, nothing was said.
- With SDDM the screen could stay black after Bedrock failed to start, with no login screen till a restart.
- Picking Bedrock on the login screen from an account it isn't installed for says so on screen.
### mango
- A middle click was taken by mango and made the window bigger instead of reaching the app: no pasting in a terminal, no closing a tab with it. On a config Monolith made, that click is the app's again (with Super it still does mango's thing). A config of your own isn't touched.
- Super+M, Super+Shift+E and Ctrl+Alt+Delete ended the session at once, with everything open in it. They open the power menu now.
- Settings → Displays did nothing for a screen that has a rule in your own keys file. That rule is switched off when you set the screen in Settings.
- Desktop mode put every window on the same spot. They open one a little beside the other now.
### Live wallpapers
- A live wallpaper could take most of a gigabyte of memory when the graphics card wasn't decoding the video: the decoder started one worker for every processor core, each holding its own pictures. It uses as many as the video needs now. A 4K 60 one went from 585 MB to about 330, a 4K 30 one to 250, a 1080p one to 150. The small preview in the wallpaper picker went from 500 MB to about 200.
- The installer adds the video drivers that let the graphics card decode (Debian, Ubuntu, Void, Alpine, Fedora, openSUSE: a small install had none). With them a 4K wallpaper takes about 180 MB and hardly any processor time.
- Settings → Wallpaper says when the processor is decoding the video.
### Fixed
- Some icons were missing, with an empty circle in their place: the sun beside "Switch by itself" in Settings → Appearance, and eleven more (#88).
### Power modes
- On a PC without a Performance mode, picking it jumped straight back. Only the modes your PC has are offered now, and the control center's Gaming page says which one is missing. Game mode doesn't ask for it there either.
### New
- Convert and Download on the bar and the dock: two modules that open them in a menu. On the bar, holding a file or a link over the icon opens it too, to drop it there. Settings → Bar → Layout & modules, or Dock → Modules (#86).
- Mouse buttons as shortcuts: the buttons at your mouse's side can open an app, close a window or do any other shortcut. Settings → Keyboard shortcuts: press the button where it asks for the keys. Devices → Keyboard & mouse has a button to it. The middle button works with Super, Ctrl or Alt. On Umbriel the side ones need one of those too; DriftWM can't do it (#85).
- The Karaoke lyrics widget has the Mask look, with the translation under each line, its language and the soft shade, as Simple lyrics has: How lines come in → Mask (#87).

## 8.1.1 (23 December 2026)
### Installing and updating
- Installs and updates no longer stop with "no connection?" while your connection is fine. A git setting of yours (GitHub over SSH, an old proxy, a wrong certificate path) was enough to make the download fail, and any failure was called a network error. Now it tries again without those settings, then downloads Monolith without git, and if it still can't, it says what really went wrong.
- The installer no longer starts NetworkManager next to another service that keeps your PC online (iwd, systemd-networkd, dhcpcd, ConnMan). The two together could cut the Wi-Fi. If both already run, it says so.
- Settings only says "check your connection" when GitHub really can't be reached.
- The installer's Packages page: Enter does something on every row. It shows an app's alternatives, changes a package, opens what you searched for, or says why it can't. A Done button at the bottom goes back.
- Picking the window manager: the picked one is pure white, the one you're on with the arrows grey.
### New
- The welcome tour has a Profile step: start from a whole look (BSDs, Edge, Gentoo rice, Liquid mac or Minimal) or from none. It's put on as you pick it, "No profile" puts back what you had, and it stays in Settings → Profiles.
- Virtual keyboard: keys on the screen for a mouse or a finger, on your own layout and languages, with AltGr, held keys and an optional F row. At the bottom or floating. It's a module for the bar and the dock, a button in Settings → Devices → Keyboard & mouse, and `monolith keyboard` for a keybind.
- Calendar: switching between the month and Orbit is animated. Each day flies from its square to its place on its orbit, today's becomes the Sun, and back again.
- The virtual keyboard glides between the bottom of the screen and floating instead of jumping. Its new size button lets you drag any edge or corner, with the mouse or a finger; Settings → Input has its size and its keys' height too.
- The performance overlay has an editor: Settings → Gaming → Performance overlay. Drag in what you want to see, in your order: frame rate, frame time and its graph, use, temperature, clock and power of the CPU and GPU, the GPU's fan, memory, swap, network, disk, battery, clock. Rows or one line, size, colour, background. The frame rate needs Bedrock.
- Keys on screen: the keys and mouse buttons you pick, lit while you press them, with keys a second (KPS), the most, the average, the total and BPM. Arrange them as on your keyboard, with trails if you like. Settings → Gaming → Keys on screen, or the control center's Gaming page.
- Both can be dragged anywhere on the screen, and work whenever they're on. The overlay only showed in game mode. `monolith overlay` and `monolith overlay keys` switch them, for a shortcut of yours.
- The Network menu (Wi-Fi, Ethernet, Bluetooth) works from the keyboard: the arrows go through it, Enter connects or pairs, Left and Right change the tab, Delete forgets a paired device, and for a saved network goes to its Forget button.
- Touchscreens: a finger works on the bar, the dock and the menus.
- Modules on the dock: the bar's modules before or after your apps. Settings → Dock → Modules.
- Public holidays in the calendar, in a colour of their own with their names: 37 countries, from your weather's place or picked by hand (Settings → General → You & weather → Public holidays), worked out on your PC (#84).
- Download and Convert widgets: × beside each finished file takes it off the list, and × in the top right corner clears them all. The files stay where they were saved.
- The emoji menu is a grid now: tabs for each kind (smileys, people, animals, food, travel, activities, objects, symbols, flags), the ones you used last first, and the name of the one you point at below. Flags and joined emojis show as they are, not as letters or half of them.
- Super + Tab shows your windows as cards with their pictures, titles, apps and workspaces, the last used first: Super + Tab, then Enter goes back to the window before. The arrows, Tab, the mouse or typing pick another.
- Control center: with nothing playing the cover sits in the middle of the media card. With music on it glides to the side as the menu opens and the record comes out, turning slowly; pause, and it runs down to a stop. The record came out only the first time the menu was opened.
### Keyboard shortcuts
- Super + P is easier to read: your shortcuts by what they're for, with the groups down the side, plain names and the keys drawn as keys. A group takes you to its shortcuts, and a click on a shortcut opens it in Settings to change it. The ten workspaces are one line, not ten.
- Looking for keys finds them, there and in Settings: "super s" gives the shortcuts with Super and S, not every one with an s in its name.
- The microphone key is called "Microphone on or off". It said "Sound on or off", like the one for the sound.
- Settings → Keyboard shortcuts is new. Each thing is one row with every key it has: click a set of keys to press others, × takes it away, + adds one more. A dot marks what you changed, and the arrow beside it puts that one back. Adding is one box for apps, Monolith's actions and commands, and "Press keys" finds what a key does.
- Adding one: type an app, an action or a command, or pick from two menus, one with everything Monolith does and one for windows (close, fullscreen, float, workspaces, screens), each with the keys it has already. Its keys are recorded right there, and it stays with the others of its kind.
- Bedrock: a shortcut can minimise the window.
- Bedrock: a window you make bigger with Super + T comes to the front. With the pointer over it but another window clicked last, that one stayed on top of it. The same for fullscreen and floating.
- Every shortcut in the list works on your desktop now. Up to 35 of them did nothing on some desktops (Bedrock and DriftWM the most, then sway, mango, Hyprland and Umbriel) and were listed all the same. The ones the desktop can do were added, the ones it can't are left out, and a change that didn't take is undone and said.
- A shortcut you take away is really gone: Bedrock, Umbriel and DriftWM did their own action on that key instead.
- Scrolling with Super, Ctrl or Alt can be a shortcut.
- Keys are saved as they are on your keyboard. On AZERTY, QWERTZ or Dvorak the wrong letter was saved.
- sway's shortcuts can be changed in Settings when Monolith made them. On Hyprland there are as many window actions to pick as elsewhere, and a reset.
- Bedrock: the wheel can have shortcuts, and first and last window, the next and previous workspace, and widths have actions of their own. After an update they need a new login.
- Umbriel: Monolith's zoom shortcuts use Umbriel's own live zoom.
- Bedrock: Super + Enter opens the terminal you picked instead of always kitty. DriftWM: Alt + Print takes its screenshot.
### Bar, dock and widgets
- Notifications go along when the bar moves to another edge. One joined to the bar was left hanging in the air where the bar had been.
- Clock widgets: a digit no longer stays half faded for a minute when the computer was busy just as it changed.
- Control center: going from one page to another, the wallpaper behind its glass no longer jumps at the end.
- Menus are smoother. The Fluid waves and the lava lamp behind an open menu, and in Settings while you scroll, moved 13 to 17 times a second. They go up to 60 now and take about a quarter of the time to draw.
- The bar on the left or right looks better. Everything stands in the middle of it (with a line along its inside, it was all pushed against the line), single icons sit in round pills that show on a dark bar, and the clock is bigger and its digits fade as they change.
- There, the volume, battery, notifications, Bluetooth and keyboard layout have their number under the icon. They were squeezed into the width, too small to read. Now playing has a ring round the cover that shows how far in the song is.
- A side bar slides out past its edge when it hides. It faded where it stood, with the frame's line running down the middle of it.
- Hiding the bar with its key (Super + A) works with a menu open, like the search in the middle of the screen: the bar goes, the menu stays. Opening one no longer brings a hidden bar back, unless the menu comes out of the bar.
- A side bar with a lot on it no longer draws the clock on top of the next modules.
- Liquid glass: the Island bar and the curves that join it to the screen's edge are one piece of glass. A bright line ran down where they met, and the curves had no light on them. Its shadow starts right at the bar; there was a thin pale line between them on a light wallpaper.
- With the Frame style and a see-through theme, the dock no longer has a pale strip along its foot where the frame's line showed through.
- With the Frame style, a menu that comes out of the frame fades its own colours (the Fluid waves, the lava lamp, the song's) into the frame. They ended in a hard edge and a square corner under the frame's curves.
- A clock widget that fills its box no longer has its digits cut off at the bottom while they change.
### Lighter
- With Liquid glass, the settings file was read again for every picture of every menu and widget. Now only when it changed: about half the processor use while music plays with the record and media widgets on the desktop, and menus draw faster.
- Widgets that move all the time now draw at the same moments, 60 times a second, so the compositor puts the screen together once for all of them.
- The wallpaper picker lets go of its large pictures 10 seconds after it closes (it held them for 2 minutes), and the glass of closed menus is let go too.

### Wallpapers
- Wallpaper picker: going between Classic, Gallery and Grid is smooth. Each picture of it takes about half as long to draw, and the stop before the grid came in is mostly gone. The strip, the shadows and the badges leave gradually too, instead of all at once.
- Wallpaper picker: another tab or filter moves the wallpapers that are in both to their new places, and the rest fade. They were swapped at once.
- The wallpaper picker fills the whole screen with a clear background, so you see your desktop behind it. The bar, the dock, the frame and the widgets step aside while it's open and come back when you close it; your windows stay where they are.
- The picker's cards use the whole width: Classic is one row of leaning pictures from side to side with a large one in the middle, no longer bent, and Gallery's cards are larger and spread out. The row goes round: past the last wallpaper comes the first.
- Switching between Classic, Gallery and Grid is animated: each picture moves from its place in one to its place in the other, and the highlight slides along the buttons.
- A new wallpaper now comes in a different way each time by default, live wallpapers too. There are eight new transitions (diagonal, curtain, blinds, slices, clock hand, drops, rising water, dissolve), and each one is used before any repeats. Pick a single one, or none, in Settings → Wallpaper → Transition.
- When you apply a wallpaper, the picker steps aside so you see it fill the screen, then comes back. A click or a key brings it back at once.
- The picker is much smoother on large screens. Its pictures take less than half the time to draw, opening no longer stutters, and only what moved is sent to the screen.
- The wallpaper picker keeps small copies on disk and reads several at once, so it opens much faster from the second time on. "Preview on the desktop" follows the arrows right away instead of waiting until you stop (#83).
- Making previews of videos is as it was before 8.1.0: ffmpeg runs at normal priority and without time limits (#77).
### Strata
- Right-click a picture, a GIF or a video → Use as wallpaper (#81). `monolith wallpaper set <file>` does the same from a terminal.
- RAR in the compress window says what to install on your distro, and can be picked as soon as it's there (#82).
- Back, Forward and the other buttons at the top no longer make the window shrink and grow back. Pressing one counted as dragging the window by its top bar.
- The app you pick for a file is remembered: "Always for…" in Open with is ticked from the start, untick it for just this once. A double-click now uses your choice for every type; before, Word files, Markdown, CSV and many others still opened in another app even when one was chosen.
- A file no app opens yet asks which app to use. It opened in the browser, or nothing happened.
### Umbriel
- Super and drag, which moves any window with or without a title bar, is shown in Settings → Windows and in the list of shortcuts. New under Title bars: a thin strip to drag windows by (#64).
### Bedrock
- A menu that opens has the keyboard at once, also for keys from a virtual keyboard: they went to the window behind it.
- Bedrock keeps to its own files. It shared niri's shortcuts file, an update went over niri's config on every desktop, and Monolith's start added a line to it. Shortcuts you changed on Bedrock come along once, into ~/.config/bedrock/keymap.kdl; niri's files are left alone.
- The pointer you pick in Settings → Appearance → Dark mode, font & icons → Cursor is used on Bedrock, at once and by the apps you start, and its size can be set there. Before, only the icons changed.
- "Hide the pointer when it's still" works on Bedrock.
- A window you're dragging comes along when you switch workspace, floating or not. It stayed behind, out of sight.
### Power modes
- Power saver, Balanced and Performance stay as you pick them. An older reading could put the old one back in the menu, quick clicks could end on the wrong mode, and leaving game mode undid a mode picked during it. If your system refuses a change, Monolith says so.
### Settings
- Profile previews: one whose wallpaper wasn't there when its preview was made (a drive plugged in later, a video) gets a new preview once it's back.
- The search goes to the setting itself and rings it for a moment, instead of only opening its page.
- Long choices in drop-down lists are translated (#64).
- On Hyprland, pointer themes with a space or brackets in their name work.
- The welcome tour and the Cursor setting name the desktop you're on (Bedrock was called Umbriel and niri).
### Installer
- The shell builds on FreeBSD again, and Bedrock on Alpine, Chimera and Void with musl.
- openSUSE: installs that came with busybox's diffutils couldn't take the login screen and the screenshot editor.
- The browser picked in the installer becomes the default also when Flatpak was only just installed.
- Bedrock built on your PC takes about 20 MB instead of up to 190.
- The note about a missing D-Bus session is no longer shown for Bedrock, which makes its own.
- Only one install or update runs at a time. Two at once emptied each other's downloads.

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
