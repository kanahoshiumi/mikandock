use dock::brightness::{self, Change};
use dock::{
    Config, Result, action,
    protocol::{self, Packet},
};
use std::{
    collections::VecDeque,
    io::{Read, Write},
    path::Path,
    sync::mpsc::{self, Receiver, SyncSender},
    thread,
    time::{Duration, Instant},
};
mod animation;
mod plugins;
mod video;
enum Control {
    Update(Box<Config>),
    Inspect(usize, usize),
}
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as os;
#[cfg(not(windows))]
mod os;
pub use os::count;

#[derive(Debug)]
pub enum Notice {
    Active(String),
    PluginIcon(usize, Vec<u8>),
    Input(usize),
    Brightness(Option<u8>),
    Error(String),
    Closed(Result<()>),
}

fn launch(id: &str) -> Result<()> {
    let path = id.strip_prefix("launch.").ok_or("アプリ指定が不正です")?;
    dock::custom::launch(path)?;
    if !Path::new(path).is_file() {
        return Err("指定されたアプリが見つかりません".into());
    }
    std::process::Command::new(path)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("アプリを開けませんでした ({e})"))
}

fn execute(id: &str) -> Result<()> {
    if let Some(url) = id.strip_prefix("url.") {
        return os::open_url(url);
    }
    if let Some(value) = id.strip_prefix("launch_args.") {
        let (path, args) = dock::custom::parse_launch_args(value)?;
        if !Path::new(&path).is_file() {
            return Err("指定されたアプリが見つかりません".into());
        }
        return std::process::Command::new(path)
            .args(args)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("アプリを開けませんでした ({e})"));
    }
    if let Some(value) = id.strip_prefix("text.") {
        return os::type_text(value);
    }
    if let Some(value) = id.strip_prefix("mouse.move.") {
        let (x, y) = value.split_once('.').ok_or("座標が不正です")?;
        return os::move_cursor(
            x.parse().map_err(|_| "座標が不正です")?,
            y.parse().map_err(|_| "座標が不正です")?,
        );
    }
    if let Some(value) = id.strip_prefix("mouse.click.") {
        let button = match value {
            "left" => os::MouseButton::Left,
            "right" => os::MouseButton::Right,
            "middle" => os::MouseButton::Middle,
            _ => return Err("ボタンが不正です".into()),
        };
        return os::click(button);
    }
    if let Some(value) = id.strip_prefix("mouse.scroll.") {
        return os::scroll(value.parse().map_err(|_| "スクロール量が不正です")?);
    }
    if let Some(name) = id.strip_prefix("focus.") {
        os::focus(name)
    } else if id.starts_with("launch.") {
        launch(id)
    } else if id.starts_with("hotkey.") {
        os::shortcut(&dock::shortcut::keys_for(id)?)
    } else {
        let a = action(id)?;
        if !(0..=12).contains(&a) {
            return Err("マクロ内の操作が不正です".into());
        }
        os::execute(a)
    }
}

fn matches_app(app: Option<&str>, foreground: Option<&str>) -> bool {
    matches!((app, foreground), (Some(a), Some(b)) if dock::custom::same_app(a,b))
}

fn manual_profile(cfg: &Config) -> usize {
    if cfg.profiles[cfg.active].app.is_none() {
        cfg.active
    } else {
        cfg.profiles
            .iter()
            .position(|p| p.app.is_none())
            .unwrap_or(cfg.active)
    }
}

fn effective_profile(cfg: &Config, manual: usize, foreground: Option<&str>) -> usize {
    cfg.profiles
        .iter()
        .position(|p| matches_app(p.app.as_deref(), foreground))
        .unwrap_or(manual)
}
fn navigate_manual(cfg: &mut Config, a: usize) {
    if cfg.current().app.is_some() {
        return;
    }
    let before = cfg.active;
    for _ in 0..cfg.profiles.len() {
        cfg.navigate(a);
        if cfg.current().app.is_none() {
            return;
        }
        if a == 17 {
            cfg.active = manual_profile(cfg);
            return;
        }
    }
    cfg.active = before
}
pub struct Session {
    tx: Option<SyncSender<Control>>,
    pub notices: Receiver<Notice>,
    worker: Option<thread::JoinHandle<()>>,
}
impl Session {
    pub fn start(cfg: Config, monitor: bool) -> Self {
        let (tx, rx) = mpsc::sync_channel(2);
        let (out, notices) = mpsc::channel();
        let worker = thread::spawn(move || {
            let result = run(cfg, monitor, rx, &out);
            let _ = out.send(Notice::Closed(result));
        });
        Self {
            tx: Some(tx),
            notices,
            worker: Some(worker),
        }
    }
    pub fn update(&self, cfg: Config) -> Result<()> {
        self.tx
            .as_ref()
            .ok_or("停止中です")?
            .try_send(Control::Update(Box::new(cfg)))
            .map_err(|_| "保存済みです。停止して再開すると反映されます".into())
    }
    pub fn inspect(&self, profile: usize, index: usize) -> Result<()> {
        self.tx
            .as_ref()
            .ok_or("停止中です")?
            .try_send(Control::Inspect(profile, index))
            .map_err(|_| "接続を確認してください".into())
    }
    pub fn stop(&mut self) {
        self.tx.take();
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        self.stop();
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}
/// Runs an inspector without opening the USB device.
pub struct PluginSettings {
    stop: Option<mpsc::Sender<()>>,
    pub notices: Receiver<Notice>,
    worker: Option<thread::JoinHandle<()>>,
}
impl PluginSettings {
    pub fn open(mut cfg: Config, plugin: &dock::plugins::Plugin) -> Result<Self> {
        if !plugin.enabled {
            return Err("プラグインを有効にしてください".into());
        }
        let assigned = cfg
            .current()
            .bindings
            .iter()
            .enumerate()
            .find_map(|(i, binding)| {
                plugin
                    .actions
                    .iter()
                    .find(|a| {
                        a.property_inspector_path.is_some()
                            && binding == &format!("plugin.{}", a.id)
                    })
                    .map(|a| (i, a))
            });
        let (index, action) = assigned
            .or_else(|| {
                plugin
                    .mikandock
                    .global_inspector
                    .then(|| {
                        plugin
                            .actions
                            .iter()
                            .filter(|a| a.property_inspector_path.is_some())
                            .find_map(|a| {
                                [0, 6].into_iter().find(|&i| a.accepts(i)).map(|i| (i, a))
                            })
                    })
                    .flatten()
            })
            .ok_or("このプラグインの設定可能な操作を表示中のプロファイルに割り当ててください")?;
        cfg.edit().bindings.fill("none".into());
        cfg.edit().bindings[index] = format!("plugin.{}", action.id);
        let (stop, stop_rx) = mpsc::channel();
        let (out, notices) = mpsc::channel();
        let worker = thread::spawn(move || {
            let result = (|| {
                let mut host = plugins::Host::start(&cfg, &out)?;
                host.send(serde_json::json!({"inspectWhenReady": index}))?;
                loop {
                    if stop_rx.recv_timeout(Duration::from_millis(50)).is_ok() {
                        break;
                    }
                    host.poll(&out)?;
                }
                Ok(())
            })();
            let _ = out.send(Notice::Closed(result));
        });
        Ok(Self {
            stop: Some(stop),
            notices,
            worker: Some(worker),
        })
    }
}
impl Drop for PluginSettings {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
trait Transport {
    fn foreground(&self) -> Option<String> {
        os::foreground()
    }
    fn clipboard_get(&self) -> Result<String> {
        os::clipboard_get()
    }
    fn clipboard_set(&mut self, value: &str) -> Result<()> {
        os::clipboard_set(value)
    }
    fn file_exists(&self, path: &str) -> Result<bool> {
        match std::fs::metadata(path) {
            Ok(meta) => Ok(meta.is_file()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(format!("ファイルを確認できません ({e})")),
        }
    }
    fn read_file(&self, path: &str) -> Result<String> {
        let file = std::fs::File::open(path).map_err(|e| format!("ファイルを開けません ({e})"))?;
        if !file.metadata().map_err(|e| e.to_string())?.is_file() {
            return Err("通常のファイルを指定してください".into());
        }
        let mut bytes = Vec::new();
        file.take(1024 * 1024 + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| format!("ファイルを読めません ({e})"))?;
        if bytes.len() > 1024 * 1024 {
            return Err("ファイルは1 MiB以下にしてください".into());
        }
        String::from_utf8(bytes).map_err(|_| "ファイルは UTF-8 テキストで指定してください".into())
    }
    fn write_file(&mut self, path: &str, content: &str, append: bool) -> Result<()> {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .append(append)
            .truncate(!append)
            .open(path)
            .map_err(|e| format!("ファイルを開けません ({e})"))?;
        file.write_all(content.as_bytes())
            .map_err(|e| format!("ファイルを書き込めません ({e})"))
    }
    fn foreground_title(&self) -> Result<Option<String>> {
        os::active_window_title()
    }
    fn windows(&self) -> Result<Vec<dock::script::WindowInfo>> {
        os::windows()
    }
    fn focus_window(&mut self, id: &str) -> Result<()> {
        os::focus_window(id)
    }
    fn window_exists(&self, name: &str) -> Result<bool> {
        os::has_app_window(name)
    }
    fn appx_install_location(&self, name: &str) -> Result<Option<String>> {
        os::appx_install_location(name)
    }
    fn perform(&mut self, id: &str) -> Result<()> {
        execute(id)
    }
    fn send(&mut self, p: &Packet) -> Result<()>;
    fn read(&mut self, b: &mut [u8; 513]) -> Result<usize>;
    fn read_timeout(&mut self, b: &mut [u8; 513], _timeout_ms: u32) -> Result<usize> {
        self.read(b)
    }
    fn fast_images(&self) -> bool {
        false
    }
}
impl Transport for os::Device {
    fn send(&mut self, p: &Packet) -> Result<()> {
        self.send(p)
    }
    fn read(&mut self, b: &mut [u8; 513]) -> Result<usize> {
        self.read(b)
    }
    fn read_timeout(&mut self, b: &mut [u8; 513], timeout_ms: u32) -> Result<usize> {
        self.read_timeout(b, timeout_ms)
    }
    fn fast_images(&self) -> bool {
        self.fast_images()
    }
}
fn run(
    cfg: Config,
    monitor: bool,
    rx: Receiver<Control>,
    out: &mpsc::Sender<Notice>,
) -> Result<()> {
    let _lock = dock::lock("device.lock")?;
    let mut device = os::Device::open()?;
    session(
        &mut device,
        cfg,
        monitor,
        rx,
        out,
        Duration::from_millis(700),
        |change| match change {
            Some(c) => brightness::update(c),
            None => brightness::load(),
        },
    )
}
fn session(
    d: &mut impl Transport,
    mut cfg: Config,
    monitor: bool,
    rx: Receiver<Control>,
    out: &mpsc::Sender<Notice>,
    delay: Duration,
    mut light: impl FnMut(Option<Change>) -> Result<Option<u8>>,
) -> Result<()> {
    let mut manual = manual_profile(&cfg);
    let mut counts = vec![[0u32; 18]; cfg.profiles.len()];
    let mut foreground = None;
    let mut macro_steps: VecDeque<String> = VecDeque::new();
    let mut lua_runner: Option<dock::script::Runner> = None;
    let mut lua_reply = dock::script::Reply::None;
    let mut launched: Option<(String, Instant)> = None;
    let mut komorebi_transition: Option<Instant> = None;
    let mut due = Instant::now();
    let mut synced = None;
    let mut next_check = Instant::now();
    let mut pending = None;
    let mut edges = protocol::Edges::default();
    let mut input = [0u8; 513];
    let mut last = Instant::now();
    let mut host: Option<plugins::Host> = None;
    let mut held = [false; 12];
    let mut redraw = true;
    // Coalesce rapid dial navigation without running other actions on an unseen layout.
    let mut navigation_redraw: Option<(Instant, Instant)> = None;
    let mut deferred_input = None;
    let mut transferring = false;
    let mut animation: Option<animation::Player> = None;
    let mut video: Option<video::Player> = None;
    let image_delay = if d.fast_images() {
        Duration::ZERO
    } else {
        delay.min(Duration::from_millis(20))
    };
    d.send(&protocol::wake())?;
    thread::sleep(delay);
    let result = (|| loop {
        match rx.try_recv() {
            Ok(Control::Inspect(profile, i)) => {
                if profile != cfg.active || host.is_none() {
                    let _ = out.send(Notice::Error(
                        "本体に表示中のプロファイルを選んでください".into(),
                    ));
                } else if let Some(h) = &mut host
                    && let Err(e) = h.send(serde_json::json!({"inspect":i}))
                {
                    let _ = out.send(Notice::Error(e));
                }
            }
            Ok(Control::Update(next)) => {
                cfg = *next;
                manual = manual_profile(&cfg);
                counts = vec![[0; 18]; cfg.profiles.len()];
                macro_steps.clear();
                lua_runner = None;
                redraw = true;
                navigation_redraw = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => return Ok(()),
            _ => {}
        }
        let current_foreground = if !monitor
            && (!macro_steps.is_empty()
                || lua_runner.is_some()
                || cfg.profiles.iter().any(|p| p.app.is_some()))
        {
            d.foreground()
        } else {
            None
        };
        if foreground != current_foreground {
            let expected = lua_runner.is_some()
                && (komorebi_transition.is_some_and(|deadline| Instant::now() <= deadline)
                    || launched.as_ref().is_some_and(|(name, deadline)| {
                        Instant::now() <= *deadline
                            && current_foreground
                                .as_deref()
                                .is_some_and(|path| dock::custom::focus_matches(name, path))
                    }));
            if expected {
                launched = None;
                komorebi_transition = None;
                foreground = current_foreground;
                let selected = effective_profile(&cfg, manual, foreground.as_deref());
                if cfg.active != selected {
                    cfg.active = selected;
                    redraw = true;
                }
            } else {
                macro_steps.clear();
                lua_runner = None;
                launched = None;
                komorebi_transition = None;
                foreground = current_foreground;
            }
        }
        let selected = effective_profile(&cfg, manual, foreground.as_deref());
        if cfg.active != selected {
            cfg.active = selected;
            redraw = true;
            macro_steps.clear();
            lua_runner = None;
        }
        if !monitor && lua_runner.is_some() && macro_steps.is_empty() && Instant::now() >= due {
            komorebi_transition = None;
            let reply = std::mem::replace(&mut lua_reply, dock::script::Reply::None);
            let request = lua_runner.as_mut().unwrap().next(reply);
            let result = match request {
                Ok(Some(dock::script::Request::Operation(step))) => {
                    macro_steps.push_back(step);
                    Ok(())
                }
                Ok(Some(dock::script::Request::ClipboardGet)) => d.clipboard_get().map(|v| {
                    lua_reply = dock::script::Reply::Text(v);
                }),
                Ok(Some(dock::script::Request::ClipboardSet(value))) => d.clipboard_set(&value),
                Ok(Some(dock::script::Request::FileExists(path))) => {
                    d.file_exists(&path).map(|v| {
                        lua_reply = dock::script::Reply::Bool(v);
                    })
                }
                Ok(Some(dock::script::Request::ReadFile(path))) => d.read_file(&path).map(|v| {
                    lua_reply = dock::script::Reply::Text(v);
                }),
                Ok(Some(dock::script::Request::WriteFile {
                    path,
                    content,
                    append,
                })) => d.write_file(&path, &content, append),
                Ok(Some(dock::script::Request::CurrentApp)) => {
                    lua_reply = dock::script::Reply::Text(
                        d.foreground()
                            .unwrap_or_default()
                            .rsplit(['\\', '/'])
                            .next()
                            .unwrap_or_default()
                            .to_owned(),
                    );
                    Ok(())
                }
                Ok(Some(dock::script::Request::CurrentTitle)) => d.foreground_title().map(|v| {
                    lua_reply = dock::script::Reply::Text(v.unwrap_or_default());
                }),
                Ok(Some(dock::script::Request::Windows)) => d.windows().map(|v| {
                    lua_reply = dock::script::Reply::Windows(v);
                }),
                Ok(Some(dock::script::Request::AppxInstallLocation(name))) => {
                    d.appx_install_location(&name).map(|v| {
                        lua_reply = v.map_or(
                            dock::script::Reply::Json(serde_json::Value::Null),
                            dock::script::Reply::Text,
                        );
                    })
                }
                Ok(Some(dock::script::Request::FocusWindow(id))) => d.focus_window(&id).map(|()| {
                    foreground = d.foreground();
                    lua_reply = dock::script::Reply::Bool(true);
                }),
                Ok(Some(dock::script::Request::Integration { name, arg })) => {
                    let (namespace, op) =
                        name.split_once('.').ok_or("プラグインの操作名が不正です")?;
                    host.as_mut()
                        .ok_or("プラグインが起動していません".to_owned())
                        .and_then(|h| h.plugin_lua(namespace, op, serde_json::json!(arg), out))
                        .map(|value| {
                            lua_reply = dock::script::Reply::Json(value);
                        })
                }
                Ok(Some(dock::script::Request::Komorebi { path, args, json })) => {
                    let request = serde_json::json!({"path": path, "args": args, "json": json});
                    host.as_mut()
                        .ok_or("komorebi プラグインが起動していません".to_owned())
                        .and_then(|h| h.plugin_lua("komorebi", "command", request, out))
                        .map(|value| {
                            if args
                                .first()
                                .is_some_and(|a| !matches!(a.as_str(), "state" | "query"))
                            {
                                foreground = d.foreground();
                                let now = Instant::now();
                                komorebi_transition = Some(now + Duration::from_millis(250));
                                due = now + Duration::from_millis(100);
                            }
                            lua_reply = dock::script::Reply::Json(value);
                        })
                }
                Ok(Some(dock::script::Request::AppRunning(name))) => {
                    d.window_exists(&name).map(|v| {
                        lua_reply = dock::script::Reply::Bool(v);
                    })
                }
                Ok(None) => {
                    lua_runner = None;
                    Ok(())
                }
                Err(e) => Err(e),
            };
            if let Err(e) = result {
                lua_runner = None;
                let _ = out.send(Notice::Error(e));
            }
        }
        if !monitor && !macro_steps.is_empty() && Instant::now() >= due {
            let step = macro_steps.pop_front().unwrap();
            if let Some(ms) = step.strip_prefix("wait.") {
                match ms.parse::<u64>() {
                    Ok(ms) if ms <= 60_000 => due = Instant::now() + Duration::from_millis(ms),
                    _ => {
                        macro_steps.clear();
                        lua_runner = None;
                        let _ = out.send(Notice::Error("待機時間が不正です".into()));
                    }
                }
            } else {
                if step == "brightness.up" || step == "brightness.down" {
                    pending = Some(if step == "brightness.up" {
                        Change::Up
                    } else {
                        Change::Down
                    });
                } else if let Ok(a @ 13..=17) = action(&step) {
                    let before = cfg.active;
                    navigate_manual(&mut cfg, a);
                    if cfg.current().app.is_none() {
                        manual = cfg.active;
                    }
                    redraw |= before != cfg.active;
                } else if let Err(e) = d.perform(&step) {
                    macro_steps.clear();
                    lua_runner = None;
                    let _ = out.send(Notice::Error(e));
                } else if lua_runner.is_some()
                    && (step.starts_with("launch.") || step.starts_with("launch_args."))
                {
                    let path = if let Some(path) = step.strip_prefix("launch.") {
                        Some(path.to_owned())
                    } else {
                        step.strip_prefix("launch_args.").and_then(|value| {
                            dock::custom::parse_launch_args(value)
                                .ok()
                                .map(|(path, _)| path)
                        })
                    };
                    launched = path
                        .and_then(|path| path.rsplit(['\\', '/']).next().map(str::to_owned))
                        .map(|name| (name, Instant::now() + Duration::from_secs(30)));
                } else if let Some(name) = step.strip_prefix("focus.") {
                    let actual = d.foreground();
                    if !actual
                        .as_deref()
                        .is_some_and(|p| dock::custom::focus_matches(name, p))
                    {
                        macro_steps.clear();
                        lua_runner = None;
                        let _ = out.send(Notice::Error(
                            "対象アプリを前面にできなかったため、残りの操作を中止しました".into(),
                        ));
                    } else {
                        foreground = actual;
                        let selected = effective_profile(&cfg, manual, foreground.as_deref());
                        if cfg.active != selected {
                            cfg.active = selected;
                            redraw = true;
                        }
                    }
                }
                due = Instant::now();
            }
        }
        if !monitor && (pending.is_some() || Instant::now() >= next_check) {
            let value = light(pending.take())?;
            if synced != value {
                if let Some(n) = value {
                    d.send(&protocol::brightness(n)?)?;
                    thread::sleep(delay.min(Duration::from_millis(45)));
                }
                synced = value;
                let _ = out.send(Notice::Brightness(value));
            }
            next_check = Instant::now() + Duration::from_millis(500);
        }
        if redraw && navigation_redraw.is_none_or(|(_, deadline)| Instant::now() >= deadline) {
            navigation_redraw = None;
            if let Some(h) = &mut host {
                for (i, down) in held.iter().enumerate() {
                    if *down {
                        let _ = h.send(serde_json::json!({"slot":i,"down":false}));
                    }
                }
                if let Err(e) = h.configure(&cfg, out) {
                    let _ = out.send(Notice::Error(e));
                }
            }
            held.fill(false);
            if !monitor
                && host.is_none()
                && cfg
                    .current()
                    .bindings
                    .iter()
                    .any(|b| b.starts_with("plugin.") || b.starts_with("lua."))
            {
                match plugins::Host::start(&cfg, out) {
                    Ok(h) => host = Some(h),
                    Err(e) => {
                        let _ = out.send(Notice::Error(e));
                    }
                }
            }
            // Give a newly displayed plugin a brief chance to provide its first
            // image, then use the last known image on subsequent visits.
            if let Some(h) = &mut host {
                let deadline = Instant::now() + delay.min(Duration::from_millis(200));
                while h.missing_images(&cfg) && Instant::now() < deadline {
                    if let Err(e) = h.poll(out) {
                        let _ = out.send(Notice::Error(e));
                        break;
                    }
                    if h.missing_images(&cfg) {
                        thread::sleep(Duration::from_millis(10));
                    }
                }
            }
            video = None;
            let profile = host
                .as_ref()
                .map_or_else(|| cfg.current().clone(), |h| h.cached_profile(&cfg));
            let frames = protocol::display(&profile)?;
            transferring = true;
            for packet in frames {
                d.send(&packet)?;
                if !image_delay.is_zero() {
                    thread::sleep(image_delay);
                }
            }
            transferring = false;
            animation = Some(animation::Player::new(cfg.current(), Instant::now()));
            if let Some(path) = &cfg.current().video {
                let mask = std::array::from_fn(|i| cfg.current().icons[i].is_none());
                if mask.iter().any(|show| *show) {
                    match video::Player::start(path, mask, cfg.current().video_gap) {
                        Ok(player) => video = Some(player),
                        Err(e) => {
                            let _ = out.send(Notice::Error(e));
                        }
                    }
                }
            }
            let _ = out.send(Notice::Active(cfg.current().name.clone()));
            redraw = false;
        }
        if !redraw && let Some(h) = &mut host {
            match h.poll(out) {
                Ok(frames) => {
                    transferring = true;
                    for packet in frames {
                        d.send(&packet)?;
                        if !image_delay.is_zero() {
                            thread::sleep(image_delay);
                        }
                    }
                    transferring = false;
                }
                Err(e) => {
                    let _ = out.send(Notice::Error(e));
                    host = None;
                }
            }
        }
        if !redraw && let Some(player) = &mut animation {
            let frames = player.update(Instant::now())?;
            if !frames.is_empty() {
                transferring = true;
                for packet in frames {
                    d.send(&packet)?;
                    if !image_delay.is_zero() {
                        thread::sleep(image_delay);
                    }
                }
                transferring = false;
            }
        }
        if !redraw && let Some(player) = &video {
            match player.update() {
                Ok(frames) if !frames.is_empty() => {
                    transferring = true;
                    for packet in frames {
                        d.send(&packet)?;
                        if !image_delay.is_zero() {
                            thread::sleep(image_delay);
                        }
                    }
                    transferring = false;
                }
                Err(e) => {
                    let _ = out.send(Notice::Error(e));
                    video = None;
                }
                _ => {}
            }
        }
        if last.elapsed() >= Duration::from_secs(10) {
            d.send(&protocol::heartbeat())?;
            last = Instant::now()
        }
        let input_edge = if let Some(i) = deferred_input.take() {
            Some(i)
        } else {
            let n = if video.is_some() || animation.as_ref().is_some_and(animation::Player::active)
            {
                d.read_timeout(&mut input, 15)?
            } else {
                d.read(&mut input)?
            };
            if n == 0 {
                continue;
            }
            if !matches!(n, 512 | 513) {
                return Err("受信長が不正です".into());
            }
            if let Some((i, false)) = protocol::parse(&input[..n])
                && std::mem::take(&mut held[i])
                && let Some(h) = &mut host
            {
                let _ = h.send(serde_json::json!({"slot":i,"down":false}));
            }
            edges.accept(&input[..n])
        };
        if let Some(i) = input_edge {
            if redraw
                && navigation_redraw.is_some()
                && !(i >= 12 && matches!(action(&cfg.current().bindings[i]), Ok(13..=17)))
            {
                deferred_input = Some(i);
                navigation_redraw = None;
                continue;
            }
            let _ = out.send(Notice::Input(i));
            if monitor {
                continue;
            }
            // Focus can change while the HID read is pending.
            let now_focused = if cfg.current().bindings[i].starts_with("macro.")
                || cfg.current().bindings[i].starts_with("lua.")
                || cfg.profiles.iter().any(|p| p.app.is_some())
            {
                d.foreground()
            } else {
                None
            };
            if now_focused != foreground {
                foreground = now_focused;
                macro_steps.clear();
                lua_runner = None;
                let selected = effective_profile(&cfg, manual, foreground.as_deref());
                if cfg.active != selected {
                    cfg.active = selected;
                    redraw = true;
                    // The press belongs to the layout shown before the focus change.
                    continue;
                }
            }
            if cfg.current().app.is_some()
                && !matches_app(cfg.current().app.as_deref(), foreground.as_deref())
            {
                continue;
            }
            macro_steps.clear();
            lua_runner = None;
            let id = &cfg.current().bindings[i];
            if id.starts_with("plugin.") {
                if let Some(h) = &mut host {
                    if i < 12 {
                        held[i] = true
                    }
                    if let Err(e) = h.send(serde_json::json!({"slot":i,"down":true})) {
                        let _ = out.send(Notice::Error(e));
                    }
                }
                continue;
            }
            if let Some(source) = id.strip_prefix("lua.") {
                launched = None;
                let count = &mut counts[cfg.active][i];
                *count = count.saturating_add(1);
                let app = foreground
                    .as_deref()
                    .unwrap_or_default()
                    .rsplit(['\\', '/'])
                    .next()
                    .unwrap_or_default();
                match dock::script::Runner::new(
                    source,
                    &dock::script::Env {
                        app: app.into(),
                        profile: cfg.current().name.clone(),
                        count: *count,
                        slot: i,
                        brightness: synced,
                    },
                ) {
                    Ok(runner) => {
                        lua_runner = Some(runner);
                        lua_reply = dock::script::Reply::None;
                        due = Instant::now();
                    }
                    Err(e) => {
                        let _ = out.send(Notice::Error(e));
                    }
                }
                continue;
            }
            if id.starts_with("macro.") {
                match dock::custom::steps(id) {
                    Ok(steps) => {
                        macro_steps = steps.into();
                        due = Instant::now();
                    }
                    Err(e) => {
                        let _ = out.send(Notice::Error(e));
                    }
                }
                continue;
            }
            if id.starts_with("hotkey.") || id.starts_with("launch.") {
                if let Err(e) = d.perform(id) {
                    let _ = out.send(Notice::Error(e));
                }
                continue;
            }
            let a = action(id)?;
            if matches!(a, 18 | 19) {
                pending = Some(if a == 18 { Change::Down } else { Change::Up });
            } else if matches!(a, 13..=17) {
                let before = cfg.active;
                navigate_manual(&mut cfg, a);
                if cfg.current().app.is_none() {
                    manual = cfg.active;
                }
                macro_steps.clear();
                lua_runner = None;
                if before != cfg.active {
                    redraw = true;
                    if i >= 12 && !delay.is_zero() {
                        let now = Instant::now();
                        let started = navigation_redraw.map_or(now, |(started, _)| started);
                        navigation_redraw = Some((
                            started,
                            (now + Duration::from_millis(65))
                                .min(started + Duration::from_millis(250)),
                        ));
                    } else {
                        navigation_redraw = None;
                    }
                }
            } else {
                if let Err(e) = os::execute(a) {
                    let _ = out.send(Notice::Error(e));
                }
            }
        }
    })();
    // A partial image must not be followed by a command interpreted as JPEG data.
    if !transferring {
        let closed = d.send(&protocol::idle());
        result.and(closed)
    } else {
        result
    }
}

#[cfg(test)]
mod tests;
