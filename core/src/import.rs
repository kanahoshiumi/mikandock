//! Read only manifests and embedded key images. Never extract or execute archive files.
use crate::{Config, Profile, Result, err, protocol};
use serde_json::Value;
use std::{collections::HashSet, fs::File, io::Read, path::Path};
use zip::ZipArchive;
const COORDS: [&str; 12] = [
    "0,0", "1,0", "2,0", "0,1", "1,1", "2,1", "3,0", "3,1", "4,1", "5,0", "5,1", "5,2",
];
pub struct Import {
    profiles: Vec<Profile>,
    selected: usize,
    pub mapped: usize,
    pub skipped: usize,
}
impl Import {
    pub fn apply(self, c: &mut Config) -> Result<String> {
        let mut next = c.clone();
        let first = next.profiles.len();
        for p in self.profiles {
            let base = p.name.trim().chars().take(24).collect::<String>();
            let mut name = base.clone();
            let mut n = 2;
            while next.profiles.iter().any(|p| p.name == name) {
                name = format!("{base} ({n})");
                n += 1
            }
            next.add(name.clone())?;
            *next.edit() = Profile {
                name,
                group: Some(first),
                ..p
            }
        }
        next.active = first + self.selected;
        next.validate()?;
        *c = next;
        Ok(format!(
            "{}ページを取込・{}件変換・{}件未対応",
            c.profiles.len() - first,
            self.mapped,
            self.skipped
        ))
    }
}
fn read(zip: &mut ZipArchive<File>, path: &str, limit: u64) -> Result<Vec<u8>> {
    let mut buf = Vec::new();
    zip.by_name(path)
        .map_err(err)?
        .take(limit + 1)
        .read_to_end(&mut buf)
        .map_err(err)?;
    if buf.len() as u64 > limit {
        return Err("取込上限を超えました".into());
    }
    Ok(buf)
}
fn assign(profile: &mut Profile, i: usize, a: &Value) -> bool {
    let Some(id) = a["UUID"]
        .as_str()
        .and_then(|s| s.strip_prefix("com.hotspot.streamdock."))
    else {
        return false;
    };
    let idx = a["Settings"]["actionIdx"].as_u64();
    if (6..9).contains(&i) {
        let (press, left, right) = match (id, idx) {
            ("system.volume", Some(0)) | ("system.multimedia", Some(0 | 18)) => (5, 6, 7),
            ("system.multimedia", Some(22)) => (2, 1, 3),
            ("profile.rotate", _) => (17, 13, 14),
            ("device.brightness", _) => (0, 18, 19),

            _ => return false,
        };
        profile.bind(i, press);
        profile.bind(i * 2, left);
        profile.bind(i * 2 + 1, right);
        return true;
    }
    match id {
        "page.previous" => {
            profile.bind(i, 15);
            return true;
        }
        "page.next" => {
            profile.bind(i, 16);
            return true;
        }
        "profile.rotate" => {
            profile.bind(i, 14);
            return true;
        }
        _ => {}
    }
    if id == "system.multimedia"
        && let Some(n @ 0..=6) = idx
    {
        profile.bind(i, [1, 2, 3, 4, 5, 7, 6][n as usize]);
        return true;
    }
    false
}
pub fn load(path: &Path) -> Result<Import> {
    let f = File::open(path).map_err(err)?;
    if f.metadata().map_err(err)?.len() > 64 * 1024 * 1024 {
        return Err("取込は64 MiBまでです".into());
    }
    let mut zip = ZipArchive::new(f).map_err(err)?;
    if zip.len() > 1024 {
        return Err("ファイルが多すぎます".into());
    }
    let mut names = HashSet::new();
    let mut docs = Vec::new();
    for i in 0..zip.len() {
        let file = zip.by_index(i).map_err(err)?;
        let name = file.name().map_err(err)?.into_owned();
        if file.enclosed_name().is_none()
            || file.is_symlink()
            || name.contains(['\\', ':'])
            || name.split('/').any(|s| s == "..")
            || !names.insert(name.to_lowercase())
        {
            return Err("安全に読み込めないパスまたは重複があります".into());
        }
        if name == "manifest.json"
            || matches!(
                name.split('/').collect::<Vec<_>>().as_slice(),
                ["profiles", _, "manifest.json"]
            )
        {
            docs.push(name.to_owned())
        }
    }
    docs.sort();
    if docs.first().map(String::as_str) != Some("manifest.json") || docs.len() > 16 {
        return Err("N3 のプロファイルを選んでください".into());
    }
    let root: Value =
        serde_json::from_slice(&read(&mut zip, "manifest.json", 1024 * 1024)?).map_err(err)?;
    let pages = &root["Pages"];
    let order = pages["Pages"].as_array().ok_or("ページ情報がありません")?;
    let id = |name: &str| name.split('/').nth(1).map(str::to_owned);
    docs[1..].sort_by_key(|p| {
        order
            .iter()
            .position(|entry| entry.as_str() == id(p).as_deref())
            .unwrap_or(usize::MAX)
    });
    let selected = docs
        .iter()
        .position(|p| id(p).as_deref() == pages["Current"].as_str())
        .unwrap_or(0);
    let mut import = Import {
        selected,
        profiles: vec![],
        mapped: 0,
        skipped: 0,
    };
    let mut base = String::new();
    for (n, path) in docs.iter().enumerate() {
        let doc: Value =
            serde_json::from_slice(&read(&mut zip, path, 1024 * 1024)?).map_err(err)?;
        if n == 0 {
            if doc["DeviceUUID"] != "VSDN3" {
                return Err("N3 用ではありません".into());
            }
            base = doc["Name"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("取込")
                .to_owned();
        }
        let mut profile = Profile::new(if n == 0 {
            base.clone()
        } else {
            format!("{} · {}", base.chars().take(17).collect::<String>(), n + 1)
        });
        let actions = doc["Actions"].as_object().ok_or("Actions がありません")?;
        for (coord, a) in actions {
            let Some(i) = COORDS.iter().position(|&s| s == coord) else {
                import.skipped += 1;
                continue;
            };
            if assign(&mut profile, i, a) {
                import.mapped += 1
            } else {
                import.skipped += 1
            }
            if i < 6
                && let Some(name) = a["States"][0]["Image"].as_str()
                && !name.is_empty()
                && !name.contains(['/', '\\', ':'])
                && name != ".."
            {
                let image = format!("{}Images/{name}", path.trim_end_matches("manifest.json"));
                if let Ok(bytes) = read(&mut zip, &image, 2 * 1024 * 1024)
                    && let Ok((icon, animation)) = protocol::load_image(&bytes)
                {
                    profile.icons[i] = Some(icon);
                    profile.animations[i] = animation;
                }
            }
        }
        import.profiles.push(profile)
    }
    Ok(import)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn map_only_known() {
        let mut p = Profile::new("a".into());
        let mut doc = serde_json::json!({"UUID":"com.hotspot.streamdock.system.multimedia","Settings":{"actionIdx":5}});
        assert!(assign(&mut p, 0, &doc));
        assert_eq!(p.bindings[0], "audio.up");
        doc["UUID"] = "com.hotspot.streamdock.system.open".into();
        assert!(!assign(&mut p, 1, &doc));
        assert_eq!(p.bindings[1], "none");
    }
}
