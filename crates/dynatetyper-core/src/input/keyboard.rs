use super::InputError;
use enigo::Key;

// Win32 virtual keys. Keep capture and playback on the same table.
const KEYS: &[(u32, &str)] = &[
    (0x8, "Backspace"),
    (0x9, "Tab"),
    (0xd, "Enter"),
    (0x10, "Shift"),
    (0x11, "Ctrl"),
    (0x12, "Alt"),
    (0x13, "Pause"),
    (0x14, "CapsLock"),
    (0x1b, "Esc"),
    (0x20, "Space"),
    (0x21, "PageUp"),
    (0x22, "PageDown"),
    (0x23, "End"),
    (0x24, "Home"),
    (0x25, "Left"),
    (0x26, "Up"),
    (0x27, "Right"),
    (0x28, "Down"),
    (0x2c, "PrintScreen"),
    (0x2d, "Insert"),
    (0x2e, "Delete"),
    (0x30, "0"),
    (0x31, "1"),
    (0x32, "2"),
    (0x33, "3"),
    (0x34, "4"),
    (0x35, "5"),
    (0x36, "6"),
    (0x37, "7"),
    (0x38, "8"),
    (0x39, "9"),
    (0x41, "A"),
    (0x42, "B"),
    (0x43, "C"),
    (0x44, "D"),
    (0x45, "E"),
    (0x46, "F"),
    (0x47, "G"),
    (0x48, "H"),
    (0x49, "I"),
    (0x4a, "J"),
    (0x4b, "K"),
    (0x4c, "L"),
    (0x4d, "M"),
    (0x4e, "N"),
    (0x4f, "O"),
    (0x50, "P"),
    (0x51, "Q"),
    (0x52, "R"),
    (0x53, "S"),
    (0x54, "T"),
    (0x55, "U"),
    (0x56, "V"),
    (0x57, "W"),
    (0x58, "X"),
    (0x59, "Y"),
    (0x5a, "Z"),
    (0x5b, "Win"),
    (0x60, "Num0"),
    (0x61, "Num1"),
    (0x62, "Num2"),
    (0x63, "Num3"),
    (0x64, "Num4"),
    (0x65, "Num5"),
    (0x66, "Num6"),
    (0x67, "Num7"),
    (0x68, "Num8"),
    (0x69, "Num9"),
    (0x6a, "Num*"),
    (0x6b, "Num+"),
    (0x6d, "Num-"),
    (0x6e, "NumDel"),
    (0x6f, "Num/"),
    (0x70, "F1"),
    (0x71, "F2"),
    (0x72, "F3"),
    (0x73, "F4"),
    (0x74, "F5"),
    (0x75, "F6"),
    (0x76, "F7"),
    (0x77, "F8"),
    (0x78, "F9"),
    (0x79, "F10"),
    (0x7a, "F11"),
    (0x7b, "F12"),
    (0x90, "NumLock"),
    (0x91, "ScrollLock"),
    (0xa5, "AltGr"),
    (0xba, ";"),
    (0xbb, "="),
    (0xbc, ","),
    (0xbd, "-"),
    (0xbe, "."),
    (0xbf, "/"),
    (0xc0, "`"),
    (0xdb, "["),
    (0xdc, "\\"),
    (0xdd, "]"),
    (0xde, "'"),
    (0xe2, "IntlBackslash"),
];
pub fn canonical_keys() -> impl Iterator<Item = &'static str> {
    KEYS.iter().map(|&(_, k)| k).chain(["NumEnter", "Fn"])
}
pub fn is_modifier(name: &str) -> bool {
    ["Ctrl", "Shift", "Alt", "AltGr", "Win"]
        .iter()
        .any(|s| name.eq_ignore_ascii_case(s))
}
pub fn vk_to_key_name(vk: u32, scan_code: u32, is_extended: bool) -> String {
    let extended = is_extended || scan_code & 0xff00 == 0xe000;
    if !extended {
        let keypad = match vk {
            0x2d => "Num0",
            0x23 => "Num1",
            0x28 => "Num2",
            0x22 => "Num3",
            0x25 => "Num4",
            0x0c => "Num5",
            0x27 => "Num6",
            0x24 => "Num7",
            0x26 => "Num8",
            0x21 => "Num9",
            0x2e => "NumDel",
            _ => "",
        };
        if !keypad.is_empty() {
            return keypad.into();
        }
    }
    let code = match vk {
        0x0d if extended => return "NumEnter".into(),
        0xa0 | 0xa1 => 0x10,
        0xa2 | 0xa3 => 0x11,
        0xa4 => 0x12,
        0x12 if extended => 0xa5,
        0x5c => 0x5b,
        _ => vk,
    };
    KEYS.iter()
        .find(|&&(v, _)| v == code)
        .map(|&(_, s)| s.to_owned())
        .unwrap_or_else(|| format!("Key({vk})"))
}
/// Fn is firmware-specific and has no portable Windows VK.
pub fn to_key(name: &str) -> Result<Key, InputError> {
    if name.eq_ignore_ascii_case("NumEnter") {
        return Ok(Key::Return);
    }
    KEYS.iter()
        .find(|(_, s)| s.eq_ignore_ascii_case(name))
        .map(|&(v, _)| Key::Other(v))
        .ok_or_else(|| InputError::UnsupportedKey(name.into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vk_round_trip() {
        for &(code, name) in KEYS {
            assert_eq!(vk_to_key_name(code, 0, code != 0x12 && code != 13), name);
            assert_eq!(to_key(name).unwrap(), Key::Other(code))
        }
        assert_eq!(vk_to_key_name(13, 28, true), "NumEnter");
        assert_eq!(vk_to_key_name(0x12, 56, true), "AltGr");
        assert_eq!(vk_to_key_name(0x24, 71, false), "Num7");
        assert_eq!(vk_to_key_name(0x24, 71, true), "Home");
        assert_eq!(vk_to_key_name(0xa3, 29, true), "Ctrl");
        assert!(to_key("missing").is_err());
    }
}
