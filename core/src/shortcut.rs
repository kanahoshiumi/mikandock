use crate::{ACTIONS, Result, action};

const ERROR: &str = "キー名または Ctrl+Shift+K のようなショートカットを指定してください";

const NAMED: &[(&str, u16)] = &[
    ("ctrl", 0x11),
    ("shift", 0x10),
    ("alt", 0x12),
    ("win", 0x5b),
    ("backspace", 0x08),
    ("tab", 0x09),
    ("enter", 0x0d),
    ("pause", 0x13),
    ("capslock", 0x14),
    ("escape", 0x1b),
    ("space", 0x20),
    ("pageup", 0x21),
    ("pagedown", 0x22),
    ("end", 0x23),
    ("home", 0x24),
    ("left", 0x25),
    ("up", 0x26),
    ("right", 0x27),
    ("down", 0x28),
    ("printscreen", 0x2c),
    ("insert", 0x2d),
    ("delete", 0x2e),
    ("menu", 0x5d),
    ("multiply", 0x6a),
    ("add", 0x6b),
    ("subtract", 0x6d),
    ("decimal", 0x6e),
    ("divide", 0x6f),
    ("numlock", 0x90),
    ("scrolllock", 0x91),
    ("semicolon", 0xba),
    ("equals", 0xbb),
    ("comma", 0xbc),
    ("minus", 0xbd),
    ("period", 0xbe),
    ("slash", 0xbf),
    ("backtick", 0xc0),
    ("leftbracket", 0xdb),
    ("backslash", 0xdc),
    ("rightbracket", 0xdd),
    ("quote", 0xde),
    ("oem102", 0xe2),
    ("kana", 0x15),
    ("convert", 0x1c),
    ("nonconvert", 0x1d),
    ("oem8", 0xdf),
    ("oem9", 0xf0),
    ("oem10", 0xf1),
    ("oem11", 0xf2),
    ("oem12", 0xf3),
    ("oem13", 0xf4),
    ("oem14", 0xf5),
    ("lctrl", 0xa2),
    ("rctrl", 0xa3),
    ("lshift", 0xa0),
    ("rshift", 0xa1),
    ("lalt", 0xa4),
    ("ralt", 0xa5),
    ("rwin", 0x5c),
];

pub const KEY_NAMES: &[&str] = &[
    "ctrl",
    "shift",
    "alt",
    "win",
    "lctrl",
    "rctrl",
    "lshift",
    "rshift",
    "lalt",
    "ralt",
    "rwin",
    "backspace",
    "tab",
    "enter",
    "escape",
    "space",
    "pageup",
    "pagedown",
    "end",
    "home",
    "left",
    "up",
    "right",
    "down",
    "insert",
    "delete",
    "printscreen",
    "pause",
    "capslock",
    "numlock",
    "scrolllock",
    "menu",
    "semicolon",
    "equals",
    "comma",
    "minus",
    "period",
    "slash",
    "backtick",
    "leftbracket",
    "backslash",
    "rightbracket",
    "quote",
    "oem102",
    "kana",
    "convert",
    "nonconvert",
    "multiply",
    "add",
    "subtract",
    "decimal",
    "divide",
    "a",
    "b",
    "c",
    "d",
    "e",
    "f",
    "g",
    "h",
    "i",
    "j",
    "k",
    "l",
    "m",
    "n",
    "o",
    "p",
    "q",
    "r",
    "s",
    "t",
    "u",
    "v",
    "w",
    "x",
    "y",
    "z",
    "0",
    "1",
    "2",
    "3",
    "4",
    "5",
    "6",
    "7",
    "8",
    "9",
    "numpad0",
    "numpad1",
    "numpad2",
    "numpad3",
    "numpad4",
    "numpad5",
    "numpad6",
    "numpad7",
    "numpad8",
    "numpad9",
    "f1",
    "f2",
    "f3",
    "f4",
    "f5",
    "f6",
    "f7",
    "f8",
    "f9",
    "f10",
    "f11",
    "f12",
    "f13",
    "f14",
    "f15",
    "f16",
    "f17",
    "f18",
    "f19",
    "f20",
    "f21",
    "f22",
    "f23",
    "f24",
];

fn canonical(name: &str) -> &str {
    match name {
        "control" | "ctl" => "ctrl",
        "meta" | "super" | "cmd" | "command" | "windows" => "win",
        "return" => "enter",
        "esc" => "escape",
        "arrowleft" => "left",
        "arrowright" => "right",
        "arrowup" => "up",
        "arrowdown" => "down",
        "prior" => "pageup",
        "next" => "pagedown",
        "del" => "delete",
        "ins" => "insert",
        " " => "space",
        ";" => "semicolon",
        "=" => "equals",
        "," => "comma",
        "-" => "minus",
        "." => "period",
        "/" => "slash",
        "`" => "backtick",
        "[" => "leftbracket",
        "\\" => "backslash",
        "]" => "rightbracket",
        "'" => "quote",
        _ => name,
    }
}

fn vk(name: &str) -> Option<u16> {
    if name.len() == 1 && name.as_bytes()[0].is_ascii_alphanumeric() {
        return Some(name.as_bytes()[0].to_ascii_uppercase() as u16);
    }
    if let Some(n) = name
        .strip_prefix("numpad")
        .and_then(|s| s.parse::<u16>().ok())
    {
        return (n <= 9).then(|| 0x60 + n);
    }
    if let Some(n) = name.strip_prefix('f').and_then(|s| s.parse::<u16>().ok()) {
        return (1..=24).contains(&n).then(|| 0x6f + n);
    }
    NAMED.iter().find_map(|&(s, v)| (s == name).then_some(v))
}

pub fn binding_id(text: &str) -> Result<String> {
    if let Ok(a) = action(text) {
        return Ok(ACTIONS[a].0.into());
    }
    let lower = text.to_ascii_lowercase();
    let keys = lower.strip_prefix("hotkey.").unwrap_or(&lower);
    let names: Vec<_> = keys.split('+').map(|s| canonical(s.trim())).collect();
    let id = format!("hotkey.{}", names.join("+"));
    keys_for(&id)?;
    Ok(id)
}

pub fn keys_for(id: &str) -> Result<Vec<u16>> {
    let keys = id.strip_prefix("hotkey.").ok_or(ERROR)?;
    let names: Vec<_> = keys.split('+').collect();
    let mut result = Vec::new();
    for (i, name) in names.iter().enumerate() {
        let value = vk(canonical(name)).ok_or(ERROR)?;
        let modifier = matches!(value, 0x10..=0x12 | 0x5b..=0x5c | 0xa0..=0xa5);
        if (i + 1 < names.len() && !modifier) || result.contains(&value) {
            return Err(ERROR.into());
        }
        result.push(value);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn key_matrix() {
        for _ in 0..50 {
            for name in KEY_NAMES {
                let id = binding_id(name).unwrap();
                assert_eq!(keys_for(&id).unwrap().len(), 1);
                let id = binding_id(&format!("Ctrl+{name}")).unwrap_or_default();
                if *name != "ctrl" {
                    assert_eq!(keys_for(&id).unwrap().len(), 2, "{name}");
                }
            }
        }
        assert_eq!(
            keys_for(&binding_id("Control+Shift+K").unwrap()).unwrap(),
            [17, 16, 75]
        );
        assert_eq!(
            keys_for(&binding_id("Win+Numpad3").unwrap()).unwrap(),
            [0x5b, 0x63]
        );
        for bad in ["ctrl+ctrl+r", "alt+", "F25", "unknown", "Ctrl+F0", "A+B"] {
            assert!(binding_id(bad).is_err(), "{bad}");
        }
    }
}
