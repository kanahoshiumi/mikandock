use super::{code::CodeField, *};
use dock::script::{self, Env};

pub(super) struct Draft {
    code: Entity<CodeField>,
    app: Entity<NameField>,
    count: Entity<NameField>,
    light: Entity<NameField>,
    result: Option<dock::Result<Vec<String>>>,
    tested: Option<[String; 4]>,
    subscriptions: Vec<Subscription>,
}
impl Draft {
    fn inputs(&self, cx: &App) -> [String; 4] {
        [
            self.code.read(cx).text(),
            self.app.read(cx).text(),
            self.count.read(cx).text(),
            self.light.read(cx).text(),
        ]
    }
    pub(super) fn changed(&self, cx: &App) -> bool {
        self.code.read(cx).changed()
    }
}

impl Editor {
    pub(super) fn open_script(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let existing = self.cfg.current().bindings[self.index].strip_prefix("lua.");
        let source = existing.unwrap_or(script::EXAMPLE).to_owned();
        let app = cx.new(|cx| NameField::input("notepad.exe".into(), 255, w, cx));
        let count = cx.new(|cx| NameField::input("1".into(), 10, w, cx));
        let light = cx.new(|cx| {
            NameField::input(
                self.brightness.map(|n| n.to_string()).unwrap_or_default(),
                3,
                w,
                cx,
            )
        });
        let code = cx.new(|cx| CodeField::new(source, w, cx));
        let mut draft = Draft {
            code,
            app,
            count,
            light,
            result: None,
            tested: None,
            subscriptions: Vec::new(),
        };
        draft
            .subscriptions
            .push(cx.observe(&draft.code, |s, _, cx| s.invalidate_preview(cx)));
        draft
            .subscriptions
            .push(cx.observe(&draft.app, |s, _, cx| s.invalidate_preview(cx)));
        for field in [&draft.count, &draft.light] {
            draft
                .subscriptions
                .push(cx.observe(field, |s, _, cx| s.invalidate_preview(cx)))
        }
        self.script = Some(draft);
        self.message("", false);
        cx.notify()
    }
    fn invalidate_preview(&mut self, cx: &mut Context<Self>) {
        if let Some(d) = self.script.as_mut()
            && d.result.is_some()
            && d.tested.as_ref() != Some(&d.inputs(cx))
        {
            d.result = None;
            cx.notify()
        }
    }
    fn preview_script(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.script.as_mut() else {
            return;
        };
        d.tested = Some(d.inputs(cx));
        let count = d.count.read(cx).text();
        let light = d.light.read(cx).text();
        let Some(count) = count.trim().parse::<u32>().ok().filter(|n| *n > 0) else {
            d.result = Some(Err("操作回数は1以上の整数です".into()));
            cx.notify();
            return;
        };
        let brightness = if light.trim().is_empty() {
            None
        } else {
            let Some(value) = light.trim().parse::<u8>().ok().filter(|n| *n <= 60) else {
                d.result = Some(Err("輝度は0〜60、未指定は空欄です".into()));
                cx.notify();
                return;
            };
            Some(value)
        };
        let env = Env {
            app: d.app.read(cx).text(),
            profile: self.cfg.current().name.clone(),
            slot: self.index,
            count,
            brightness,
        };
        d.result = Some(script::plan(&d.code.read(cx).text(), &env));
        cx.notify()
    }
    fn finish_script(&mut self, apply: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.script.as_mut() else {
            return;
        };
        if apply {
            match script::binding(&d.code.read(cx).text()) {
                Ok(id) => self.cfg.edit().bindings[self.index] = id,
                Err(e) => {
                    d.result = Some(Err(e));
                    cx.notify();
                    return;
                }
            }
        }
        self.script = None;
        self.focus.focus(w);
        self.change(self.index, cx);
    }
    fn cancel_script(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.script.as_ref().is_some_and(|d| d.changed(cx)) {
            self.finish_script(false, w, cx);
            return;
        }
        let reply = w.prompt(
            PromptLevel::Warning,
            "スクリプトの編集を破棄しますか？",
            None,
            &["編集に戻る", "破棄する"],
            cx,
        );
        let view = cx.weak_entity();
        w.spawn(cx, async move |cx| {
            if matches!(reply.await, Ok(1)) {
                let _ = cx.update(|w, cx| {
                    let _ = view.update(cx, |s, cx| s.finish_script(false, w, cx));
                });
            }
        })
        .detach()
    }
    pub(super) fn render_script(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let d = self.script.as_ref().unwrap();
        let existing = self.cfg.current().bindings[self.index].starts_with("lua.");
        let mut pane = col()
            .p_4()
            .gap_2()
            .child(div().font_weight(FontWeight::SEMIBOLD).child("試す条件"))
            .child(label("前面のアプリ名（例  Code.exe）"))
            .child(d.app.clone())
            .child(
                row()
                    .gap_3()
                    .child(
                        col()
                            .min_w_0()
                            .flex_1()
                            .gap_1()
                            .child(label("操作回数"))
                            .child(d.count.clone()),
                    )
                    .child(
                        col()
                            .min_w_0()
                            .flex_1()
                            .gap_1()
                            .child(label("輝度（0〜60）"))
                            .child(d.light.clone()),
                    ),
            )
            .child(
                button("preview", "実行手順をプレビュー", true)
                    .on_click(cx.listener(|s, _, _, cx| s.preview_script(cx))),
            )
            .child(label("Ctrl+Enter で確認。状態は仮の値です。"));
        match &d.result {
            Some(Err(e)) => pane = pane.child(div().text_color(rgb(0xac2435)).child(e.clone())),
            Some(Ok(items)) => {
                pane = pane.child(
                    div()
                        .mt_2()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!("実行予定  ·  {} 件", items.len())),
                );
                for (i, id) in items.iter().enumerate() {
                    pane = pane.child(
                        row()
                            .gap_3()
                            .child(label(format!("{:02}", i + 1)))
                            .child(custom::label(id)),
                    )
                }
            }
            None => {}
        }
        pane = pane
            .child(
                div()
                    .border_t_1()
                    .border_color(rgb(LINE))
                    .pt_3()
                    .mt_2()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("使える変数"),
            )
            .child(label("app  前面アプリのファイル名"))
            .child(label("count  この操作の回数（1から）"))
            .child(label("profile  プロファイル名"))
            .child(label(format!(
                "slot  操作番号（ここでは {}）",
                self.index + 1
            )))
            .child(label("brightness  設定輝度（未指定は −1）"))
            .child(
                div()
                    .border_t_1()
                    .border_color(rgb(LINE))
                    .pt_3()
                    .mt_2()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("使える操作"),
            )
            .child(label("focus(\"Code.exe\")  前面へ"))
            .child(label("os.date(\"%H:%M\")  現在時刻"))
            .child(label("clipboard_get()  コピー内容"))
            .child(label("clipboard_set(\"文字列\")  コピー"))
            .child(label("read_file(path)  ファイル読込"))
            .child(label("open_url(\"https://…\")"))
            .child(label("current_app()  前面アプリ"))
            .child(label("current_title()  ウィンドウ名"))
            .child(label("window_exists(\"Code.exe\")"))
            .child(label("text(\"こんにちは\")  文字入力"))
            .child(label("mouse_move(100, 200)  移動"))
            .child(label("click(\"left\")  クリック"))
            .child(label("scroll(-1)  スクロール"))
            .child(label("詳細は同梱の LUA.md を参照"));
        col().id("script-page").on_key_down(cx.listener(|s,e:&KeyDownEvent,w,cx|{
            let k=&e.keystroke;
            if k.key=="tab" && let Some(d)=&s.script{
                let fields=[&d.app,&d.count,&d.light];
                if let Some(i)=fields.iter().position(|f|f.read(cx).focused(w)){
                    fields[(i+if k.modifiers.shift{2}else{1})%3].read(cx).focus(w);
                    cx.stop_propagation()
                }
            }
            if k.key=="enter" && (k.modifiers.control||s.script.as_ref().is_some_and(|d|!d.code.read(cx).focused(w))){s.preview_script(cx);cx.stop_propagation()}
        })).size_full().bg(rgb(WHITE)).text_color(rgb(INK)).text_size(px(16.))
            .when(cfg!(windows),|d|d.font_family("Yu Gothic UI"))
            .child(row().h(px(62.)).flex_shrink_0().px_5().gap_4().border_b_1().border_color(rgb(LINE))
                .child(div().text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).child("Lua スクリプト"))
                .child(label(format!("{}   /   {}",self.cfg.current().name,slot(self.index))).truncate().flex_1())
                .child(button("cancel","キャンセル",false).on_click(cx.listener(|s,_,w,cx|s.cancel_script(w,cx))))
                .child(button("apply","割り当てに反映",true).on_click(cx.listener(|s,_,w,cx|s.finish_script(true,w,cx)))))
            .child(div().flex().flex_1().min_h_0()
                .child(col().flex_1().min_w_0().p_4().gap_3()
                    .child(label(if existing{"Lua 5.4   ·   反映後に「変更を保存」で確定します。"}else{"サンプルを編集中です。反映すると現在の割り当てを置き換えます。"}))
                    .child(d.code.clone())
                    .child(label("キー  key(\"Ctrl+S\")　 文字  text(\"Hello\")　 前面  focus(\"Code.exe\")")))
                .child(col().id("conditions").w(px(326.)).flex_shrink_0().border_l_1().border_color(rgb(LINE)).bg(rgb(0xf4f6fa)).overflow_y_scroll().child(pane.flex_shrink_0())))
    }
}
