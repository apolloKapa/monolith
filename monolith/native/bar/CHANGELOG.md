# Changelog

What changed in the newest versions of Monolith, newest first: the latest and the 4 before it
(older ones aren't kept). The shell shows this in Settings → Updates & about.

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

## 8.2.1 (27 December 2026)
### Dock
- Magnify on hover can grow the neighbours too, the way a Mac's dock does: the app under the pointer is the biggest, the ones beside it a little less, and the dock makes room as the wave follows the pointer. Settings → Dock → Size and look → Magnify on hover, then What grows → Its neighbours too. Under it: How big it gets (110 to 250 %), How far it reaches (1 to 5 apps either side) and How fast it grows.
- The big icons stand out of the dock, away from the screen's edge, on every edge and joined to the Frame style; an app's name shows clear of them. What's under the pointer stays under it, so a click lands on the app you see there.
- "That app" is the magnify there was: nothing about it changed.
### Settings
- The carpet couldn't be found with the desktop's icons off: its switch only showed once Icons on the desktop was on. It always shows now (Settings → Desktop → Desktop mode → Carpet → Carpet on the desktop), turns the icons on with it, and goes off when they do.
- Settings' groups have names in place of the lines between them, every box to type or pick in has the same thin outline, and sliders and switches are slimmer. In **Pages on top** a press on your picture brings the menu out of it in small: every part by its name, with the open one's pages.
- Picking from pictures moves now: the ring glides from one to the next, and the one you press gives way a little and comes back. So it is for the lock and login screens, colour themes, styles, icons and cursors, Settings' own looks, the start button's logo and the power button.
- Buttons in Settings that open a terminal now close Settings first: Extras' install and remove buttons, Other desktops, the Pokes sprite tool, snapshots, the clean-up steps, OpenRGB and the title bars' build. The terminal opened behind Settings, where nobody saw it ask.
### Bedrock
- Canvas layout: a dialog (Save changes?, a file picker) opens over the middle of the window it belongs to and stays in front of it. It was placed beside it like any new window, and the view glided over to it and left its window half out of sight.
### Installer
- In a narrow terminal the last buttons of a page ran off its edge, and in Greek the Exit button was out of sight even at 68 columns. Buttons that don't fit go on a second row.
- Desktop page: Down went from the first row of cards straight to the buttons; the desktops under it were only reached with Right. The arrows follow the rows now (Right still goes through all of them).
- Packages page: the explanation under the title ended mid-sentence at 80 columns (in Greek and Russian at 120 too). It takes the lines it needs.
- The Packages and the Ready pages counted differently ("19 to install", then "17 to install").
- In a terminal of 24 lines (the usual size) the desktops' cards showed one line of their text, cut mid-sentence. The card you are on now has its whole text under the buttons.
- Language names were cut ("Portugu…", "Nederla…") with room to spare. The list takes fewer columns when a name wouldn't fit.
- Everything about Bedrock, the Welcome page's first paragraph and other texts added since 8.0 showed in English in every language: 26 texts, translated into all 16 languages. The translation check now notices a text that isn't listed at all.
### Login screen
- Thrown back to the login screen on every desktop after removing another shell: its installer had pointed SDDM at its own program for starting sessions (Ryoku's does), and with the program gone no login could start. The installer and `monolith login-theme` turn such a setting off now, in whichever SDDM file it's in, with a copy of the file kept, so SDDM uses its own again.
- The pointer always shows. On a login screen that runs on Wayland there was none at all unless the mouse happened to move while it started. On X11 it was the old 8 by 14 pixel arrow, easy to lose on a big screen, wherever the system has no pointer theme of its own.
- It is your own pointer and size now. A login screen you already have gets this with the next update, or with `monolith login-theme`.
- On Gentoo and Arch the login screen showed on every monitor when it runs on X11: the tool that puts it on one (xrandr) was never installed. New installs bring it.
### Other shells
- Ryoku's bar next to Monolith's: Monolith knows it now. Where Monolith is the shell, its bar is stopped at login and its service is kept out of those desktops by the installer and by updates, as for Noctalia or Waybar. Ryoku itself stays installed and still runs on the desktops Monolith isn't set up on.
- A bar that runs as a service set to start again by itself came back two seconds after Monolith stopped it. Its service is stopped for that login now.
- Ryoku on Hyprland came back after every update or reinstall of Monolith: the installer kept Ryoku's Hyprland config as "yours" with every start-up line and key of Ryoku's still on, so both ran, and `monolith hyprland off` put that config back whole. Ryoku's lines are another shell's now: its start-up commands are turned off (the one that starts its whole session first), its keys become Monolith's, and the installer's "Other shells" finds it and turns its bar's service off. Ryoku's packages and its own folders are left alone (with them gone its login service lays all its files down again). Undo gives Ryoku's config back as it was.
- A shell's own shortcuts (`global, caelestia:launcher`, `hl.dsp.global("ryoku:launcher")`) are that shell's keys too: they stayed on as dead keys once the shell was off. They become Monolith's key for the same thing; a catch-all one is only turned off.

## 8.2.0 (27 December 2026)
### Wallpaper Engine
- Scenes, web pages and presets from the Workshop are in the wallpaper picker now, not only the videos. They move with linux-wallpaperengine, a free player you install yourself; without it they show their picture, and Monolith says what's missing. Pausing under a fullscreen app, the frame rate, the fit and the sound work as for videos.
- A tab of its own in the picker, and a button beside Video: only what Steam has downloaded from Wallpaper Engine. Their switch is in Settings → Wallpaper.
- One live wallpaper on screens of different shapes is played by one player, each screen showing its part. There was a player for each shape: the video was decoded twice, and with an NVIDIA card some 450 MB were used for each.
- Setting a new live wallpaper needs a third of the memory it did for a moment (a 1440p video 340 MB, now 120).
- Video wallpapers no longer look made of squares in their dark and smooth parts. They were drawn at the screen's full size all along; the squares are in the files, left by their compression (a 4K one at 16 Mb/s has them all over a sky), and read as too few pixels. The player now smooths them out and leaves edges and detail as they are. At Full and High quality (Settings → Wallpaper → Live wallpapers); it takes about 3 % of a graphics card's time for a 4K video at 60 pictures a second.
- The right mouse button opens the desktop's menu over a scene that answers to the mouse, and a scene that follows the pointer goes on following it over your widgets. This needs a newer linux-wallpaperengine than the one there is to download today: Monolith looks whether yours can do it, and plays it as before when it can't.
- Live wallpapers have sharp previews in the picker. They were blown up from the small square picture the Workshop shows. A web page gets its own the first time you put it on.
### Launcher
- A second launcher to choose: Riel, designed by Alexbyxd (#95). One calm column in a card as tall as what it found, your favourites first with a star, how often you opened each app, and the search field as a pill at the bottom. The rows glide to their new place as you type. The launcher you have now stays the default. Pick one in Settings → Menus & launcher → Launcher, where each is shown with your own apps, colours and wallpaper.
- With Riel, a ring of the six apps you open most can stand beside the list: the taller the card, the more often you opened it. It's off until you switch it on, right under the two looks.
- The magnifier in the launcher's search field is in its place on screens set to 125 %, 150 % or 200 %.
- A menu that opens at the bottom, a side or a corner of the screen comes back where you dragged it. It came back somewhere else, or at the screen's edge.
- Sums read thousands: 1,234,567 and 1,234.5 are what they look like, and in English 1,500 is fifteen hundred. 1,5 is still one and a half.
- Log out works on Hyprland with a hyprland.conf, not only with a Lua config.
### Volume
- A new sound menu, Canal, designed by Alexbyxd (#93). A turning ring of bars stands as high as the volume, and the sliders are waves that move only while something plays, each app's own too. It says what your sound comes out of and how that's connected (Bluetooth, USB, HDMI or built-in).
- Your microphone can be muted and changed from the sound menu, and it says when something is listening. The menu scrolls when it's taller than the screen.
- The menu before it is still there: "Sound menu" in Settings → Bar → Layout & modules → Module settings → Sound.
- The volume pop-up can be three columns: volume, microphone and brightness side by side, with the device's name under them. It's a third Direction in Settings → Sound → Volume & brightness pop-up.
- A pop-up when your microphone is muted, and when it isn't any more. It has a switch of its own.
- "Louder than 100 %", off until you switch it on, lets the sound menu and the wheel go up to 150 %. Past 100 % the level is red.
- Choices in Settings whose words didn't fit their box have one as wide as they need.
- The pop-up for the volume, brightness, keyboard layout, Caps Lock and Num Lock grows in and shrinks away. It was there from one moment to the next, and gone the same way.
### App icons
- Give any app another icon in Settings → Apps & startup → App icons, or with "Change its icon" when you right-click it in the dock or the launcher. Pick one from your icon pack, from another pack you have, or a picture of your own. The dock, the launcher, the taskbar, widgets, notifications, the desktop and Strata show it, and it stays when the app updates. One click brings its own icon back.
### Desktop mode
- Desktop icons keep the places you gave them when they're on a smaller screen for a while.
- A network drive that stopped answering no longer holds the shell.
- Bedrock's title bars have the window's own corners however round it is. With a Roundness past 17 px the bar's tighter corner covered the window's border there.
- A carpet for the desktop, to sweep things under. Drag icons onto it: its corner folds back for them, and once you let go it falls over them with a wave. A click folds a corner back so you can take them out again, a drag moves the carpet, and a right click tells how many things are under it. The files stay in their folder, only covered. Persian, kilim or plain, in its own colours or your theme's, in three sizes. Right-click the desktop → Lay out a carpet, or Settings → Desktop → Desktop mode → Carpet on the desktop.
### Terminal
- Settings → Terminal opens sooner: its fonts and your terminal's own settings are read in the background as Settings opens. The page's first picture took 40 ms, now 18.
- Settings has a Terminal section: how see-through it is, blur behind it, its background colour, font, text size, line height, ligatures, the space round the words, the cursor with its blinking and trail, where the tabs are, lines to scroll back, copying what you select, the bell and asking before closing. A preview over your wallpaper shows it as you set it.
- It works for kitty, foot, Ghostty and Alacritty. Only what you change is written, to a file of Monolith's own beside the terminal's config; "Back to its own settings" takes it all away and the config is as it was. An open kitty changes with it (the first time you make it see-through, open it again); the others show it in their next window.
- Blur behind windows on Bedrock: any app that asks for it gets the wallpaper under it, blurred. Bedrock's part needs you to log out and in once.
### Styles
- Liquid glass on Bedrock shows what's really behind it: the windows and the widgets under a menu, the bar, the dock, a notification or a tooltip, frosted and bent at the edges, and moving as they move. It was a copy of the wallpaper alone, so a menu over a window looked as if the window weren't there. On other window managers it stays as it was, and so where Bedrock draws with the processor or the screen is on a second graphics card.
- The glass comes and goes with its menu, as much there as the menu is: a pane no longer stands frosted before its menu has arrived. A hidden dock or bar leaves none behind.
- Manga, a style for the whole shell: white paper, edges drawn with a pen that presses harder and lighter, screentone in the corner of every menu and on what's picked, focus lines and a hard shadow. Menus are printed dot by dot, notifications slam in, and the lock screen can come in as screentone. In dark mode the pages are black with white ink. It starts in light mode and gives you your own mode back when you pick another style. Settings → Appearance → Style & colours.
- Cyberpunk is new, in three sets of colours: HUD red, 2077 yellow and Edgerunners. They colour the style and the Cyberpunk widgets, menus carry the game's marks, and the control centre greets you as Night City would. Edgerunners' menus leave a trail behind them.
- Styles that belong together share a card, split by a slash: Frutiger and Aqua Aero, and Cyberpunk's three. Click it and it comes apart; click the one you want. It brings its colours: with a colour theme on, picking one changed next to nothing.
- Settings in Frutiger Aero and Aqua Aero takes a bit more than half the time to draw. Concrete, Paper and the other styles with a texture no longer make it again and again with a wide bar and a menu open.
- Strata and Vessel wear both looks too.
- Every style and colour theme works in dark and in light. The other way round, colours were only turned over: Aero's dark side couldn't be read, Doodle's was olive, Cyberpunk's and Christmas' light sides were solid pink and mint. Now the page is properly dark or light, words stand out on it, and each theme keeps its own colours.
- Frutiger Aero and Aqua Aero: panels are clearer to read, and their gloss and water light are softer on dark panels.
- Small text was too faint in Material Ocean, Material Darker, Palenight, Panda, Solarized and both Aeros.
- A widget without a card uses a lighter or darker shade of the theme's colour when it can't be seen on your wallpaper. Manga's black clock was lost on a dark picture.
- Colours that change while the screen is locked, as when dark mode comes on in the evening, reach all of the lock screen. The password box and the date kept the old ones.
- A style set from a script or with `monolith set` brings its corners and outlines at once, not only its colours.
- Manga, Frutiger Aero, Aqua Aero and Cyberpunk are much lighter: a menu that moves over a page, a gloss or water no longer draws those again for every picture, and one that a song keeps moving isn't drawn a second time for its water or its lines. The bubbles and the light behind the desktop cost less as well.
### Widgets
- Eight new looks. Clock: Segments (the hours and the minutes a block each, the minutes in your accent, the day and the date beside them), Tuner (a dial that slides under a fixed needle, a tick every ten minutes) and Outline (the hours filled, the minutes only their outline, straight on the wallpaper). Music: Cassette, the song on the tape's label, reels that turn while it plays and a gauge between them that fills with the song; its label opens the player card. Visualiser: Mirror (bars growing both ways from the middle) and Dots (a grid of dots, each column lit as high as the sound). You: Segments, with how long the computer has been up. System usage: Segments, four blocks that fill from the bottom and glide to each new reading. They are in Add widget beside the looks you have, which stay as they are.
- Add widget: the widgets on the small screen can be resized there, by an edge or a corner. They could only be moved.
- Add widget: a widget on the small screen can be turned and taken away there. Point at it: a round handle and a bin sit off its top right corner. Drag the handle to turn it (twice quickly sets it upright), press the bin or the Delete key to remove it.
- Add widget: going from one card to the next, the looks of the first are gone before the next ones come. They faded where they hung while the new ones came in over them, one set through the other.
- Add widget: a card stands up the moment the pointer is on it, white at once, as the chosen one does. It waited, stood half up first and faded to white, so going along the hand two grey cards lay over each other and the rest stepped aside in one jump; now the others lean over smoothly as one comes down and the next goes up.
- Add widget: the small screen is larger, as large as fits between the toolbar and a raised card (on a 2560 × 1440 screen 1580 × 889, it was 1382 × 778). The cards are a little smaller for it.
- Cyberpunk and Manga bring their widgets with them. Pick one of the two styles and the widgets on the desktop and the lock screen take its look: one of each kind on a screen (the biggest), and a lyrics widget stays as it is. Another style gives them back exactly as they were, sizes too; one you gave another look by hand since keeps it. Add widget's list of styles follows. Settings → Appearance → Style & colours → Widgets take the style's look turns it off.
- The widget editor: a widget's settings glide after the wheel as every other list does (they jumped a notch at a time), and their drop-down lists too. Each picture of the way takes a third of the time it took: the rows are drawn once and moved.
- The record (Music → Round) and the sound around it are drawn as often as the sound's Frame rate says (in the widget's settings, under Sound), 60 times a second at least. It was 60 whatever that said: at 120 the bars of a Visualiser beside it moved twice as often as it did.
- Add widget: a list in the top right corner keeps the cards and looks to one style: Normal, Dot, Cyberpunk, Manga or all of them. Normal to begin with, so the themed ones aren't everywhere.
- The widget editor is several times faster. A frame while you carry a widget took 4.5 ms and a wide one 8, now 1 and 2; pointing at one took 6, now 1; resizing 5, now 1.5; letting one go 15 once, now 5. Wavy lines made it this slow: each outline was worked out along its whole length, several times a frame. Moving over a widget's settings tells the screen only the rows that change, not the whole panel.
- Add widget: the cards and their looks follow the pointer at once, however slow your animations are, and moving over them takes a third of the processor time.
- The Cyberpunk music widget goes on air: as a song starts its tab shoots out, the letters of "// ON AIR" are decoded one after another and the lamp flickers on. It runs back in when the song stops, and stays put between two songs.
- Adding widgets is new. The desktop steps back and becomes a small screen on a wall, every widget is a card in your hand below it, and the looks of the card you point at hang on pins beside the screen. Drag a card or a look onto the small screen, or click it for a free place; it stays open for the next one. Widgets on the small screen can be moved there too, and a click on one goes back to it with its settings. Type to find a card, the arrows and the wheel go along the hand, Enter puts it down.
- A new look for every widget but Apps, Convert and Download: Manga. White paper with a hand-inked edge, screentone, speech bubbles, focus lines and a hard shadow; under Themed in the widget editor, with a ready-made layout of its own, and on the lock screen too. Its corners follow Roundness (or the widget's Rounding), and so do the buttons, covers and photos on it.
- Widgets keep their order. The one you move goes on top and is still there after a restart, a login, or when you put the theme on again; it went back under the others. Right-click a widget → Put behind the others does the opposite (reported by Aroty on Discord).
- The desktop clock is drawn when it changes. With seconds in the bar it was drawn again about 70 times a second, in every style.
### Clips
- Save what just happened: switch on Settings → Gaming → Clips and the last moments of your screen are always ready, from 15 seconds to 20 minutes, all the time or only in games. Your key saves them all, or only the last 15, 30 or 60 seconds; `monolith clip 45` any length. The graphics card does the work, through gpu-screen-recorder.
- A window for them (`monolith clips`, or Clips in the launcher): watch one, drag two handles, keep that part or cut it out (the whole one stays), rename it, copy it into a chat, or get a link that anyone can watch and that's gone by itself after up to 3 days. Nothing is sent before you press Send.
- Make a version to share: tall for phones (cut to the middle, or all of it over a blurred edge) or square, under 10, 25 or 50 MB, a GIF, slower or faster, without your voice, with words on it. You see how it will look before it's made.
- Record a whole session with a key, and mark a moment with another: it's a flag on the clip's timeline, one press away.
- Find clips by name or game, star the good ones, put several into one, take a picture of any moment, play it slowly or a picture at a time. Move the pointer across a clip in the list to look through it.
- Apps can stay out of the clip's sound, like Discord or Spotify, and the clips can be kept under a size you choose: the oldest go to the trash, never a favourite.
- The performance overlay and your keys can be only in the clips, not on your screen.
- Your four newest clips are on the page itself, in Settings → Gaming → Clips. Point at one and it plays right there, without its sound; click it to open it in the clips window.
- Off until you switch it on, and never while the screen is locked.
- A damaged file of favourites and marks is kept beside a new one, and Monolith says so. An export stops when its words can't be put on it, and joining names the clip that can't be read.
### Monolith
- Mango: with the bar hidden in the Frame style, the frame's corners meet its edge again.
- The idle timers go on counting when a setting is written: with the wallpaper changing every few minutes, the PC never locked or slept by itself.
- Screens that went off by themselves come back on when you do, also when a setting was written meanwhile.
- A monitor switched off with the screenshot menu or a password question on it no longer leaves them open out of reach, with no other menu opening.
- Password questions still come after polkit was updated or restarted.
- The Caps Lock and Num Lock pop-ups go on after the keyboard was unplugged.
- niri: a window asking for you is marked in the bar.
- Without wpctl, a muted output shows as muted in every language.
- A widget deleted while it's being dragged no longer ends the shell.
- Window opacity and app rules no longer write niri's window rules at the same moment: one could take the other's away, or your own.
- A notification taken out of the list is said to be closed to its app, also when its pop-up is long gone.
- Settings can have its pages on top: a slim row of icons floats at the side, and the open part's pages are tabs over the page, with the search beside its name. Pages that don't fit go under More. Settings → Appearance → Settings window. The list at the side stays what you have until you pick it.
- A new install starts with one of its wallpapers by chance. It took the first by name, and of the ten the installer picks at random that was nearly always the same picture, so everyone started with it.
- Publish your look: when your wallpaper can't be read as a picture, the notification says it isn't in the file and where to pick it by hand. Such a theme went out without a wallpaper and nobody was told.
- Settings → Appearance answers a click at once. After every click it asked two helper programs for a list of icon packs that no row shows any more, 45 ms each time.
- One menu turns into another like a drop: its front runs ahead, its corners round off and it settles. With the Frame bar it stretches off the frame, a neck thins and lets go, and a menu going back is taken in again. Before, one with the Frame bar slid away while the other faded in, or showed square corners on the way. Settings → Animations → Menu opening → "One menu into another": Absorbed is this, Normal is as it was before, or Off.
- A menu you carry with Super keeps its moving background: lava, Fluid's waves and Christmas snow went still in your hand.
- Apps in the launcher and the start menu move to their new places as you type, and those that go and come fade.
- Default apps: changing one or opening the page no longer holds everything up. Refresh turns its arrows while it looks, and the apps go and come back.
- Keyboard shortcuts and Clips in Settings open at once. Each click there waited a tenth of a second.
- The hard shadow of Concrete, Doodle and Manga follows the shadow colour in Settings. It was the text's colour, white in dark mode.
- "The overlay's screen" and the other choices of a screen list your screens again. Their lists were empty until Lock & idle had been opened.
- The network icon has a menu of its own, after a design by Alexbyxd (#91): what you're connected with and the other two going round it, address, gateway, DNS, speed and the rest as cards (a click copies one), what comes in and goes out, a switch for your VPN, and the networks near. More opens the control center's page; "A click opens" (Settings → Bar → Layout & modules → Network) brings the old way back.
- The network icon shows how strong the Wi-Fi is, and beside it, if you like, the network's name and the speeds (Settings → Bar → Layout & modules → Network).
- Notifications stand together by app, after a design by Alexbyxd (#90): the newest few in a line each, a click on the name opens them all, the middle button clears them. They say when they came, urgent ones have a red edge, and the list keeps 100 (it was 30).
- The control center's Gaming tab has every gaming setting: Play, Performance overlay, Keys on screen and Clips, each a click away. They're the same pages as in Settings → Gaming, with their editors, shortcuts and lists.
- The calendar's Orbit wheel turns the other way when you go back a month. It turned forwards whichever arrow you pressed.
- Cyberpunk's lines go down the list of notifications, the sound and the system menus smoothly. They stood still there and jumped each time the pointer moved (#92).
- Opening the list of notifications puts their popups away; the lower ones looked out from under it. In the Fluid style its last card is whole.
- A popup's time runs out as a line round its icon, and stands still while the pointer is on it. "Time left" in Settings → Notifications turns the line off.
- Silence an app from its notification in the list, or in Settings → Notifications → Silenced apps: its popups and sounds stop, the list still has them.
- Menus in the Cyberpunk and Doodle styles come and go on several cores at once on big screens, about three times faster a frame. Pictures, icons and widgets are laid on each other faster everywhere.
- Searching in Settings no longer stutters: while you type, only the list of results is drawn again, not the page beside it, and nothing is read from the disk.
- Menus that move while you type or point at them drew every frame of the screen two or three times over, more with each key. Once now.
- One menu turning into another: icons and words keep their size and the old ones fade out as the new ones come in. They were stretched to the changing box.
- Opening the wallpaper picker is about twice as smooth: the bar and the widgets making way for it move as one picture each (they were drawn anew for every step), nothing is drawn behind it, its first picture takes half as long, and it keeps a third of the memory it did.
- The Frame style: the bar and the frame's sides fade as one piece when the wallpaper picker opens and closes. The bar slid away while the sides stood still, and the frame came apart at its corners.
- A new wallpaper's colours come into the bar, the frame, the widgets and the menus over a moment. They changed from one picture to the next.
- The Screen time widget made of dots is laid out like the card: the week at the top right, the hours big, how it compares with yesterday, and each app with its icon and line. "Goal as a bar" works in it.
- Settings, profiles and backups from another PC: the widgets, the lock screen and the mini bars go to the right screens here. What was on the main screen goes on your main screen, also when the screens have other names.
- "Direct install" on the community page opened a browser window with nothing in it on some desktops. It opens Monolith again.
- A window's frame (Settings → Windows → Frame theme) goes along when the window is resized, on Bedrock, mango and sway. It stood there at the size from before, lines and brackets with nothing in them.
- Switching profiles: the wallpaper starts to change at once, not up to a second later, and Settings shows the new profile's style when it was switched from outside.
- An older theme from the community put on after another one: what the one before had switched on (a lava lamp, say) goes with it. What the theme doesn't name is as you had it before the themes.
- The widget editor: Angle and the other sliders move as smoothly as dragging the widget does. The widget was made again at every step of the mouse.
- A paused song stays where it is: with players whose clock runs on while they say "paused", the time under the song and the lyrics went on, a step every two seconds.
- The picker's first tab is called Wallpapers.
- fastfetch 2.40 (Debian 13's) showed "invalid color code" and nothing else with Monolith's configs.
- Intel and NVIDIA graphics show how busy they are, in the Performance menu, the Overview, the bar and the widgets, where only AMD's did: a dash stood there. NVIDIA's own driver also tells its memory, heat, power and clock; a laptop's card that sleeps is left asleep. Graphics inside the processor say their memory is shared.
- Lyrics word by word: the words slide in smoothly, where their letters shook from pixel to pixel; they keep to a song played faster or slower; and the next song, a pause or a jump shows at once, not up to two seconds later.
- Settings → Appearance → Fastfetchlings: the Pokes card is as tall as the others and goes through Pokémon in their right colours. That page and Startup apps no longer ask for their lists again and again while they're open.
- Icons of the dock and of Desktop mode's taskbar are dragged to another place right away, no holding first; an open app put among the pinned ones is pinned there. Held still, the dock is arranged after half a second (it was a whole one). Moving over the dock no longer draws the bar as well, which was most of the work.
- Names on notifications made of signs that go round a letter, or of letters that are only a gap, no longer cover the icon or leave a box or an empty line.
- mango: the Frame style's round corners were broken where the frame met the bar and the far edge.
- HDMI scaling: a screen that can't draw smaller says so, with how to turn the zoom off on the TV; what's shown is what the screen really has; two screens changed one after the other both keep their change.
- A theme from the community you import opens the one you asked for: "Night" could open "Night 2026".
- The pictures of a theme you publish show what goes out: without the widgets you moved in somebody else's theme, and without your own wallpaper when none goes with it.
- The lock screen's password box stays where you put it on each screen when the screens have their own.
- The wallpaper picker's colour filter follows a picture replaced under the same name.
- Themes on the community page carry what your text and picture widgets show: the words, and up to six pictures. The page shows you all of it before you publish, and you can leave it out. Themes published before this have neither in them: their makers need to publish them again.
- The wallpaper picker is laid out anew, with the look it had: the tabs, the filters and the views each have their place.
- Picking a wallpaper no longer hides the picker: the picture changes behind it. Its bars are one bar at the top, and the pictures have the room.
- Zooming with Super+Ctrl+wheel glides and follows the wheel, toward the pointer. On Bedrock the screen stays live while you're zoomed in (log out and in once for it); on niri, mango, sway and DriftWM Monolith has a magnifier of its own now, and Esc or a click closes it. Super+Ctrl+Z zooms in and back.
- Emojis: a picked one goes straight into the app you were in, terminals too, and stays copied (Settings → Menus & launcher → Launcher, "Put emojis where you type"). They show on PCs without an emoji font too: Monolith brings one.
- Joined menus wait for each other: opened one right after the other, the second comes out when the first is back in. They were drawn over each other.
- Theme previews show the live wallpaper the theme was saved with. After a while they could show another one's.
- A profile's or a theme's saved wallpaper changes only when you press Update. One that has none keeps the first you pick.
- The same goes for widgets, on the desktop and the lock screen: what you move, add or change is written into the profile you're on only when you press Update. It was saved into it as you did it.
- Putting a theme from the community on no longer adds a backup profile to your list. What you had is kept aside, and "Go back" brings it back.
- One switch for animations: Settings → Animations → Animations. "No animations" said the same thing a second time.
- Keys on screen: "Keys fade out when you let go" (Settings → Gaming → Keys on screen). Off: a key goes dark the moment you let go.
- A menu you pick up with Super while it's still opening or closing goes on doing so in your hand. It stayed as far as it had come. A menu on its way out no longer takes clicks either.
- "Its own colour" for the dock (Settings → Dock): any colour, and what's written on it stays readable. Its outline goes along in a shade of it, or has a colour you pick: "Outline colour", right under Outline.
- "Icon colour" (Settings → Appearance): icon packs of one colour, such as YAMIS, in the text's colour, the theme's, changing with it, or one you pick.
- Keys on screen: "Which key it is" changes a key to another one: pick it, click, press the new key. Only what's written on it could be changed.
- Keys on screen: the trail has its speed, height, width, colour and strength, whether it fades on its way up, and round ends (Settings → Gaming → Keys on screen).
- With nothing in the middle of the bar, what stands in the two "Between" places shares the room. The two were drawn over each other.
- The visualiser needs half the processor time it did.
- On Bedrock the small menus under the bar (notifications, sound, system, network, player) no longer stop you typing or clicking: what you type goes on to your window, a click does what you clicked and puts the menu away, and Escape closes it.
- With more than one graphics card you pick which one's numbers are shown: Settings → System monitor → Graphics card (also under the stats in Settings → Bar).
- Your own keyboard shortcuts go with you from one desktop to the next, by themselves: log into another and the keys you added or changed are there, with those from your Hyprland config. A key you set on that desktop yourself stays, and Monolith keeps a key for the launcher, Settings and the lock. They stayed behind on each desktop before.
- Your Hyprland config is read as Hyprland reads it: files it sources in their place, keys taken off again, commas and `--` in a command.
- An app can have an opacity of its own: Settings → Windows, under "Other windows' opacity". Look an app up, click it, and its slider comes in below. It goes over the two general ones, on every desktop (#97).
- niri: with only one of the two window opacities under 100 %, niri refused its whole config and no other change came through either. Fixed.
- In Settings' app searches one click picks what was found. It took two.
- App rules: say where an app opens (workspace, screen) and how (tiled, floating, maximised, full screen, at a size of its own). They hold on every desktop, from the next window it opens. Settings → Windows → App rules.
- Clipboard: pin what you use often, and find copied pictures by the words in them. The words are read on your PC. Settings → Menus & launcher → Launcher.
- Entries of your own: a command, a script or a website shown as an app, in the launcher, Start and the dock. Settings → Menus & launcher → Your entries.
- Low battery warnings for this computer and for a wireless mouse, headset or controller: one when it runs low, one just before it's empty. Settings → Notifications → Low battery.
- Super+Tab shows how much memory each window uses, and has a button to end one that doesn't answer (press twice).
- Wi-Fi hotspot: your computer's internet for your phone, with a QR code to join. The network menu → Wi-Fi → Hotspot; its name and band are in Settings → Devices → Hotspot. It needs NetworkManager and dnsmasq, which the menu can install.
- Check your microphone: speak for three seconds and it says if you're too quiet or too loud, and can fix it. Settings → Devices → Microphone & camera.
- Keyboard sounds: five to pick from, a folder of your own or a Mechvibes pack. Silent on the lock screen and, unless you want them there, in full screen. Off until you turn them on in Settings → Sound → Keyboard sounds. Bedrock tells the shell only that a key went down, never which.
- RGB lights in your accent colour, through OpenRGB: keyboard, mouse, case. Turned off, they're as they were before. A Wooting is left alone. Settings → Devices → RGB lights.
- A snapshot of the system before each update, to go back to if something goes wrong, on Btrfs and ZFS. Off until you turn it on in Settings → General → Updates & about. Also `monolith snapshot`.
- "About this computer": a new module for the bar with your system's logo. A click opens a window in the middle of the screen with what the computer is and what's in it. Settings → Bar → Layout & modules, or a key for `monolith msg page computer` Drag it by any empty part of it; it opens where you left it (#98).
- Settings → Extras → Packs → Microsoft fonts: installs the ones Microsoft gives away (Arial, Times New Roman, Verdana, Georgia and more) and free fonts as wide as Calibri, Cambria and Segoe UI. The others come only with Windows: they can be copied from yours. Also `monolith fonts` (#99).
- A long text typed into a number's box in Settings can't end the shell any more.
- Nor can dragging a menu to an edge in Settings on an upright monitor, or making a version of a clip on a very narrow screen.
- The login screen's page has no empty headings while its theme isn't set up.
- A window title or a song's name thousands of letters long no longer stops the bar for a moment.
- Lyrics files with a time offset of their own are followed.
- A repeating calendar entry ends on the right day in your time zone.
- Whiteboard: closed with the button still down, what you were drawing is kept. A drawing with many pictures doesn't read them all again at each repaint, and Undo waits while something is being moved.
- Turning off "Apps follow dark or light" gives your GTK theme from before back.
- Uninstalling an app from the launcher finds its package on systems that have more than one package tool, and an AppImage with spaces in its path. A Flatpak is found too: it said no package manager had installed it.
- Hyprland: borders and workspaces are written for the config it really reads, when you have both a .conf and a .lua. HDMI scaling set on another desktop stays when you change a screen there.
- A live wallpaper fills the screen when its scale goes from 200% to 100%. It stayed in a quarter of the screen, the rest black, until it was picked again.
- The timer and the stopwatch count the time the computer slept: a 30 minute timer rang 20 minutes late after 20 minutes of sleep.
- The clock, the calendar and the widgets follow a new time zone by themselves, without the shell being restarted.
- A laptop with two batteries (many ThinkPads) shows both as one, in the bar and the widgets. One of them was shown, whichever came first, and the low battery warning could stay away.
- What moves in the shell (wavy song lines, lava, snow) stays smooth after days without a restart.
- A wallpaper slideshow goes on when the clock was ahead for a while (Windows on the same computer does that), and night light set to Always no longer turns off for the minute before midnight.
- Settings files that are links into a dotfiles folder stay links when a default app, the icon pack or one of Bedrock's settings is changed. The link was replaced by a plain file.
- A colour that got damaged in a widget's settings, or a styles file cut short by an update that broke off, no longer ends the bar or Bedrock.
- Lights get their colours back on the right device after a restart, also with two of the same kind.
- A notification's buttons work from the bell's list too. Once its pop-up was gone they did nothing, Monolith's own "Go back" and "Update" among them.
- Pinning a picture in the clipboard history no longer shows the small picture of one you unpinned before.
- Sound bars move again after the sound server restarts. They stood still until the shell did.
- A profile no longer loses your title bar buttons when Desktop mode is turned off after switching to it.
- The microphone check works with PipeWire older than 1.4, where it always heard nothing at all.
- Volumes and the balance are read right when the whole system is set to a language with decimal commas (LC_ALL).
- The weather is asked for again on waking. It showed last night's for up to the whole wait.
- Stopping the search for new Bluetooth devices really stops it.
- Other languages: "Clear" on a button is no longer the weather's word (over the notifications it said "a cloudless sky" in 15 languages).
- Other languages: a song, a window or an app's notification whose words happen to be Monolith's own ("Home", "Open") stays as it is. A song called "Home" was translated.
- niri: a config of your own with blocks written on one line is edited correctly. niri refused such a file as a whole afterwards, so the next login had no keys and no Monolith. Every change is now shown to niri first, and taken back if it says no.
- An older niri that doesn't know a newer setting (blur, recent windows) no longer refuses Monolith's part of the config: that setting is left out.
- niri: settings for every window go into the rule for every window, not into one app's.
- Config files that are links (dotfiles kept in a repository) stay links for sway, Hyprland, mango and workspaces too, and other letters in them are kept as they were.
- Notes on the desktop show what you changed right away.
- The Dot looks (clock, date, calendar, usage) have words in Greek, Russian, Japanese and other languages without dotted letters. They were empty.
- Week days in the calendar widgets are in your language, in a size that keeps them apart, and Greek capitals have no accents.
- Other languages: "Length" in the converter is a distance, not a duration; "Open" on a Wi-Fi network says "No password"; the Home key isn't the home folder; "Light" in the welcome tour isn't "bright".
- Temperatures follow °F in every usage widget and in Quick access, and with no sensor or battery a widget shows "--", not 0.
- Quick access: a long note scrolls to where you type, and a long link is broken into lines.
- Hours in the control center's weather show the moon at night.
- Wallpapers: `~` works in the folder setting, a Wallhaven page that failed is asked for again, and a picture that can't be read stops loading for ever.
- The wallpaper picker and the widgets' ready-made layouts fit narrow screens.
- The widget editor no longer writes "Music · when something plays" over a widget that already says nothing is playing.
- Album covers whose address changes for each song are shown for the right one.
### Strata
- A Refresh button on the toolbar, beside the arrows. It was there before, but switched off and called "Read again". Settings → Toolbar turns it off or moves it.
- In a very narrow window the toolbar's menu button stays in sight: other buttons step aside.
- Renaming a file with a long name in the icon view: the text moves along with the cursor, so its other end can be reached.
- The side bar always shows where you are: in a folder inside one of its places, the closest one is marked. After going back it could show nothing.
- Pasting always takes what you copied last. A file cut earlier could be moved when the same file was copied in another window, or when an address on the network was copied.
- A default app you pick holds on every desktop, and Open with notices when an app's entry changes.
- White page icons keep their lines in light styles. They were solid black.
- A phone that doesn't answer no longer holds up other drives.
- Nothing moves on a guess: when the clipboard doesn't answer in time, Paste says so. What you cut in one window stays cut when an older move in another one ends, and what the desktop's clipboard wouldn't take still pastes in that window.
- A folder copied in Strata pastes into the path bar as its path.
- Files whose names aren't text open in the app you pick, and app entries with an empty option or a %% are read right.
- The Recent list stays whole when an app writes it differently, or at the same moment.
- A camera plugged in again opens as it is now, not as the empty folder from before.
- When what you cut couldn't be moved, copying words elsewhere afterwards pastes those words, not the old files.
- Taking a phone out says so only when it really can be taken out.
- Moving a folder to a USB stick, or another drive that doesn't tell capitals apart, keeps both of two files called “A.txt” and “a.txt”. The second took the place of the first, and the move then removed both originals.
- A move to a server that turns out to be full, or drops out, no longer removes the originals: they go only once the copy is known to be written.
- Joining folders on a drive without links no longer loses the file a link was to replace.
- Moving or deleting everything a search found goes on when a folder and something inside it were both found.
- Moving something you aren't allowed to move says so at once, instead of copying it all and leaving two.
- Only the capitals of a name can be changed on a USB stick too, and pressing Enter without typing never changes a name.
- Unpacking: folders that are only for reading come out, and when one of several archives is broken the others are still shown and can be taken back. Converting what is inside a folder keeps a file that already has the new name.
- Move to trash works on NTFS drives. It said the drive's trash wasn't yours, and a file you replaced there was gone for good.
- Tags can be changed on Opus and Ogg songs with a cover, and the cover stays.
- A side bar search or a tab in a folder on a server that's gone no longer freezes the window.
- Enter on Cancel in a window cancels. It also did what the window was for: renamed all the files, for one.
- Opening a file in a terminal app (Vim, Nano) hands it the file in GNOME's, Ptyxis' and Xfce's terminal too.
- After an update, a Strata that's still open can open new windows, and drives go on being mounted at login.
- Moving files to a server through rclone sends each one before the original goes, not five seconds later.
- "Open in a new window" and "Open as administrator" open the right folder when its name ends in a space.
- What you trash in a btrfs subvolume inside your home shows up in Trash.
### Bedrock
- X11 apps open on systems without systemd that never ran an X server (Alpine, Void, the BSDs): Bedrock makes the folder their sockets need.
- An app's open menu is closed when the screen locks: it kept the keys, and what was typed on the lock screen went into it.
- Xwayland ending on its own no longer leaves its windows in the layout with nothing to close them by, and it's started again for the next app.
- A window's edge pressed and let go without moving it no longer sends the window back there later.
- A screen switched on while another session is in front lights up when you're back.
- The key you locked with isn't held down any more after unlocking.
- With no screen connected, a notification or a menu no longer ends the session.
- A program that asks Bedrock things and never reads the answers is let go of.
- One screen that the graphics card keeps refusing no longer ends the whole session after ten seconds while the others are fine: it's tried again every five.
- An unplugged screen's pictures are let go of.
- A screen that's turned round is shared the right way up. Discord and other apps showed a screen turned 180° upside down, and one turned 90° lying on its side.
- Anything see-through shows what's under it, blurred: a menu or bar in any style with Transparency on, a window that asks for blur (kitty, foot, Ghostty), and a see-through title bar. The widgets and the windows underneath are in it, not the wallpaper alone. Up to three windows lying over others get this at once; more than that, and those further back show the widgets and the wallpaper.
- `bedrock ipc mem` lists the pictures kept for this (`glass`, `glass_kb`): one screen-sized picture for the panels, one for the windows, given back three seconds after the last see-through thing is gone.
- A screen the login screen turned off or held on to as it went away is set up again. Bedrock could stay dark, or end, when that happened. For a screen that is dark anyway: `bedrock msg screens-again`.
- A layout for each workspace: Settings → Windows → Workspaces. One can be Tiling, another Canvas, the rest Scrolling. Super+Alt+P then changes only the workspace you're on.
- Sharing the screen works on Debian 13: its older xdg-desktop-portal-wlr ended every share as it began, and the picker said there was no screen to share. The files that tell apps how to share are written before the first login's apps start, and a notification says when a part for it isn't installed.
- Bedrock starts when Xwayland can't: apps for X11 don't open then, everything else does.
- Turning the wheel a little with one key held and a little with another no longer runs the second one's shortcut.
- A turn of the wheel begun on one screen doesn't change the workspace of the next.
- Two apps that ask for the same shortcut at once no longer both get it, and the window for picking keys says when the app uses them already.
- An app's shortcut that has become one of yours, or another app's, is asked about again instead of doing nothing. A shortcuts file with a mistake in it is never written over.
- A layout picked with Super+Alt+P in Desktop mode is kept for that workspace, and it says when it couldn't be saved.
- Unplugging a zoomed screen no longer keeps the others drawing, and a touch on the lock screen lands where your finger is with zoom on.
- Screens made smaller stay so when the file with their sizes can't be read.
- `watch-keys` takes `"take": true`: a small menu that's open gets Escape, and the window doesn't.
- "Window opacity" and "Other windows' opacity" (Settings → Windows) work on Bedrock. They did nothing there.
- Closing or minimising a window in Desktop mode or Canvas gives the keys to the window you used before it, and that one is on top. It was the one opened beside it, which came up from behind.
- A very bouncy animation no longer makes a window that gets much smaller flicker on its way, and odd values in Bedrock's own settings files (gaps, a screen's scale) are kept within what a screen can show.
- Pictures, files and formatted text copied in an X11 app can be pasted in Wayland apps. Only plain text came through; anything else pasted nothing.
- A large text copied in an X11 app is pasted as it was. Four bytes that don't belong to it came in front, and on a busy PC the end of it could be missing.
- Very large copies between X11 and Wayland apps take a moment. 100 MB held everything up for 26 seconds; it takes 0.14 now.
- Xwayland crashing no longer takes the whole session with it when something was just being pasted, or an X11 app was asking for something at that moment. X11 apps can be opened again a few seconds later, from the shell's menus too.
- Xwayland ending while it's still starting no longer keeps a whole processor core busy until you log out, and X11 apps still work afterwards.
- What you copied is never written into Bedrock's log. A copy that was cut off had all of it in there.
- An X11 window its app hides while you drag it stays hidden. An empty one was put back.
- Unplugging a second graphics card or a DisplayLink dock no longer ends the session when the next app closes.
- An X11 app can bring its own window to the front: a click on its notification or tray icon, or a link opened in one that runs already, goes to it. Nothing happened. When you're typing or playing somewhere else it asks for you in the bar and the taskbar instead, and so does an app that flashes its window.
- With an input method (fcitx5) on, menus stay open: right-click menus and dropdowns closed the moment they opened. The first letter typed into the launcher from a text field isn't lost, a second input method no longer switches off the first, and `wtype` beside one types the right letters.
- A game or Windows program can choose its screen: with two of them, one opened on the second and set to cover the first never went fullscreen. Asked to minimise or maximise itself on tiles, it's answered: it stayed convinced it was minimised, or as big as the screen, and drew nothing or took clicks in the wrong place from then on. In Desktop mode it's told when it is minimised and when it's back, so it stops drawing meanwhile.
- Vulkan games and videos on another workspace go on, slowly, where they stood still until you came back.
- On the canvas, a new window always comes into view. After one that draws only once (a simple app at rest), the next opened out of sight, with the keyboard.
- A misbehaving app can no longer end or freeze the whole session in five ways found by trying them, and unplugging a screen no longer takes apps down with it.
- Touch: a tap outside an open menu closes it, and a touch the system calls off (a pen comes near) no longer leaves a finger "down" in the app.
- Desktop mode: the dialogs of X11 apps and Windows programs (Save as, "Save changes?") have a title bar to move and close them by.
- Turning a screen back from portrait while it's shared no longer ends the session.
- A screen unplugged and back, or a monitor that slept, returns to its own side. With no places set in Displays, left and right were changed round.
- Apps are told where a screen really is after another one came, went or changed its size: menus of X11 apps and screenshots of a region could land in the wrong place.
- A laptop's screen set to show the TV gets a desktop of its own when the TV is unplugged, and shows it again when it's back. There was no screen at all.
- Screens that are off stay off when a monitor drops its connection in its sleep. They came on again, showing black.
- `outputs.toml` and `[output.…]` in config.toml count as soon as the settings are read again, also a line taken out: a turn, a scale or a mode stayed until the next login.
- Night light is right again after a visit to a text console or another desktop.
- A USB dock with its own display chip no longer turns glass and blur off on every screen, a second graphics card that can't draw no longer ends the session, and a screen whose first picture failed is tried again.
- A monitor that was switched off, slept or was unplugged gets its windows back when it's on again, each on its workspace and in its place. They stayed piled up on the other screen. A window you moved yourself meanwhile stays where you put it.
- A window moved to a screen where another is fullscreen is in front there, and going to a workspace with a fullscreen window gives that one the keyboard. What you typed went to a window hidden behind it.
- Canvas: after closing, minimising or sending away a window, the keyboard goes to one you can see. With none in view, the view goes to the next one.
- Canvas: windows keep their size when Desktop mode is turned on and off. Each time they came back a title bar's height shorter.
- With an app's menu open, what you type in the launcher goes to the launcher, and on another workspace to the window there: the menu closes. It kept the keyboard till you clicked.
- A window closing, on any workspace, no longer takes the keyboard from a panel you're typing in, such as Settings.
- A window being resized when the screen locks is let go of. It kept jumping back to where it was held.
- A window dropped on a screen, or carried to a workspace, where another is fullscreen is in front. It went behind it, and got the keyboard there.
- A maximised window dragged with Super comes back to its own size under the pointer in every layout, and by its title bar on the Canvas too. It snapped back, or stayed as big as the screen.
- X11 windows resized by their left or top edge follow that edge. They grew the other way and jumped when let go.
- An app can't resize a tile over its neighbours by its own edge.
- Desktop mode: an app opened by a finger or a pen opens in front, as with the mouse.
- An app rule that opens an app maximised on the Canvas: it has a sensible size when it's not maximised any more. It became a sliver.
- Alt+Tab from a mouse button ends at once, so a fullscreen window you left that way gives way as it should.
- Desktop mode: after a right-button drag in a game the pointer comes back where it was, not a title bar's height too high.
- A window held by the mouse while the layout changes goes to its place when let go, and keeps no size of its own.
- Tiles just past the screen's edge in Scrolling draw their new size. They came into view with the old one.
- A window can't be dragged to a sliver, and an app closed as one no longer opens as one.
- A see-through border on square windows has the right colour.
- Canvas: the view moved absurdly far by a script no longer breaks where new windows go.
### Vessel
- Every game has a page: click its cover (a double-click still plays it), or ⋯ → "Its page". It shows what the game is, its screenshots, your time in it and more. Escape or the mouse's back button goes back. The description and pictures come from Steam's shop, which is sent the game's name; Settings → Game pages and saves turns that off. Private games and apps are never looked up unless you click for it.
- Save backups: a game's saves are copied each time you've played it, and one click puts an older copy back. The present saves are copied first, so that can be undone too. Vessel finds most saves by itself, and you can pick the folder on the page. The copies can go into a synced folder (Settings → Game pages and saves).
- Time to beat: how long people on Steam play it, a button that opens HowLongToBeat, and your own number with how far along you are.
- Achievements, for the games your own Steam keeps them for on this PC.
- RAR sets that start with part01 or part001 are found, and Linux programs with a dot in their name.
- Libraries aren't offered as the game any more, and games with everything built in are found.
- Updates and Proton builds are always the ones for your PC's processor, and each download is checked against its own checksum.
- Turning off "Open .exe files with Vessel" can be tried again when it failed. Pictures no longer in use are cleared away.
- Two games of the same name are told apart in the cover picker, and a menu shortcut that couldn't be updated is said.
- Save backups: the copy being put back is never cleared away while it's used, the safety copies don't push out the automatic ones, and a copy you made yourself stays yours.
- Downloading a Proton, or Vessel's own update, no longer stops after 30 seconds: on most connections it never finished.
- Games with names in Greek, Cyrillic, Japanese and other letters each get a prefix of their own. They all shared one. Games you have keep theirs.
- Moving a game to a drive that doesn't tell capitals apart stops and says so when two of its files would become one. One of them was lost.
- Escape closes an open list in a game's settings or in Settings, not the whole window with what you typed in it.
- A shortcut to a game made while Vessel was open during an update works.
- Vessel's own update can't be started twice. The second wrote into the first one's file, and Vessel could end up broken.
- With many games, scrolling and starting one is smoother: every Proton folder was read for each game, for every picture on screen.
- The Wine you picked stays picked when its drive is away and you change something else.
### Login screen
- The login designs' little previews in Settings keep their dark ground in Liquid Glass: white clocks stood on light glass.
- Settings → Lock & idle → Login screen moves twice as smoothly: the preview and the six designs are drawn once and kept. They were drawn again for every frame of the page, 8 ms each; now 4.5.
- A log out could end on a black screen with a blinking _, on any desktop and most of all on Gentoo: the login screen was set to run on a Weston that couldn't start there, and SDDM tries only once. It now uses what works on your PC, tries again, and goes on to the next one if that fails. An update repairs a login screen Monolith set up before.
- On Gentoo the login screen runs on X11 unless you pick Wayland. On Alpine it had only half of Weston and didn't come up at all: the rest is installed now, by an update too.
- Six login screens: Plain, Orbit, Split, Poster, Card and Terminal (Settings → Lock & idle → Login screen → Design).
- The session's name at the bottom left can go, so only its icon and arrow stay: Settings → Lock & idle → Login screen → "The session's name". A click opens the list as before (#96).
### Window managers
- Another window manager without logging out. Settings → Extras → Other desktops: click one, say yes, and it starts in place of the one you're on. No login screen, no password; your apps open again on their workspaces, your settings come along. One that can't start brings you back, with the reason. Also `monolith switch NAME`. Where the login screen starts niri, Hyprland and the others directly, `monolith session --setup` adds one entry, Monolith, that can do it.
- Before a switch that has to go by the login screen, the question says whether the desktop will be picked for you there. It promised that also where the login screen couldn't: an older copy of Monolith's (`monolith login-theme` brings it up to date) or another login screen. Then it says to pick it yourself.
- Hyprland and mango configs kept in another folder and linked in (stow, a dotfiles repo) are set up and undone in full: the links stay, and nothing of Monolith is left in your files.
- An update brings Bedrock and niri's keys up to date too when you update from another desktop.
### Installing and removing
- `monolith remove` says so first when Bedrock is the only desktop on the computer: without it there's only a text console to log in to.
- With two accounts on Monolith, removing one leaves the login screen and lock screen files the other one uses.
- An update that breaks off halfway keeps the version to go back to, and puts the shell you had back whole.
- Shortcuts of yours that work only in a mode of their own (a submap on Hyprland, a `mode` on sway) stay there. One on a plain letter could end up everywhere, and that letter opened the launcher instead of being typed.
- A start-up line that starts a bar and other things together (`waybar & nm-applet`) loses only the bar: the others still start.
- sway: commands written over several lines are turned off whole. With such a line for swayidle, Monolith couldn't be set up at all.
- niri: shortcuts with a comment after them are understood: they're in Settings, they come along to other desktops, and Monolith doesn't take their keys twice.
- "Change the setup" starts from what you have. It started from a first install's choices, so going through it for one thing gave niri Monolith's config again, put a login screen you had moved to X11 back on Wayland, and set one up when you had none. Reinstall still starts from scratch.
- With doas instead of sudo (Alpine, Chimera, FreeBSD) the installer's password page never took the right password. The terminal asks for it now.
- Someone with NOPASSWD who's also in a group that asks for a password no longer sees the installer close by itself.
- Fedora: the login screen can be switched between Wayland and X11. The one that was there stopped the other from being installed. Fedora KDE no longer says a login screen package failed.
- In a very small terminal (a phone over SSH) the installer uses its plain menu, and that menu scrolls when it's longer than the terminal. Ctrl+C leaves.
- WezTerm picked on Fedora or Chimera becomes the terminal Mod+C opens.
- A niri config of your own that you chose to keep is left alone by the later steps: only the lines you agreed to are added.

### System check
- System check (Settings → General → System check, or `monolith doctor`): 24 looks at the shell, the desktop, sound, screen sharing, Flatpak, fonts and the login screen. What can be repaired is repaired and looked at again; the rest says which step is yours. A quiet look once a day, a report to copy.
- It heals itself: a shell that freezes is started again; one that keeps stopping starts in safe mode, with your settings untouched; a broken settings file is replaced by the last good copy (one a day is kept, any of them can be brought back).
- Undo in Settings: Ctrl+Z takes the last change back, Ctrl+Shift+Z does it again, and the System check page lists what you changed lately.
- A screen's new resolution, scale or rotation goes back by itself after 15 seconds unless you keep it.
- The version before is kept at an update: `monolith rollback`, or Settings → General → Updates & about.
