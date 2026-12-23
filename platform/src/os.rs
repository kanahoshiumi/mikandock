//! Experimental hidapi transport. Only fixed system commands and validated keys are used.
pub fn open_url(_url: &str) -> dock::Result<()> {
    Err("URL を開く操作は現在 Windows のみ対応しています".into())
}
pub fn focus(_name: &str) -> dock::Result<()> {
    Err("アプリの前面表示は現在 Windows のみ対応しています".into())
}
use dock::{Result, err, protocol::Packet};
use hidapi::{DeviceInfo, HidApi, HidDevice};

pub fn clipboard_get() -> Result<String> {
    Err("クリップボードは現在 Windows のみ対応しています".into())
}

pub fn clipboard_set(_text: &str) -> Result<()> {
    Err("クリップボードは現在 Windows のみ対応しています".into())
}
pub fn foreground() -> Option<String> {
    None
}

#[derive(Clone, Copy, Debug)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

pub fn active_window_title() -> Result<Option<String>> {
    Err("ウィンドウ情報は現在 Windows のみ対応しています".into())
}

pub fn has_app_window(_name: &str) -> Result<bool> {
    Err("ウィンドウ検索は現在 Windows のみ対応しています".into())
}

pub fn appx_install_location(_name: &str) -> Result<Option<String>> {
    Err("Appx パッケージの参照は現在 Windows のみ対応しています".into())
}

pub fn type_text(_text: &str) -> Result<()> {
    Err("Unicode 入力は現在 Windows のみ対応しています".into())
}

pub fn move_cursor(_x: i32, _y: i32) -> Result<()> {
    Err("カーソル移動は現在 Windows のみ対応しています".into())
}

pub fn click(_button: MouseButton) -> Result<()> {
    Err("クリックは現在 Windows のみ対応しています".into())
}

pub fn scroll(_detents: i32) -> Result<()> {
    Err("スクロールは現在 Windows のみ対応しています".into())
}
fn matches(d: &&DeviceInfo) -> bool {
    d.vendor_id() == 0x5548
        && d.product_id() == 0x1001
        && d.usage_page() == 0xffa0
        && d.usage() == 1
}
pub fn count() -> Result<usize> {
    let api = HidApi::new().map_err(err)?;
    Ok(api.device_list().filter(matches).count())
}
pub struct Device(HidDevice);
impl Device {
    pub fn open() -> Result<Self> {
        let api = HidApi::new().map_err(err)?;
        let mut found = api.device_list().filter(matches);
        let info = found
            .next()
            .ok_or("N3 が見つかりません。USB 接続と権限を確認してください")?;
        if found.next().is_some() {
            return Err("N3 が複数あります".into());
        }
        let d = info.open_device(&api).map_err(err)?;
        let mut desc = [0; 512];
        let n = d.get_report_descriptor(&mut desc).map_err(err)?;
        let expected = [
            0x06, 0xa0, 0xff, 0x09, 0x01, 0xa1, 0x01, 0x09, 0x02, 0xa1, 0, 0x06, 0xa1, 0xff, 0x09,
            0x03, 0x09, 0x04, 0x15, 0x80, 0x25, 0x7f, 0x35, 0, 0x45, 0xff, 0x75, 8, 0x96, 0, 2,
            0x81, 2, 9, 5, 9, 6, 0x15, 0x80, 0x25, 0x7f, 0x35, 0, 0x45, 0xff, 0x75, 8, 0x96, 0, 4,
            0x91, 2, 0xc0, 0xc0,
        ];
        if desc[..n] != expected {
            return Err("HID 記述子が一致しません".into());
        }
        Ok(Self(d))
    }
    pub fn read(&mut self, b: &mut [u8; 513]) -> Result<usize> {
        self.read_timeout(b, 45)
    }
    pub fn read_timeout(&mut self, b: &mut [u8; 513], timeout_ms: u32) -> Result<usize> {
        self.0.read_timeout(b, timeout_ms as i32).map_err(err)
    }
    pub fn fast_images(&self) -> bool {
        false
    }
    pub fn send(&mut self, p: &Packet) -> Result<()> {
        if self.0.write(p).map_err(err)? != 1025 {
            return Err("短い書き込み".into());
        }
        Ok(())
    }
}

fn invoke(tool: &str, args: &[&str]) -> Result<()> {
    let status = std::process::Command::new(tool)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .status()
        .map_err(|e| format!("{tool} を実行できません。導入状況を確認してください ({e})"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "{tool} が失敗しました。権限と実行環境を確認してください"
        ))
    }
}
#[cfg(target_os = "linux")]
pub fn shortcut(keys: &[u16]) -> Result<()> {
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        return Err("Wayland のキー送信には未対応です".into());
    }
    let parts: Vec<String> = keys
        .iter()
        .map(|&key| match key {
            16 => "shift".into(),
            17 => "ctrl".into(),
            18 => "alt".into(),
            32 => "space".into(),
            13 => "Return".into(),
            9 => "Tab".into(),
            37 => "Left".into(),
            38 => "Up".into(),
            39 => "Right".into(),
            40 => "Down".into(),
            112..=135 => format!("F{}", key - 111),
            _ => char::from(key as u8).to_ascii_lowercase().to_string(),
        })
        .collect();
    invoke("/usr/bin/xdotool", &["key", &parts.join("+")])
}
#[cfg(target_os = "linux")]
pub fn execute(a: usize) -> Result<()> {
    match a {
        1..=4 => invoke(
            "/usr/bin/playerctl",
            &[["previous", "play-pause", "next", "stop"][a - 1]],
        ),
        5 => invoke(
            "/usr/bin/wpctl",
            &["set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"],
        ),
        6 | 7 => invoke(
            "/usr/bin/wpctl",
            &[
                "set-volume",
                "@DEFAULT_AUDIO_SINK@",
                if a == 6 { "5%-" } else { "5%+" },
                "--limit",
                "1.0",
            ],
        ),
        8..=12 => shortcut(&[17, [67, 86, 90, 83, 89][a - 8]]),
        _ => Ok(()),
    }
}
#[cfg(target_os = "macos")]
pub fn shortcut(keys: &[u16]) -> Result<()> {
    let (&key, mods) = keys.split_last().ok_or("キーがありません")?;
    let mut cmd = match key {
        48..=57 | 65..=90 => format!(
            "keystroke \"{}\"",
            char::from(key as u8).to_ascii_lowercase()
        ),
        9 | 13 | 32 | 37..=40 => format!(
            "key code {}",
            match key {
                9 => 48,
                13 => 36,
                32 => 49,
                37 => 123,
                38 => 126,
                39 => 124,
                _ => 125,
            }
        ),
        112..=123 => format!(
            "key code {}",
            [122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111][(key - 112) as usize]
        ),
        _ => return Err("未対応のキーです".into()),
    };
    if !mods.is_empty() {
        let labels: Vec<_> = mods
            .iter()
            .map(|v| match v {
                16 => "shift down",
                17 => "control down",
                18 => "option down",
                _ => "command down",
            })
            .collect();
        cmd.push_str(&format!(" using {{{}}}", labels.join(", ")))
    }
    invoke(
        "/usr/bin/osascript",
        &[
            "-e",
            &format!("tell application \"System Events\" to {cmd}"),
        ],
    )
}
#[cfg(target_os = "macos")]
pub fn execute(a: usize) -> Result<()> {
    let script = match a {
        1..=4 => format!(
            "tell application \"Music\" to {}",
            ["previous track", "playpause", "next track", "stop"][a - 1]
        ),
        5 => "set volume output muted (not (output muted of (get volume settings)))".into(),
        6 | 7 => format!(
            "set volume output volume ((output volume of (get volume settings)) {} 5)",
            if a == 6 { "-" } else { "+" }
        ),
        8..=11 => return shortcut(&[91, [67, 86, 90, 83][a - 8]]),
        12 => return shortcut(&[91, 16, 90]),
        _ => return Ok(()),
    };
    invoke("/usr/bin/osascript", &["-e", &script])
}

pub fn windows() -> Result<Vec<dock::script::WindowInfo>> {
    Err("ウィンドウ一覧は現在 Windows のみ対応しています".into())
}

pub fn focus_window(_id: &str) -> Result<()> {
    Err("ウィンドウの前面表示は現在 Windows のみ対応しています".into())
}
