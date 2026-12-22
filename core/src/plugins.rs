use crate::{Result, directory, err};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "PascalCase")]
pub struct Action {
    #[serde(rename = "UUID")]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub controllers: Vec<String>,
    #[serde(default)]
    pub property_inspector_path: Option<String>,
}
impl Action {
    pub fn accepts(&self, i: usize) -> bool {
        let dial = matches!(i,6..=8|12..=17);
        if self.controllers.is_empty() {
            return true;
        }
        self.controllers
            .iter()
            .any(|c| c.eq_ignore_ascii_case(if dial { "Encoder" } else { "Keypad" }))
    }
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "PascalCase")]
pub struct Plugin {
    #[serde(rename = "UUID")]
    pub id: String,
    pub name: String,
    pub actions: Vec<Action>,
    #[serde(default)]
    pub property_inspector_path: Option<String>,
    #[serde(default, rename = "Mikandock")]
    pub mikandock: PluginOptions,
    #[serde(skip)]
    pub path: PathBuf,
    #[serde(skip_deserializing)]
    pub enabled: bool,
    #[serde(skip_deserializing)]
    pub bundled: bool,
}
#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "PascalCase")]
pub struct PluginOptions {
    #[serde(default)]
    pub global_inspector: bool,
    #[serde(default)]
    pub lua_namespace: String,
    #[serde(default)]
    pub lua_actions: Vec<String>,
}
pub fn valid(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 255
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
        && !id.starts_with('.')
        && !id.ends_with('.')
}
pub fn runtime() -> Result<PathBuf> {
    let dir = std::env::current_exe()
        .map_err(err)?
        .parent()
        .unwrap()
        .join("runtime");
    if dir.is_dir() {
        return Ok(dir);
    }
    #[cfg(debug_assertions)]
    return Ok(Path::new(env!("CARGO_MANIFEST_DIR")).join("../runtime"));
    #[cfg(not(debug_assertions))]
    Err("実行ファイルと同じ場所に runtime フォルダーが必要です".into())
}
fn read(path: &Path, bundled: bool) -> Result<Plugin> {
    let file = path.join("manifest.json");
    if fs::metadata(&file).map_err(err)?.len() > 4194304 {
        return Err("manifest.json が大きすぎます".into());
    }
    let raw = fs::read_to_string(file).map_err(err)?;
    let mut p: Plugin = serde_json::from_str(raw.trim_start_matches('\u{feff}')).map_err(err)?;
    if !valid(&p.id) || p.actions.is_empty() || p.actions.iter().any(|a| !valid(&a.id)) {
        return Err("プラグインの識別子または操作が不正です".into());
    }
    if let Some(pi) = &p.property_inspector_path {
        for a in &mut p.actions {
            a.property_inspector_path.get_or_insert_with(|| pi.clone());
        }
    }
    p.path = path.to_owned();
    p.bundled = bundled;
    p.enabled = if bundled {
        !disabled_path(&p.id)?.is_file()
    } else {
        enabled_path(&p.id)?.is_file()
    };
    Ok(p)
}
fn enabled_path(id: &str) -> Result<PathBuf> {
    Ok(directory()?.join("plugins").join(format!("enabled-{id}")))
}
fn disabled_path(id: &str) -> Result<PathBuf> {
    Ok(directory()?.join("plugins").join(format!("disabled-{id}")))
}
pub fn list() -> Result<Vec<Plugin>> {
    let mut list = Vec::new();
    for (root, bundled) in [
        (runtime()?.join("plugins"), true),
        (directory()?.join("plugins"), false),
    ] {
        if !root.exists() {
            continue;
        }
        for entry in fs::read_dir(root).map_err(err)? {
            let path = entry.map_err(err)?.path();
            if path.extension().is_some_and(|v| v == "sdPlugin") && path.is_dir() {
                if bundled
                    && !matches!(
                        path.file_name().and_then(|s| s.to_str()),
                        Some("mikandock.komorebi.sdPlugin" | "me.amankhanna.oadiscord.sdPlugin")
                    )
                {
                    continue;
                }
                let p = read(&path, bundled)?;
                if !bundled && path.file_stem() != Some(p.id.as_ref()) {
                    continue;
                }
                list.push(p)
            }
        }
    }
    list.sort_by_key(|p| p.name.clone());
    Ok(list)
}
pub fn enable(id: &str, on: bool) -> Result<()> {
    let plugin = list()?
        .into_iter()
        .find(|p| p.id == id)
        .ok_or("プラグインが見つかりません")?;
    let path = if plugin.bundled {
        disabled_path(id)?
    } else {
        enabled_path(id)?
    };
    let create = if plugin.bundled { !on } else { on };
    if create {
        fs::create_dir_all(path.parent().unwrap()).map_err(err)?;
        fs::write(path, []).map_err(err)
    } else if path.exists() {
        fs::remove_file(path).map_err(err)
    } else {
        Ok(())
    }
}
pub fn install(file: &Path) -> Result<String> {
    let _lock = crate::lock("plugins.lock")?;
    let root = directory()?.join("plugins");
    fs::create_dir_all(&root).map_err(err)?;
    let stage = root.join(format!("stage-{}", std::process::id()));
    fs::create_dir(&stage).map_err(err)?;
    let result = install_into(file, &stage, &root);
    let _ = fs::remove_dir_all(stage);
    result
}
fn install_into(file: &Path, stage: &Path, root: &Path) -> Result<String> {
    let mut remaining = 256 * 1024 * 1024u64;
    let mut count = 0;
    let mut copy = |relative: &Path, src: &mut dyn std::io::Read| -> Result<()> {
        use std::io::Read;
        count += 1;
        if count > 12000
            || relative
                .components()
                .any(|c| !matches!(c, std::path::Component::Normal(_)))
            || relative.to_string_lossy().contains(':')
        {
            return Err("パッケージ内のパスまたはファイル数が不正です".into());
        }
        let dest = stage.join(relative);
        fs::create_dir_all(dest.parent().unwrap()).map_err(err)?;
        let mut dst = fs::File::create_new(dest).map_err(err)?;
        let size = std::io::copy(&mut src.take(remaining + 1), &mut dst).map_err(err)?;
        remaining = remaining.checked_sub(size).ok_or("展開上限は256 MiBです")?;
        Ok(())
    };
    if file.is_dir() || file.file_name().is_some_and(|n| n == "manifest.json") {
        let base = if file.is_dir() {
            file
        } else {
            file.parent().unwrap()
        };
        let base = base.canonicalize().map_err(err)?;
        if stage.canonicalize().map_err(err)?.starts_with(&base) {
            return Err("プラグイン単体を選択してください".into());
        }
        let mut dirs = vec![base.clone()];
        while let Some(dir) = dirs.pop() {
            for entry in fs::read_dir(dir).map_err(err)? {
                let entry = entry.map_err(err)?;
                let ty = entry.file_type().map_err(err)?;
                let path = entry.path();
                if ty.is_dir() {
                    dirs.push(path)
                } else if ty.is_file() {
                    copy(
                        path.strip_prefix(&base).unwrap(),
                        &mut fs::File::open(&path).map_err(err)?,
                    )?
                } else {
                    return Err("リンクを含むパッケージです".into());
                }
            }
        }
    } else {
        let mut zip = zip::ZipArchive::new(fs::File::open(file).map_err(err)?)
            .map_err(|_| "通常のZIP形式か manifest.json を選択してください")?;
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).map_err(err)?;
            if entry.is_dir() {
                continue;
            }
            let name = entry
                .enclosed_name()
                .ok_or("展開パスが不正です")?
                .to_owned();
            copy(&name, &mut entry)?;
        }
    }
    let mut base = stage.to_owned();
    if !base.join("manifest.json").is_file() {
        let dirs: Vec<_> = fs::read_dir(stage)
            .map_err(err)?
            .flatten()
            .map(|e| e.path())
            .filter(|d| d.join("manifest.json").is_file())
            .collect();
        if dirs.len() != 1 {
            return Err("manifest.json を1件含むパッケージを選択してください".into());
        }
        base = dirs[0].clone();
    }
    let p = read(&base, false)?;
    for old in list()? {
        if old.id.eq_ignore_ascii_case(&p.id)
            || old
                .actions
                .iter()
                .any(|a| p.actions.iter().any(|b| a.id == b.id))
        {
            return Err("同じプラグインまたは操作が登録済みです".into());
        }
    }
    if p.enabled {
        fs::remove_file(enabled_path(&p.id)?).map_err(err)?
    }
    fs::rename(base, root.join(format!("{}.sdPlugin", p.id))).map_err(err)?;
    Ok(p.id)
}
