#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

#[cfg(not(windows))]
mod fallback {
    use gpui::Window;

    pub enum Event {
        Show,
        Toggle,
        Exit,
    }
    pub struct Instance;
    impl Instance {
        pub fn acquire() -> Result<Option<Self>, String> {
            Ok(Some(Self))
        }
    }
    pub struct Tray;
    impl Tray {
        pub fn start() -> Result<Self, String> {
            Err("トレイは Windows のみ対応しています".into())
        }
        pub fn events(&self) -> Vec<Event> {
            Vec::new()
        }
    }
    pub fn show(_: &Window, _: bool) -> Result<(), String> {
        Ok(())
    }
    pub fn window_icon(_: &Window) -> Result<(), String> {
        Ok(())
    }
    pub fn startup_enabled() -> Result<bool, String> {
        Ok(false)
    }
    pub fn set_startup(_: bool) -> Result<(), String> {
        Err("自動起動は Windows のみ対応しています".into())
    }
}
#[cfg(not(windows))]
pub use fallback::*;
