use std::sync::OnceLock;

use crate::error::Error;

use super::caniuse::compression::{decompress_blob, read_varint};

/// Electron (major, minor) -> Chromium version, ascending. Each u32 packs
/// `major << 24 | minor << 16 | canonical version-table index`; decoded once from a delta
/// varint stream (see `build_electron_to_chromium` in xtask for the layout).
pub fn electron_versions() -> &'static [u32] {
    static ELECTRON_VERSIONS: OnceLock<Vec<u32>> = OnceLock::new();
    ELECTRON_VERSIONS.get_or_init(|| {
        let data = decompress_blob(&[0x47u8,0x03,0x00,0x00,0x62,0xec,0x60,0xda,0xde,0x18,0x00,0x28,0x85,0x1a,0x90,0x1d,0x88,0x82,0xe0,0xf7,0xfb,0xc7,0xee,0xd8,0xe7,0x8b,0x6d,0xdb,0xce,0x54,0x75,0xb4,0xde,0xad,0x1a,0xa3,0x07,0x31,0xfc,0x80,0xe4,0xa3,0xa4,0x4b,0x9b,0xe4,0x17,0x02,0x06,0x7f,0x61,0xc9,0x91,0x24,0x21,0x46,0x04,0x15,0x05,0xfc,0x84,0x70,0xb8,0xa9,0x00,0x44,0x5d,0x29,0x86,0x8d,0x0a,0x00,0xff,0x02,0xc2,0x20,0x6e,0xf5,0x0b,0x3a,0xa4,0x00,0x06,0x2f,0x21,0x3f,0x26,0xc6,0x3e,0x43,0x6c,0x89,0x63,0xc3,0xe4,0x4b,0xbe,0xa3,0x78,0xd3,0xc6,0xb8,0xd9,0xff,0x96,0x9c,0x1f,0xc7,0xea,0xa9,0x4c,0x36,0xe5,0xf6,0x8c,0x19,0xaf,0x96,0x60,0x52,0x5b,0x49,0x62,0x4e,0x7e,0x66,0x9c,0x2e,0x98,0x9c,0x24,0x14,0xd5,0x8e,0xb2,0xf9,0x2f,0x4d,0xa2,0xa1,0x39,0xc0,0x3b,0x90,0xf1,0x4d,0xc6,0x14,0x47,0xc6,0xd5,0xc3,0xb4,0x39,0x6d,0x45,0xc6,0x43,0x45,0x0a,0x95,0xd7,0x57,0x5f,0x00]);
        let data = data.as_slice();
        assert_eq!(data[0], 1, "unsupported electron data format");
        let mut pos = 1;
        let count = read_varint(data, &mut pos);
        let mut versions = Vec::with_capacity(count);
        let mut previous = 0u32;
        for _ in 0..count {
            previous += read_varint(data, &mut pos) as u32;
            versions.push(previous);
        }
        assert_eq!(pos, data.len(), "trailing electron data");
        versions
    })
}

/// Unpack the Electron version from an [`electron_versions`] entry.
pub fn unpack_version(packed: u32) -> ElectronVersion {
    ElectronVersion::new((packed >> 24) as u16, ((packed >> 16) & 0xff) as u16)
}

/// Unpack the Chromium version string from an [`electron_versions`] entry.
pub fn unpack_chromium(packed: u32) -> &'static str {
    super::caniuse::version_table()[(packed & 0xffff) as usize].as_str()
}

#[derive(Debug, Default, Clone, Copy, Eq, PartialEq, Ord, PartialOrd)]
pub struct ElectronVersion {
    pub major: u16,
    pub minor: u16,
}

impl ElectronVersion {
    pub const fn new(major: u16, minor: u16) -> Self {
        Self { major, minor }
    }

    pub fn parse(major: &str, minor: &str) -> Result<Self, std::num::ParseIntError> {
        let major = major.parse()?;
        let minor = minor.parse()?;
        Ok(Self { major, minor })
    }
}

pub fn parse_version(version: &str) -> Result<ElectronVersion, Error> {
    let mut split = version.split('.');

    let Some(first) = split.next() else {
        return Err(err(version));
    };

    let Some(second) = split.next().filter(|n| check_number(n)) else {
        return Err(err(version));
    };

    if split.next().is_some() && split.next().is_some() {
        return Err(err(version));
    }

    ElectronVersion::parse(first, second).map_err(|_| err(version))
}

fn check_number(n: &str) -> bool {
    n == "0" || !n.starts_with('0')
}

fn err(version: &str) -> Error {
    Error::UnknownElectronVersion(version.to_string())
}
