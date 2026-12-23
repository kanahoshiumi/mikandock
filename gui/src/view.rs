use super::*;

fn title(t: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(21.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(t.into())
}
fn section(t: impl Into<SharedString>) -> Div {
    div()
        .font_weight(FontWeight::SEMIBOLD)
        .mt_3()
        .mb_1()
        .child(t.into())
}
fn link(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Stateful<Div> {
    row()
        .id(id)
        .px_2()
        .h(px(34.))
        .cursor_pointer()
        .text_color(rgb(BLUE))
        .hover(|d| d.bg(rgb(PALE)))
        .child(text.into())
}
fn item(id: impl Into<ElementId>, text: impl Into<SharedString>, selected: bool) -> Stateful<Div> {
    row()
        .id(id)
        .px_3()
        .min_h(px(40.))
        .cursor_pointer()
        .justify_between()
        .when(selected, |d| {
            d.bg(rgb(PALE))
                .text_color(rgb(BLUE))
                .font_weight(FontWeight::SEMIBOLD)
        })
        .hover(|d| d.bg(rgb(0xeef3fc)))
        .child(div().truncate().child(text.into()))
}
fn line() -> Div {
    div().h(px(1.)).flex_shrink_0().bg(rgb(LINE)).my_2()
}
fn image_for(p: &dock::Profile, i: usize) -> Option<Vec<u8>> {
    if let Some(bytes) = &p.icons[i] {
        return Some(bytes.clone());
    }
    let a = dock::action(&p.bindings[i])
        .ok()
        .filter(|a| (1..=7).contains(a))?;
    static ICONS: [std::sync::OnceLock<Option<Vec<u8>>>; 7] =
        [const { std::sync::OnceLock::new() }; 7];
    ICONS[a - 1]
        .get_or_init(|| {
            dock::protocol::preview(p, i)
                .and_then(|img| dock::protocol::encode(&img))
                .ok()
        })
        .clone()
}
impl Editor {
    fn header(&self, cx: &mut Context<Self>) -> Div {
        let connected = self.devices == Some(1);
        let device = match self.devices {
            Some(1) => "N3 接続済み",
            Some(0) => "N3 未接続",
            Some(_) => "N3 複数接続",
            None => "N3 確認中",
        };
        row()
            .h(px(56.))
            .px_5()
            .justify_between()
            .border_b_1()
            .border_color(rgb(LINE))
            .flex_shrink_0()
            .child(
                row()
                    .gap_4()
                    .child(
                        div()
                            .text_size(px(19.))
                            .font_weight(FontWeight::BOLD)
                            .child("mikandock"),
                    )
                    .child(label(match self.page {
                        Page::Layout => "割り当て",
                        Page::Profiles => "プロファイル",
                        Page::Plugins => "プラグイン",
                        Page::Settings => "設定",
                    })),
            )
            .child(
                row()
                    .gap_3()
                    .child(div().size(px(9.)).rounded_full().bg(rgb(if connected {
                        0x198159
                    } else {
                        0x8895a9
                    })))
                    .child(label(device))
                    .when(self.session.is_some(), |d| {
                        d.child(label(self.status.clone()).max_w(px(165.)).truncate())
                    })
                    .when(
                        connected || self.session.is_some() || self.auto_connect,
                        |d| {
                            d.child(
                                button(
                                    "start",
                                    if self.stopping {
                                        "停止中"
                                    } else if self.session.is_some() {
                                        "停止"
                                    } else if self.auto_connect {
                                        "自動接続を停止"
                                    } else {
                                        "開始"
                                    },
                                    self.session.is_none(),
                                )
                                .on_click(cx.listener(|s, _, _, cx| s.toggle(cx))),
                            )
                        },
                    ),
            )
    }
    fn sidebar(&self, cx: &mut Context<Self>) -> Div {
        let mut nav = col().gap_1();
        for (i, (page, text)) in [
            (Page::Layout, "割り当て"),
            (Page::Profiles, "プロファイル"),
            (Page::Plugins, "プラグイン"),
            (Page::Settings, "設定"),
        ]
        .into_iter()
        .enumerate()
        {
            nav = nav.child(
                item(("page", i), text, self.page == page)
                    .on_click(cx.listener(move |s, _, w, cx| s.select(page, w, cx))),
            );
        }
        let mut list = col().id("profiles").flex_1().min_h_0().overflow_y_scroll();
        for (i, p) in self.cfg.profiles.iter().enumerate() {
            list = list.child(
                item(("profile", i), p.name.clone(), self.cfg.active == i)
                    .flex_shrink_0()
                    .when(p.app.is_some(), |d| d.child(label("自動")))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.cfg.active = i;
                        s.select(s.page, w, cx);
                    })),
            );
        }
        let mut sidebar = col()
            .w(px(190.))
            .flex_shrink_0()
            .bg(rgb(0xf4f6fa))
            .border_r_1()
            .border_color(rgb(LINE))
            .px_2()
            .py_3()
            .child(nav);
        if matches!(self.page, Page::Layout | Page::Profiles) {
            sidebar = sidebar
                .child(line())
                .child(label("プロファイル").px_3().my_2())
                .child(list)
                .child(
                    link("new-profile", "＋  プロファイル作成").on_click(cx.listener(
                        |s, _, w, cx| {
                            s.select(Page::Profiles, w, cx);
                            s.edit_name(true, w, cx)
                        },
                    )),
                );
        }
        sidebar
    }
    fn layout(&self, cx: &mut Context<Self>) -> Div {
        let p = self.cfg.current();
        let mut body = col().p_6().gap_2().child(
            row()
                .justify_between()
                .child(title(p.name.clone()).truncate())
                .child(
                    link("manage", "プロファイルを選択・編集")
                        .flex_shrink_0()
                        .on_click(cx.listener(|s, _, w, cx| s.select(Page::Profiles, w, cx))),
                ),
        );
        if let Some(path) = &p.app {
            body = body.child(label(format!(
                "{} が前面のとき",
                path.rsplit(['/', '\\']).next().unwrap_or(path)
            )))
        }
        body = body.child(section("液晶キー"));
        let mut pad = col().gap_2().p_3().bg(gpui::rgb(0x212832)).rounded_lg();
        for r in 0..2 {
            let mut keys = row().gap_2();
            for i in r * 3..r * 3 + 3 {
                let selected = i == self.index;
                let mut key = col()
                    .id(("slot", i))
                    .relative()
                    .min_w_0()
                    .flex_1()
                    .h(px(100.))
                    .items_center()
                    .justify_center()
                    .gap_1()
                    .rounded_md()
                    .cursor_pointer()
                    .bg(gpui::rgb(if selected { 0x203e60 } else { 0x10151c }))
                    .border_2()
                    .border_color(gpui::rgb(if selected { 0x69bcff } else { 0x10151c }))
                    .hover(|d| d.border_color(gpui::rgb(0x90bedf)))
                    .text_color(gpui::rgb(0xffffff))
                    .on_click(cx.listener(move |s, _, _, cx| s.change(i, cx)));
                let live = if self.live_profile == p.name
                    && p.bindings[i].starts_with("plugin.")
                    && p.icons[i].is_none()
                    && p.video.is_none()
                    && self.cfg == self.saved
                {
                    self.live_icons[i].clone()
                } else {
                    None
                };
                if let Some(bytes) = live.or_else(|| image_for(p, i)) {
                    key = key
                        .child(
                            img(Arc::new(Image::from_bytes(ImageFormat::Jpeg, bytes)))
                                .size(px(48.))
                                .rounded_md(),
                        )
                        .child(
                            div()
                                .absolute()
                                .top_1()
                                .left_2()
                                .text_color(gpui::rgb(0xbdcde0))
                                .child((i + 1).to_string()),
                        )
                } else {
                    key = key.child(
                        div()
                            .text_size(px(24.))
                            .text_color(gpui::rgb(0xc1ccda))
                            .child((i + 1).to_string()),
                    )
                }
                keys = keys.child(key.child(div().max_w_full().px_1().truncate().child(p.label(i))))
            }
            pad = pad.child(keys)
        }
        body = body.child(pad).child(section("専用ボタン"));
        let mut buttons = row().gap_2();
        for i in 9..12 {
            buttons = buttons.child(
                item(
                    ("slot", i),
                    format!("{}   {}", i - 8, p.label(i)),
                    self.index == i,
                )
                .min_w_0()
                .flex_1()
                .border_b_1()
                .border_color(rgb(LINE))
                .on_click(cx.listener(move |s, _, _, cx| s.change(i, cx))),
            )
        }
        let mut labels = row().child(div().w(px(66.)));
        for name in ["左回転", "押す", "右回転"] {
            labels = labels.child(label(name).flex_1().px_3())
        }
        body = body.child(buttons).child(section("ノブ")).child(labels);
        for n in 0..3 {
            let mut line = row()
                .border_t_1()
                .border_color(rgb(LINE))
                .child(label(format!("ノブ {}", n + 1)).w(px(66.)));
            for i in [12 + 2 * n, 6 + n, 13 + 2 * n] {
                line = line.child(
                    item(("slot", i), p.label(i), self.index == i)
                        .flex_1()
                        .min_w_0()
                        .on_click(cx.listener(move |s, _, _, cx| s.change(i, cx))),
                )
            }
            body = body.child(line)
        }
        body
    }
    fn inspector(&self, cx: &mut Context<Self>) -> Div {
        let p = self.cfg.current();
        let i = self.index;
        let id = &p.bindings[i];
        let mut top = col()
            .px_5()
            .pt_5()
            .pb_3()
            .gap_2()
            .border_b_1()
            .border_color(rgb(LINE))
            .child(
                row().justify_between().child(title(slot(i))).child(
                    row()
                        .child(
                            link("copy", "コピー").on_click(cx.listener(|s, _, _, cx| s.copy(cx))),
                        )
                        .when(self.clipboard.is_some(), |d| {
                            d.child(
                                link("paste", "貼り付け")
                                    .on_click(cx.listener(|s, _, _, cx| s.paste(cx))),
                            )
                        }),
                ),
            )
            .child(
                row()
                    .justify_between()
                    .child(div().truncate().text_color(rgb(BLUE)).child(p.label(i)))
                    .when(id != "none", |d| {
                        d.child(
                            link("clear", "割り当て解除")
                                .flex_shrink_0()
                                .on_click(cx.listener(|s, _, _, cx| s.assign(0, cx))),
                        )
                    }),
            );
        if let Some(uuid) = id.strip_prefix("plugin.")
            && self.plugins.iter().any(|p| {
                p.enabled
                    && p.actions
                        .iter()
                        .any(|a| a.id == uuid && a.property_inspector_path.is_some())
            })
        {
            top = top.child(
                link("inspector", "プラグイン設定をブラウザーで開く").on_click(cx.listener(
                    |s, _, _, cx| {
                        let result = if s.saved != s.cfg {
                            Err("保存してから開いてください".to_string())
                        } else {
                            s.session
                                .as_ref()
                                .ok_or_else(|| "本体に接続してから開いてください".to_string())
                                .and_then(|h| h.inspect(s.cfg.active, s.index))
                        };
                        if let Err(e) = result {
                            s.message(e, true);
                            cx.notify()
                        }
                    },
                )),
            );
        }
        if let Some(path) = id.strip_prefix("launch.") {
            top = top.child(label(path.to_owned()))
        }
        if i < 6 {
            top = top.child(
                row()
                    .child(label("キー画像"))
                    .when(p.animations[i].is_some(), |d| {
                        d.child(label("アニメーション"))
                    })
                    .child(
                        link("icon", "画像を選択…")
                            .on_click(cx.listener(|s, _, _, cx| s.choose_image(cx))),
                    )
                    .when(p.icons[i].is_some(), |d| {
                        d.child(link("reset-img", "標準に戻す").on_click(cx.listener(
                            move |s, _, _, cx| {
                                s.cfg.edit().icons[i] = None;
                                s.cfg.edit().animations[i] = None;
                                cx.notify()
                            },
                        )))
                    }),
            )
        }
        let body = match self.mode {
            Mode::Plugins => self.plugin_actions(cx),
            Mode::Actions => self.actions(cx),
            Mode::Keys | Mode::MacroKeys => self.keys(cx),
            Mode::Macro => self.macros(cx),
        };
        col().child(top).child(body.px_4().py_3())
    }
    pub(super) fn open_plugins(&mut self, cx: &mut Context<Self>) {
        match dock::plugins::list() {
            Ok(list) => {
                self.plugins = list;
                self.mode = Mode::Plugins;
            }
            Err(e) => self.message(e, true),
        }
        cx.notify()
    }
    fn plugin_actions(&self, cx: &mut Context<Self>) -> Div {
        let mut list = col().child(
            row()
                .justify_between()
                .child(
                    link("back-plugins", "‹ 操作一覧").on_click(cx.listener(|s, _, _, cx| {
                        s.mode = Mode::Actions;
                        cx.notify()
                    })),
                )
                .child(
                    link("add-plugin", "プラグインを追加…")
                        .on_click(cx.listener(|s, _, _, cx| s.pick(Pick::Plugin, cx))),
                ),
        );
        let binding = &self.cfg.current().bindings[self.index];
        let mut n = 0usize;
        for (k, p) in self.plugins.iter().enumerate() {
            if !p.enabled {
                continue;
            }
            let collapsed = self.collapsed_plugins.contains(&p.id);
            let plugin_id = p.id.clone();
            list = list.child(
                item(
                    ("plugin-group", k),
                    format!("{}  {}", if collapsed { "▸" } else { "▾" }, p.name),
                    false,
                )
                .on_click(cx.listener(move |s, _, _, cx| {
                    if let Some(i) = s.collapsed_plugins.iter().position(|id| id == &plugin_id) {
                        s.collapsed_plugins.remove(i);
                    } else {
                        s.collapsed_plugins.push(plugin_id.clone());
                    }
                    cx.notify();
                })),
            );
            if collapsed {
                continue;
            }
            for a in p.actions.iter().filter(|a| a.accepts(self.index)) {
                n += 1;
                let id = format!("plugin.{}", a.id);
                if a.controllers.len() == 1 && a.controllers[0].eq_ignore_ascii_case("encoder") {
                    let knob = if self.index < 12 {
                        self.index - 6
                    } else {
                        (self.index - 12) / 2
                    };
                    let targets = [6 + knob, 12 + knob * 2, 13 + knob * 2];
                    let combined = id.clone();
                    list = list.child(
                        item(
                            ("dial-action", n),
                            format!("ノブ全体に設定  ·  {}", a.name),
                            targets
                                .iter()
                                .all(|i| self.cfg.current().bindings[*i] == id),
                        )
                        .on_click(cx.listener(move |s, _, _, cx| {
                            for i in targets {
                                s.cfg.edit().bindings[i] = combined.clone()
                            }
                            s.change(s.index, cx);
                            s.message("押す・左回転・右回転の3操作を設定しました", false);
                        })),
                    );
                    continue;
                }
                list = list.child(
                    item(("plug-action", n), a.name.clone(), binding == &id)
                        .on_click(cx.listener(move |s, _, _, cx| s.put(id.clone(), cx))),
                );
            }
        }
        list
    }
    fn plugin_settings(&self, cx: &mut Context<Self>) -> Div {
        let mut content = col()
            .p_8()
            .gap_3()
            .max_w(px(860.))
            .child(title("プラグイン"))
            .child(
                link("install-plugin-page", "プラグインを追加…")
                    .on_click(cx.listener(|s, _, _, cx| s.pick(Pick::Plugin, cx))),
            );
        for (i, p) in self.plugins.iter().enumerate() {
            let enabled = p.enabled;
            let id = p.id.clone();
            content = content.child(line()).child(
                row()
                    .justify_between()
                    .child(
                        col()
                            .child(section(p.name.clone()))
                            .child(label(p.id.clone())),
                    )
                    .child(
                        link(
                            ("plugin-toggle-page", i),
                            if enabled {
                                "無効にする"
                            } else {
                                "有効にする"
                            },
                        )
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.plugin_settings_session.take();
                            match dock::plugins::enable(&id, !enabled) {
                                Ok(()) => {
                                    s.plugins = dock::plugins::list().unwrap_or_default();
                                    if let Some(session) = &s.session
                                        && let Err(e) = session.update(s.saved.clone())
                                    {
                                        s.message(e, true);
                                    }
                                }
                                Err(e) => s.message(e, true),
                            }
                            cx.notify();
                        })),
                    ),
            );
            if enabled
                && p.actions
                    .iter()
                    .any(|a| a.property_inspector_path.is_some())
            {
                let plugin = p.clone();
                let action_ids: Vec<String> = p
                    .actions
                    .iter()
                    .filter(|a| a.property_inspector_path.is_some())
                    .map(|a| format!("plugin.{}", a.id))
                    .collect();
                content = content.child(
                    link(("plugin-settings-page", i), "設定を開く…").on_click(cx.listener(
                        move |s, _, _, cx| {
                            let result = if s.cfg != s.saved {
                                Err("変更を保存してから開いてください".to_owned())
                            } else if let Some(session) = &s.session {
                                s.saved.current().bindings.iter().position(|id| action_ids.contains(id))
                                    .ok_or_else(|| "稼働中は設定する操作を表示中のプロファイルに割り当ててください".to_owned())
                                    .and_then(|index| session.inspect(s.saved.active, index))
                            } else {
                                s.plugin_settings_session.take();
                                platform::PluginSettings::open(s.saved.clone(), &plugin).map(|settings| {
                                    s.plugin_settings_session = Some(settings);
                                    s.message("設定画面を開いています。終了後は「設定を閉じる」を押してください", false);
                                })
                            };
                            if let Err(e) = result { s.message(e, true); }
                            cx.notify();
                        },
                    )),
                );
            }
        }
        if self.plugin_settings_session.is_some() {
            content = content.child(link("close-plugin-settings", "設定を閉じる").on_click(
                cx.listener(|s, _, _, cx| {
                    s.plugin_settings_session.take();
                    s.message("プラグインの設定を閉じました", false);
                    cx.notify();
                }),
            ));
        }
        content.child(label(
            "操作ごとの設定は、表示中のプロファイルの割り当てに保存されます。",
        ))
    }
    fn actions(&self, cx: &mut Context<Self>) -> Div {
        let mut list = col()
            .child(section("操作を選択"))
            .child(
                item("plugins", "プラグイン", false)
                    .child(label("›"))
                    .on_click(cx.listener(|s, _, _, cx| s.open_plugins(cx))),
            )
            .child(
                item("record", "キー・ショートカット", false)
                    .child(label("›"))
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.mode = Mode::Keys;
                        cx.notify()
                    })),
            )
            .child(
                item("launch", "アプリを開く…", false)
                    .on_click(cx.listener(|s, _, _, cx| s.pick(Pick::Launch, cx))),
            )
            .child(
                item(
                    "macro",
                    if self.sequence().is_empty() {
                        "手順マクロを作成"
                    } else {
                        "手順マクロを編集"
                    },
                    false,
                )
                .child(label("›"))
                .on_click(cx.listener(|s, _, _, cx| {
                    s.mode = Mode::Macro;
                    cx.notify()
                })),
            )
            .child(
                item(
                    "lua",
                    if self.cfg.current().bindings[self.index].starts_with("lua.") {
                        "Lua スクリプトを編集"
                    } else {
                        "Lua スクリプトを作成"
                    },
                    false,
                )
                .child(label("›"))
                .on_click(cx.listener(|s, _, w, cx| s.open_script(w, cx))),
            )
            .child(line());
        let current = dock::action(&self.cfg.current().bindings[self.index]).ok();
        for (group, (name, actions)) in [
            ("音量・メディア", &[5, 6, 7, 1, 2, 3, 4][..]),
            ("編集", &[8, 9, 10, 11, 12]),
            ("本体の輝度", &[18, 19]),
            ("プロファイル・ページ", &[13, 14, 15, 16, 17]),
        ]
        .into_iter()
        .enumerate()
        {
            let open = self.category == Some(group);
            list = list.child(
                item(("category", group), name, false)
                    .child(label(if open { "−" } else { "＋" }))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.category = (!open).then_some(group);
                        cx.notify()
                    })),
            );
            if open {
                for &a in actions {
                    list = list.child(
                        item(("action", a), ACTIONS[a].1, current == Some(a))
                            .ml_3()
                            .on_click(cx.listener(move |s, _, _, cx| s.assign(a, cx))),
                    )
                }
            }
        }
        list
    }
    fn keys(&self, cx: &mut Context<Self>) -> Div {
        let mut body = col()
            .gap_2()
            .child(link("back", "‹  戻る").on_click(cx.listener(|s, _, _, cx| {
                s.capture = false;
                s.mode = if s.mode == Mode::MacroKeys {
                    Mode::Macro
                } else {
                    Mode::Actions
                };
                cx.notify()
            })))
            .child(
                button(
                    "capture",
                    if self.capture {
                        "入力待ち  ·  Esc で中止"
                    } else {
                        "キーボードから入力"
                    },
                    true,
                )
                .on_click(cx.listener(|s, _, _, cx| {
                    s.capture = !s.capture;
                    cx.notify()
                })),
            )
            .child(section("一覧から指定"))
            .child(label("必要な修飾キーを選び、下のキーを押します。"));
        let mut mods = row();
        for (i, name) in ["Ctrl", "Alt", "Shift", "Win"].iter().enumerate() {
            mods = mods.child(
                item(("mod", i), *name, self.modifiers[i]).on_click(cx.listener(
                    move |s, _, _, cx| {
                        s.modifiers[i] = !s.modifiers[i];
                        cx.notify()
                    },
                )),
            )
        }
        body = body.child(mods).child(line());
        let mut keys = row().flex_wrap();
        for (i, &key) in dock::shortcut::KEY_NAMES.iter().enumerate() {
            let group = match key {
                "ctrl" => Some("修飾キー単体"),
                "backspace" => Some("移動・編集"),
                "semicolon" => Some("記号・日本語入力"),
                "multiply" => Some("テンキー演算"),
                "a" => Some("英数字"),
                "numpad0" => Some("テンキー"),
                "f1" => Some("ファンクションキー"),
                _ => None,
            };
            if let Some(group) = group {
                keys = keys.child(section(group).w_full())
            }
            let caption = match key {
                "convert" => "変換".into(),
                "nonconvert" => "無変換".into(),
                "kana" => "かな".into(),
                _ => key.to_ascii_uppercase(),
            };
            keys = keys.child(
                link(("key", i), caption)
                    .on_click(cx.listener(move |s, _, _, cx| s.bind_key(key, s.modifiers, cx))),
            )
        }
        body.child(keys)
    }
    fn macros(&self, cx: &mut Context<Self>) -> Div {
        let steps = self.sequence();
        let mut body = col()
            .gap_1()
            .child(
                link("back", "‹  操作一覧").on_click(cx.listener(|s, _, _, cx| {
                    s.mode = Mode::Actions;
                    cx.notify()
                })),
            )
            .child(section("マクロの実行順"));
        if steps.is_empty() {
            body = body.child(label("最初の手順を追加すると現在の操作を置き換えます。"))
        }
        for (i, id) in steps.iter().enumerate() {
            let mut step = row().border_b_1().border_color(rgb(LINE)).child(
                div()
                    .flex_1()
                    .truncate()
                    .child(format!("{}.  {}", i + 1, custom::label(id))),
            );
            for (j, text) in ["↑", "↓", "削除"].iter().enumerate() {
                if j == 0 && i == 0 || j == 1 && i + 1 == steps.len() {
                    continue;
                }
                step = step.child(link(("step", i * 3 + j), *text).on_click(cx.listener(
                    move |s, _, _, cx| {
                        let mut list = s.sequence();
                        match j {
                            0 => list.swap(i, i - 1),
                            1 => list.swap(i, i + 1),
                            _ => {
                                list.remove(i);
                            }
                        }
                        s.store_steps(list, cx)
                    },
                )))
            }
            body = body.child(step);
            if let Some(path) = id.strip_prefix("launch.") {
                body = body.child(label(path.to_owned()))
            }
        }
        let mut delays = row().flex_wrap();
        for ms in [50, 100, 250, 500, 1000, 2000, 5000] {
            delays = delays.child(
                link(("delay", ms as usize), format!("{ms} ms"))
                    .on_click(cx.listener(move |s, _, _, cx| s.put(format!("wait.{ms}"), cx))),
            )
        }
        body.child(section("手順を追加"))
            .child(
                link("macro-key", "＋ キー・ショートカット").on_click(cx.listener(
                    |s, _, _, cx| {
                        s.mode = Mode::MacroKeys;
                        cx.notify()
                    },
                )),
            )
            .child(
                link("macro-app", "＋ アプリを開く…")
                    .on_click(cx.listener(|s, _, _, cx| s.pick(Pick::Launch, cx))),
            )
            .child(
                link(
                    "macro-media",
                    if self.category == Some(10) {
                        "− メディア・編集"
                    } else {
                        "＋ メディア・編集"
                    },
                )
                .on_click(cx.listener(|s, _, _, cx| {
                    s.category = if s.category == Some(10) {
                        None
                    } else {
                        Some(10)
                    };
                    cx.notify()
                })),
            )
            .when(self.category == Some(10), |mut d| {
                for (a, &(id, name)) in ACTIONS.iter().enumerate().take(13).skip(1) {
                    d = d.child(
                        item(("macro-item", a), name, false)
                            .on_click(cx.listener(move |s, _, _, cx| s.put(id.into(), cx))),
                    )
                }
                d
            })
            .child(section("待機を追加"))
            .child(delays)
            .child(line())
            .child(label(
                "前面のアプリが変わるか、別の操作を行うと残りの手順を中止します。",
            ))
    }
    fn profiles(&self, cx: &mut Context<Self>) -> Div {
        let p = self.cfg.current();
        let mut body = col().p_8().gap_2().max_w(px(850.));
        if let Some(field) = &self.name {
            return body
                .child(title(if self.create {
                    "プロファイルを作成"
                } else {
                    "名前を変更"
                }))
                .child(section("名前（1〜32文字）"))
                .child(field.clone())
                .child(
                    row()
                        .gap_2()
                        .child(
                            button("confirm", if self.create { "作成" } else { "変更" }, true)
                                .on_click(cx.listener(|s, _, w, cx| s.confirm(w, cx))),
                        )
                        .child(
                            link("cancel", "キャンセル")
                                .on_click(cx.listener(|s, _, w, cx| s.select(s.page, w, cx))),
                        ),
                );
        }
        body = body
            .child(title(p.name.clone()))
            .child(
                row()
                    .gap_2()
                    .child(
                        link("rename", "名前を変更")
                            .on_click(cx.listener(|s, _, w, cx| s.edit_name(false, w, cx))),
                    )
                    .child(
                        link("duplicate", "複製").on_click(cx.listener(|s, _, _, cx| {
                            let p = s.cfg.current().clone();
                            match custom::append(&mut s.cfg, p) {
                                Ok(()) => {
                                    s.message("複製しました。自動切り替えは引き継ぎません", false)
                                }
                                Err(e) => s.message(e, true),
                            }
                            cx.notify()
                        })),
                    )
                    .child(
                        link("remove", "削除")
                            .text_color(rgb(0xac2435))
                            .on_click(cx.listener(|s, _, _, cx| {
                                let name = s.cfg.current().name.clone();
                                match s.cfg.remove_current() {
                                    Ok(()) => s.message(
                                        format!(
                                            "「{name}」を削除予定です。保存前なら変更を破棄できます"
                                        ),
                                        false,
                                    ),
                                    Err(e) => s.message(e, true),
                                }
                                cx.notify()
                            })),
                    )
                    .child(
                        link("export", "このプロファイルを書き出す…")
                            .on_click(cx.listener(|s, _, _, cx| s.export(cx))),
                    ),
            )
            .child(
                row()
                    .gap_2()
                    .child(
                        link("move-up", "↑ 上へ移動")
                            .on_click(cx.listener(|s, _, _, cx| s.move_profile(true, cx))),
                    )
                    .child(
                        link("move-down", "↓ 下へ移動")
                            .on_click(cx.listener(|s, _, _, cx| s.move_profile(false, cx))),
                    ),
            )
            .child(label(
                "並べ替えは一覧とプロファイル切り替えの順序に反映されます。ページのグループはまとめて移動します。",
            ))
            .child(label(
                "書き出す JSON には操作、画像、アプリと動画のフルパスが含まれます。動画ファイル自体は含まれません。",
            ))
            .child(line())
            .child(section("動画モード"))
            .child(label("動画を6つのキーに分割して繰り返し表示します。個別画像を設定したキーはその画像を優先します。"))
            .child(label("再生には FFmpeg が必要です。元の動画ファイルを移動・削除しないでください。"))
            .child(div().child(p.video.clone().unwrap_or_else(|| "動画なし".into())))
            .child(row().gap_2()
                .child(link("video-select", "動画を選択…").on_click(cx.listener(|s, _, _, cx| s.choose_video(cx))))
                .when(p.video.is_some(), |d| d.child(link("video-clear", "動画モードを解除").on_click(cx.listener(|s, _, _, cx| {
                    s.cfg.edit().video = None;
                    cx.notify();
                }))))
            )
            .child(label("画面の隙間に相当する部分を動画から省き、映像の位置を合わせます。"))
            .child(row().gap_2()
                .child(item("gap-off", "隙間補正なし", p.video_gap.is_none()).on_click(cx.listener(|s, _, _, cx| {
                    s.cfg.edit().video_gap = None; cx.notify();
                })))
                .child(item("gap-on", "隙間を補正", p.video_gap.is_some()).on_click(cx.listener(|s, _, _, cx| {
                    if s.cfg.current().video_gap.is_none() {
                        s.cfg.edit().video_gap = Some(dock::VideoGap { horizontal: 36, vertical: 36 });
                    }
                    cx.notify();
                })))
            )
            .when_some(p.video_gap, |d, gap| d
                .child(label("数値は画面1個の幅・高さを64としたときの隙間です。保存すると本体に反映します。"))
                .child(row().gap_2()
                    .child(div().w(px(140.)).child(format!("左右の隙間: {}", gap.horizontal)))
                    .child(link("gap-x-down", "−").on_click(cx.listener(|s, _, _, cx| {
                        if let Some(gap) = &mut s.cfg.edit().video_gap { gap.horizontal = gap.horizontal.saturating_sub(1); } cx.notify();
                    })))
                    .child(link("gap-x-up", "＋").on_click(cx.listener(|s, _, _, cx| {
                        if let Some(gap) = &mut s.cfg.edit().video_gap { gap.horizontal = gap.horizontal.saturating_add(1).min(64); } cx.notify();
                    })))
                )
                .child(row().gap_2()
                    .child(div().w(px(140.)).child(format!("上下の隙間: {}", gap.vertical)))
                    .child(link("gap-y-down", "−").on_click(cx.listener(|s, _, _, cx| {
                        if let Some(gap) = &mut s.cfg.edit().video_gap { gap.vertical = gap.vertical.saturating_sub(1); } cx.notify();
                    })))
                    .child(link("gap-y-up", "＋").on_click(cx.listener(|s, _, _, cx| {
                        if let Some(gap) = &mut s.cfg.edit().video_gap { gap.vertical = gap.vertical.saturating_add(1).min(64); } cx.notify();
                    })))
                )
            )
            .child(line())
            .child(section("アプリに合わせて自動切り替え"))
            .child(label(
                "指定したアプリが前面の間だけ、この割り当てを使います。通常用を1件残してください。",
            ))
            .child(
                div().child(
                    p.app
                        .clone()
                        .unwrap_or_else(|| "通常用（アプリ指定なし）".into()),
                ),
            )
            .child(
                row()
                    .child(
                        link("app", "アプリを選択（.exe）…")
                            .on_click(cx.listener(|s, _, _, cx| s.pick(Pick::Match, cx))),
                    )
                    .when(p.app.is_some(), |d| {
                        d.child(link("unmatch", "指定を解除").on_click(cx.listener(
                            |s, _, _, cx| {
                                s.cfg.edit().app = None;
                                cx.notify()
                            },
                        )))
                    }),
            )
            .child(line())
            .child(section("ファイルからプロファイルを追加"))
            .child(label(
                "信頼できるファイルだけを選び、保存前に割り当てを確認してください。",
            ))
            .child(
                link("restore", "mikandock のプロファイル（JSON）を読み込む…")
                    .on_click(cx.listener(|s, _, _, cx| s.pick(Pick::Restore, cx))),
            )
            .child(
                link("vsd", "VSD Craft の N3 プロファイル（ZIP）を変換…")
                    .on_click(cx.listener(|s, _, _, cx| s.import(cx))),
            )
            .child(label(
                "ZIP は対応する操作と画像だけを変換します。未対応の操作は未設定になります。",
            ));
        body
    }
    fn settings(&self, cx: &mut Context<Self>) -> Div {
        let mut themes = row().gap_2();
        for (i, name) in ["システムに合わせる", "ライト", "ダーク"]
            .iter()
            .enumerate()
        {
            themes = themes.child(
                item(("theme", i), *name, self.theme == i)
                    .on_click(cx.listener(move |s, _, _, cx| s.theme(i, cx))),
            )
        }
        let mut lights = row()
            .gap_3()
            .child(div().w(px(100.)).child(brightness::label(self.brightness)));
        for (i, (text, change)) in [
            ("− 5", Change::Down),
            ("＋ 5", Change::Up),
            ("指定を解除", Change::Set(None)),
        ]
        .into_iter()
        .enumerate()
        {
            lights = lights.child(link(("brightness", i), text).on_click(cx.listener(
                move |s, _, _, cx| {
                    match brightness::update(change) {
                        Ok(v) => {
                            s.brightness = v;
                            s.message("本体の輝度設定を保存しました", false)
                        }
                        Err(e) => s.message(e, true),
                    }
                    cx.notify()
                },
            )))
        }
        col().p_8().gap_3().max_w(px(860.)).child(title("設定"))
        .child(section("起動と接続"))
        .child(link("startup", if self.startup { "ログイン時の自動起動を無効にする" } else { "ログイン時の自動起動を有効にする" })
            .on_click(cx.listener(|s, _, _, cx| {
                match native::set_startup(!s.startup) {
                    Ok(()) => { s.startup = !s.startup; s.message("自動起動の設定を変更しました", false); }
                    Err(e) => s.message(e, true),
                }
                cx.notify();
            })))
        .child(label("ログイン時はトレイに常駐し、N3 が接続されると自動接続します。"))
        .child(label("ウィンドウの × はトレイへ格納します。終了はトレイの右クリックから行えます。"))
        .child(line()).child(section("外観")).child(themes).child(line())
        .child(section("N3 の画面の明るさ")).child(lights)
        .child(label("0〜60 の設定値です。指定がない場合は 25 を基準に調整します。"))
        .child(label("稼働中は本体に反映し、停止中は次の開始時に適用します。指定を解除しても現在の明るさは変わりません。"))
        .child(line()).child(label("外観と明るさの変更はすぐに保存されます。"))
    }
    fn footer(&self, cx: &mut Context<Self>) -> Div {
        let dirty = self.cfg != self.saved;
        let msg = if !self.feedback.is_empty() {
            self.feedback.clone()
        } else if dirty {
            "未保存の変更があります".into()
        } else if self.session.is_some() {
            "停止すると本体が消灯します".into()
        } else if self.page != Page::Layout {
            "設定はこの PC に保存されます".into()
        } else {
            "Ctrl+C  割り当てをコピー     Ctrl+V  貼り付け     Ctrl+S  保存".into()
        };
        row()
            .min_h(px(56.))
            .px_5()
            .gap_3()
            .flex_shrink_0()
            .border_t_1()
            .border_color(rgb(LINE))
            .child(
                label(msg)
                    .flex_1()
                    .when(self.failed, |d| d.text_color(rgb(0xac2435))),
            )
            .child(
                link(
                    "undo",
                    if dirty {
                        "変更を破棄"
                    } else {
                        "設定を再読込"
                    },
                )
                .on_click(cx.listener(|s, _, w, cx| {
                    match dock::load() {
                        Ok(c) => {
                            s.cfg = c.clone();
                            s.saved = c;
                            s.blocked = false;
                            s.select(s.page, w, cx);
                            s.message("保存済みの設定に戻しました", false)
                        }
                        Err(e) => s.message(e, true),
                    }
                    cx.notify()
                })),
            )
            .when(dirty && !self.blocked, |d| {
                d.child(
                    button("save", "変更を保存", true)
                        .on_click(cx.listener(|s, _, _, cx| s.save(cx))),
                )
            })
    }
}
impl Render for Editor {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        DARK.set(match self.theme {
            1 => false,
            2 => true,
            _ => matches!(
                win.appearance(),
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
        });
        if self.script.is_some() {
            return self.render_script(cx);
        }
        let mut body = div().flex().min_h_0().flex_1();
        body = body.child(self.sidebar(cx));
        let pane = col()
            .id(("content", self.page as usize))
            .flex_1()
            .min_w_0()
            .overflow_y_scroll();
        body = match self.page {
            Page::Layout => body
                .child(pane.child(self.layout(cx).flex_shrink_0()))
                .child(
                    col()
                        .id(("inspector", self.mode as usize))
                        .w(if win.viewport_size().width < px(1000.) {
                            px(300.)
                        } else {
                            px(340.)
                        })
                        .border_l_1()
                        .border_color(rgb(LINE))
                        .overflow_y_scroll()
                        .child(self.inspector(cx).flex_shrink_0()),
                ),
            Page::Profiles => body.child(pane.child(self.profiles(cx).flex_shrink_0())),
            Page::Plugins => body.child(pane.child(self.plugin_settings(cx).flex_shrink_0())),
            Page::Settings => body.child(pane.child(self.settings(cx).flex_shrink_0())),
        };
        col()
            .id("root")
            .track_focus(&self.focus)
            .size_full()
            .bg(rgb(WHITE))
            .text_color(rgb(INK))
            .text_size(px(16.))
            .when(cfg!(windows), |d| d.font_family("Yu Gothic UI"))
            .on_key_down(cx.listener(Self::key))
            .child(self.header(cx))
            .child(body)
            .child(self.footer(cx))
    }
}
