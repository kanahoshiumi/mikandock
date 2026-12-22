use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use dock::{err, plugins};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{BufRead, BufReader},
    process::{Child, Command, Stdio},
};

pub(super) struct Host {
    started_lua_plugins: std::collections::HashSet<String>,
    child: Child,
    profile: String,
    updates: Receiver<Value>,
    next: Instant,
    icons: [Option<Vec<u8>>; 6],
    icon_cache: HashMap<(String, usize, String), Vec<u8>>,
    bindings: [String; 6],
    custom_icons: [bool; 6],
    deferred_frames: Vec<Packet>,
    lua_reply: Option<Value>,
}
fn apply_cached_icons(
    profile: &dock::Profile,
    cache: &HashMap<(String, usize, String), Vec<u8>>,
) -> dock::Profile {
    let mut profile = profile.clone();
    for i in 0..6 {
        if profile.video.is_none()
            && profile.icons[i].is_none()
            && profile.bindings[i].starts_with("plugin.")
            && let Some(image) = cache.get(&(profile.name.clone(), i, profile.bindings[i].clone()))
        {
            profile.icons[i] = Some(image.clone());
        }
    }
    profile
}
impl Host {
    fn specs(
        cfg: &Config,
        out: &mpsc::Sender<Notice>,
        retained: &std::collections::HashSet<String>,
    ) -> Result<Vec<Value>> {
        let list = plugins::list()?;
        let mut specs = Vec::new();
        let mut found = [false; 18];
        for p in list.into_iter().filter(|p| p.enabled) {
            let mut slots = Vec::new();
            for (i, binding) in cfg.current().bindings.iter().enumerate() {
                if let Some(id) = binding.strip_prefix("plugin.")
                    && p.actions.iter().any(|a| a.id == id && a.accepts(i))
                {
                    found[i] = true;
                    slots.push(json!({"slot":i,"id":id,"profile":cfg.current().name}));
                }
            }
            if !p.mikandock.lua_namespace.is_empty()
                && (retained.contains(&p.id)
                    || !slots.is_empty()
                    || cfg.current().bindings.iter().any(|b| b.starts_with("lua.")))
            {
                for (i, id) in p.mikandock.lua_actions.iter().take(16).enumerate() {
                    if p.actions.iter().any(|action| action.id == *id) {
                        slots.push(json!({"slot":18 + i,"id":id,"profile":"__lua__"}));
                    }
                }
            }
            if !slots.is_empty() {
                specs.push(json!({"path":p.path,"slots":slots,"bundled":p.bundled,"id":p.id,"luaNamespace":p.mikandock.lua_namespace}))
            }
        }
        for (i, b) in cfg.current().bindings.iter().enumerate() {
            if b.starts_with("plugin.") && !found[i] {
                let _ = out.send(Notice::Error(format!(
                    "{} は無効・未登録または対象外です",
                    b
                )));
            }
        }
        Ok(specs)
    }
    pub fn configure(&mut self, cfg: &Config, out: &mpsc::Sender<Notice>) -> Result<()> {
        let specs = Self::specs(cfg, out, &self.started_lua_plugins)?;
        self.started_lua_plugins
            .extend(specs.iter().filter_map(|v| {
                (!v["luaNamespace"].as_str().unwrap_or_default().is_empty())
                    .then(|| v["id"].as_str().map(str::to_owned))
                    .flatten()
            }));
        self.icons = Default::default();
        self.deferred_frames.clear();
        self.profile = cfg.current().name.clone();
        self.bindings = std::array::from_fn(|i| cfg.current().bindings[i].clone());
        self.custom_icons = std::array::from_fn(|i| {
            cfg.current().icons[i].is_some() || cfg.current().video.is_some()
        });
        self.next = Instant::now();
        self.send(json!({"plugins":specs}))
    }
    pub fn start(cfg: &Config, out: &mpsc::Sender<Notice>) -> Result<Self> {
        let runtime = plugins::runtime()?;
        let specs = Self::specs(cfg, out, &Default::default())?;
        let bundled = runtime.join(if cfg!(windows) { "node.exe" } else { "node" });
        let mut cmd = Command::new(if bundled.is_file() {
            bundled
        } else {
            "node".into()
        });
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        let mut child = cmd
            .arg(runtime.join("host.cjs"))
            .arg(dock::directory()?.join("plugin-settings"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Node.js を起動できません ({e})"))?;
        let stdout = child.stdout.take().unwrap();
        let (tx, updates) = mpsc::sync_channel(24);
        thread::spawn(move || {
            for line in BufReader::new(stdout)
                .lines()
                .map_while(std::result::Result::ok)
            {
                if let Ok(v) = serde_json::from_str(&line)
                    && tx.send(v).is_err()
                {
                    break;
                }
            }
        });
        let started_lua_plugins = specs
            .iter()
            .filter_map(|v| {
                (!v["luaNamespace"].as_str().unwrap_or_default().is_empty())
                    .then(|| v["id"].as_str().map(str::to_owned))
                    .flatten()
            })
            .collect();
        let mut host = Self {
            started_lua_plugins,
            child,
            profile: cfg.current().name.clone(),
            updates,
            next: Instant::now(),
            icons: Default::default(),
            icon_cache: HashMap::new(),
            bindings: std::array::from_fn(|i| cfg.current().bindings[i].clone()),
            custom_icons: std::array::from_fn(|i| {
                cfg.current().icons[i].is_some() || cfg.current().video.is_some()
            }),
            deferred_frames: Vec::new(),
            lua_reply: None,
        };
        host.send(json!({"plugins":specs}))?;
        Ok(host)
    }
    pub fn send(&mut self, msg: Value) -> Result<()> {
        writeln!(self.child.stdin.as_mut().unwrap(), "{msg}").map_err(err)
    }
    pub fn poll(&mut self, out: &mpsc::Sender<Notice>) -> Result<Vec<Packet>> {
        for _ in 0..24 {
            let msg = match self.updates.try_recv() {
                Ok(msg) => msg,
                Err(mpsc::TryRecvError::Empty) => break,
                Err(_) => {
                    return Err(
                        "プラグインホストが終了しました。runtime と Node.js を確認してください"
                            .into(),
                    );
                }
            };
            if let Some(e) = msg["error"].as_str() {
                let _ = out.send(Notice::Error(e.into()));
            }
            if msg["luaReply"].is_boolean() {
                self.lua_reply = Some(msg);
                continue;
            }
            if let Some(url) = msg["url"].as_str()
                && let Err(e) = dock::custom::validate_url(url).and_then(|_| os::open_url(url))
            {
                let _ = out.send(Notice::Error(e));
            }
            if msg["profile"].as_str() == Some(self.profile.as_str())
                && let Some(i @ 0..=5) = msg["slot"].as_u64()
                && !self.custom_icons[i as usize]
                && let Some(img) = msg["image"].as_str()
                && let Ok(data) = STANDARD.decode(img)
            {
                self.icons[i as usize] = Some(data);
            }
        }
        let mut frames = std::mem::take(&mut self.deferred_frames);
        if Instant::now() >= self.next {
            let mut final_packet = None;
            for (i, icon) in self.icons.iter_mut().enumerate() {
                if let Some(data) = icon.take() {
                    match protocol::thumbnail(&data).and_then(|jpeg| {
                        let frames = protocol::plugin_frame(i, &jpeg)?;
                        self.icon_cache.insert(
                            (self.profile.clone(), i, self.bindings[i].clone()),
                            jpeg.clone(),
                        );
                        let _ = out.send(Notice::PluginIcon(i, jpeg));
                        Ok(frames)
                    }) {
                        Ok(mut frame) => {
                            final_packet = frame.pop();
                            frames.extend(frame);
                        }
                        Err(e) => {
                            let _ = out.send(Notice::Error(e));
                        }
                    }
                }
            }
            if let Some(packet) = final_packet {
                frames.push(packet);
            }
            if !frames.is_empty() {
                self.next = Instant::now() + Duration::from_millis(75)
            }
        }
        Ok(frames)
    }
    pub fn cached_profile(&self, cfg: &Config) -> dock::Profile {
        apply_cached_icons(cfg.current(), &self.icon_cache)
    }
    pub fn missing_images(&self, cfg: &Config) -> bool {
        let profile = cfg.current();
        (0..6).any(|i| {
            profile.video.is_none()
                && profile.bindings[i].starts_with("plugin.")
                && profile.icons[i].is_none()
                && !self.icon_cache.contains_key(&(
                    profile.name.clone(),
                    i,
                    profile.bindings[i].clone(),
                ))
        })
    }
    pub fn plugin_lua(
        &mut self,
        namespace: &str,
        name: &str,
        arg: Value,
        out: &mpsc::Sender<Notice>,
    ) -> Result<Value> {
        self.lua_reply = None;
        self.send(json!({"luaPlugin":{"namespace":namespace,"op":name,"arg":arg}}))?;
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            let frames = self.poll(out)?;
            self.deferred_frames.extend(frames);
            if let Some(reply) = self.lua_reply.take() {
                if let Some(error) = reply["error"].as_str() {
                    return Err(error.to_owned());
                }
                return Ok(reply["value"].clone());
            }
            if Instant::now() >= deadline {
                return Err("プラグインの応答がタイムアウトしました".into());
            }
            thread::sleep(Duration::from_millis(10));
        }
    }
}
impl Drop for Host {
    fn drop(&mut self) {
        self.child.stdin.take();
        for _ in 0..40 {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_matches_profile_slot_and_action() {
        let mut profile = dock::Profile::new("first".into());
        profile.bindings[0] = "plugin.example.action".into();
        let mut cache = HashMap::new();
        cache.insert(
            ("first".into(), 0, "plugin.example.action".into()),
            vec![1, 2, 3],
        );
        assert_eq!(
            apply_cached_icons(&profile, &cache).icons[0],
            Some(vec![1, 2, 3])
        );
        profile.name = "second".into();
        assert_eq!(apply_cached_icons(&profile, &cache).icons[0], None);
        profile.name = "first".into();
        profile.bindings[0] = "plugin.example.other".into();
        assert_eq!(apply_cached_icons(&profile, &cache).icons[0], None);
        profile.bindings[0] = "plugin.example.action".into();
        profile.icons[0] = Some(vec![9, 8, 7]);
        assert_eq!(
            apply_cached_icons(&profile, &cache).icons[0],
            Some(vec![9, 8, 7])
        );
    }
}

#[cfg(test)]
mod video_tests {
    use super::*;
    #[test]
    fn video_background_suppresses_plugin_defaults() {
        let mut profile = dock::Profile::new("test".into());
        profile.bindings[0] = "plugin.example.action".into();
        let mut cache = HashMap::new();
        cache.insert(
            (profile.name.clone(), 0, profile.bindings[0].clone()),
            vec![1, 2, 3],
        );
        assert!(apply_cached_icons(&profile, &cache).icons[0].is_some());
        profile.video = Some(
            if cfg!(windows) {
                "C:\\video.mp4"
            } else {
                "/video.mp4"
            }
            .into(),
        );
        assert!(apply_cached_icons(&profile, &cache).icons[0].is_none());
    }
}
