# Changelog

What changed in the newest versions of Monolith, newest first: the latest and the 4 before it
(older ones aren't kept). The shell shows this in Settings → Updates & about.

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
- Settings can have its pages on top: a slim row of icons floats at the side, and the open part's pages are tabs over the page, with the search beside its name. Pages that don't fit go under More. Settings → Appearance → Dark mode, font & icons → Settings window. The list at the side stays what you have until you pick it.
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

## 8.1.3 (24 December 2026)
### Login screen
- "Press Enter for me" (Settings → Lock & idle → Login screen): you're logged in as soon as your whole password is typed. The first time you press Enter yourself, and the login screen remembers how long the password is, never the password. After a wrong one, Enter is yours again.
- "Log in without a password", in the same place: Enter is enough at the login screen. It says first what that means: anyone who can get to your computer can get into it. The lock screen, sudo and the console still ask. Also as a command: `monolith login-password off` and `on`.
### Bar and menus
- Two new looks for the bar's Now playing, in Settings → Bar → Layout & modules → Module settings → Now playing → Look. Segments: joined pieces, one for the song and one for each button. Vinyl: the cover is a sleeve, and a disc slides out of it and turns while the song plays. The song's place is a small wave in both (straight with Wavy lines off), and the player card opens in the same look. The one from before stays the one you have until you pick another.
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
