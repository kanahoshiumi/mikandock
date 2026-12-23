use super::*;
use std::{fs, path::PathBuf};
impl Editor {
    pub(super) fn read_theme() -> usize {
        dock::directory()
            .ok()
            .and_then(|d| fs::read_to_string(d.join("theme")).ok())
            .and_then(|x| x.parse().ok())
            .filter(|n| *n <= 2)
            .unwrap_or(0)
    }
    pub(super) fn theme(&mut self, n: usize, cx: &mut Context<Self>) {
        let result = dock::directory().and_then(|dir| {
            fs::create_dir_all(&dir).map_err(dock::err)?;
            fs::write(dir.join("theme"), n.to_string()).map_err(dock::err)
        });
        match result {
            Ok(()) => {
                self.theme = n;
                self.message("外観を保存しました", false)
            }
            Err(e) => self.message(e, true),
        }
        cx.notify()
    }
    pub(super) fn select(&mut self, page: Page, w: &mut Window, cx: &mut Context<Self>) {
        self.page = page;
        self.name = None;
        self.focus.focus(w);
        self.change(self.index, cx);
    }
    pub(super) fn copy(&mut self, cx: &mut Context<Self>) {
        let p = self.cfg.current();
        self.clipboard = Some((
            p.bindings[self.index].clone(),
            p.icons.get(self.index).cloned().flatten(),
            p.animations.get(self.index).cloned().flatten(),
        ));
        self.message(
            format!(
                "{} をコピーしました。貼り付け先を選んでください",
                slot(self.index)
            ),
            false,
        );
        cx.notify()
    }
    pub(super) fn paste(&mut self, cx: &mut Context<Self>) {
        if let Some((binding, icon, animation)) = self.clipboard.clone() {
            let p = self.cfg.edit();
            p.bindings[self.index] = binding;
            if let Some(target) = p.icons.get_mut(self.index) {
                *target = icon
            }
            if let Some(target) = p.animations.get_mut(self.index) {
                *target = animation
            }
            self.change(self.index, cx);
            self.message("割り当てを貼り付けました", false)
        }
    }
    pub(super) fn edit_name(&mut self, new: bool, w: &mut Window, cx: &mut Context<Self>) {
        let text = if new {
            String::new()
        } else {
            self.cfg.current().name.clone()
        };
        self.create = new;
        self.name = Some(cx.new(|cx| NameField::new(text, w, cx)));
        cx.notify()
    }
    pub(super) fn confirm(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(field) = &self.name else { return };
        let name = field.read(cx).text().trim().to_owned();
        let mut next = self.cfg.clone();
        let result = if self.create {
            next.add(name)
        } else {
            next.edit().name = name;
            next.validate()
        };
        match result {
            Ok(()) => {
                self.cfg = next;
                self.select(
                    if self.create {
                        Page::Layout
                    } else {
                        Page::Profiles
                    },
                    w,
                    cx,
                )
            }
            Err(e) => self.message(e, true),
        }
        cx.notify()
    }
    pub(super) fn move_profile(&mut self, up: bool, cx: &mut Context<Self>) {
        let grouped = self.cfg.current().group.is_some();
        match self.cfg.move_current(up) {
            Ok(()) => {
                let target = if grouped {
                    "ページグループを".to_owned()
                } else {
                    format!("「{}」を", self.cfg.current().name)
                };
                self.message(
                    format!(
                        "{target}{}へ移動しました。保存すると本体に反映されます",
                        if up { "上" } else { "下" }
                    ),
                    false,
                )
            }
            Err(e) => self.message(e, true),
        }
        cx.notify()
    }
    pub(super) fn export(&mut self, cx: &mut Context<Self>) {
        let p = self.cfg.current().clone();
        let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
            .map(PathBuf::from)
            .unwrap_or_default();
        let dialog = cx.prompt_for_new_path(&home, Some("profile.mikandock.json"));
        cx.spawn(async move |this, cx| {
            let result = match dialog.await {
                Ok(Ok(Some(file))) => custom::export(&p, &file),
                Ok(Err(e)) => Err(e.to_string()),
                _ => return,
            };
            let _ = this.update(cx, |s, cx| {
                match result {
                    Ok(()) => s.message("プロファイルを書き出しました", false),
                    Err(e) => s.message(e, true),
                }
                cx.notify()
            });
        })
        .detach()
    }
    pub(super) fn pick(&mut self, kind: Pick, cx: &mut Context<Self>) {
        let dialog = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(
                match kind {
                    Pick::Match => "切り替え先のアプリを選ぶ",
                    Pick::Launch => "起動するアプリを選ぶ",
                    Pick::Plugin => "manifest.json または .streamDeckPlugin を選ぶ",
                    Pick::Restore => "mikandock の JSON を選ぶ",
                }
                .into(),
            ),
        });
        let target = (self.cfg.active, self.index, self.mode);
        cx.spawn(async move|this,cx|{
            let file=match dialog.await{
                Ok(Ok(Some(files))) if !files.is_empty()=>Ok(files[0].clone()),
                Ok(Err(e))=>Err(e.to_string()),_=>return
            };
            if matches!(kind,Pick::Plugin){
                let result=cx.background_executor().spawn(async move{file.and_then(|path|dock::plugins::install(&path))}).await;
                let _=this.update(cx,|s,cx|{
                    match result{
                        Ok(_)=>s.open_plugins(cx),
                        Err(e)=>s.message(e,true)
                    }
                    cx.notify()
                });
                return
            }
            let _=this.update(cx,|s,cx|{
                let result=file.and_then(|path|{
                    if target!=(s.cfg.active,s.index,s.mode){return Err("編集先が変わりました".into())}
                    let text=path.to_str().ok_or("パスを読み取れません")?.to_owned();
                    match kind{
                        Pick::Plugin=>unreachable!(),
                        Pick::Restore=>{
                            custom::import(&mut s.cfg,&path)?;
                            s.page=Page::Layout;s.change(0,cx);
                            s.message("JSON を追加しました。保存前にアプリとマクロの内容を確認してください",false);
                        }
                        Pick::Match=>{custom::set_app(&mut s.cfg,Some(text))?;s.message("前面にある間だけ自動で切り替えます",false)}
                        Pick::Launch=>s.put(custom::launch(&text)?,cx),
                    }
                    Ok(())
                });
                if let Err(e)=result{s.message(e,true)}
                cx.notify()
            });
        }).detach()
    }
    pub(super) fn sequence(&self) -> Vec<String> {
        custom::steps(&self.cfg.current().bindings[self.index]).unwrap_or_default()
    }
    pub(super) fn store_steps(&mut self, steps: Vec<String>, cx: &mut Context<Self>) {
        let result = if steps.is_empty() {
            Ok("none".into())
        } else {
            custom::macro_id(&steps)
        };
        match result {
            Ok(id) => {
                self.cfg.edit().bindings[self.index] = id;
                self.mode = Mode::Macro;
                self.message("", false)
            }
            Err(e) => self.message(e, true),
        }
        cx.notify()
    }
    pub(super) fn put(&mut self, id: String, cx: &mut Context<Self>) {
        if matches!(self.mode, Mode::Macro | Mode::MacroKeys) {
            let mut steps = self.sequence();
            steps.push(id);
            self.store_steps(steps, cx)
        } else {
            self.cfg.edit().bindings[self.index] = id;
            self.change(self.index, cx)
        }
    }
    pub(super) fn bind_key(&mut self, key: &str, mods: [bool; 4], cx: &mut Context<Self>) {
        let mut names = Vec::new();
        for (i, name) in ["ctrl", "alt", "shift", "win"].iter().enumerate() {
            if mods[i] {
                names.push(*name)
            }
        }
        names.push(key);
        self.capture = false;
        match dock::shortcut::binding_id(&names.join("+")) {
            Ok(id) => {
                self.put(id, cx);
                self.modifiers = [false; 4]
            }
            Err(e) => self.message(e, true),
        }
        cx.notify()
    }
    pub(super) fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if self.script.is_some() {
            return;
        }
        let k = &e.keystroke;
        if self.name.is_some() {
            match k.key.as_str() {
                "enter" => self.confirm(w, cx),
                "escape" => self.select(self.page, w, cx),
                _ => {}
            }
            return;
        }
        if e.is_held {
            return;
        }
        if self.capture {
            if k.key == "escape" {
                self.capture = false;
                cx.notify();
                return;
            }
            let m = k.modifiers;
            self.bind_key(&k.key, [m.control, m.alt, m.shift, m.platform], cx);
            return;
        }
        if k.modifiers.control || k.modifiers.platform {
            match k.key.as_str() {
                "s" => self.save(cx),
                "c" if self.page == Page::Layout => self.copy(cx),
                "v" if self.page == Page::Layout => self.paste(cx),
                _ => {}
            }
            return;
        }
        if self.page != Page::Layout {
            return;
        }
        match k.key.as_str() {
            "escape" => self.change(self.index, cx),
            "delete" => self.assign(0, cx),
            "left" | "right" | "up" | "down" | "tab" => {
                let order = [0, 1, 2, 3, 4, 5, 9, 10, 11, 12, 6, 13, 14, 7, 15, 16, 8, 17];
                let pos = order.iter().position(|&i| i == self.index).unwrap();
                let d = match k.key.as_str() {
                    "up" => 15,
                    "down" => 3,
                    "left" => 17,
                    "tab" if k.modifiers.shift => 17,
                    _ => 1,
                };
                self.change(order[(pos + d) % 18], cx)
            }
            _ => {}
        }
    }
}
