//! Each Settings page's rows in the order the Quickshell shell's page had them (read off
//! hub/settings/*.qml), with its headings: "#…" a section heading (ui/SectionHead.qml), "##…" a
//! title, "~…" a note in small type, "---" a line across the page between two of its parts (lines
//! above headings and round a switch with its settings come by themselves: prefs.rs with_lines).
//! Rows a page has beyond these come after. A switch stands above the settings it switches.

pub static ORDER: &[(&str, &[&str])] = &[
    ("About", &["*Monolith ", "@about:pc", "@about:update", "@about:changelog", "---", "Check automatically", "Check every", "---", "Experimental features", "@about:exp", "---", "Welcome tour", "Keybinds", "@small:Clean up", "…", "@about:recheck"]),
    ("Animations", &["#The shell (menus, the bar, pop-ups)", "~Point at the preview to play it", "@anim:preview", "Animations", "Smooth sailing", "=theme.animSpeed", "#Windows (niri)", "Window animations", "Overall speed", "Ready-made sets", "…"]),
    ("Appearance", &["Dark or light", "Apps follow dark or light", "---", "Font", "@look:fontpreview", "---", "Icons", "@look:icons", "---", "Cursor", "@look:cursors"]),
    ("Apps", &["Apps in the launcher"]),
    ("BarLayout", &["Desktop mode is on", "#Style and place", "Position", "#When it shows", "When it shows", "#Size and spacing", "Space from the edge", "Border width", "Border's inside corners", "Frame outline", "Outline width", "Height", "Length", "Share of the screen", "Length in pixels", "At least this long", "#Look", "Bar opacity", "Modules on their own pills", "Space between modules", "Space between left, middle and right", "Screens with a bar", "Seconds", "Hours over minutes", "12-hour time", "Date", "Date layout", "Day of the week", "Switching animation", "Space between them", "Look", "Bars", "Width", "Height", "Gap between bars", "Grows from", "Bar ends", "How tall loud parts get", "Height when silent", "Movement", "Fade towards the edges", "Quiet bars are dimmer", "Colour", "Blend into", "Show with nothing playing", "What it hears", "System stats", "A click opens", "Now playing peek", "Volume number"]),
    ("Capture", &["Save and copy as soon as you let go", "Copy when saving", "Screenshot folder", "Preview after a shot", "Preview corner", "Preview stays for", "File type", "Quality", "---", "Editor", "Tools in the capture menu", "Delay in the Capture page", "Text languages", "---", "Recordings", "Keybinds", "In the capture menu"]),
    ("Colours", &["Kitty", "GTK apps", "Qt apps", "---", "Dark or light apps", "Reapply colours"]),
    ("DefaultApps", &["@text:The app that opens each kind of file or link, for every app and the file manager. Only apps that say they can open it are listed.", "Web browser", "File manager", "Text editor", "Video player", "Music player", "Image viewer", "PDF viewer", "Email", "Archive manager"]),
    ("DesktopMode", &["Desktop mode", "---", "Where the taskbar goes", "Apps on the taskbar", "Start button", "Taskbar size", "---", "Windows float", "Remembered window sizes", "---", "Title bars", "Title bars on every window", "Double-click speed", "No title bar for", "---", "Icons on the desktop", "Icon size", "Home on the desktop", "Trash on the desktop", "---", "Show desktop", "Minimising", "---", "Your bar and dock"]),
    ("Desktop", &["Desktop widgets", "---", "GitHub widget", "Picture widget's picture", "Shadows under widgets", "---", "From a keybind"]),
    ("Devices", &["@small:Microphone", "Microphone level", "@dev:mics", "@small:Camera", "Look through the camera"]),
    ("Dock", &["Desktop mode is on", "Dock", "#Where it sits", "Position", "=dock.margin", "#When it shows", "When it shows", "Hides after", "Keep windows clear of it", "Above fullscreen apps", "#Apps", "Open apps that aren't pinned", "Unpinned open apps", "Open apps only on their screen", "Most apps shown", "Edit the dock", "Pinned apps", "#Size and look", "Size", "Space between apps", "Magnify on hover", "Open-window dots", "Glass", "Icons", "Tint colour", "Dock opacity", "Outline", "---", "Its own roundness", "=dock:radiuspx"]),
    ("Effects", &["#See-through panels", "Transparency", "Panel opacity", "Blur behind panels", "Blur over fullscreen apps", "Blur strength", "#Finishes", "Material", "Texture", "---", "Film grain", "Edge light", "#Shadows", "Shadows", "Strength", "Softness", "Distance", "Direction", "Colour"]),
    ("Fastfetch", &["Fastfetchlings", "Fastfetch's own colours", "@ff:cards"]),
    ("General", &["Your picture", "---", "Location", "@found", "Temperature units", "Weather refresh", "---", "Lyrics from the internet"]),
    ("Idle", &["When you're away", "Lock after", "Screens off after", "Dim first", "Suspend after", "Not while playing", "@small:Lock screen", "Each screen its own lock screen", "Password box on", "Arrange the lock screen", "Media on the lock screen", "Lock now", "@small:Your own actions", "Run a command when you're away"]),
    ("Input", &["@small:Keyboard", "Keyboard languages", "Repeat delay", "Repeat rate", "Num Lock on at login", "@small:Mouse", "Mouse speed", "No acceleration", "Mouse scroll speed", "Natural scrolling (mouse)", "Hide the pointer when it's still", "Hide after", "@small:Touchpad", "Tap to click", "Natural scrolling (touchpad)", "Off while typing", "Touchpad speed"]),
    ("MenuOpening", &["@menu:intro", "@menu:stage", "---", "Opening speed", "Closing speed", "How menus open", "Style effect speed"]),
    ("Menus", &["Menus share one window with tabs", "---", "*Out of the bar", "Hanging from the bar", "Floating", "---", "Open by hovering the edge", "Menu scroll speed", "@small:Each menu", "~Two choices for each, like the defaults above: out of the bar (first), and where it floats when it isn't (second)", "…"]),
    ("Night", &["Night light", "Warmth", "Schedule", "Custom hours"]),
    ("Notifications", &["Do not disturb", "---", "How long they stay", "While an app is fullscreen", "Thrown away", "Try it", "---", "Style", "Where at the side"]),
    ("Osd", &["Show a pop-up", "---", "Horizontal position", "Vertical position", "Direction", "---", "Volume", "Brightness", "Keyboard layout", "Caps Lock", "Num Lock", "Airplane mode"]),
    ("QuickAccess", &["Quick access", "---", "Edges", "Touching the edge", "Size when open", "Open on the last tool", "Edge thickness", "---", "Wait before it shows", "Wait before it goes", "Slide speed", "---", "Off in Game mode", "Disable during fullscreen applications", "Only on an empty workspace", "@small:Tools (in this order)", "#Whiteboard keys", "All whiteboard keys"]),
    ("Search", &["Terminal app", "---", "Usage ranking", "Forget what it learned", "---", "Width", "Height", "---", "All apps as a grid", "Grid columns", "Category tabs", "Results shown", "What you can type", "@small:Favourites", "Favourite apps", "Where the favourites are", "Favourites per row", "Favourites per row (beside the apps)", "@small:Hidden apps", "Hide apps from the launcher"]),
    ("Software", &["@small:Start at login", "=startup:find", "@su:list", "@small:AppImages", "The AppImages window", "AppImage folder", "Set up AppImages put in the folder", "@ai:list"]),
    ("SoundEffects", &["Sound effects", "Volume", "How they're played", "#Sound pack", "Use the style's sounds", "Your sounds folder", "A notification arriving", "Its sound", "Tone", "Your own sound", "Its volume", "Sound while fullscreen"]),
    ("Styles", &["##Style", "The shell's look", "@look:styles", "---", "Roundness", "Wavy lines", "Continuous corners", "Corner smoothing", "---", "Lights", "Snow", "Knitted pattern", "Waves", "Glass frost", "##Lava lamp", "Lava lamp", "Lava colours", "Lava's own colours", "Lava blobs", "Lava blob size", "Lava speed", "Lava strength", "Lava softness", "Lava stickiness", "##^Colours", "Where the colours come from", "Edit colours", "@edit:whole", "@edit:shell", "@edit:apps", "---", "=look:themefilter", "@look:themes"]),
    ("SysMon", &["Clicking the bar's stats", "What the bar shows", "#Warnings", "Warn me", "Video memory over", "Memory over", "CPU hotter than", "GPU hotter than"]),
    ("Wallpaper", &["@wall:now", "---", "Wallpaper folder", "Pick a wallpaper", "…"]),
    ("WallPlaylist", &["Change the wallpaper by itself", "When", "Every", "From", "Order", "A different one on each screen", "---", "Next wallpaper", "Add a time", "Favourites"]),
    ("Windows", &["Gaps", "---", "Borders", "Border width", "=border:active:mode", "=border:active:solid", "=border:active:a", "=border:active:b", "=border:active:angle", "=border:inactive:mode", "=border:inactive:solid", "=border:inactive:a", "=border:inactive:b", "=border:inactive:angle", "---", "Focus ring", "Window corners", "Window animations", "#Alt+Tab", "Window switcher", "In the theme's look", "Preview size", "Show after"]),
    ("Workspaces", &["@text:How many workspaces each screen keeps. They're always there, even when empty, and go back to their screen when it's turned off and on. 0: as many as you use (they come and go).", "…"]),
    ("WorkspaceSwitch", &["@ws:intro", "@ws:stage", "Style", "Speed", "Feel"]),
];

pub fn of(page: &str) -> &'static [&'static str] { ORDER.iter().find(|o| o.0 == page).map_or(&[], |o| o.1) }

/// Each row's control as the old page had it: (page, title, b'S' a segmented control / b'D' a
/// dropdown / b'F' a text box, its width, and what each dropdown choice says under its name).
pub static CTLS: &[(&str, &str, u8, f32, &[(&str, &str)])] = &[
    ("Menus", "Out of the bar or a side", b'D', 260.0, &[]),
    ("Menus", "Out of the bar or the frame", b'D', 260.0, &[]),
    ("Display", "Resolution", b'D', 200.0, &[]),
    ("Display", "Refresh rate", b'D', 200.0, &[]),
    ("Software", "Startup apps", b'F', 200.0, &[]),
    ("Windows", "Focused window's border", b'S', 170.0, &[]),
    ("Windows", "Other windows' border", b'S', 170.0, &[]),
    ("Windows", "Fades to", b'N', 190.0, &[]),
    ("BarLayout", "Position", b'D', 220.0, &[("top", "Along the top edge"), ("bottom", "Along the bottom edge"), ("left", "Down the left side"), ("right", "Down the right side")]),
    ("BarLayout", "When it shows", b'D', 250.0, &[("always", "Windows keep clear of it"), ("dodge", "Out of the way while a window is where it sits"), ("edge", "Auto-hide: away until you touch its edge")]),
    ("MiniBars", "When it shows", b'D', 250.0, &[("bar", "Goes away and comes back with the bar"), ("always", "There all the time"), ("dodge", "Out of the way while a window is where it sits"), ("edge", "Away until you touch its edge")]),
    ("Appearance", "Font", b'D', 300.0, &[]),
    ("Animations", "Ready-made sets", b'D', 220.0, &[]),
    ("Appearance", "Dark or light", b'S', 220.0, &[]),
    ("Capture", "Screenshot folder", b'F', 240.0, &[]),
    ("Capture", "Preview corner", b'D', 240.0, &[]),
    ("Capture", "File type", b'D', 220.0, &[]),
    ("Capture", "Editor", b'D', 220.0, &[]),
    ("Capture", "Delay in the Capture page", b'D', 220.0, &[]),
    ("DesktopMode", "Where the taskbar goes", b'D', 230.0, &[]),
    ("DesktopMode", "Apps on the taskbar", b'D', 230.0, &[]),
    ("DesktopMode", "Start button", b'D', 230.0, &[]),
    ("DesktopMode", "Icon size", b'D', 230.0, &[]),
    ("DesktopMode", "No title bar for", b'F', 300.0, &[]),
    ("Desktop", "GitHub widget", b'F', 220.0, &[]),
    ("Desktop", "Shadows under widgets", b'D', 220.0, &[]),
    ("Display", "Display", b'D', 300.0, &[]),
    ("Display", "Resolution", b'D', 200.0, &[]),
    ("Display", "Refresh rate", b'D', 200.0, &[]),
    ("Display", "Mirror", b'D', 230.0, &[]),
    ("Display", "Rotation", b'D', 230.0, &[]),
    ("Dock", "Position", b'D', 240.0, &[]),
    ("Dock", "When it shows", b'D', 250.0, &[("always", "There all the time"), ("dodge", "Out of the way while a window is where it sits"), ("empty", "When nothing is open on the workspace"), ("edge", "Away until you touch its edge")]),
    ("Dock", "Unpinned open apps", b'D', 240.0, &[]),
    ("Dock", "Glass", b'D', 240.0, &[]),
    ("Dock", "Icons", b'D', 240.0, &[]),
    ("Effects", "Material", b'D', 220.0, &[]),
    ("Effects", "Colour", b'D', 220.0, &[]),
    ("General", "Your picture", b'F', 260.0, &[]),
    ("General", "Location", b'F', 200.0, &[]),
    ("General", "Temperature units", b'S', 220.0, &[]),
    ("Idle", "Password box on", b'D', 240.0, &[]),
    ("Input", "Keyboard languages", b'F', 240.0, &[]),
    ("Keybinds", "Add a shortcut", b'F', 240.0, &[]),
    ("MenuOpening", "How menus open", b'D', 220.0, &[]),
    ("Menus", "Hanging from the bar", b'D', 260.0, &[]),
    ("Menus", "Floating", b'D', 260.0, &[]),
    ("Night", "Schedule", b'D', 220.0, &[]),
    ("Night", "Custom hours", b'F', 100.0, &[]),
    ("Notifications", "While an app is fullscreen", b'D', 240.0, &[]),
    ("Notifications", "Thrown away", b'D', 220.0, &[]),
    ("Notifications", "Style", b'S', 240.0, &[]),
    ("Notifications", "Where at the side", b'D', 220.0, &[]),
    ("Osd", "Direction", b'S', 220.0, &[]),
    ("Profiles", "Save these settings as a profile", b'F', 200.0, &[]),
    ("QuickAccess", "Edges", b'D', 220.0, &[]),
    ("QuickAccess", "Touching the edge", b'D', 240.0, &[]),
    ("QuickAccess", "Size when open", b'D', 240.0, &[]),
    ("QuickAccess", "Edge thickness", b'D', 240.0, &[]),
    ("Search", "Terminal app", b'F', 240.0, &[]),
    ("Search", "Where the favourites are", b'D', 240.0, &[]),
    ("Software", "Startup apps", b'F', 200.0, &[]),
    ("Software", "AppImage folder", b'F', 240.0, &[]),
    ("SoundEffects", "How they're played", b'D', 200.0, &[]),
    ("SoundEffects", "Your sounds folder", b'F', 280.0, &[]),
    ("SoundEffects", "Its sound", b'D', 220.0, &[]),
    ("SoundEffects", "Tone", b'D', 180.0, &[]),
    ("SoundEffects", "Your own sound", b'F', 280.0, &[]),
    ("SysMon", "Clicking the bar's stats", b'S', 260.0, &[]),
    ("Wallpaper", "Wallpaper folder", b'F', 240.0, &[]),
    ("WallPlaylist", "When", b'S', 260.0, &[]),
    ("WallPlaylist", "From", b'D', 240.0, &[]),
    ("WallPlaylist", "Order", b'S', 220.0, &[]),
    ("Windows", "Preview size", b'D', 220.0, &[]),
    ("WorkspaceSwitch", "Style", b'D', 220.0, &[]),
    ("WorkspaceSwitch", "Speed", b'D', 220.0, &[]),
    ("WorkspaceSwitch", "Feel", b'S', 220.0, &[]),
];

/// (Default apps: every row's picker is 280 wide)
static DEFAULT_APPS: (&str, &str, u8, f32, &[(&str, &str)]) = ("DefaultApps", "", b'D', 280.0, &[]);
pub fn ctl(page: &str, title: &str) -> Option<&'static (&'static str, &'static str, u8, f32, &'static [(&'static str, &'static str)])> { if page == "DefaultApps" { return Some(&DEFAULT_APPS); } CTLS.iter().find(|c| c.0 == page && c.1 == title) }

/// Settings the old pages gave no default for: their row shows as changed whenever they're set at all.
pub static NODEF: &[&str] = &["bar.clock.date", "bar.clock.dateLayout", "bar.clock.hour12", "bar.clock.seconds", "bar.clock.stackTime", "bar.clock.weekday", "bar.frameRadius", "bar.height", "bar.length", "bar.lengthMode", "bar.lengthPx", "bar.look", "bar.margin", "bar.minWidth", "bar.minis", "bar.opacity", "bar.pills", "bar.show", "bar.vis.colour", "bar.vis.colour2", "bar.vis.rest", "bar.vis.roundness", "bar.vis.scale", "bar.vis.smoothing", "capture.tools", "desktop.noBar", "desktop.sizes", "dock.show", "idle.actions", "idle.dimBefore", "idle.enabled", "idle.lockAfter", "idle.mediaPauses", "idle.screenOffAfter", "idle.suspendAfter", "launches", "nightlight.enabled", "nightlight.schedule", "nightlight.temp", "osd.y", "quick.drawKeys", "quick.tools", "search.hidden", "search.terminal", "software.appimages", "software.appimagesAuto", "theme.animations", "theme.mode", "theme.palette", "theme.panelOpacity", "theme.radius", "wallpaper.dir", "wallpaper.playlist", "weather.unit"];

/// A row's one button as the old page had it: (page, title, its words, its icon, in the accent).
pub static BTNS: &[(&str, &str, &str, &str, bool)] = &[
    ("Devices", "Look through the camera", "Show", "", true),
    ("About", "Welcome tour", "Show it", "", false),
    ("About", "Keybinds", "Open", "", false),
    ("Apps", "Apps in the launcher", "Show all", "", false),
    ("BarLayout", "Desktop mode is on", "Desktop mode", "arrow_forward", false),
    ("BarLayout", "Screens with a bar", "Open", "", false),
    ("Colours", "Dark or light apps", "Appearance", "", false),
    ("Colours", "Reapply colours", "Refresh", "", false),
    ("DesktopMode", "Remembered window sizes", "Forget them", "", false),
    ("Desktop", "Desktop widgets", "Edit the desktop", "edit", true),
    ("Dock", "Desktop mode is on", "Desktop mode", "arrow_forward", false),
    ("Dock", "Edit the dock", "Edit", "edit", true),
    ("Dock", "Pinned apps", "Reset", "", false),
    ("Idle", "Arrange the lock screen", "Edit", "edit", true),
    ("Idle", "Lock now", "Lock", "", false),
    ("Idle", "Run a command when you're away", "Add", "add", false),
    ("Notifications", "Try it", "Send", "send", false),
    ("Profiles", "Back up to a file", "Back up…", "download", false),
    ("Profiles", "Bring back from a file", "Open…", "folder_open", false),
    ("QuickAccess", "All whiteboard keys", "Reset", "", false),
    ("Search", "Forget what it learned", "Reset", "", false),
    ("Search", "Hide apps from the launcher", "Open", "", false),
    ("Software", "The AppImages window", "Open", "open_in_new", true),
    ("SysMon", "What the bar shows", "Open", "", false),
    ("Wallpaper", "Pick a wallpaper", "Open", "", true),
    ("WallPlaylist", "Next wallpaper", "Next", "skip_next", false),
    ("WallPlaylist", "Add a time", "Add", "add", true),
    ("WallPlaylist", "Favourites", "Open picker", "", false),
    ("Windows", "Window animations", "Open", "arrow_forward", false),
];

pub fn btn(page: &str, title: &str) -> Option<&'static (&'static str, &'static str, &'static str, &'static str, bool)> { BTNS.iter().find(|b| b.0 == page && b.1 == title) }

/// Sliders that end before their range does (the rest is typed): (page, title, where the slider ends).
pub static SLIDE: &[(&str, &str, f64)] = &[("Animations", "Overall speed", 5.0), ("Appearance", "Cursor", 96.0), ("BarLayout", "Height", 60.0), ("BarLayout", "Length in pixels", 2560.0), ("BarLayout", "At least this long", 1400.0), ("BarLayout", "Space between left, middle and right", 60.0), ("BarLayout", "Width", 200.0), ("Capture", "Preview stays for", 20.0), ("Display", "Scale", 2.5), ("Dock", "Hides after", 2000.0), ("Dock", "Most apps shown", 20.0), ("Dock", "Size", 120.0), ("Dock", "Its own roundness", 50.0), ("Idle", "Lock after", 60.0), ("Idle", "Screens off after", 120.0), ("Idle", "Dim first", 120.0), ("Idle", "Suspend after", 240.0), ("Input", "Repeat delay", 1500.0), ("Input", "Repeat rate", 100.0), ("Input", "Mouse scroll speed", 3.0), ("Menus", "Menu scroll speed", 3.0), ("Notifications", "How long they stay", 30.0), ("QuickAccess", "Wait before it shows", 1500.0), ("QuickAccess", "Wait before it goes", 2000.0), ("QuickAccess", "Slide speed", 800.0), ("Search", "Width", 1100.0), ("Search", "Height", 1000.0), ("Search", "Results shown", 20.0), ("Styles", "Roundness", 40.0), ("WallPlaylist", "Every", 240.0), ("Windows", "Gaps", 60.0), ("Windows", "Border width", 12.0), ("Windows", "Window corners", 40.0), ("Windows", "Show after", 600.0)];
pub fn slide(page: &str, title: &str) -> Option<f64> {
    if page == "Workspaces" { return Some(10.0); }
    if page == "Dock" && matches!(title, "How high it sits" | "How low it sits" | "Distance from the edge") { return Some(200.0); } SLIDE.iter().find(|x| x.0 == page && x.1 == title).map(|x| x.2) }
