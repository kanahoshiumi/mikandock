use super::*;
use crate::NameField;

pub(super) struct Snapshot {
    text: String,
    selection: Range<usize>,
    backwards: bool,
}

pub(super) struct Search {
    pub query: Entity<NameField>,
    pub replacement: Entity<NameField>,
}

fn word(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}
fn boundary(s: &str, p: usize, right: bool) -> usize {
    if right {
        let mut iter = s[p..].char_indices().peekable();
        if let Some(&(_, first)) = iter.peek() {
            while iter
                .peek()
                .is_some_and(|(_, c)| word(*c) == word(first) && !c.is_whitespace())
            {
                iter.next();
            }
            while iter.peek().is_some_and(|(_, c)| c.is_whitespace()) {
                iter.next();
            }
        }
        iter.next().map_or(s.len(), |(i, _)| p + i)
    } else {
        let mut iter = s[..p]
            .char_indices()
            .rev()
            .skip_while(|(_, c)| c.is_whitespace());
        let Some((mut dest, first)) = iter.next() else {
            return 0;
        };
        for (i, c) in iter {
            if c.is_whitespace() || word(c) != word(first) {
                break;
            }
            dest = i
        }
        dest
    }
}
fn block(text: &str, command: &str) -> String {
    let uncomment = text
        .lines()
        .filter(|s| !s.trim().is_empty())
        .all(|s| s.trim_start().starts_with("--"));
    text.split('\n')
        .map(|line| {
            let body = line.trim_start();
            let indent = &line[..line.len() - body.len()];
            match command {
                "comment" if body.is_empty() => line.into(),
                "comment" if uncomment => format!(
                    "{indent}{}",
                    body[2..].strip_prefix(' ').unwrap_or(&body[2..])
                ),
                "comment" => format!("{indent}-- {body}"),
                "outdent" => line
                    .strip_prefix('\t')
                    .unwrap_or(&line[indent.bytes().take(4).take_while(|b| *b == b' ').count()..])
                    .into(),
                _ => format!("    {line}"),
            }
        })
        .collect::<Vec<String>>()
        .join("\n")
}
fn newline(before: &str, after: &str) -> String {
    let pad = &before[..before.len() - before.trim_start().len()];
    let token = before.split_whitespace().next_back().unwrap_or_default();
    let opens = matches!(token, "then" | "do" | "else" | "repeat")
        || before.trim_end().ends_with(['{', '('])
        || (before.contains("function") && before.trim_end().ends_with(')'));
    if !opens {
        return format!("\n{pad}");
    }
    let tail = after.trim_start();
    if tail.starts_with(['}', ')']) || tail == "end" {
        format!("\n{pad}    \n{pad}")
    } else {
        format!("\n{pad}    ")
    }
}
impl CodeField {
    pub(super) fn snapshot(&self) -> Snapshot {
        Snapshot {
            text: self.value.clone(),
            selection: self.selected.clone(),
            backwards: self.backwards,
        }
    }
    fn history(&mut self, redo: bool) {
        let current = self.snapshot();
        let entry = if redo {
            self.redo.pop()
        } else {
            self.undo.pop()
        };
        if let Some(s) = entry {
            if redo {
                self.undo.push(current)
            } else {
                self.redo.push(current)
            }
            self.value = s.text;
            self.revision = self.revision.wrapping_add(1);
            self.syntax = None;
            self.selected = s.selection;
            self.backwards = s.backwards;
            self.error = None;
            self.lines.clear();
            self.marked = None;
        }
    }
    pub(super) fn enter(&mut self) {
        let before = &self.value[self.start(self.selected.start)..self.selected.start];
        let after = &self.value[self.selected.end..self.end(self.selected.end)];
        let insertion = newline(before, after);
        let dest =
            self.selected.start + insertion[1..].find('\n').map_or(insertion.len(), |i| i + 1);
        self.replace(self.selected.clone(), &insertion);
        if self.error.is_none() {
            self.move_to(dest, false)
        }
    }
    pub(super) fn transform(&mut self, command: &str) {
        let start = self.start(self.selected.start);
        let last = if !self.selected.is_empty() && self.value[..self.selected.end].ends_with('\n') {
            self.selected.end - 1
        } else {
            self.selected.end
        };
        let end = self.end(last);
        let updated = block(&self.value[start..end], command);
        let pos = self
            .caret()
            .saturating_add(updated.len())
            .saturating_sub(end - start)
            .clamp(start, start + updated.len());
        let empty = self.selected.is_empty();
        self.replace(start..end, &updated);
        if self.error.is_none() {
            if empty {
                self.move_to(self.value.floor_char_boundary(pos), false)
            } else {
                self.selected = start..start + updated.len()
            }
        }
    }
    pub(super) fn by_word(&mut self, key: &str, shift: bool) {
        let p = self.caret();
        let q = boundary(&self.value, p, matches!(key, "right" | "delete"));
        if matches!(key, "backspace" | "delete") {
            let r = if self.selected.is_empty() {
                p.min(q)..p.max(q)
            } else {
                self.selected.clone()
            };
            self.replace(r, "");
        } else {
            self.move_to(q, shift)
        }
    }
    pub(super) fn select_word(&mut self, p: usize) {
        let start = self.value[..p]
            .char_indices()
            .rev()
            .find(|(_, c)| !word(*c))
            .map_or(0, |(i, c)| i + c.len_utf8());
        let end = p + self.value[p..]
            .find(|c: char| !word(c))
            .unwrap_or(self.value.len() - p);
        self.selected = start..end;
        self.backwards = false;
    }
    pub(super) fn command(&mut self, cmd: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_completion();
        self.focus.focus(w);
        match cmd {
            "undo" | "redo" => self.history(cmd == "redo"),
            "comment" | "indent" | "outdent" => self.transform(cmd),
            "snippets" => self.snippets = !self.snippets,
            "find" => {
                if let Some(s) = &self.search {
                    s.query.read(cx).focus(w)
                } else {
                    let query = self.value[self.selected.clone()]
                        .lines()
                        .next()
                        .unwrap_or_default()
                        .to_owned();
                    let replacement = cx.new(|cx| NameField::input(String::new(), 256, w, cx));
                    let query = cx.new(|cx| NameField::input(query, 256, w, cx));
                    self.search = Some(Search { query, replacement });
                }
            }
            "close" => {
                self.search = None;
                self.error = None
            }
            "next" | "prev" | "all" | "replace" => {
                let Some(s) = &self.search else { return };
                let query = s.query.read(cx).text();
                let replacement = s.replacement.read(cx).text();
                s.query.read(cx).focus(w);
                if query.is_empty() {
                    return;
                }
                self.error = None;
                if cmd == "all" {
                    let n = self.value.matches(&query).count();
                    if n == 0 {
                        self.error = Some("一致なし".into())
                    } else if self.value.len() - n * query.len() + n * replacement.len() > 16384 {
                        self.error = Some("置換後に 16 KiB を超えます".into())
                    } else {
                        let value = self.value.replace(&query, &replacement);
                        self.replace(0..self.value.len(), &value)
                    }
                } else {
                    if cmd == "replace" && self.value[self.selected.clone()] == query {
                        self.replace(self.selected.clone(), &replacement);
                    }
                    let pos = if cmd == "prev" {
                        self.value[..self.selected.start]
                            .rfind(&query)
                            .or_else(|| self.value.rfind(&query))
                    } else {
                        self.value[self.selected.end..]
                            .find(&query)
                            .map(|i| self.selected.end + i)
                            .or_else(|| self.value.find(&query))
                    };
                    if let Some(i) = pos {
                        self.selected = i..i + query.len();
                        self.backwards = false
                    } else if self.error.is_none() {
                        self.error = Some("一致なし".into())
                    }
                }
            }
            _ => {}
        }
        self.reveal();
        self.schedule_syntax(cx);
        cx.notify()
    }
    pub(super) fn controls(&self, cx: &mut Context<Self>) -> Div {
        let mut bar = crate::col().flex_shrink_0();
        let make = |id: &'static str, title: &'static str| {
            crate::row()
                .id(id)
                .h(px(32.))
                .px_2()
                .cursor_pointer()
                .text_color(rgb(BLUE))
                .hover(|d| d.bg(rgb(crate::PALE)))
                .child(title)
                .on_click(cx.listener(move |s, _, w, cx| s.command(id, w, cx)))
        };
        bar = bar.child(
            crate::row()
                .flex_wrap()
                .border_b_1()
                .border_color(rgb(LINE))
                .child(make("undo", "元に戻す"))
                .child(make("redo", "やり直す"))
                .child(make("comment", "コメント"))
                .child(make("find", "検索・置換"))
                .child(make(
                    "snippets",
                    if self.snippets {
                        "挿入を閉じる"
                    } else {
                        "ひな形を挿入"
                    },
                )),
        );
        if self.snippets {
            let mut options = crate::row().flex_wrap().bg(rgb(0xf4f6fa));
            for (i, (name, body, select)) in [
                (
                    "条件分岐",
                    "if count % 2 == 1 then\n    key(\"Right\")\nelse\n    key(\"Left\")\nend",
                    "count % 2 == 1",
                ),
                ("繰り返し", "for i = 1, 3 do\n    key(\"Right\")\nend", "3"),
                (
                    "関数",
                    "local function run()\n    key(\"Space\")\nend",
                    "run",
                ),
                ("キー", "key(\"Ctrl+S\")", "Ctrl+S"),
                ("待機", "wait(100)", "100"),
                ("操作", "action(\"audio.up\")", "audio.up"),
            ]
            .into_iter()
            .enumerate()
            {
                options = options.child(
                    crate::row()
                        .id(("snippet", i))
                        .h(px(32.))
                        .px_2()
                        .cursor_pointer()
                        .text_color(rgb(BLUE))
                        .hover(|d| d.bg(rgb(crate::PALE)))
                        .child(name)
                        .on_click(cx.listener(move |s, _, w, cx| {
                            let p = s.selected.start;
                            let prefix = &s.value[s.start(p)..p];
                            let indent = &prefix[..prefix.len() - prefix.trim_start().len()];
                            let expanded = body.replace('\n', &format!("\n{indent}"));
                            let start = p + expanded.find(select).unwrap_or_default();
                            s.replace(s.selected.clone(), &expanded);
                            if s.error.is_none() {
                                s.selected = start..start + select.len();
                                s.snippets = false;
                                s.reveal()
                            }
                            s.focus.focus(w);
                            s.schedule_syntax(cx);
                            cx.notify()
                        })),
                );
            }
            bar = bar.child(options);
        }
        if let Some(search) = &self.search {
            bar = bar
                .child(
                    crate::row()
                        .gap_1()
                        .p_1()
                        .child(crate::label("検索"))
                        .child(div().min_w_0().flex_1().child(search.query.clone()))
                        .child(make("prev", "前へ"))
                        .child(make("next", "次へ"))
                        .child(make("close", "閉じる")),
                )
                .child(
                    crate::row()
                        .gap_1()
                        .p_1()
                        .child(crate::label("置換"))
                        .child(div().min_w_0().flex_1().child(search.replacement.clone()))
                        .child(make("replace", "置換"))
                        .child(make("all", "すべて置換")),
                )
        }
        bar
    }
}
#[cfg(test)]
mod tests {
    use super::{block, boundary, newline};
    #[test]
    fn transforms() {
        let src = "  key('あ')\n\n  wait(100)";
        assert_eq!(block(&block(src, "comment"), "comment"), src);
        assert_eq!(block(&block(src, "indent"), "outdent"), src);
        assert_eq!(newline("  if true then", ""), "\n      ");
        assert_eq!(newline("  local x = {", "}"), "\n      \n  ");
    }
    #[test]
    fn word_motion() {
        let s = "日本 foo_bar()";
        assert_eq!(boundary(s, 0, true), 7);
        assert_eq!(boundary(s, 14, false), 7);
        assert_eq!(boundary(s, 7, false), 0);
    }
}
