//! The side bar's icon styles (#73): your icon set's own pictures, or a set of line drawings of
//! ours in the text's colour. Another style is one more entry in `Style::ALL`, with its name and
//! its drawings in `drawing()`; Settings → Icons shows whatever is in the list.

use crate::dir::Place;
use crate::i18n::tr;
use std::path::{Path, PathBuf};

/// what a row of the side bar is
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum What {
    Home,
    Recent,
    Starred,
    Desktop,
    Documents,
    Downloads,
    Music,
    Pictures,
    Videos,
    Projects,
    Public,
    Templates,
    Trash,
    Folder,
    Collection,
    Search,
    Computer,
    Drive,
    Stick,
    Phone,
    Camera,
    Server,
    Connect,
    Nearby,
}

impl What {
    /// the icon set's names for it (Settings' samples)
    pub fn set_names(self) -> &'static [&'static str] {
        match self {
            What::Home => &["user-home", "folder-home", "folder"],
            What::Documents => &["folder-documents", "folder"],
            What::Music => &["folder-music", "folder"],
            What::Pictures => &["folder-pictures", "folder-images", "folder"],
            What::Trash => &["user-trash", "trashcan_empty", "folder"],
            What::Drive => &["drive-harddisk", "drive-harddisk-system", "folder"],
            _ => &["folder"],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// the icon set's pictures, as everywhere else
    Set,
    Lines,
}

impl Style {
    pub const ALL: [Style; 2] = [Style::Set, Style::Lines];

    pub fn key(self) -> &'static str {
        match self {
            Style::Set => "set",
            Style::Lines => "lines",
        }
    }

    pub fn from_key(k: &str) -> Style {
        Style::ALL.into_iter().find(|s| s.key() == k).unwrap_or(Style::Set)
    }

    pub fn name(self) -> &'static str {
        match self {
            Style::Set => tr("Original"),
            Style::Lines => tr("Lines"),
        }
    }

    /// this style's own drawing of `w`, as the inside of an SVG 24 units on a side, white (it is
    /// coloured where it is drawn); None: the icon set's picture
    pub fn drawing(self, w: What) -> Option<String> {
        match self {
            Style::Set => None,
            Style::Lines => Some(format!(r##"<path d="{}" fill="none" stroke="#fff" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/>"##, lines(w))),
        }
    }
}

/// what Settings shows of each style
pub const SAMPLE: [What; 6] = [What::Home, What::Documents, What::Music, What::Pictures, What::Trash, What::Drive];

const FOLDER: &str = "M3.5 6.5A1.5 1.5 0 0 1 5 5h4.2l2.3 2.5H19A1.5 1.5 0 0 1 20.5 9v8.5A1.5 1.5 0 0 1 19 19H5a1.5 1.5 0 0 1-1.5-1.5z";
const PAGE: &str = "M13 3.5H7A1.5 1.5 0 0 0 5.5 5v14A1.5 1.5 0 0 0 7 20.5h10a1.5 1.5 0 0 0 1.5-1.5V9zM13 3.5V9h5.5";

fn lines(w: What) -> String {
    match w {
        What::Home => "M4 11 12 4.2 20 11v8a1.5 1.5 0 0 1-1.5 1.5h-13A1.5 1.5 0 0 1 4 19zM9.3 20.5v-6.2h5.4v6.2".into(),
        // (a clock, its rim an arrow going back)
        What::Recent => "M4.6 8.4a8.3 8.3 0 1 1-.9 3.9M4 4.2v4.6h4.6M12 7.6v4.8l3.2 1.9".into(),
        What::Starred => "M12 3.8l2.5 5.2 5.7.8-4.1 4 1 5.7-5.1-2.7-5.1 2.7 1-5.7-4.1-4 5.7-.8z".into(),
        What::Desktop => "M5 4.5h14A1.5 1.5 0 0 1 20.5 6v9a1.5 1.5 0 0 1-1.5 1.5H5A1.5 1.5 0 0 1 3.5 15V6A1.5 1.5 0 0 1 5 4.5zM12 16.5v3.7M8.3 20.2h7.4".into(),
        What::Documents => format!("{PAGE}M9 13h6M9 16.7h4"),
        What::Downloads => "M12 3.8v11.4M7.2 10.6l4.8 4.8 4.8-4.8M4 16.8V19a1.5 1.5 0 0 0 1.5 1.5h13A1.5 1.5 0 0 0 20 19v-2.2".into(),
        What::Music => "M9.2 17.4V6.2L20 4v11.2M9.2 10 20 7.8M9.2 17.4a2.8 2.8 0 1 1-5.6 0 2.8 2.8 0 0 1 5.6 0zM20 15.2a2.8 2.8 0 1 1-5.6 0 2.8 2.8 0 0 1 5.6 0z".into(),
        What::Pictures => "M5.5 4h13A1.5 1.5 0 0 1 20 5.5v13a1.5 1.5 0 0 1-1.5 1.5h-13A1.5 1.5 0 0 1 4 18.5v-13A1.5 1.5 0 0 1 5.5 4zM4 16l4.6-4.6L17 19.8M13.8 16.4l2.4-2.4 3.8 3.8M16.6 8.6a1.3 1.3 0 1 1-2.6 0 1.3 1.3 0 0 1 2.6 0z".into(),
        What::Videos => "M4.5 6h9A1.5 1.5 0 0 1 15 7.5v9a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 3 16.5v-9A1.5 1.5 0 0 1 4.5 6zM15 11l6-3.4v8.8L15 13".into(),
        What::Projects => format!("{FOLDER}M10 10.9l-2.3 2.3 2.3 2.3M14 10.9l2.3 2.3-2.3 2.3"),
        What::Public => "M12.4 8.2a3.4 3.4 0 1 1-6.8 0 3.4 3.4 0 0 1 6.8 0zM2.8 19.8v-1.3A4.3 4.3 0 0 1 7.1 14.2h3.8a4.3 4.3 0 0 1 4.3 4.3v1.3M15.6 5a3.4 3.4 0 0 1 0 6.4M18 14.5a4.3 4.3 0 0 1 3.2 4.1v1.2".into(),
        What::Templates => format!("{PAGE}M12 11.8v5.4M9.3 14.5h5.4"),
        What::Trash => "M4 6.8h16M9 6.8V5a1.3 1.3 0 0 1 1.3-1.3h3.4A1.3 1.3 0 0 1 15 5v1.8M6 6.8l.7 12.3a1.5 1.5 0 0 0 1.5 1.4h7.6a1.5 1.5 0 0 0 1.5-1.4L18 6.8M10 11v5.4M14 11v5.4".into(),
        What::Folder => FOLDER.into(),
        // (sheets, one on another)
        What::Collection => "M12 3.8 20.5 8.2 12 12.6 3.5 8.2zM3.5 12.2 12 16.6l8.5-4.4M3.5 16.2 12 20.6l8.5-4.4".into(),
        What::Search => "M17 10.6a6.4 6.4 0 1 1-12.8 0 6.4 6.4 0 0 1 12.8 0zM15.2 15.2l4.9 4.9".into(),
        What::Computer => "M6.5 5h11A1.5 1.5 0 0 1 19 6.5V15H5V6.5A1.5 1.5 0 0 1 6.5 5zM2.8 18.8h18.4".into(),
        // (a stack of discs)
        What::Drive => "M20 6.4c0 1.6-3.6 2.8-8 2.8S4 8 4 6.4s3.6-2.8 8-2.8 8 1.2 8 2.8zM4 6.4v11.2c0 1.6 3.6 2.8 8 2.8s8-1.2 8-2.8V6.4M4 12c0 1.6 3.6 2.8 8 2.8s8-1.2 8-2.8".into(),
        What::Stick => "M7.5 9.5h9V19a1.5 1.5 0 0 1-1.5 1.5H9A1.5 1.5 0 0 1 7.5 19zM9.3 9.5v-6h5.4v6M12 13.4v3".into(),
        What::Phone => "M8 3h8a1.5 1.5 0 0 1 1.5 1.5v15A1.5 1.5 0 0 1 16 21H8a1.5 1.5 0 0 1-1.5-1.5v-15A1.5 1.5 0 0 1 8 3zM11 17.6h2".into(),
        What::Camera => "M8.6 6.6 10 4.5h4l1.4 2.1H19A1.5 1.5 0 0 1 20.5 8v10a1.5 1.5 0 0 1-1.5 1.5H5A1.5 1.5 0 0 1 3.5 18V8A1.5 1.5 0 0 1 5 6.6zM15.4 12.9a3.4 3.4 0 1 1-6.8 0 3.4 3.4 0 0 1 6.8 0z".into(),
        What::Server => "M5 4h14a1.5 1.5 0 0 1 1.5 1.5v4A1.5 1.5 0 0 1 19 11H5a1.5 1.5 0 0 1-1.5-1.5v-4A1.5 1.5 0 0 1 5 4zM5 13h14a1.5 1.5 0 0 1 1.5 1.5v4A1.5 1.5 0 0 1 19 20H5a1.5 1.5 0 0 1-1.5-1.5v-4A1.5 1.5 0 0 1 5 13zM7.2 7.5h.01M7.2 16.5h.01".into(),
        // (the world on a stand)
        What::Connect => "M18.4 9a6.4 6.4 0 1 1-12.8 0 6.4 6.4 0 0 1 12.8 0zM5.6 9h12.8M12 2.6c-3.4 3.4-3.4 9.4 0 12.8 3.4-3.4 3.4-9.4 0-12.8zM12 15.4v4.8M7 20.2h10".into(),
        What::Nearby => "M9.5 3.5h5v5h-5zM3.5 15.5h5v5h-5zM15.5 15.5h5v5h-5zM12 8.5V12M6 15.5V12h12v3.5".into(),
    }
}

/// what a folder of yours is, by where it is: one of the desktop's named folders, or just a folder
pub fn of_folder(p: &Path) -> What {
    static NAMED: std::sync::OnceLock<Vec<(PathBuf, What)>> = std::sync::OnceLock::new();
    let home = crate::util::home();
    if p == home {
        return What::Home;
    }
    let named = NAMED.get_or_init(|| {
        let dir = crate::places::user_dir;
        [
            (dir("DESKTOP", "Desktop"), What::Desktop), // (not words)
            (dir("DOCUMENTS", "Documents"), What::Documents), // (not words)
            (dir("DOWNLOAD", "Downloads"), What::Downloads), // (not words)
            (dir("MUSIC", "Music"), What::Music), // (not words)
            (dir("PICTURES", "Pictures"), What::Pictures), // (not words)
            (dir("VIDEOS", "Videos"), What::Videos), // (not words)
            (dir("PROJECTS", "Projects"), What::Projects), // (not words)
            (dir("PUBLICSHARE", "Public"), What::Public), // (not words)
            (dir("TEMPLATES", "Templates"), What::Templates), // (not words)
        ]
        .into()
    });
    named.iter().find(|(d, _)| d == p).map_or(What::Folder, |(_, w)| *w)
}

pub fn of_place(p: &Place) -> What {
    match p {
        Place::Dir(d) => of_folder(d),
        Place::Trash => What::Trash,
        Place::Starred => What::Starred,
        Place::Collection => What::Collection,
        Place::Recent => What::Recent,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EVERY: [What; 24] = [What::Home, What::Recent, What::Starred, What::Desktop, What::Documents, What::Downloads, What::Music, What::Pictures, What::Videos, What::Projects, What::Public, What::Templates, What::Trash, What::Folder, What::Collection, What::Search, What::Computer, What::Drive, What::Stick, What::Phone, What::Camera, What::Server, What::Connect, What::Nearby];

    /// each style draws everything, inside its square and no two alike
    #[test]
    fn every_drawing_is_whole() {
        for st in Style::ALL.into_iter().filter(|s| *s != Style::Set) {
            let mut seen: Vec<Vec<u8>> = Vec::new();
            for w in EVERY {
                let px = crate::icons::drawn(&st.drawing(w).unwrap(), 48).unwrap_or_else(|| panic!("{w:?} can't be drawn"));
                let on = |x: usize, y: usize| px[(y * 48 + x) * 4 + 3] > 0;
                let ink = (0..48 * 48).filter(|i| on(i % 48, i / 48)).count();
                assert!(ink > 250, "{w:?} is hardly there ({ink})");
                assert!((0..48).all(|k| !on(k, 0) && !on(k, 47) && !on(0, k) && !on(47, k)), "{w:?} is cut off");
                assert!(!seen.contains(&px), "{w:?} looks like another");
                seen.push(px);
            }
        }
    }

    #[test]
    fn a_style_is_kept_by_its_key() {
        for s in Style::ALL {
            assert_eq!(Style::from_key(s.key()), s);
        }
        assert_eq!(Style::from_key("one from a newer Strata"), Style::Set);
    }
}
