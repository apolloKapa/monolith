//! Hyprland's global shortcuts (hyprland-global-shortcuts-v1, from hyprland-protocols): a key
//! bound in Hyprland's config as `global, quickshell:monolith-alttab` reaches the client that
//! registered that id under that app id. The native shell registers the shell's own (app id
//! "quickshell"), so Monolith's Hyprland keys work unchanged.
#![allow(dead_code, non_camel_case_types, unused_unsafe, unused_variables, non_upper_case_globals, non_snake_case, unused_imports, missing_docs, clippy::all)]

pub mod client {
    use wayland_client;
    use wayland_client::protocol::*;
    pub mod __interfaces {
        use wayland_client::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("protocols/hyprland-global-shortcuts-v1.xml");
    }
    use self::__interfaces::*;
    wayland_scanner::generate_client_code!("protocols/hyprland-global-shortcuts-v1.xml");
}
