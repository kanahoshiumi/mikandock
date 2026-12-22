//! Custom bindings remain strings so existing profiles need no migration.
use crate::{Config, Profile, Result, action, err, shortcut};
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
};

pub fn launch(path: &str) -> Result<String> {
    let bytes = path.as_bytes();
    if bytes.len() < 7
        || bytes.len() > 4096
        || !bytes[0].is_ascii_alphabetic()
        || bytes[1] != b':'
        || !matches!(bytes[2], b'\\' | b'/')
        || path[2..].contains(['"', ':', '*', '?', '|', '<', '>'])
        || path.chars().any(char::is_control)
        || !path.to_ascii_lowercase().ends_with(".exe")
    {
        return Err("アプリの .exe をドライブからフルパスで指定してください（引数なし）".into());
    }
    Ok(format!("launch.{path}"))
}
pub fn parse_launch_args(value: &str) -> Result<(String, Vec<String>)> {
    let (path, args): (String, Vec<String>) =
        serde_json::from_str(value).map_err(|_| "アプリ起動の指定が不正です")?;
    launch(&path)?;
    if args.len() > 32
        || args
            .iter()
            .any(|arg| arg.len() > 1024 || arg.contains('\0'))
    {
        return Err("アプリの引数が不正です".into());
    }
    Ok((path, args))
}
pub fn validate_url(url: &str) -> Result<()> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"));
    if url.len() > 4096
        || url.chars().any(|c| c.is_whitespace() || c == '\0')
        || rest.is_none_or(|value| {
            value
                .split(['/', '?', '#'])
                .next()
                .unwrap_or_default()
                .is_empty()
        })
    {
        return Err("URL はホストを含む http または https で指定してください".into());
    }
    Ok(())
}
pub fn focus(name: &str) -> Result<String> {
    if name.is_empty()
        || name.len() > 255
        || name.contains(['/', '\\', ':', '*', '?', '"', '|', '<', '>'])
        || name.chars().any(char::is_control)
        || !name.to_ascii_lowercase().ends_with(".exe")
        || name == ".exe"
    {
        return Err("前面にするアプリを .exe のファイル名で指定してください".into());
    }
    Ok(format!("focus.{name}"))
}
pub fn focus_matches(name: &str, path: &str) -> bool {
    path.rsplit(['\\', '/'])
        .next()
        .is_some_and(|file| file.eq_ignore_ascii_case(name))
}
pub fn same_app(a: &str, b: &str) -> bool {
    a.replace('/', "\\").to_lowercase() == b.replace('/', "\\").to_lowercase()
}

pub fn set_app(cfg: &mut Config, path: Option<String>) -> Result<()> {
    if let Some(p) = &path {
        launch(p)?;
        if cfg
            .profiles
            .iter()
            .enumerate()
            .any(|(i, q)| i != cfg.active && q.app.as_ref().is_some_and(|a| same_app(a, p)))
        {
            return Err("このアプリは別のプロファイルに登録済みです".into());
        }
        if !cfg
            .profiles
            .iter()
            .enumerate()
            .any(|(i, q)| i != cfg.active && q.app.is_none())
        {
            return Err(
                "通常用を1件残してください。プロファイルを複製してアプリを指定できます".into(),
            );
        }
    }
    cfg.edit().app = path.map(|s| s.replace('/', "\\"));
    Ok(())
}
fn normalize(steps: &[String]) -> Result<Vec<String>> {
    if !(1..=64).contains(&steps.len()) {
        return Err("マクロは1〜64ステップです".into());
    }
    steps
        .iter()
        .map(|s| {
            if let Some(delay) = s.strip_prefix("wait.") {
                let n = delay
                    .parse::<u32>()
                    .ok()
                    .filter(|n| (1..=60000).contains(n))
                    .ok_or("待機時間は1〜60000ミリ秒です")?;
                return Ok(format!("wait.{n}"));
            }
            if let Some(path) = s.strip_prefix("launch.") {
                return launch(path);
            }
            let id = shortcut::binding_id(s)?;
            if !id.starts_with("hotkey.") && !matches!(action(&id), Ok(1..=12)) {
                return Err(
                    "マクロにはキー、アプリ起動、待機、メディア、音量、編集操作を指定できます"
                        .into(),
                );
            }
            Ok(id)
        })
        .collect()
}
pub fn macro_id(steps: &[String]) -> Result<String> {
    Ok(format!(
        "macro.{}",
        serde_json::to_string(&normalize(steps)?).map_err(err)?
    ))
}
pub fn steps(id: &str) -> Result<Vec<String>> {
    let items: Vec<String> =
        serde_json::from_str(id.strip_prefix("macro.").ok_or("マクロを選んでください")?)
            .map_err(err)?;
    normalize(&items)
}
pub fn validate(id: &str) -> Result<()> {
    if let Some(uuid) = id.strip_prefix("plugin.") {
        return crate::plugins::valid(uuid)
            .then_some(())
            .ok_or("プラグインIDが不正です".into());
    }
    if let Some(src) = id.strip_prefix("lua.") {
        return crate::script::check(src);
    }
    if let Some(path) = id.strip_prefix("launch.") {
        launch(path)?;
    } else if id.starts_with("macro.") {
        steps(id)?;
    } else if id.starts_with("hotkey.") {
        shortcut::keys_for(id)?;
    } else {
        action(id)?;
    }
    Ok(())
}
pub fn label(id: &str) -> String {
    if let Some(uuid) = id.strip_prefix("plugin.") {
        return format!("拡張  {}", uuid.strip_prefix("mikandock.").unwrap_or(uuid));
    }
    if id.starts_with("lua.") {
        return "Lua スクリプト".into();
    }
    if let Some(keys) = id.strip_prefix("hotkey.") {
        return keys.to_ascii_uppercase();
    }
    if let Some(path) = id.strip_prefix("launch.") {
        return path.rsplit(['\\', '/']).next().unwrap_or(path).to_owned();
    }
    if let Some(spec) = id.strip_prefix("launch_args.")
        && let Ok((path, args)) = serde_json::from_str::<(String, Vec<String>)>(spec)
    {
        let file = path.rsplit(['\\', '/']).next().unwrap_or(&path);
        return format!("{file} を起動（引数 {} 件）", args.len());
    }
    if let Some(url) = id.strip_prefix("url.") {
        return format!("URL を開く  {url}");
    }
    if id == "clipboard.set" {
        return "クリップボードを書き換え".into();
    }
    if let Some(path) = id.strip_prefix("file.write.") {
        return format!("ファイルを保存  {path}");
    }
    if let Some(path) = id.strip_prefix("file.append.") {
        return format!("ファイルに追記  {path}");
    }
    if let Some(text) = id.strip_prefix("text.") {
        return format!("文字を入力（{} 文字）", text.chars().count());
    }
    if let Some(mouse) = id.strip_prefix("mouse.") {
        return format!("マウス操作 {mouse}");
    }
    if let Some(name) = id.strip_prefix("focus.") {
        return format!("{name} を前面に表示");
    }
    if let Some(ms) = id.strip_prefix("wait.") {
        return format!("{ms} ms 待機");
    }
    if let Ok(list) = steps(id) {
        return format!("マクロ（{} 件）", list.len());
    }
    crate::ACTIONS[action(id).unwrap_or_default()].1.into()
}

const LIMIT: u64 = 8 * 1024 * 1024;
pub fn export(p: &Profile, path: &Path) -> Result<()> {
    let mut p = p.clone();
    p.group = None;
    let buf = serde_json::to_vec_pretty(&p).map_err(err)?;
    if buf.len() as u64 > LIMIT {
        return Err("プロファイルが8 MBを超えています".into());
    }
    let mut f = File::options()
        .create_new(true)
        .write(true)
        .open(path)
        .map_err(err)?;
    f.write_all(&buf).and_then(|_| f.sync_all()).map_err(err)
}
pub fn import(cfg: &mut Config, path: &Path) -> Result<()> {
    let mut buf = Vec::new();
    File::open(path)
        .map_err(err)?
        .take(LIMIT + 1)
        .read_to_end(&mut buf)
        .map_err(err)?;
    if buf.len() as u64 > LIMIT {
        return Err("プロファイルが8 MBを超えています".into());
    }
    let p: Profile = serde_json::from_slice(&buf)
        .map_err(|e| format!("mikandock プロファイル JSON を確認してください。{e}"))?;
    append(cfg, p)
}
pub fn append(cfg: &mut Config, mut p: Profile) -> Result<()> {
    let mut next = cfg.clone();
    p.group = None;
    if next.profiles.iter().any(|q| q.name == p.name) {
        let stem: String = p.name.chars().take(28).collect();
        let n = (2..=65)
            .find(|n| {
                !next
                    .profiles
                    .iter()
                    .any(|q| q.name == format!("{stem} {n}"))
            })
            .ok_or("上限です")?;
        p.name = format!("{stem} {n}");
    }
    if p.app.as_ref().is_some_and(|a| {
        next.profiles
            .iter()
            .any(|q| q.app.as_ref().is_some_and(|b| same_app(a, b)))
    }) {
        p.app = None
    }
    next.add(p.name.clone())?;
    *next.edit() = p;
    next.validate()?;
    *cfg = next;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip() {
        let mut c = Config::default();
        let path = std::env::temp_dir().join(format!(
            "dock-{}-{:?}.json",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let a = launch(r"C:\demo folder\テスト.exe").unwrap();
        let id = macro_id(&[a.clone(), "wait.300".into(), "Ctrl+C".into()]).unwrap();
        assert_eq!(
            steps(&id).unwrap(),
            [a, "wait.300".into(), "hotkey.ctrl+c".into()]
        );
        c.edit().bindings[0] = id;
        export(c.current(), &path).unwrap();
        assert!(export(c.current(), &path).is_err());
        import(&mut c, &path).unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!(c.current().bindings, c.profiles[0].bindings);
        assert_ne!(c.current().name, c.profiles[0].name);
    }
    #[test]
    fn invalid() {
        for p in [
            "demo.exe",
            r"\\server\file.exe",
            "C:/app.cmd",
            "D:/app.exe --a",
            "C:/file:app.exe",
        ] {
            assert!(launch(p).is_err())
        }
        for id in ["wait.0", "wait.60001", "none", "macro.[]", "profile.next"] {
            assert!(macro_id(&[id.into()]).is_err())
        }
        assert!(macro_id(&vec!["F1".into(); 65]).is_err());
    }
}
