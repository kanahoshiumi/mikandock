//! The N3 does not report its brightness. None means leave the device alone.
use crate::{Result, directory, err, lock};
use std::{fs, io::ErrorKind, path::Path};

pub const MAX: u8 = 60;
pub const BASE: u8 = 25;
pub const STEP: u8 = 5;

#[derive(Clone, Copy)]
pub enum Change {
    Set(Option<u8>),
    Up,
    Down,
}
pub fn adjust(current: Option<u8>, change: Change) -> Result<Option<u8>> {
    let value = current.unwrap_or(BASE);
    match change {
        Change::Set(Some(n)) if n > MAX => Err("輝度は0〜60で指定してください".into()),
        Change::Set(n) => Ok(n),
        Change::Up => Ok(Some(value.saturating_add(STEP).min(MAX))),
        Change::Down => Ok(Some(value.saturating_sub(STEP))),
    }
}
fn read(path: &Path) -> Result<Option<u8>> {
    match fs::read(path) {
        Ok(data) => adjust(
            None,
            Change::Set(serde_json::from_slice(&data).map_err(err)?),
        ),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(err(e)),
    }
}
pub fn load() -> Result<Option<u8>> {
    read(&directory()?.join("brightness.json"))
}
pub fn update(change: Change) -> Result<Option<u8>> {
    let _guard = lock("brightness.lock")?;
    let path = directory()?.join("brightness.json");
    let value = match change {
        Change::Set(_) => adjust(None, change)?,
        _ => adjust(read(&path)?, change)?,
    };
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, serde_json::to_vec(&value).map_err(err)?).map_err(err)?;
    fs::rename(tmp, path).map_err(err)?;
    Ok(value)
}
pub fn label(n: Option<u8>) -> String {
    n.map(|v| format!("{v} / {MAX}"))
        .unwrap_or_else(|| "指定なし".into())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn limits() {
        assert_eq!(adjust(None, Change::Up), Ok(Some(30)));
        assert_eq!(adjust(Some(58), Change::Up), Ok(Some(60)));
        assert_eq!(adjust(Some(3), Change::Down), Ok(Some(0)));
        assert!(adjust(None, Change::Set(Some(61))).is_err());
        assert_eq!(adjust(Some(0), Change::Set(None)), Ok(None));
    }
}
