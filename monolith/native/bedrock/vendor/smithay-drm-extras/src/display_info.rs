//! # EDID - Extended Display Identification Data
//!
//! This module is meant to help with extraction of EDID data from connectors
//!
//! ```no_run
//! # mod helpers { include!("./docs/doctest_helpers.rs"); };
//! # let drm_device: helpers::FakeDevice = todo!();
//! # let connector = todo!();
//! use smithay_drm_extras::display_info;
//!
//! let info = display_info::for_connector(&drm_device, connector).unwrap();
//!
//! println!("Monitor name: {}", info.model());
//! println!("Manufacturer name: {}", info.make());
//! ```
//!
//! Bedrock: built without the `display-info` feature. The maker and model are read from the EDID
//! here: libdisplay-info's binding takes 0.3 only, while Arch and FreeBSD have 0.4.

use drm::control::{connector, Device as ControlDevice};
#[cfg(feature = "display-info")]
pub use libdisplay_info::info::Info;

/// Try to read the [`Info`] from the connector EDID property
pub fn for_connector(device: &impl ControlDevice, connector: connector::Handle) -> Option<Info> {
    let props = device.get_properties(connector).ok()?;

    let (info, value) = props
        .into_iter()
        .filter_map(|(handle, value)| {
            let info = device.get_property(handle).ok()?;

            Some((info, value))
        })
        .find(|(info, _)| info.name().to_str() == Ok("EDID"))?;

    let blob = info.value_type().convert_value(value).as_blob()?;
    let data = device.get_property_blob(blob).ok()?;

    Info::parse_edid(&data).ok()
}

/// (Bedrock: the maker and model, read from the EDID's base block without libdisplay-info)
#[cfg(not(feature = "display-info"))]
#[derive(Debug, Clone)]
pub struct Info {
    make: Option<String>,
    model: Option<String>,
}

#[cfg(not(feature = "display-info"))]
impl Info {
    /// the base block (128 bytes, the fixed header first); Err: not an EDID
    pub fn parse_edid(data: &[u8]) -> Result<Info, ()> {
        const HEADER: [u8; 8] = [0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x00];
        if data.len() < 128 || data[..8] != HEADER {
            return Err(());
        }
        // (the maker: three letters, five bits each, in bytes 8 and 9)
        let id = u16::from_be_bytes([data[8], data[9]]);
        let letters: Option<String> = [(id >> 10) & 31, (id >> 5) & 31, id & 31]
            .iter()
            .map(|c| (1..=26).contains(c).then(|| (b'@' + *c as u8) as char))
            .collect();
        let make = letters.map(|l| listed(&l).or_else(|| maker_name(&l).map(str::to_owned)).unwrap_or(l));
        // (the model: the "monitor name" descriptor; else the product code, as libdisplay-info does)
        let mut model = None;
        for d in data[54..126].chunks_exact(18) {
            if d[0] == 0 && d[1] == 0 && d[3] == 0xfc {
                let text: String = d[5..18]
                    .iter()
                    .take_while(|b| **b != 0x0a && **b != 0)
                    .map(|b| if b.is_ascii_graphic() || *b == b' ' { *b as char } else { '?' })
                    .collect();
                let text = text.trim().to_owned();
                if !text.is_empty() {
                    model = Some(text);
                    break;
                }
            }
        }
        let model = model.or_else(|| Some(format!("0x{:04X}", u16::from_le_bytes([data[10], data[11]]))));
        Ok(Info { make, model })
    }

    /// the maker's name (its three-letter code when it isn't one of the common ones)
    pub fn make(&self) -> Option<String> {
        self.make.clone()
    }

    /// the model's name
    pub fn model(&self) -> Option<String> {
        self.model.clone()
    }
}

/// the maker's name in the system's list (hwdata), where that's installed
#[cfg(not(feature = "display-info"))]
fn listed(code: &str) -> Option<String> {
    let list = ["/usr/share/hwdata/pnp.ids", "/usr/local/share/hwdata/pnp.ids"]
        .iter()
        .find_map(|f| std::fs::read(f).ok())?;
    in_list(&String::from_utf8_lossy(&list), code)
}

/// ("DEL<tab>Dell Inc." a line)
#[cfg(not(feature = "display-info"))]
fn in_list(list: &str, code: &str) -> Option<String> {
    let name = list.lines().find_map(|l| l.strip_prefix(code)?.strip_prefix('\t'))?.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

/// (the names libdisplay-info gives the commonest makers, from the PNP ID list)
#[cfg(not(feature = "display-info"))]
fn maker_name(code: &str) -> Option<&'static str> {
    Some(match code {
        "ACR" => "Acer Technologies",
        "AOC" => "AOC",
        "APP" => "Apple Computer Inc",
        "AUS" => "ASUSTek COMPUTER INC",
        "BNQ" => "BenQ Corporation",
        "BOE" => "BOE",
        "CMN" => "Chimei Innolux Corporation",
        "DEL" => "Dell Inc.",
        "ENC" => "Eizo Nanao Corporation",
        "GBT" => "GIGA-BYTE TECHNOLOGY CO., LTD.",
        "GSM" => "LG Electronics",
        "HPN" => "HP Inc.",
        "HWP" => "Hewlett Packard",
        "IVM" => "Iiyama North America",
        "LEN" => "Lenovo Group Limited",
        "LGD" => "LG Display",
        "MSI" => "Microstep",
        "NEC" => "NEC Corporation",
        "PHL" => "Philips Consumer Electronics Company",
        "SAM" => "Samsung Electric Company",
        "SDC" => "Samsung Display Corp",
        "SHP" => "Sharp Corporation",
        "SNY" => "Sony",
        "VSC" => "ViewSonic Corporation",
        "XMI" => "Xiaomi Communications Co., Ltd.",
        _ => return None,
    })
}

#[cfg(all(test, not(feature = "display-info")))]
mod tests {
    use super::{in_list, Info};

    #[test]
    fn reads_maker_and_model() {
        let mut e = vec![0u8; 128];
        e[..8].copy_from_slice(&[0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x00]);
        // DEL: D=4, E=5, L=12
        let id: u16 = (4 << 10) | (5 << 5) | 12;
        e[8..10].copy_from_slice(&id.to_be_bytes());
        e[10..12].copy_from_slice(&0xa0b1u16.to_le_bytes());
        let d = &mut e[72..90];
        d[3] = 0xfc;
        d[5..18].copy_from_slice(b"DELL U2720Q\n ");
        let i = Info::parse_edid(&e).unwrap();
        assert_eq!(i.make().as_deref(), Some("Dell Inc."));
        assert_eq!(i.model().as_deref(), Some("DELL U2720Q"));
        e[75] = 0;
        assert_eq!(Info::parse_edid(&e).unwrap().model().as_deref(), Some("0xA0B1"));
        assert!(Info::parse_edid(&e[..100]).is_err());
        let list = "DEK\tX\nDEL\tDell Inc.\nDEM\t\n";
        assert_eq!(in_list(list, "DEL").as_deref(), Some("Dell Inc."));
        assert!(in_list(list, "DEM").is_none() && in_list(list, "ZZZ").is_none());
    }
}
