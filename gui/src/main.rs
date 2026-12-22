#![cfg_attr(windows, windows_subsystem = "windows")]
use dock::brightness::{self, Change};
mod code;
mod edit;
mod name;
mod native;
mod scripts;
mod view;
use dock::custom;
use dock::{ACTIONS, Config, slot};
use gpui::{prelude::*, *};
use name::NameField;
use platform::{Notice, Session};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

// GPUI paints on the UI thread. Resolve the palette once per render pass.
thread_local! {static DARK:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
fn rgb(value: u32) -> Rgba {
    if !DARK.get() {
        return gpui::rgb(value);
    }
    gpui::rgb(match value {
        INK => 0xe9eef8,
        MUTED => 0xb2bfd3,
        WHITE => 0x202630,
        LINE => 0x404b5b,
        BLUE => 0x85b2ff,
        PALE => 0x283e63,
        0xf4f6fa => 0x171b23,
        0xeef3fc => 0x303c50,
        0x1744a4 => 0xa1c5ff,
        0xac2435 => 0xff989e,
        0x198159 => 0x62cf9d,
        0x893aad => 0xe1a5ff,
        0xa04410 => 0xffbd89,
        other => other,
    })
}
const INK: u32 = 0x172339;
const MUTED: u32 = 0x526279;
const BLUE: u32 = 0x155cbe;
const LINE: u32 = 0xd5dce6;
const WHITE: u32 = 0xffffff;
const PALE: u32 = 0xe5efff;
fn row() -> Div {
    div().flex().items_center()
}
fn col() -> Div {
    div().flex().flex_col()
}
fn label(s: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(15.))
        .text_color(rgb(MUTED))
        .child(s.into())
}
fn button(id: &'static str, text: impl Into<SharedString>, primary: bool) -> Stateful<Div> {
    row()
        .id(id)
        .justify_center()
        .h(px(38.))
        .px_4()
        .rounded_md()
        .cursor_pointer()
        .border_1()
        .bg(rgb(if primary { BLUE } else { WHITE }))
        .border_color(rgb(if primary { BLUE } else { LINE }))
        .text_color(rgb(if primary { WHITE } else { INK }))
        .hover(move |b| b.bg(rgb(if primary { 0x1744a4 } else { PALE })))
        .child(text.into())
}
#[derive(Clone, Copy, PartialEq)]
enum Page {
    Layout,
    Profiles,
    Plugins,
    Settings,
}
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Plugins,
    Actions,
    Keys,
    Macro,
    MacroKeys,
}
#[derive(Clone, Copy)]
enum Pick {
    Plugin,
    Launch,
    Match,
    Restore,
}
struct Editor {
    live_profile: String,
    live_icons: [Option<Vec<u8>>; 6],
    plugins: Vec<dock::plugins::Plugin>,
    collapsed_plugins: Vec<String>,
    script: Option<scripts::Draft>,
    page: Page,
    mode: Mode,
    modifiers: [bool; 4],
    theme: usize,
    clipboard: Option<(String, Option<Vec<u8>>, Option<dock::protocol::Animation>)>,
    name: Option<Entity<NameField>>,
    create: bool,
    category: Option<usize>,
    focus: FocusHandle,
    cfg: Config,
    saved: Config,
    index: usize,
    session: Option<Session>,
    plugin_settings_session: Option<platform::PluginSettings>,
    devices: Option<usize>,
    status: String,
    feedback: String,
    failed: bool,
    stopping: bool,

    brightness: Option<u8>,
    blocked: bool,
    capture: bool,
    tray: Option<native::Tray>,
    startup: bool,
    auto_connect: bool,
    retry_after: Instant,
}

fn confirm_close(view: Entity<Editor>, window: &mut Window, cx: &mut App) -> bool {
    let editor = view.read(cx);
    if editor.cfg == editor.saved && !editor.script.as_ref().is_some_and(|d| d.changed(cx)) {
        view.update(cx, |s, _| drop(s.session.take()));
        return true;
    }
    let reply = window.prompt(
        PromptLevel::Warning,
        "未保存の変更があります",
        Some("閉じると稼働中の N3 は停止します。"),
        &["編集に戻る", "変更を破棄して閉じる"],
        cx,
    );
    window
        .spawn(cx, async move |cx| {
            if matches!(reply.await, Ok(1)) {
                let _ = cx.update(|w, cx| {
                    view.update(cx, |s, _| drop(s.session.take()));
                    w.remove_window();
                });
            }
        })
        .detach();
    false
}

impl Editor {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (tray, tray_error) =
            if std::env::args().any(|a| a == "--offline" || a == "--smoke-test") {
                (None, None)
            } else {
                match native::Tray::start() {
                    Ok(tray) => (Some(tray), None),
                    Err(error) => (None, Some(error)),
                }
            };
        let startup = native::startup_enabled().unwrap_or(false);
        let background = std::env::args().any(|a| a == "--background");
        let _ = native::window_icon(window);
        if background && tray.is_some() {
            let _ = native::show(window, false);
        } else if background {
            let _ = native::show(window, true);
        }
        let view = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            let Some(view) = view.upgrade() else {
                return true;
            };
            if view.read(cx).tray.is_some() && native::show(window, false).is_ok() {
                return false;
            }
            confirm_close(view, window, cx)
        });
        let window_handle = window.window_handle();
        let focus = cx.focus_handle();
        focus.focus(window);
        let result = dock::load();
        let blocked = result.is_err();
        let feedback = result
            .as_ref()
            .err()
            .cloned()
            .or(tray_error)
            .unwrap_or_default();
        let cfg = result.unwrap_or_default();
        let failed = blocked || !feedback.is_empty();
        let smoke = std::env::args().any(|arg| arg == "--smoke-test");
        if smoke {
            window.on_next_frame(|w, _| w.on_next_frame(|w, _| w.remove_window()));
        } else if !std::env::args().any(|arg| arg == "--offline") {
            cx.spawn(async move |this, cx| {
                let mut tick = 0;
                loop {
                    Timer::after(Duration::from_millis(125)).await;
                    let check = if tick % 24 == 0 {
                        Some(
                            cx.background_executor()
                                .spawn(async { platform::count().ok() })
                                .await,
                        )
                    } else {
                        None
                    };
                    tick += 1;
                    if this
                        .update(cx, |s, cx| {
                            if let Some(n) = check
                                && n != s.devices
                            {
                                s.devices = n;
                                cx.notify()
                            }
                            if check.is_some()
                                && let Ok(level) = brightness::load()
                                && level != s.brightness
                            {
                                s.brightness = level;
                                cx.notify()
                            }
                            s.poll(cx);
                            s.try_auto_connect(cx);
                        })
                        .is_err()
                    {
                        break;
                    }
                    let events = this
                        .update(cx, |s, _| {
                            s.tray.as_ref().map(|t| t.events()).unwrap_or_default()
                        })
                        .unwrap_or_default();
                    for event in events {
                        let _ = window_handle.update(cx, |_, window, cx| {
                            let Some(view) = this.upgrade() else {
                                return;
                            };
                            match event {
                                native::Event::Show => {
                                    let _ = native::show(window, true);
                                    window.activate_window();
                                    cx.activate(true);
                                }
                                native::Event::Toggle => {
                                    view.update(cx, |s, cx| s.toggle(cx));
                                }
                                native::Event::Exit => {
                                    let _ = native::show(window, true);
                                    window.activate_window();
                                    if confirm_close(view, window, cx) {
                                        window.remove_window();
                                    }
                                }
                            }
                        });
                    }
                }
            })
            .detach();
        }
        Self {
            live_profile: String::new(),
            live_icons: Default::default(),
            plugins: dock::plugins::list().unwrap_or_default(),
            collapsed_plugins: Vec::new(),
            script: None,
            focus,
            cfg: cfg.clone(),
            saved: cfg,
            index: 0,
            session: None,
            plugin_settings_session: None,
            devices: if std::env::args().any(|arg| arg == "--offline") {
                Some(0)
            } else {
                None
            },
            status: "停止中".into(),
            feedback,
            failed,
            stopping: false,
            page: Page::Layout,
            mode: Mode::Actions,
            modifiers: [false; 4],
            theme: Self::read_theme(),
            clipboard: None,
            name: None,
            create: false,
            category: None,
            blocked,
            brightness: brightness::load().unwrap_or(None),
            capture: false,
            tray,
            startup,
            auto_connect: startup || background,
            retry_after: Instant::now(),
        }
    }
    fn message(&mut self, msg: impl Into<String>, failed: bool) {
        self.feedback = msg.into();
        self.failed = failed
    }
    fn poll(&mut self, cx: &mut Context<Self>) {
        if let Some(settings) = &self.plugin_settings_session {
            let notices: Vec<_> = settings.notices.try_iter().collect();
            for notice in notices {
                match notice {
                    Notice::Error(error) | Notice::Closed(Err(error)) => self.message(error, true),
                    _ => {}
                }
                cx.notify();
            }
        }
        while let Some(session) = &self.session {
            let msg = match session.notices.try_recv() {
                Ok(n) => n,
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(_) => Notice::Closed(Err("通信が終了しました".into())),
            };
            match msg {
                Notice::Active(name) => {
                    self.status = format!("稼働中  ·  {name}");
                    self.live_profile = name;
                    self.live_icons = Default::default();
                }
                Notice::PluginIcon(i, bytes) => self.live_icons[i] = Some(bytes),
                Notice::Error(e) => self.message(e, true),
                Notice::Brightness(level) => self.brightness = level,
                Notice::Input(i) => self.status = format!("稼働中  ·  {}", slot(i)),
                Notice::Closed(r) => {
                    self.live_profile.clear();
                    self.session.take();
                    self.status = "停止中".into();
                    self.stopping = false;
                    self.retry_after = Instant::now() + Duration::from_secs(10);
                    if let Err(e) = r {
                        self.message(e, true)
                    }
                }
            }
            cx.notify()
        }
    }
    fn try_auto_connect(&mut self, cx: &mut Context<Self>) {
        if self.auto_connect
            && self.session.is_none()
            && self.plugin_settings_session.is_none()
            && !self.blocked
            && self.cfg == self.saved
            && self.devices == Some(1)
            && Instant::now() >= self.retry_after
        {
            self.plugin_settings_session.take();
            self.status = "接続中…".into();
            self.session = Some(Session::start(self.cfg.clone(), false));
            self.retry_after = Instant::now() + Duration::from_secs(10);
            cx.notify();
        }
    }
    fn toggle(&mut self, cx: &mut Context<Self>) {
        if let Some(s) = &mut self.session {
            self.auto_connect = false;
            s.stop();
            self.stopping = true;
            self.status = "停止中…".into()
        } else if self.auto_connect {
            self.auto_connect = false;
            self.status = "自動接続を停止しました".into();
        } else if self.blocked {
            self.message("設定の読込に失敗しています", true)
        } else if self.cfg != self.saved {
            self.message("変更を保存してから開始してください", true)
        } else if self.devices != Some(1) {
            self.message(
                "N3 を1台接続してください。設定は未接続でも編集できます",
                true,
            )
        } else {
            self.plugin_settings_session.take();
            self.auto_connect = true;
            self.status = "接続中…".into();
            self.message("", false);
            self.session = Some(Session::start(self.cfg.clone(), false))
        }
        cx.notify()
    }
    fn save(&mut self, cx: &mut Context<Self>) {
        if self.blocked {
            return;
        }
        match dock::save(&mut self.cfg) {
            Err(e) => self.message(e, true),
            Ok(()) => {
                self.saved = self.cfg.clone();
                self.message("保存しました", false);
                if let Some(s) = &self.session
                    && let Err(e) = s.update(self.cfg.clone())
                {
                    self.message(e, true)
                }
            }
        }
        cx.notify()
    }
    fn change(&mut self, i: usize, cx: &mut Context<Self>) {
        self.index = i;
        self.capture = false;
        self.mode = Mode::Actions;
        self.category = None;
        self.modifiers = [false; 4];
        if !self.blocked {
            self.message("", false)
        }
        cx.notify()
    }
    fn assign(&mut self, a: usize, cx: &mut Context<Self>) {
        self.capture = false;
        self.cfg.edit().bind(self.index, a);
        self.mode = Mode::Actions;
        self.message("", false);
        cx.notify()
    }
    fn import(&mut self, cx: &mut Context<Self>) {
        let dialog = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("N3 プロファイルを取り込む".into()),
        });
        cx.spawn(async move |this, cx| {
            let result = match dialog.await {
                Ok(Ok(Some(paths))) if !paths.is_empty() => {
                    cx.background_executor()
                        .spawn(async move { dock::import::load(&paths[0]) })
                        .await
                }
                Ok(Err(e)) => Err(e.to_string()),
                _ => return,
            };
            let _ = this.update(cx, |s, cx| {
                match result.and_then(|v| v.apply(&mut s.cfg)) {
                    Ok(msg) => {
                        s.page = Page::Layout;
                        s.change(0, cx);
                        s.message(format!("{msg}。保存前に確認してください"), false)
                    }
                    Err(e) => s.message(e, true),
                }
                cx.notify()
            });
        })
        .detach();
    }
    fn choose_video(&mut self, cx: &mut Context<Self>) {
        let dialog = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("背景動画を選ぶ".into()),
        });
        let profile = self.cfg.active;
        cx.spawn(async move |this, cx| {
            let path = match dialog.await {
                Ok(Ok(Some(paths))) if !paths.is_empty() => paths[0].clone(),
                Ok(Err(e)) => {
                    let _ = this.update(cx, |s, cx| {
                        s.message(e.to_string(), true);
                        cx.notify();
                    });
                    return;
                }
                _ => return,
            };
            let result = std::fs::canonicalize(&path)
                .map_err(dock::err)
                .and_then(|path| {
                    if !path.is_file() {
                        return Err("動画ファイルを選んでください".into());
                    }
                    path.to_str()
                        .map(str::to_owned)
                        .ok_or("動画のパスを読み取れません".into())
                });
            let _ = this.update(cx, |s, cx| {
                match result {
                    Ok(path) if profile == s.cfg.active => {
                        s.cfg.edit().video = Some(path);
                        s.message("動画を設定しました。保存すると本体に反映されます", false);
                    }
                    Ok(_) => s.message("プロファイルが変わりました。もう一度選んでください", true),
                    Err(e) => s.message(e, true),
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn choose_image(&mut self, cx: &mut Context<Self>) {
        let dialog = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("キー画像を選ぶ".into()),
        });
        let i = self.index;
        let p = self.cfg.active;
        cx.spawn(async move |this, cx| {
            let result = match dialog.await {
                Ok(Ok(Some(paths))) if !paths.is_empty() => {
                    cx.background_executor()
                        .spawn(async move { dock::protocol::load_icon(&paths[0]) })
                        .await
                }
                Ok(Err(e)) => Err(e.to_string()),
                _ => return,
            };
            let _ = this.update(cx, |s, cx| {
                match result {
                    Ok((icon, animation)) if p == s.cfg.active && i < 6 => {
                        s.cfg.edit().icons[i] = Some(icon);
                        s.cfg.edit().animations[i] = animation;
                        s.message("", false)
                    }
                    Ok(_) => s.message("選択が変わりました。もう一度画像を選んでください", true),
                    Err(e) => s.message(e, true),
                }
                cx.notify()
            });
        })
        .detach();
    }
}
fn main() {
    if std::env::args().any(|a| a == "--tray-smoke-test") {
        match native::Tray::start() {
            Ok(tray) => {
                std::thread::sleep(Duration::from_millis(250));
                drop(tray);
            }
            Err(_) => std::process::exit(1),
        }
        return;
    }
    let offline = std::env::args().any(|a| a == "--offline" || a == "--smoke-test");
    let _instance = if offline {
        None
    } else {
        match native::Instance::acquire() {
            Ok(Some(instance)) => Some(instance),
            Ok(None) => return,
            Err(_) => return,
        }
    };
    Application::new().run(|cx: &mut App| {
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
        let bounds = Bounds::centered(None, size(px(1160.), px(760.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(760.), px(480.))),
                show: !std::env::args().any(|a| a == "--background"),
                ..Default::default()
            },
            |w, cx| {
                w.set_window_title("mikandock");
                cx.new(|cx| Editor::new(w, cx))
            },
        )
        .expect("mikandock の画面を開けません");
        cx.activate(true);
    });
}
