//! Which Hyprland window a toplevel is (hyprland-toplevel-mapping-v1, from hyprland-protocols):
//! the toplevel list (ext-foreign-toplevel-list) names each window by an identifier that
//! `grim -T` captures, and this maps it to the window's address, the id Alt+Tab knows it by.
#![allow(dead_code, non_camel_case_types, unused_unsafe, unused_variables, non_upper_case_globals, non_snake_case, unused_imports, missing_docs, clippy::all)]

pub mod client {
    use wayland_client;
    use wayland_client::protocol::*;
    use wayland_protocols::ext::foreign_toplevel_list::v1::client::*;
    pub mod __interfaces {
        use wayland_client::protocol::__interfaces::*;
        use wayland_protocols::ext::foreign_toplevel_list::v1::client::__interfaces::*;
        wayland_scanner::generate_interfaces!("protocols/hyprland-toplevel-mapping-v1.xml");
    }
    use self::__interfaces::*;
    wayland_scanner::generate_client_code!("protocols/hyprland-toplevel-mapping-v1.xml");
}
