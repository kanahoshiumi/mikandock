use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
};
pub mod brightness;
pub mod custom;
pub mod import;
pub mod plugins;
pub mod protocol;
pub mod script;
pub mod shortcut;
mod symbol;
pub type Result<T> = std::result::Result<T, String>;
pub fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
pub const ACTIONS: [(&str, &str); 20] = [
    ("none", "未設定"),
    ("media.previous", "前の曲"),
    ("media.play-pause", "再生 / 停止"),
    ("media.next", "次の曲"),
    ("media.stop", "停止"),
    ("audio.mute", "ミュート"),
    ("audio.down", "音量を下げる"),
    ("audio.up", "音量を上げる"),
    ("edit.copy", "コピー"),
    ("edit.paste", "貼り付け"),
    ("edit.undo", "元に戻す"),
    ("edit.save", "保存"),
    ("edit.redo", "やり直す"),
    ("profile.previous", "前のプロファイル"),
    ("profile.next", "次のプロファイル"),
    ("page.previous", "前のページ"),
    ("page.next", "次のページ"),
    ("profile.default", "既定に戻る"),
    ("brightness.down", "輝度を下げる"),
    ("brightness.up", "輝度を上げる"),
];
pub fn action(id: &str) -> Result<usize> {
    ACTIONS
        .iter()
        .position(|&(k, n)| id == k || id == n)
        .ok_or_else(|| "操作が見つかりません。mikandock actions で確認してください".into())
}
pub fn slot(i: usize) -> String {
    match i {
        0..=5 => format!("キー {}", i + 1),
        6..=8 => format!("ノブ {} 押す", i - 5),
        9..=11 => format!("ボタン {}", i - 8),
        _ => format!(
            "ノブ {} {}",
            (i - 12) / 2 + 1,
            if i.is_multiple_of(2) { "左" } else { "右" }
        ),
    }
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Debug)]
#[serde(deny_unknown_fields)]
pub struct VideoGap {
    /// Gap in virtual pixels, where each key is 64×64 pixels.
    pub horizontal: u8,
    pub vertical: u8,
}
#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub name: String,
    #[serde(default)]
    pub group: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    pub bindings: [String; 18],
    pub icons: [Option<Vec<u8>>; 6],
    #[serde(default, skip_serializing_if = "animations_empty")]
    pub animations: [Option<protocol::Animation>; 6],
    /// Local video used as a shared background for keys without custom images.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video_gap: Option<VideoGap>,
}
fn animations_empty(a: &[Option<protocol::Animation>; 6]) -> bool {
    a.iter().all(Option::is_none)
}
impl Profile {
    pub fn new(name: String) -> Self {
        Self {
            name,
            group: None,
            app: None,
            bindings: std::array::from_fn(|_| "none".into()),
            icons: Default::default(),
            animations: Default::default(),
            video: None,
            video_gap: None,
        }
    }
    pub fn label(&self, i: usize) -> String {
        custom::label(&self.bindings[i])
    }
    pub fn bind(&mut self, i: usize, a: usize) {
        self.bindings[i] = ACTIONS[a].0.into()
    }
}
#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub schema_version: u32,
    pub revision: u64,
    pub active: usize,
    pub profiles: Vec<Profile>,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            schema_version: 1,
            revision: 0,
            active: 0,
            profiles: vec![Profile::new("標準".into())],
        }
    }
}
impl Config {
    pub fn current(&self) -> &Profile {
        &self.profiles[self.active]
    }
    pub fn edit(&mut self) -> &mut Profile {
        &mut self.profiles[self.active]
    }
    pub fn step(&mut self, next: bool) {
        let n = self.profiles.len();
        self.active = (self.active + if next { 1 } else { n - 1 }) % n
    }
    pub fn navigate(&mut self, action: usize) {
        let original = self.active;
        if action == 17 {
            self.active = 0;
            return;
        }
        let page = matches!(action, 15 | 16);
        let group = self.current().group;
        for _ in 0..self.profiles.len() {
            self.step(matches!(action, 14 | 16));
            let target = self.current().group;
            if page {
                if group.is_some() && target == group {
                    return;
                }
            } else if target.is_none() || target != group {
                if let Some(first) = target
                    && first < self.profiles.len()
                    && self.profiles[first].group == target
                {
                    self.active = first
                }
                return;
            }
        }
        self.active = original;
    }
    pub fn add(&mut self, name: String) -> Result<()> {
        if name.trim().is_empty()
            || name.chars().count() > 32
            || name.chars().any(char::is_control)
            || self.profiles.iter().any(|p| p.name == name)
            || self.profiles.len() >= 64
        {
            return Err("名前は重複のない1〜32文字、最大64件です".into());
        }
        self.active = self.profiles.len();
        self.profiles.push(Profile::new(name));
        Ok(())
    }
    /// Contiguous range moved together: one profile or all pages of a page group.
    fn block_at(&self, index: usize) -> (usize, usize) {
        let Some(group) = self.profiles[index].group else {
            return (index, index);
        };
        if group > index || self.profiles.get(group).and_then(|p| p.group) != Some(group) {
            return (index, index);
        }
        let mut end = index;
        while end + 1 < self.profiles.len() && self.profiles[end + 1].group == Some(group) {
            end += 1;
        }
        (group, end)
    }
    pub fn can_move_current(&self, up: bool) -> bool {
        let (start, end) = self.block_at(self.active);
        if up {
            start > 0
        } else {
            end + 1 < self.profiles.len()
        }
    }
    /// Move the active profile one step. Page groups move together.
    pub fn move_current(&mut self, up: bool) -> Result<()> {
        let active = self.active;
        let (start, end) = self.block_at(active);
        if up {
            if start == 0 {
                return Err("これより上へは移動できません".into());
            }
            let prev_start = self.block_at(start - 1).0;
            self.profiles[prev_start..=end].rotate_left(start - prev_start);
            self.active = prev_start + (active - start);
        } else {
            if end + 1 >= self.profiles.len() {
                return Err("これより下へは移動できません".into());
            }
            let (_, next_end) = self.block_at(end + 1);
            self.profiles[start..=next_end].rotate_left(end + 1 - start);
            self.active = active + (next_end - end);
        }
        self.renumber_groups();
        Ok(())
    }
    fn renumber_groups(&mut self) {
        let mut i = 0;
        while i < self.profiles.len() {
            let Some(group) = self.profiles[i].group else {
                i += 1;
                continue;
            };
            let mut end = i + 1;
            while end < self.profiles.len() && self.profiles[end].group == Some(group) {
                end += 1;
            }
            for p in &mut self.profiles[i..end] {
                p.group = Some(i);
            }
            i = end;
        }
    }
    pub fn remove_current(&mut self) -> Result<()> {
        if self.current().app.is_none()
            && self.profiles.iter().filter(|p| p.app.is_none()).count() == 1
        {
            return Err("通常用プロファイルを1件残してください".into());
        }
        let i = self.active;
        self.profiles.remove(i);
        for p in &mut self.profiles {
            if let Some(first) = p.group
                && first > i
            {
                p.group = Some(first - 1)
            }
        }
        self.active = i.min(self.profiles.len() - 1);
        Ok(())
    }
    pub fn validate(&self) -> Result<()> {
        if self.schema_version != 1
            || self.active >= self.profiles.len()
            || self.profiles.len() > 64
        {
            return Err("設定の形式または選択位置が不正です".into());
        }
        for (i, p) in self.profiles.iter().enumerate() {
            if p.name.trim().is_empty()
                || p.name.chars().count() > 32
                || p.name.chars().any(char::is_control)
                || self.profiles[..i].iter().any(|q| q.name == p.name)
            {
                return Err("プロファイル名が不正です".into());
            }
            if let Some(app) = &p.app {
                custom::launch(app)?;
                if !self.profiles.iter().any(|q| q.app.is_none())
                    || self.profiles[..i].iter().any(|q| {
                        q.app
                            .as_ref()
                            .is_some_and(|other| custom::same_app(other, app))
                    })
                {
                    return Err("アプリの重複または通常用プロファイルがありません".into());
                }
            }
            if let Some(gap) = p.video_gap
                && (gap.horizontal > 64 || gap.vertical > 64)
            {
                return Err("動画の隙間補正が範囲外です".into());
            }
            if let Some(video) = &p.video {
                let path = Path::new(video);
                if !path.is_absolute() || video.chars().any(char::is_control) {
                    return Err("動画ファイルのパスが不正です".into());
                }
            }
            for a in &p.bindings {
                custom::validate(a)?;
            }
            for data in p.icons.iter().flatten() {
                protocol::validate_icon(data)?;
            }
            for (icon, animation) in p.icons.iter().zip(&p.animations) {
                if let Some(animation) = animation {
                    animation.validate()?;
                    if icon.as_ref() != Some(&animation.frames[0].jpeg) {
                        return Err("アニメーションの先頭画像が一致しません".into());
                    }
                }
            }
        }
        Ok(())
    }
}
pub fn directory() -> Result<PathBuf> {
    let var = if cfg!(windows) { "APPDATA" } else { "HOME" };
    let base = std::env::var_os(var)
        .map(PathBuf::from)
        .ok_or_else(|| format!("{var} がありません"))?;
    Ok(if cfg!(windows) {
        base
    } else if cfg!(target_os = "macos") {
        base.join("Library/Application Support")
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| base.join(".config"))
    }
    .join("mikandock"))
}
pub fn load() -> Result<Config> {
    read(&directory()?.join("config.json"))
}
fn read(path: &Path) -> Result<Config> {
    let raw = match fs::read(path) {
        Ok(v) => v,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Config::default()),
        Err(e) => return Err(err(e)),
    };
    let cfg: Config = serde_json::from_slice(&raw).map_err(err)?;
    cfg.validate()?;
    Ok(cfg)
}
pub fn lock(name: &str) -> Result<File> {
    let root = directory()?;
    fs::create_dir_all(&root).map_err(err)?;
    let f = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(root.join(name))
        .map_err(err)?;
    f.try_lock()
        .map_err(|_| "使用中です。別の mikandock の処理を停止してください".to_string())?;
    Ok(f)
}
pub fn save(cfg: &mut Config) -> Result<()> {
    let _guard = lock("config.lock")?;
    let path = directory()?.join("config.json");
    persist(cfg, &path)
}
fn persist(cfg: &mut Config, path: &Path) -> Result<()> {
    cfg.validate()?;
    if read(path)?.revision != cfg.revision {
        return Err("他の画面で設定が変更されました。再読込してください".into());
    }
    let mut updated = cfg.clone();
    updated.revision = cfg.revision.checked_add(1).ok_or("設定の更新上限です")?;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut f = File::options()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .map_err(err)?;
    let result = (|| -> Result<()> {
        f.write_all(&serde_json::to_vec(&updated).map_err(err)?)
            .map_err(err)?;
        f.sync_all().map_err(err)?;
        drop(f);
        fs::rename(&tmp, path).map_err(err)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result?;
    *cfg = updated;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pages_stay_in_group() {
        let mut cfg = Config::default();
        for i in 1..=3 {
            cfg.add(format!("page{i}")).unwrap();
            cfg.edit().group = Some(1);
        }
        cfg.add("other".into()).unwrap();
        cfg.navigate(13);
        assert_eq!(cfg.active, 1);
        cfg.navigate(15);
        assert_eq!(cfg.active, 3);
        cfg.navigate(16);
        assert_eq!(cfg.active, 1);
        cfg.navigate(14);
        assert_eq!(cfg.active, 4);
        cfg.navigate(16);
        assert_eq!(cfg.active, 4);
        cfg.navigate(17);
        assert_eq!(cfg.active, 0);
    }
    #[test]
    fn remove_keeps_regular_profile_and_page_groups() {
        let mut cfg = Config::default();
        assert!(cfg.remove_current().is_err());
        for i in 1..=3 {
            cfg.add(format!("page{i}")).unwrap();
            cfg.edit().group = Some(1);
        }
        cfg.active = 0;
        cfg.remove_current().unwrap();
        cfg.navigate(16);
        assert_eq!(cfg.active, 1);
        cfg.active = 0;
        cfg.remove_current().unwrap();
        cfg.navigate(16);
        assert_eq!(cfg.active, 1);
        cfg.validate().unwrap();
    }
    #[test]
    fn reorder_profiles_and_page_groups() {
        let mut cfg = Config::default();
        cfg.add("ページ1".into()).unwrap();
        cfg.edit().group = Some(1);
        cfg.add("ページ2".into()).unwrap();
        cfg.edit().group = Some(1);
        cfg.add("作業".into()).unwrap();
        cfg.add("音楽".into()).unwrap();
        assert_eq!(
            cfg.profiles
                .iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>(),
            ["標準", "ページ1", "ページ2", "作業", "音楽"]
        );

        cfg.active = 1;
        assert!(cfg.can_move_current(true));
        cfg.move_current(false).unwrap();
        assert_eq!(
            cfg.profiles
                .iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>(),
            ["標準", "作業", "ページ1", "ページ2", "音楽"]
        );
        assert_eq!(cfg.active, 2);
        assert_eq!(cfg.profiles[2].group, Some(2));
        assert_eq!(cfg.profiles[3].group, Some(2));
        assert!(cfg.profiles[1].group.is_none());
        cfg.navigate(15);
        assert_eq!(cfg.current().name, "ページ2");
        cfg.navigate(14);
        assert_eq!(cfg.current().name, "音楽");

        cfg.active = 2;
        cfg.move_current(true).unwrap();
        assert_eq!(
            cfg.profiles
                .iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>(),
            ["標準", "ページ1", "ページ2", "作業", "音楽"]
        );
        assert_eq!(cfg.active, 1);
        assert_eq!(cfg.profiles[1].group, Some(1));
        assert_eq!(cfg.profiles[2].group, Some(1));

        cfg.active = 3;
        cfg.move_current(true).unwrap();
        assert_eq!(
            cfg.profiles
                .iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>(),
            ["標準", "作業", "ページ1", "ページ2", "音楽"]
        );
        assert_eq!(cfg.active, 1);
        assert_eq!(cfg.profiles[2].group, Some(2));
        assert_eq!(cfg.profiles[3].group, Some(2));

        cfg.active = 0;
        assert!(!cfg.can_move_current(true));
        assert!(cfg.move_current(true).is_err());
        cfg.active = 4;
        assert!(!cfg.can_move_current(false));
        assert!(cfg.move_current(false).is_err());
        cfg.validate().unwrap();
    }
    #[test]
    fn reorder_moves_page_group_across_profiles() {
        let mut cfg = Config::default();
        cfg.add("ページ1".into()).unwrap();
        cfg.edit().group = Some(1);
        cfg.add("ページ2".into()).unwrap();
        cfg.edit().group = Some(1);
        cfg.add("作業".into()).unwrap();
        cfg.active = 1;
        cfg.move_current(true).unwrap();
        assert_eq!(
            cfg.profiles
                .iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>(),
            ["ページ1", "ページ2", "標準", "作業"]
        );
        assert_eq!(cfg.active, 0);
        assert_eq!(cfg.profiles[0].group, Some(0));
        assert_eq!(cfg.profiles[1].group, Some(0));
        cfg.move_current(false).unwrap();
        assert_eq!(
            cfg.profiles
                .iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>(),
            ["標準", "ページ1", "ページ2", "作業"]
        );
        assert_eq!(cfg.active, 1);
        assert_eq!(cfg.profiles[1].group, Some(1));
        assert_eq!(cfg.profiles[2].group, Some(1));
        cfg.validate().unwrap();
    }
    #[test]
    fn conflict() {
        let p = std::env::temp_dir().join(format!(
            "mikandock-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut a = Config::default();
        let mut stale = a.clone();
        a.add("音楽".into()).unwrap();
        a.edit().bind(2, 3);
        persist(&mut a, &p).unwrap();
        assert_eq!(a, read(&p).unwrap());
        assert!(persist(&mut stale, &p).is_err());
        a.step(true);
        persist(&mut a, &p).unwrap();
        assert_eq!(a.active, 0);
        fs::remove_file(p).unwrap()
    }
}
