use super::*;

#[test]
#[ignore = "requires Node.js and bundled Discord plugin; run with isolated APPDATA"]
fn custom_icon_wins_until_removed_then_plugin_icon_returns() {
    let mut cfg = Config::default();
    cfg.edit().bindings[0] = "plugin.me.amankhanna.oadiscord.togglemute".into();
    let custom = protocol::encode(&protocol::preview(cfg.current(), 1).unwrap()).unwrap();
    cfg.edit().icons[0] = Some(custom.clone());
    let (out, notices) = mpsc::channel();
    let mut host = plugins::Host::start(&cfg, &out).unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        assert!(host.poll(&out).unwrap().is_empty());
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(host.cached_profile(&cfg).icons[0], Some(custom));
    assert!(
        !notices
            .try_iter()
            .any(|n| matches!(n, Notice::PluginIcon(0, _)))
    );
    cfg.edit().icons[0] = None;
    host.configure(&cfg, &out).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut image = None;
    while Instant::now() < deadline && image.is_none() {
        host.poll(&out).unwrap();
        image = notices.try_iter().find_map(|n| match n {
            Notice::PluginIcon(0, image) => Some(image),
            _ => None,
        });
        thread::sleep(Duration::from_millis(10));
    }
    let image = image.expect("plugin did not restore its default image");
    assert_eq!(host.cached_profile(&cfg).icons[0], Some(image));
}

#[test]
fn animation_updates_follow_profile_and_input_remains_responsive() {
    use dock::protocol::{Animation, AnimationFrame};

    struct Screen {
        packets: Vec<Packet>,
        stage: usize,
        actions: Vec<String>,
    }
    impl Transport for Screen {
        fn send(&mut self, p: &Packet) -> Result<()> {
            self.packets.push(*p);
            Ok(())
        }
        fn fast_images(&self) -> bool {
            true
        }
        fn read(&mut self, b: &mut [u8; 513]) -> Result<usize> {
            self.read_timeout(b, 15)
        }
        fn read_timeout(&mut self, b: &mut [u8; 513], _: u32) -> Result<usize> {
            match self.stage {
                0 | 2 => {
                    self.stage += 1;
                    thread::sleep(Duration::from_millis(90));
                    Ok(0)
                }
                1 | 3 => {
                    let code = if self.stage == 1 { 2 } else { 1 };
                    self.stage += 1;
                    b[1..10].copy_from_slice(b"ACK\0\0OK\0\0");
                    b[10] = code;
                    b[11] = 1;
                    Ok(513)
                }
                _ => Err("end".into()),
            }
        }
        fn perform(&mut self, action: &str) -> Result<()> {
            self.actions.push(action.into());
            Ok(())
        }
    }
    let mut cfg = Config::default();
    cfg.add("second".into()).unwrap();
    let mut images = Vec::new();
    for i in 0..4 {
        images.push(protocol::encode(&protocol::preview(cfg.current(), i).unwrap()).unwrap());
    }
    for (i, profile) in cfg.profiles.iter_mut().enumerate() {
        profile.bindings[1] = "profile.next".into();
        profile.icons[0] = Some(images[i * 2].clone());
        profile.animations[0] = Some(Animation {
            frames: vec![
                AnimationFrame {
                    jpeg: images[i * 2].clone(),
                    delay_ms: 70,
                },
                AnimationFrame {
                    jpeg: images[i * 2 + 1].clone(),
                    delay_ms: 300,
                },
            ],
            repeat: None,
        });
    }
    cfg.profiles[1].bindings[0] = "hotkey.a".into();
    cfg.active = 0;
    let mut screen = Screen {
        packets: vec![],
        stage: 0,
        actions: vec![],
    };
    let (_tx, rx) = mpsc::sync_channel(1);
    let (out, notices) = mpsc::channel();
    let _ = session(
        &mut screen,
        cfg,
        false,
        rx,
        &out,
        Duration::from_millis(1),
        |_| Ok(None),
    );
    let active: Vec<_> = notices
        .try_iter()
        .filter_map(|n| match n {
            Notice::Active(name) => Some(name),
            _ => None,
        })
        .collect();
    assert_eq!(active, ["標準", "second"]);
    assert_eq!(screen.actions, ["hotkey.a"]);
    let old = protocol::plugin_frame(0, &images[1]).unwrap();
    let new = protocol::plugin_frame(0, &images[3]).unwrap();
    let contains =
        |packets: &[Packet], frame: &[Packet]| packets.windows(frame.len()).any(|w| w == frame);
    assert!(contains(&screen.packets, &old));
    let second_start = screen
        .packets
        .iter()
        .enumerate()
        .filter(|(_, p)| &p[6..9] == b"STP")
        .nth(2)
        .unwrap()
        .0;
    assert!(contains(&screen.packets[second_start + 1..], &new));
    assert!(!contains(&screen.packets[second_start + 1..], &old));
}

#[test]
fn foreground_selection_restores_manual_profile() {
    let mut cfg = Config::default();
    cfg.add("通常".into()).unwrap();
    let manual = 0;
    cfg.add("編集".into()).unwrap();
    cfg.edit().app = Some(r"C:\Apps\Editor.exe".into());
    assert_eq!(manual_profile(&cfg), manual);
    for (focus, expected) in [
        (Some(r"c:\apps\editor.EXE"), 2),
        (Some(r"C:\Apps\Other.exe"), manual),
        (None, manual),
    ] {
        assert_eq!(effective_profile(&cfg, manual, focus), expected);
    }
}

#[test]
fn lua_navigation_continues_after_profile_and_page_change() {
    struct Replay {
        tick: usize,
        actions: Vec<String>,
    }
    impl Transport for Replay {
        fn foreground(&self) -> Option<String> {
            None
        }
        fn perform(&mut self, id: &str) -> Result<()> {
            self.actions.push(id.into());
            Ok(())
        }
        fn send(&mut self, _: &Packet) -> Result<()> {
            Ok(())
        }
        fn read(&mut self, b: &mut [u8; 513]) -> Result<usize> {
            self.tick += 1;
            match self.tick {
                1 => {
                    b[1..10].copy_from_slice(b"ACK\0\0OK\0\0");
                    b[10] = 0x61;
                    Ok(513)
                }
                2..=20 => Ok(0),
                _ => Err("end".into()),
            }
        }
    }
    let mut cfg = Config::default();
    cfg.add("second".into()).unwrap();
    cfg.edit().group = Some(1);
    cfg.add("second page".into()).unwrap();
    cfg.edit().group = Some(1);
    cfg.active = 0;
    let initial_name = cfg.current().name.clone();
    cfg.edit().bindings[17] =
        dock::script::binding(r#"action("profile.next"); action("page.next"); key("A")"#).unwrap();
    let mut device = Replay {
        tick: 0,
        actions: vec![],
    };
    let (_tx, rx) = mpsc::sync_channel(1);
    let (out, notices) = mpsc::channel();
    let _ = session(&mut device, cfg, false, rx, &out, Duration::ZERO, |_| {
        Ok(None)
    });
    let active: Vec<_> = notices
        .try_iter()
        .filter_map(|notice| match notice {
            Notice::Active(name) => Some(name),
            _ => None,
        })
        .collect();
    assert_eq!(active, [initial_name.as_str(), "second", "second page"]);
    assert_eq!(device.actions, ["hotkey.a"]);
}

#[test]
fn app_execution_validates_before_launch() {
    assert!(launch("launch.relative.exe").is_err());
    assert!(launch("launch.C:/missing.cmd").is_err());
}
struct Fake {
    sent: Vec<Packet>,
    fail: usize,
}
impl Transport for Fake {
    fn send(&mut self, b: &Packet) -> Result<()> {
        self.sent.push(*b);
        if self.sent.len() == self.fail {
            return Err("disconnected".into());
        }
        Ok(())
    }
    fn read(&mut self, _: &mut [u8; 513]) -> Result<usize> {
        Err("unplug".into())
    }
}
#[test]
fn disconnect() {
    for fail in [0, 3] {
        let mut d = Fake { sent: vec![], fail };
        let (_tx, rx) = mpsc::sync_channel(1);
        let (out, _) = mpsc::channel();
        assert!(
            session(
                &mut d,
                Config::default(),
                true,
                rx,
                &out,
                Duration::ZERO,
                |_| panic!("monitor must not change brightness")
            )
            .is_err()
        );
        assert_eq!(d.sent[0], protocol::wake());
        if fail == 3 {
            assert_eq!(d.sent.len(), 3)
        } else {
            assert_eq!(d.sent.last(), Some(&protocol::idle()));
        }
    }
}

#[test]
fn brightness_packets() {
    for value in [None, Some(0), Some(25), Some(60)] {
        let mut d = Fake {
            sent: vec![],
            fail: 0,
        };
        let (_tx, rx) = mpsc::sync_channel(1);
        let (out, _) = mpsc::channel();
        let _ = session(
            &mut d,
            Config::default(),
            false,
            rx,
            &out,
            Duration::ZERO,
            |_| Ok(value),
        );
        if let Some(n) = value {
            let mut frame = [0; 1025];
            frame[1..4].copy_from_slice(b"CRT");
            frame[6..9].copy_from_slice(b"LIG");
            frame[11] = n;
            assert_eq!(d.sent[1], frame);
        } else {
            assert!(!d.sent.iter().any(|p| &p[6..9] == b"LIG"))
        }
    }
    assert!(protocol::brightness(61).is_err());
}

#[test]
fn dial_changes_brightness_without_redrawing() {
    struct Dial {
        events: std::vec::IntoIter<u8>,
        sent: Vec<Packet>,
    }
    impl Transport for Dial {
        fn send(&mut self, frame: &Packet) -> Result<()> {
            self.sent.push(*frame);
            Ok(())
        }
        fn read(&mut self, b: &mut [u8; 513]) -> Result<usize> {
            b[1..10].copy_from_slice(b"ACK\0\0OK\0\0");
            b[10] = self.events.next().ok_or("end")?;
            Ok(513)
        }
    }
    let mut dial = Dial {
        events: vec![0x61, 0x61, 0x60].into_iter(),
        sent: vec![],
    };
    let mut cfg = Config::default();
    cfg.edit().bindings[16] = "brightness.down".into();
    cfg.edit().bindings[17] = "brightness.up".into();
    let (_tx, rx) = mpsc::sync_channel(1);
    let (out, _) = mpsc::channel();
    let mut level = Some(55);
    let _ = session(&mut dial, cfg, false, rx, &out, Duration::ZERO, |change| {
        if let Some(c) = change {
            level = brightness::adjust(level, c)?
        }
        Ok(level)
    });
    assert_eq!(
        dial.sent
            .iter()
            .filter(|p| &p[6..9] == b"LIG")
            .map(|p| p[11])
            .collect::<Vec<_>>(),
        [55, 60, 55]
    );
    assert_eq!(dial.sent.iter().filter(|p| &p[6..9] == b"STP").count(), 1);
}

#[test]
fn rapid_profile_dial_navigation_draws_final_layout_before_key_action() {
    struct Burst {
        events: std::vec::IntoIter<u8>,
        sent: Vec<Packet>,
        actions: Vec<String>,
        idle_reads: u8,
    }
    impl Transport for Burst {
        fn send(&mut self, frame: &Packet) -> Result<()> {
            self.sent.push(*frame);
            Ok(())
        }
        fn read(&mut self, b: &mut [u8; 513]) -> Result<usize> {
            b[1..10].copy_from_slice(b"ACK\0\0OK\0\0");
            let Some(code) = self.events.next() else {
                if self.idle_reads == 0 {
                    return Err("end".into());
                }
                self.idle_reads -= 1;
                thread::sleep(Duration::from_millis(10));
                return Ok(0);
            };
            b[10] = code;
            b[11] = u8::from(b[10] == 1);
            Ok(513)
        }
        fn perform(&mut self, action: &str) -> Result<()> {
            self.actions.push(action.into());
            Ok(())
        }
    }
    let mut cfg = Config::default();
    for name in ["second", "third", "fourth"] {
        cfg.add(name.into()).unwrap();
    }
    for profile in &mut cfg.profiles {
        profile.bindings[17] = "profile.next".into();
    }
    cfg.profiles[3].bindings[0] = "hotkey.a".into();
    cfg.active = 0;
    let first = cfg.current().name.clone();
    let mut device = Burst {
        events: vec![0x61, 0x61, 0x61, 1].into_iter(),
        sent: vec![],
        actions: vec![],
        idle_reads: 0,
    };
    let (_tx, rx) = mpsc::sync_channel(1);
    let (out, notices) = mpsc::channel();
    let _ = session(
        &mut device,
        cfg.clone(),
        false,
        rx,
        &out,
        Duration::from_millis(1),
        |_| Ok(None),
    );
    let active: Vec<_> = notices
        .try_iter()
        .filter_map(|n| match n {
            Notice::Active(name) => Some(name),
            _ => None,
        })
        .collect();
    assert_eq!(active, [first, "fourth".to_owned()]);
    assert_eq!(device.sent.iter().filter(|p| &p[6..9] == b"STP").count(), 2);
    assert_eq!(device.actions, ["hotkey.a"]);

    let mut idle_device = Burst {
        events: vec![0x61, 0x61, 0x61].into_iter(),
        sent: vec![],
        actions: vec![],
        idle_reads: 12,
    };
    let (_tx, rx) = mpsc::sync_channel(1);
    let (out, notices) = mpsc::channel();
    let _ = session(
        &mut idle_device,
        cfg,
        false,
        rx,
        &out,
        Duration::from_millis(1),
        |_| Ok(None),
    );
    let active: Vec<_> = notices
        .try_iter()
        .filter_map(|n| match n {
            Notice::Active(name) => Some(name),
            _ => None,
        })
        .collect();
    assert_eq!(active.last().map(String::as_str), Some("fourth"));
    assert_eq!(
        idle_device
            .sent
            .iter()
            .filter(|p| &p[6..9] == b"STP")
            .count(),
        2
    );
}

#[test]
fn automatic_profiles_do_not_block_manual_navigation() {
    let mut cfg = Config::default();
    cfg.add("app".into()).unwrap();
    dock::custom::set_app(&mut cfg, Some(r"C:\Tools\Demo.exe".into())).unwrap();
    cfg.add("manual".into()).unwrap();
    cfg.active = 0;
    navigate_manual(&mut cfg, 14);
    assert_eq!(cfg.active, 2);
    navigate_manual(&mut cfg, 13);
    assert_eq!(cfg.active, 0);
}

#[test]
fn macro_order_and_cancellation() {
    struct Replay {
        tick: usize,
        change: bool,
        actions: Vec<String>,
    }
    impl Transport for Replay {
        fn foreground(&self) -> Option<String> {
            Some(
                if self.change && self.tick >= 2 {
                    "other"
                } else {
                    "editor"
                }
                .into(),
            )
        }
        fn perform(&mut self, id: &str) -> Result<()> {
            self.actions.push(id.into());
            Ok(())
        }
        fn send(&mut self, _: &Packet) -> Result<()> {
            Ok(())
        }
        fn read(&mut self, b: &mut [u8; 513]) -> Result<usize> {
            self.tick += 1;
            match self.tick {
                1 => {
                    b[1..10].copy_from_slice(b"ACK\0\0OK\0\0");
                    b[10] = 0x61;
                    Ok(513)
                }
                2..=5 => Ok(0),
                _ => Err("end".into()),
            }
        }
    }
    for id in [
        dock::custom::macro_id(&["A".into(), "Ctrl+C".into(), "edit.save".into()]).unwrap(),
        dock::script::binding("if app=='editor' and slot==18 and count==1 then key('A');key('Ctrl+C');action('edit.save') end").unwrap()
    ]{
    for change in [false, true] {
        let mut cfg = Config::default();
        cfg.edit().bindings[17]=id.clone();
        let mut d = Replay {
            tick: 0,
            change,
            actions: vec![],
        };
        let (_tx, rx) = mpsc::sync_channel(1);
        let (out, _) = mpsc::channel();
        let _ = session(&mut d, cfg, false, rx, &out, Duration::ZERO, |_| Ok(None));
        if change {
            assert_eq!(d.actions, ["hotkey.a"])
        } else {
            assert_eq!(d.actions, ["hotkey.a", "hotkey.ctrl+c", "edit.save"])
        }
    }
}
}

#[test]
fn lua_count_and_brightness_are_sampled_per_trigger() {
    struct Knob {
        tick: usize,
        sent: Vec<String>,
    }
    impl Transport for Knob {
        fn foreground(&self) -> Option<String> {
            Some(r"C:\Tools\Editor.exe".into())
        }
        fn perform(&mut self, id: &str) -> Result<()> {
            self.sent.push(id.into());
            Ok(())
        }
        fn send(&mut self, _: &Packet) -> Result<()> {
            Ok(())
        }
        fn read(&mut self, b: &mut [u8; 513]) -> Result<usize> {
            self.tick += 1;
            if self.tick > 5 {
                return Err("end".into());
            }
            b[1..10].copy_from_slice(b"ACK\0\0OK\0\0");
            b[10] = if self.tick == 3 { 0x60 } else { 0x61 };
            Ok(513)
        }
    }
    let mut cfg = Config::default();
    let source = r#"
        assert(app=="Editor.exe")
        if brightness==25 then action("brightness.up")
        else key("F"..count) end
    "#;
    for i in [16, 17] {
        cfg.edit().bindings[i] = dock::script::binding(source).unwrap()
    }
    let mut level = Some(25);
    let mut d = Knob {
        tick: 0,
        sent: vec![],
    };
    let (_tx, rx) = mpsc::sync_channel(1);
    let (out, _) = mpsc::channel();
    let _ = session(&mut d, cfg, false, rx, &out, Duration::ZERO, |change| {
        if let Some(c) = change {
            level = brightness::adjust(level, c)?
        }
        Ok(level)
    });
    assert_eq!(level, Some(30));
    assert_eq!(d.sent, ["hotkey.f2", "hotkey.f1", "hotkey.f3", "hotkey.f4"]);
}

#[test]
fn lua_focus_continues_only_when_target_is_foreground() {
    struct Replay {
        tick: usize,
        focused: bool,
        allow: bool,
        actions: Vec<String>,
    }
    impl Transport for Replay {
        fn foreground(&self) -> Option<String> {
            Some(
                if self.focused {
                    r"C:\Apps\Editor.exe"
                } else {
                    r"C:\Apps\Other.exe"
                }
                .into(),
            )
        }
        fn perform(&mut self, id: &str) -> Result<()> {
            self.actions.push(id.into());
            if id.starts_with("focus.") && self.allow {
                self.focused = true;
            }
            Ok(())
        }
        fn send(&mut self, _: &Packet) -> Result<()> {
            Ok(())
        }
        fn read(&mut self, b: &mut [u8; 513]) -> Result<usize> {
            self.tick += 1;
            match self.tick {
                1 => {
                    b[1..10].copy_from_slice(b"ACK\0\0OK\0\0");
                    b[10] = 0x61;
                    Ok(513)
                }
                2..=5 => Ok(0),
                _ => Err("end".into()),
            }
        }
    }
    for allow in [true, false] {
        let mut cfg = Config::default();
        cfg.edit().bindings[17] =
            dock::script::binding("focus('Editor.exe');key('Ctrl+S')").unwrap();
        cfg.add("editor".into()).unwrap();
        dock::custom::set_app(&mut cfg, Some(r"C:\Apps\Editor.exe".into())).unwrap();
        cfg.active = 0;
        let mut device = Replay {
            tick: 0,
            focused: false,
            allow,
            actions: vec![],
        };
        let (_tx, rx) = mpsc::sync_channel(1);
        let (out, _) = mpsc::channel();
        let _ = session(&mut device, cfg, false, rx, &out, Duration::ZERO, |_| {
            Ok(None)
        });
        if allow {
            assert_eq!(device.actions, ["focus.Editor.exe", "hotkey.ctrl+s"]);
        } else {
            assert_eq!(device.actions, ["focus.Editor.exe"]);
        }
    }
}

#[test]
fn lua_uses_live_window_query_results() {
    struct Replay {
        tick: usize,
        actions: Vec<String>,
        focused: bool,
    }
    impl Transport for Replay {
        fn foreground(&self) -> Option<String> {
            Some(
                if self.focused {
                    r"C:\Apps\Editor.exe"
                } else {
                    r"C:\Apps\Other.exe"
                }
                .into(),
            )
        }
        fn foreground_title(&self) -> Result<Option<String>> {
            Ok(Some(if self.focused { "Document" } else { "Other" }.into()))
        }
        fn window_exists(&self, name: &str) -> Result<bool> {
            Ok(name == "Editor.exe")
        }
        fn perform(&mut self, id: &str) -> Result<()> {
            self.actions.push(id.into());
            if id == "focus.Editor.exe" {
                self.focused = true;
            }
            Ok(())
        }
        fn send(&mut self, _: &Packet) -> Result<()> {
            Ok(())
        }
        fn read(&mut self, b: &mut [u8; 513]) -> Result<usize> {
            self.tick += 1;
            match self.tick {
                1 => {
                    b[1..10].copy_from_slice(b"ACK\0\0OK\0\0");
                    b[10] = 0x61;
                    Ok(513)
                }
                2..=12 => Ok(0),
                _ => Err("end".into()),
            }
        }
    }
    let mut cfg = Config::default();
    cfg.edit().bindings[17] = dock::script::binding(r#"if window_exists("Editor.exe") then focus("Editor.exe"); if current_app()=="Editor.exe" and current_title()=="Document" then text("hello") end end"#).unwrap();
    let mut device = Replay {
        tick: 0,
        actions: vec![],
        focused: false,
    };
    let (_tx, rx) = mpsc::sync_channel(1);
    let (out, _) = mpsc::channel();
    let _ = session(&mut device, cfg, false, rx, &out, Duration::ZERO, |_| {
        Ok(None)
    });
    assert_eq!(device.actions, ["focus.Editor.exe", "text.hello"]);
}

#[test]
fn lua_launch_accepts_only_expected_app_transition() {
    struct Replay {
        tick: usize,
        actions: Vec<String>,
        after: bool,
        other: bool,
    }
    impl Transport for Replay {
        fn foreground(&self) -> Option<String> {
            Some(
                if self.after {
                    if self.other {
                        r"C:\Apps\Other.exe"
                    } else {
                        r"C:\Apps\Editor.exe"
                    }
                } else {
                    r"C:\Apps\Start.exe"
                }
                .into(),
            )
        }
        fn perform(&mut self, id: &str) -> Result<()> {
            self.actions.push(id.into());
            if id.starts_with("launch.") {
                self.after = true;
            }
            Ok(())
        }
        fn send(&mut self, _: &Packet) -> Result<()> {
            Ok(())
        }
        fn read(&mut self, b: &mut [u8; 513]) -> Result<usize> {
            self.tick += 1;
            match self.tick {
                1 => {
                    b[1..10].copy_from_slice(b"ACK\0\0OK\0\0");
                    b[10] = 0x61;
                    Ok(513)
                }
                2..=7 => Ok(0),
                _ => Err("end".into()),
            }
        }
    }
    for other in [false, true] {
        let mut cfg = Config::default();
        cfg.edit().bindings[17] =
            dock::script::binding("launch('C:/Apps/Editor.exe');key('A')").unwrap();
        let mut device = Replay {
            tick: 0,
            actions: vec![],
            after: false,
            other,
        };
        let (_tx, rx) = mpsc::sync_channel(1);
        let (out, _) = mpsc::channel();
        let _ = session(&mut device, cfg, false, rx, &out, Duration::ZERO, |_| {
            Ok(None)
        });
        if other {
            assert_eq!(device.actions, ["launch.C:/Apps/Editor.exe"]);
        } else {
            assert_eq!(device.actions, ["launch.C:/Apps/Editor.exe", "hotkey.a"]);
        }
    }
}

#[test]
fn lua_clipboard_and_files_use_transport_in_order() {
    struct Replay {
        tick: usize,
        path: String,
        clipboard: String,
        content: String,
        calls: std::cell::RefCell<Vec<String>>,
    }
    impl Transport for Replay {
        fn foreground(&self) -> Option<String> {
            Some("Editor.exe".into())
        }
        fn clipboard_get(&self) -> Result<String> {
            self.calls.borrow_mut().push("clipboard_get".into());
            Ok(self.clipboard.clone())
        }
        fn clipboard_set(&mut self, value: &str) -> Result<()> {
            self.calls
                .borrow_mut()
                .push(format!("clipboard_set:{value}"));
            self.clipboard = value.into();
            Ok(())
        }
        fn file_exists(&self, path: &str) -> Result<bool> {
            self.calls.borrow_mut().push(format!("file_exists:{path}"));
            Ok(path == self.path)
        }
        fn read_file(&self, path: &str) -> Result<String> {
            self.calls.borrow_mut().push(format!("read_file:{path}"));
            Ok(self.content.clone())
        }
        fn write_file(&mut self, path: &str, content: &str, append: bool) -> Result<()> {
            self.calls
                .borrow_mut()
                .push(format!("write_file:{path}:{content}:{append}"));
            if !append {
                self.content.clear();
            }
            self.content.push_str(content);
            Ok(())
        }
        fn send(&mut self, _: &Packet) -> Result<()> {
            Ok(())
        }
        fn read(&mut self, b: &mut [u8; 513]) -> Result<usize> {
            self.tick += 1;
            match self.tick {
                1 => {
                    b[1..10].copy_from_slice(b"ACK\0\0OK\0\0");
                    b[10] = 0x61;
                    Ok(513)
                }
                2..=12 => Ok(0),
                _ => Err("end".into()),
            }
        }
    }
    let path = std::env::temp_dir()
        .join("mikandock-preview-test")
        .join("note.txt");
    assert!(path.is_absolute());
    let path = path.to_str().unwrap().to_owned();
    let escaped: String = path.bytes().map(|b| format!("\\{b:03}")).collect();
    let source = r#"
        local value = clipboard_get()
        if file_exists("C:/work/note.txt") then
            local content = read_file("C:/work/note.txt")
            write_file("C:/work/note.txt", content .. value)
            append_file("C:/work/note.txt", "!")
            clipboard_set(content)
        end
    "#
    .replace("C:/work/note.txt", &escaped);
    let mut cfg = Config::default();
    cfg.edit().bindings[17] = dock::script::binding(&source).unwrap();
    let mut device = Replay {
        tick: 0,
        path: path.clone(),
        clipboard: "clip".into(),
        content: "note".into(),
        calls: Default::default(),
    };
    let (_tx, rx) = mpsc::sync_channel(1);
    let (out, _) = mpsc::channel();
    let _ = session(&mut device, cfg, false, rx, &out, Duration::ZERO, |_| {
        Ok(None)
    });
    assert_eq!(
        *device.calls.borrow(),
        [
            "clipboard_get".to_owned(),
            "file_exists:".to_owned() + &path,
            "read_file:".to_owned() + &path,
            format!("write_file:{path}:noteclip:false"),
            format!("write_file:{path}:!:true"),
            "clipboard_set:note".to_owned(),
        ]
    );
    assert_eq!(device.content, "noteclip!");
    assert_eq!(device.clipboard, "note");
}

#[test]
fn transport_files_roundtrip_in_isolated_temp_directory() {
    use std::{
        fs,
        time::{SystemTime, UNIX_EPOCH},
    };

    struct FileTransport;
    impl Transport for FileTransport {
        fn send(&mut self, _: &Packet) -> Result<()> {
            unreachable!()
        }
        fn read(&mut self, _: &mut [u8; 513]) -> Result<usize> {
            unreachable!()
        }
    }

    struct TestDirectory(std::path::PathBuf);
    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_file(self.0.join("note.txt"));
            let _ = fs::remove_dir(&self.0);
        }
    }

    let temp = std::env::temp_dir().canonicalize().unwrap();
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory = temp.join(format!("mikandock-test-{}-{nonce}", std::process::id()));
    assert!(directory.starts_with(&temp));
    fs::create_dir(&directory).unwrap();
    let directory = TestDirectory(directory);
    let resolved = directory.0.canonicalize().unwrap();
    assert!(resolved.starts_with(&temp));
    let path = resolved.join("note.txt");
    let path = path.to_str().unwrap();
    let mut transport = FileTransport;
    assert!(!transport.file_exists(path).unwrap());
    transport.write_file(path, "こんにちは", false).unwrap();
    assert!(transport.file_exists(path).unwrap());
    assert_eq!(transport.read_file(path).unwrap(), "こんにちは");
    transport.write_file(path, "世界", true).unwrap();
    assert_eq!(transport.read_file(path).unwrap(), "こんにちは世界");
    transport
        .write_file(path, &"x".repeat(1024 * 1024 + 1), false)
        .unwrap();
    assert!(transport.read_file(path).is_err());
    let cleanup_path = directory.0.clone();
    drop(directory);
    assert!(!cleanup_path.exists());
}

#[test]
#[ignore = "requires Node.js 24 and pnpm install"]
fn plugin_image_reaches_simulated_display_and_monitor_stays_passive() {
    struct Screen {
        commits: usize,
        deadline: Instant,
    }
    impl Transport for Screen {
        fn send(&mut self, packet: &Packet) -> Result<()> {
            if packet[1..9] == *b"CRT\0\0STP" {
                self.commits += 1;
            }
            Ok(())
        }
        fn read(&mut self, _: &mut [u8; 513]) -> Result<usize> {
            if self.commits >= 2 || Instant::now() >= self.deadline {
                return Err("end".into());
            }
            thread::sleep(Duration::from_millis(10));
            Ok(0)
        }
    }
    for monitor in [false, true] {
        let mut cfg = Config::default();
        cfg.edit().bindings[0] = "plugin.me.amankhanna.oadiscord.togglemute".into();
        let (_tx, rx) = mpsc::sync_channel(1);
        let (out, notices) = mpsc::channel();
        let mut screen = Screen {
            commits: 0,
            deadline: Instant::now() + Duration::from_secs(if monitor { 1 } else { 5 }),
        };
        let _ = session(&mut screen, cfg, monitor, rx, &out, Duration::ZERO, |_| {
            Ok(None)
        });
        let mut updated = false;
        for notice in notices.try_iter() {
            match notice {
                Notice::PluginIcon(0, data) => {
                    protocol::validate_icon(&data).unwrap();
                    updated = true
                }
                Notice::Error(e) => panic!("{e}"),
                _ => {}
            }
        }
        assert_eq!(updated, !monitor);
        assert_eq!(screen.commits, if monitor { 1 } else { 2 });
    }
}

#[test]
#[ignore = "requires Node.js and bundled Discord plugin"]
fn plugin_image_can_be_used_in_initial_profile_display() {
    struct Screen {
        packets: Vec<Packet>,
    }
    impl Transport for Screen {
        fn send(&mut self, packet: &Packet) -> Result<()> {
            self.packets.push(*packet);
            Ok(())
        }
        fn read(&mut self, _: &mut [u8; 513]) -> Result<usize> {
            Err("end".into())
        }
    }
    let mut cfg = Config::default();
    cfg.edit().bindings[0] = "plugin.me.amankhanna.oadiscord.togglemute".into();
    let (_tx, rx) = mpsc::sync_channel(1);
    let (out, notices) = mpsc::channel();
    let mut screen = Screen { packets: vec![] };
    let _ = session(
        &mut screen,
        cfg,
        false,
        rx,
        &out,
        Duration::from_millis(700),
        |_| Ok(None),
    );
    let image = notices
        .try_iter()
        .find_map(|n| match n {
            Notice::PluginIcon(0, image) => Some(image),
            _ => None,
        })
        .expect("plugin image did not arrive before drawing");
    let expected = protocol::plugin_frame(0, &image).unwrap();
    assert_eq!(
        &screen.packets[1..expected.len()],
        &expected[..expected.len() - 1]
    );
}
