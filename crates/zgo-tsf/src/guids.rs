//! Permanent COM CLSID and TSF profile / attribute GUID definitions for zGo.

/// OS-agnostic GUID representation (matches Windows `GUID` memory layout).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RawGuid {
    pub data1: u32,
    pub data2: u16,
    pub data3: u16,
    pub data4: [u8; 8],
}

impl RawGuid {
    pub const fn new(data1: u32, data2: u16, data3: u16, data4: [u8; 8]) -> Self {
        Self {
            data1,
            data2,
            data3,
            data4,
        }
    }

    /// Formats the GUID in standard braced uppercase Windows registry format `{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}`.
    pub fn format_braced(&self) -> String {
        format!(
            "{{{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
            self.data1,
            self.data2,
            self.data3,
            self.data4[0],
            self.data4[1],
            self.data4[2],
            self.data4[3],
            self.data4[4],
            self.data4[5],
            self.data4[6],
            self.data4[7],
        )
    }

    #[cfg(target_os = "windows")]
    pub const fn to_win(self) -> windows::core::GUID {
        windows::core::GUID::from_values(self.data1, self.data2, self.data3, self.data4)
    }
}

/// Vietnamese primary language ID (`0x042A`, `MAKELANGID(LANG_VIETNAMESE, SUBLANG_DEFAULT)`).
pub const LANGID_VIETNAMESE: u16 = 0x042A;

/// English (United States) language ID (`0x0409`) so users on EN-US Windows without a VN language pack
/// can still select and type with zGo directly from `Win + Space`.
pub const LANGID_ENGLISH_US: u16 = 0x0409;

/// `{8E4A9F10-3C72-4B9E-9A51-7D2C6E8F1A01}` — COM Class ID for `ZgoTextService`.
pub const CLSID_ZGO_TEXT_SERVICE: RawGuid = RawGuid::new(
    0x8E4A_9F10,
    0x3C72,
    0x4B9E,
    [0x9A, 0x51, 0x7D, 0x2C, 0x6E, 0x8F, 0x1A, 0x01],
);

/// `{8E4A9F10-3C72-4B9E-9A51-7D2C6E8F1A02}` — TSF Language Profile GUID (`vi-VN`).
pub const GUID_ZGO_PROFILE_VI: RawGuid = RawGuid::new(
    0x8E4A_9F10,
    0x3C72,
    0x4B9E,
    [0x9A, 0x51, 0x7D, 0x2C, 0x6E, 0x8F, 0x1A, 0x02],
);

/// `{8E4A9F10-3C72-4B9E-9A51-7D2C6E8F1A06}` — TSF Language Profile GUID (`en-US` US-keyboard entry).
pub const GUID_ZGO_PROFILE_EN: RawGuid = RawGuid::new(
    0x8E4A_9F10,
    0x3C72,
    0x4B9E,
    [0x9A, 0x51, 0x7D, 0x2C, 0x6E, 0x8F, 0x1A, 0x06],
);

/// `{8E4A9F10-3C72-4B9E-9A51-7D2C6E8F1A03}` — TSF Display Attribute for composed text.
pub const GUID_ZGO_DISPLAY_ATTRIBUTE_INPUT: RawGuid = RawGuid::new(
    0x8E4A_9F10,
    0x3C72,
    0x4B9E,
    [0x9A, 0x51, 0x7D, 0x2C, 0x6E, 0x8F, 0x1A, 0x03],
);

/// `{8E4A9F10-3C72-4B9E-9A51-7D2C6E8F1A04}` — Preserved key: toggle Vietnamese (`Ctrl+Shift+V`).
pub const GUID_ZGO_PRESERVED_KEY_TOGGLE: RawGuid = RawGuid::new(
    0x8E4A_9F10,
    0x3C72,
    0x4B9E,
    [0x9A, 0x51, 0x7D, 0x2C, 0x6E, 0x8F, 0x1A, 0x04],
);

/// `{8E4A9F10-3C72-4B9E-9A51-7D2C6E8F1A05}` — Preserved key: trigger instant translation (`Ctrl+Alt+T`).
pub const GUID_ZGO_PRESERVED_KEY_TRANSLATE: RawGuid = RawGuid::new(
    0x8E4A_9F10,
    0x3C72,
    0x4B9E,
    [0x9A, 0x51, 0x7D, 0x2C, 0x6E, 0x8F, 0x1A, 0x05],
);
