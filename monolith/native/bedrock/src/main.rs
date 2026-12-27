//! Bedrock: the Wayland compositor for the Monolith desktop.
//!
//!   bedrock                 start (inside another desktop: in a window; on a TTY: the whole screen)
//!   bedrock --winit         in a window of the desktop it's started in
//!   bedrock --tty-udev      on the screens themselves (a TTY, a login manager's session)
//!   bedrock msg ACTION…     one of its actions: mode-next, mode drift, workspace 2, spawn kitty…
//!   bedrock ipc CMD         a request: windows, workspaces, outputs, mode, subscribe…

#[cfg(feature = "memprof")]
#[global_allocator]
static TRACKER: bedrock::memprof::Tracker = bedrock::memprof::Tracker;

fn usage() {
    #[allow(clippy::disallowed_macros)]
    {
        println!("Bedrock {}: the Wayland compositor for the Monolith desktop", env!("CARGO_PKG_VERSION"));
        println!();
        println!("  bedrock                 start it (in a window inside another desktop, else on the screens)");
        println!("  bedrock --winit         in a window of the desktop it's started in");
        println!("  bedrock --tty-udev      on the screens themselves");
        println!("  bedrock msg ACTION...   one of its actions (mode-next, mode drift, workspace 2, spawn kitty...)");
        println!("  bedrock ipc CMD         a request (windows, workspaces, outputs, mode, subscribe...)");
        println!();
        println!("Settings: {}", bedrock::config::path().display());
        println!("Super+Alt+P switches the mode: Scrolling, Tiling, Canvas.");
    }
}

/// The desktop before the programs on it, for the processor: with every core busy (a big build, a
/// game loading) each frame and mouse move waited its turn behind them, and everything stuttered.
/// Only this thread, and only where the system lets it (else as before); the programs started from
/// here don't have it. BEDROCK_NO_PRIORITY=1 leaves it out
fn first_in_line() {
    if std::env::var_os("BEDROCK_NO_PRIORITY").is_some() {
        return;
    }
    #[cfg(target_os = "linux")]
    unsafe {
        // (the kernel asked itself, with the one number it reads: musl's sched_param has more in it, so
        // Bedrock didn't build on Alpine, Chimera or Void with musl, and its sched_setscheduler
        // only ever says no)
        let policy = |policy: libc::c_int, priority: libc::c_int| libc::syscall(libc::SYS_sched_setscheduler, 0, policy | libc::SCHED_RESET_ON_FORK, &priority as *const libc::c_int);
        if policy(libc::SCHED_RR, 1) != 0 {
            // (no real-time allowed: a better place among the ordinary ones, if that is)
            if policy(libc::SCHED_OTHER, 0) == 0 {
                libc::setpriority(libc::PRIO_PROCESS, 0, -10);
            }
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("msg" | "ipc" | "action") => std::process::exit(bedrock::ipc::client(&args)),
        Some("--help" | "-h" | "help") => return usage(),
        Some("--version" | "-V") => {
            #[allow(clippy::disallowed_macros)]
            {
                println!("bedrock {}", env!("CARGO_PKG_VERSION"));
            }
            return;
        }
        _ => {}
    }

    // (before anything is allocated on another thread)
    bedrock::mem::tune();

    if let Ok(env_filter) = tracing_subscriber::EnvFilter::try_from_default_env() {
        tracing_subscriber::fmt().compact().with_env_filter(env_filter).init();
    } else {
        tracing_subscriber::fmt()
            .compact()
            .with_env_filter(tracing_subscriber::EnvFilter::new("info,smithay=warn"))
            .init();
    }
    profiling::register_thread!("Main Thread");

    // (names another desktop left behind, in a login profile or the user's session: what's started
    // here would take Bedrock for that one)
    for v in ["HYPRLAND_INSTANCE_SIGNATURE", "NIRI_SOCKET", "SWAYSOCK", "I3SOCK", "MANGO_INSTANCE_SIGNATURE", "DRIFTWM_SOCKET", "UMBRIEL_SOCKET", "BEDROCK_SOCKET"] {
        std::env::remove_var(v);
    }
    // (what Bedrock starts knows where it is)
    std::env::set_var("XDG_CURRENT_DESKTOP", "Bedrock");
    std::env::set_var("XDG_SESSION_DESKTOP", "Bedrock");
    std::env::set_var("XDG_SESSION_TYPE", "wayland");
    // (Electron apps as Wayland apps, unless you set it yourself: Discord as Arch and most others
    // start it ran through XWayland, and sharing the screen sent one frozen picture with the sound
    // going on (it could only capture XWayland's own screen). As a Wayland app it shares through
    // the portal. This session's apps only: other desktops never see it)
    if std::env::var_os("ELECTRON_OZONE_PLATFORM_HINT").is_none() {
        std::env::set_var("ELECTRON_OZONE_PLATFORM_HINT", "auto");
    }

    let nested = std::env::var_os("WAYLAND_DISPLAY").is_some() || std::env::var_os("DISPLAY").is_some();
    let backend = match args.first().map(String::as_str) {
        Some(b) => b.to_string(),
        None if nested => "--winit".into(),
        None => "--tty-udev".into(),
    };
    match backend.as_str() {
        "--winit" => {
            // (only to try it out: a test session isn't to get in front of the real one)
            if std::env::var_os("BEDROCK_FIRST").is_some() {
                first_in_line();
            }
            tracing::info!("Bedrock {} in a window", env!("CARGO_PKG_VERSION"));
            // (in a window only when asked: BEDROCK_WATCHDOG=1)
            if std::env::var("BEDROCK_WATCHDOG").is_ok_and(|v| v == "1") {
                bedrock::watchdog::start();
            }
            bedrock::winit::run_winit();
        }
        "--tty-udev" => {
            tracing::info!("Bedrock {} on the screens", env!("CARGO_PKG_VERSION"));
            bedrock::watchdog::start();
            first_in_line();
            bedrock::udev::run_udev();
        }
        other => {
            tracing::error!("Unknown option: {other}");
            usage();
            std::process::exit(2);
        }
    }
}
