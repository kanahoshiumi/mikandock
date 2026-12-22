mod commands;
mod completion;
use super::{BLUE, INK, LINE, MUTED, WHITE, rgb};
use commands::{Search, Snapshot};
use gpui::{prelude::*, *};
use std::collections::HashMap;
use std::ops::Range;
use std::time::Duration;
pub struct CodeField {
    focus: FocusHandle,
    value: String,
    original: String,
    selected: Range<usize>,
    backwards: bool,
    marked: Option<Range<usize>>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    search: Option<Search>,
    completion: Option<completion::Completion>,
    dragging: bool,
    snippets: bool,
    syntax: Option<String>,
    revision: u64,
    scheduled_revision: u64,
    syntax_task: Option<Task<()>>,
    scroll: ScrollHandle,
    reveal_horizontal: bool,
    lines: HashMap<usize, (Bounds<Pixels>, ShapedLine)>,
    error: Option<String>,
}
// Offsets are negative when scrolled. Keep the current position if the
// requested range is already visible.
fn reveal_offset(offset: f32, start: f32, end: f32, viewport: f32, max: f32, margin: f32) -> f32 {
    let margin = margin.min((viewport / 2.).max(0.));
    let mut next = offset;
    if start + next < margin {
        next = margin - start;
    } else if end + next > viewport - margin {
        next = viewport - margin - end;
    }
    next.clamp(-max.max(0.), 0.)
}

fn visible_lines(offset: f32, height: f32, count: usize) -> Range<usize> {
    let max_offset = (count as f32 * 24. - height.max(0.)).max(0.);
    let offset = offset.clamp(-max_offset, 0.);
    let first = ((-offset / 24.).max(0.) as usize)
        .saturating_sub(8)
        .min(count.saturating_sub(1));
    let visible = if height > 0. {
        (height / 24.).ceil() as usize + 17
    } else {
        80
    };
    first..(first + visible).min(count)
}

impl CodeField {
    pub fn new(text: String, win: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(win);
        Self {
            focus,
            original: text.clone(),
            value: text,
            selected: 0..0,
            backwards: false,
            marked: None,
            undo: vec![],
            redo: vec![],
            search: None,
            completion: None,
            dragging: false,
            snippets: false,
            syntax: None,
            revision: 0,
            scheduled_revision: 0,
            syntax_task: None,
            scroll: ScrollHandle::new(),
            reveal_horizontal: false,
            lines: HashMap::new(),
            error: None,
        }
    }
    pub fn text(&self) -> String {
        self.value.clone()
    }
    pub(super) fn focused(&self, w: &Window) -> bool {
        self.focus.is_focused(w)
    }
    pub fn changed(&self) -> bool {
        self.value != self.original
    }
    fn byte_at(&self, n: usize) -> usize {
        let mut count = 0;
        for (i, c) in self.value.char_indices() {
            if count + c.len_utf16() > n {
                return i;
            }
            count += c.len_utf16();
        }
        self.value.len()
    }
    fn utf16(&self, n: usize) -> usize {
        self.value[..n].encode_utf16().count()
    }
    fn bytes(&self, r: Range<usize>) -> Range<usize> {
        self.byte_at(r.start)..self.byte_at(r.end)
    }
    fn start(&self, p: usize) -> usize {
        self.value[..p].rfind('\n').map_or(0, |i| i + 1)
    }
    fn end(&self, p: usize) -> usize {
        self.value[p..]
            .find('\n')
            .map_or(self.value.len(), |i| p + i)
    }
    fn caret(&self) -> usize {
        if self.backwards {
            self.selected.start
        } else {
            self.selected.end
        }
    }
    fn move_to(&mut self, p: usize, extend: bool) {
        let anchor = if !extend {
            p
        } else if self.backwards {
            self.selected.end
        } else {
            self.selected.start
        };
        self.backwards = p < anchor;
        self.selected = anchor.min(p)..anchor.max(p);
    }
    fn reveal(&mut self) {
        let row = self.value[..self.caret()]
            .bytes()
            .filter(|&b| b == b'\n')
            .count();
        let viewport = self.scroll.bounds();
        let offset = self.scroll.offset();
        let height = f32::from(viewport.size.height);
        if height > 0. {
            let content_height = self.value.split('\n').count() as f32 * 24.;
            let y = reveal_offset(
                f32::from(offset.y),
                row as f32 * 24.,
                (row + 1) as f32 * 24.,
                height,
                (content_height - height).max(0.),
                0.,
            );
            self.scroll.set_offset(point(offset.x, px(y)));
        }
        // Horizontal position is measured from the shaped line during paint.
        self.reveal_horizontal = true;
    }
    fn complete(&mut self, force: bool) {
        self.completion = if self.selected.is_empty() && self.marked.is_none() {
            completion::candidates(&self.value, self.caret(), force)
        } else {
            None
        };
    }

    fn dismiss_completion(&mut self) {
        self.completion = None;
    }

    fn accept_completion(&mut self, index: usize) {
        let Some(list) = self.completion.take() else {
            return;
        };
        let Some(entry) = list.items.get(index) else {
            return;
        };
        let add_parens = entry.function && !self.value[list.range.end..].starts_with('(');
        let inserted = if add_parens {
            format!("{}()", entry.name)
        } else {
            entry.name.to_string()
        };
        let start = list.range.start;
        self.replace(list.range, &inserted);
        if self.error.is_none() && add_parens {
            self.move_to(start + entry.name.len() + 1, false);
            self.reveal();
        }
    }

    fn completion_popup(&self, win: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let list = self.completion.as_ref()?;
        let caret = self.caret();
        let start = self.start(caret);
        let prefix: SharedString = self.value[start..caret].to_owned().into();
        let run = TextRun {
            len: prefix.len(),
            font: font("Consolas"),
            color: rgb(INK).into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let shaped = win.text_system().shape_line(prefix, px(16.), &[run], None);
        let offset = self.scroll.offset();
        let x = 52. + f32::from(shaped.x_for_index(caret - start)) + f32::from(offset.x);
        let row = self.value[..start].bytes().filter(|&b| b == b'\n').count();
        let y = row as f32 * 24. + f32::from(offset.y);
        let viewport = self.scroll.bounds();
        let width = f32::from(viewport.size.width);
        let height = f32::from(viewport.size.height);
        let popup_width = width.min(300.);
        let count = list
            .items
            .len()
            .min(7)
            .min(((height - 27.) / 27.).max(0.) as usize);
        if count == 0 || y < 0. || y >= height {
            return None;
        }
        let popup_height = count as f32 * 27. + 25.;
        if width < 100. || height < popup_height {
            return None;
        }
        let left = x.clamp(0., (width - popup_width).max(0.));
        let top = if y + 24. + popup_height <= height {
            y + 24.
        } else {
            (y - popup_height).max(0.)
        };
        let first = list.selected.saturating_sub(count - 1);
        let mut popup = div()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(popup_width))
            .h(px(popup_height))
            .bg(rgb(WHITE))
            .border_1()
            .border_color(rgb(LINE))
            .shadow_md()
            .flex()
            .flex_col();
        for (index, entry) in list.items.iter().enumerate().skip(first).take(count) {
            let selected = index == list.selected;
            popup = popup.child(
                div()
                    .id(("completion", index))
                    .h(px(27.))
                    .px_2()
                    .flex_shrink_0()
                    .cursor_pointer()
                    .when(selected, |d| d.bg(rgb(crate::PALE)))
                    .hover(|d| d.bg(rgb(crate::PALE)))
                    .text_color(rgb(INK))
                    .child(entry.name.to_string())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |s, _, w, cx| {
                            s.accept_completion(index);
                            s.schedule_syntax(cx);
                            s.focus.focus(w);
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    ),
            );
        }
        Some(
            popup.child(
                div()
                    .h(px(23.))
                    .px_2()
                    .text_color(rgb(MUTED))
                    .child(format!(
                        "{} / {}   ↑↓ 選択   Tab 挿入",
                        list.selected + 1,
                        list.items.len()
                    )),
            ),
        )
    }

    fn schedule_syntax(&mut self, cx: &mut Context<Self>) {
        if self.scheduled_revision == self.revision {
            return;
        }
        self.scheduled_revision = self.revision;
        let revision = self.revision;
        let source = self.value.clone();
        self.syntax_task = Some(cx.spawn(async move |this, cx| {
            Timer::after(Duration::from_millis(250)).await;
            let error = cx
                .background_executor()
                .spawn(async move { dock::script::check(&source).err() })
                .await;
            let _ = this.update(cx, |field, cx| {
                if field.revision == revision {
                    field.syntax = error;
                    cx.notify();
                }
            });
        }));
    }

    fn replace(&mut self, r: Range<usize>, t: &str) {
        self.dismiss_completion();
        if self.value.len() - r.len() + t.len() > 16384 {
            self.error = Some("コードは 16 KiB までです".into());
            return;
        }
        self.error = None;
        if self.marked.is_none() {
            self.undo.push(self.snapshot());
        }
        self.redo.clear();
        self.backwards = false;
        if self.undo.len() > 100 {
            self.undo.remove(0);
        }
        let p = r.start + t.len();
        self.value.replace_range(r, t);
        self.revision = self.revision.wrapping_add(1);
        self.syntax = None;
        self.selected = p..p;
        self.marked = None;
        self.lines.clear();
        self.reveal();
    }
    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        let key = k.key.as_str();
        if (k.modifiers.control || k.modifiers.platform || k.modifiers.alt) && key != "space" {
            self.dismiss_completion();
        }
        if !(k.modifiers.control || k.modifiers.platform || k.modifiers.alt)
            && !k.modifiers.shift
            && self.completion.is_some()
        {
            match key {
                "up" | "down" => {
                    let list = self.completion.as_mut().unwrap();
                    let n = list.items.len();
                    list.selected = if key == "up" {
                        (list.selected + n - 1) % n
                    } else {
                        (list.selected + 1) % n
                    };
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                "tab" | "enter" if !k.modifiers.shift => {
                    let index = self.completion.as_ref().unwrap().selected;
                    self.accept_completion(index);
                    self.schedule_syntax(cx);
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                "escape" => {
                    self.dismiss_completion();
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                "backspace" | "delete" => {}
                _ => self.dismiss_completion(),
            }
        }
        if k.modifiers.control || k.modifiers.platform {
            match key {
                "a" => self.selected = 0..self.value.len(),
                "c" | "x" => {
                    if !self.selected.is_empty() {
                        cx.write_to_clipboard(ClipboardItem::new_string(
                            self.value[self.selected.clone()].to_owned(),
                        ));
                        if key == "x" {
                            self.replace(self.selected.clone(), "");
                        }
                    }
                }
                "v" => {
                    if let Some(t) = cx.read_from_clipboard().and_then(|i| i.text()) {
                        self.replace(
                            self.selected.clone(),
                            &t.replace("\r\n", "\n").replace('\r', "\n"),
                        );
                    }
                }
                "z" | "y" => self.command(
                    if key == "y" || k.modifiers.shift {
                        "redo"
                    } else {
                        "undo"
                    },
                    w,
                    cx,
                ),
                "space" => self.complete(true),
                "f" | "h" => self.command("find", w, cx),
                "/" | "slash" => self.transform("comment"),
                "home" => self.move_to(0, k.modifiers.shift),
                "end" => self.move_to(self.value.len(), k.modifiers.shift),
                "left" | "right" | "backspace" | "delete" => self.by_word(key, k.modifiers.shift),
                _ => return,
            }
        } else {
            match key {
                "enter" => self.enter(),
                "tab" if k.modifiers.shift => self.transform("outdent"),
                "tab" if !self.selected.is_empty() => self.transform("indent"),
                "tab" => self.replace(self.selected.clone(), "    "),
                "backspace" | "delete" => {
                    let mut r = self.selected.clone();
                    if r.is_empty() {
                        if key == "backspace" {
                            r.start = self.value[..r.start]
                                .char_indices()
                                .next_back()
                                .map_or(0, |(i, _)| i);
                        } else {
                            r.end = self.value[r.end..]
                                .chars()
                                .next()
                                .map_or(r.end, |c| r.end + c.len_utf8());
                        }
                    }
                    self.replace(r, "");
                }
                "left" | "right" | "up" | "down" | "home" | "end" => {
                    let p = self.caret();
                    let a = self.start(p);
                    let col = self.value[a..p].chars().count();
                    let dest = match key {
                        "home" => a,
                        "end" => self.end(p),
                        "left" if !k.modifiers.shift && !self.selected.is_empty() => {
                            self.selected.start
                        }
                        "right" if !k.modifiers.shift && !self.selected.is_empty() => {
                            self.selected.end
                        }
                        "left" => self.value[..p]
                            .char_indices()
                            .next_back()
                            .map_or(0, |(i, _)| i),
                        "right" => self.value[p..]
                            .chars()
                            .next()
                            .map_or(p, |c| p + c.len_utf8()),
                        "up" if a > 0 => {
                            let prev = self.start(a - 1);
                            self.value[prev..a - 1]
                                .char_indices()
                                .nth(col)
                                .map_or(a - 1, |(i, _)| prev + i)
                        }
                        "down" if self.end(p) < self.value.len() => {
                            let next = self.end(p) + 1;
                            let end = self.end(next);
                            self.value[next..end]
                                .char_indices()
                                .nth(col)
                                .map_or(end, |(i, _)| next + i)
                        }
                        _ => p,
                    };
                    self.move_to(dest, k.modifiers.shift);
                }
                // Let GPUI translate printable keys and deliver them through the IME handler.
                _ => return,
            }
        }
        if matches!(key, "backspace" | "delete") {
            self.complete(false);
        }
        self.reveal();
        self.schedule_syntax(cx);
        cx.stop_propagation();
        cx.notify();
    }
}
impl EntityInputHandler for CodeField {
    fn text_for_range(
        &mut self,
        r: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let b = self.bytes(r);
        *actual = Some(self.utf16(b.start)..self.utf16(b.end));
        Some(self.value[b].to_owned())
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.utf16(self.selected.start)..self.utf16(self.selected.end),
            reversed: self.backwards,
        })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked
            .as_ref()
            .map(|r| self.utf16(r.start)..self.utf16(r.end))
    }
    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        cx.notify();
    }
    fn replace_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        t: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let b = r
            .map(|r| self.bytes(r))
            .or(self.marked.clone())
            .unwrap_or(self.selected.clone());
        self.replace(b, t);
        self.complete(false);
        self.schedule_syntax(cx);
        cx.notify();
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        t: &str,
        sel: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let b = r
            .map(|r| self.bytes(r))
            .or(self.marked.clone())
            .unwrap_or(self.selected.clone());
        let start = b.start;
        if self.value.len() - b.len() + t.len() > 16384 {
            self.error = Some("コードは 16 KiB までです".into());
            cx.notify();
            return;
        }
        self.dismiss_completion();
        self.replace(b, t);
        let end = self.selected.end;
        self.marked = (end > start).then_some(start..end);
        if let Some(s) = sel {
            let base = self.utf16(start);
            let max = self.utf16(end);
            self.selected =
                self.byte_at((base + s.start).min(max))..self.byte_at((base + s.end).min(max));
        }
        self.schedule_syntax(cx);
        cx.notify();
    }
    fn bounds_for_range(
        &mut self,
        r: Range<usize>,
        _bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let p = self.byte_at(r.start);
        let start = self.start(p);
        let (b, line) = self.lines.get(&start)?;
        let end = self.byte_at(r.end).min(self.end(p));
        Some(Bounds::from_corners(
            point(b.left() + line.x_for_index(p - start), b.top()),
            point(b.left() + line.x_for_index(end - start), b.bottom()),
        ))
    }
    fn character_index_for_point(
        &mut self,
        p: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let (start, (bounds, line)) = self.lines.iter().find(|(_, (b, _))| b.contains(&p))?;
        Some(self.utf16(*start + line.closest_index_for_x(p.x - bounds.left())))
    }
}
struct CodeLine {
    field: Entity<CodeField>,
    start: usize,
    end: usize,
}
impl IntoElement for CodeLine {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}
impl Element for CodeLine {
    type RequestLayoutState = ();
    type PrepaintState = ShapedLine;
    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        win: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = px(24.).into();
        (win.request_layout(style, [], cx), ())
    }
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        win: &mut Window,
        cx: &mut App,
    ) -> ShapedLine {
        let field = self.field.read(cx);
        let style = win.text_style();
        let text: SharedString = field.value[self.start..self.end].to_owned().into();
        let run = TextRun {
            len: text.len(),
            font: style.font(),
            color: rgb(INK).into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let runs = if let Some(m) = &field.marked {
            let a = m.start.max(self.start).min(self.end) - self.start;
            let b = m.end.max(self.start).min(self.end) - self.start;
            vec![
                TextRun {
                    len: a,
                    ..run.clone()
                },
                TextRun {
                    len: b - a,
                    underline: Some(UnderlineStyle {
                        color: Some(run.color),
                        thickness: px(1.),
                        wavy: false,
                    }),
                    ..run.clone()
                },
                TextRun {
                    len: text.len() - b,
                    ..run
                },
            ]
        } else {
            highlight(&text, run)
        };
        win.text_system()
            .shape_line(text, style.font_size.to_pixels(win.rem_size()), &runs, None)
    }
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        line: &mut ShapedLine,
        win: &mut Window,
        cx: &mut App,
    ) {
        let field = self.field.read(cx);
        let focus = field.focus.clone();
        let start = field.selected.start.max(self.start).min(self.end) - self.start;
        let end = field.selected.end.max(self.start).min(self.end) - self.start;
        if end > start {
            win.paint_quad(fill(
                Bounds::from_corners(
                    point(bounds.left() + line.x_for_index(start), bounds.top()),
                    point(bounds.left() + line.x_for_index(end), bounds.bottom()),
                ),
                rgba(0x5186ed55),
            ));
        }
        if field.selected.end >= self.start
            && field.selected.end <= self.end
            && field.selected.is_empty()
            && focus.is_focused(win)
        {
            win.paint_quad(fill(
                Bounds::new(
                    point(bounds.left() + line.x_for_index(end), bounds.top()),
                    size(px(2.), bounds.size.height),
                ),
                rgb(BLUE),
            ));
        }
        let _ = line.paint(bounds.origin, px(24.), win, cx);
        self.field.update(cx, |field, cx| {
            if field.reveal_horizontal && field.start(field.caret()) == self.start {
                let viewport = field.scroll.bounds();
                let offset = field.scroll.offset();
                let width = f32::from(viewport.size.width);
                if width > 0. {
                    let caret_x = f32::from(bounds.left() - viewport.left())
                        + f32::from(line.x_for_index(field.caret() - self.start))
                        - f32::from(offset.x);
                    let x = reveal_offset(
                        f32::from(offset.x),
                        caret_x,
                        caret_x + 2.,
                        width,
                        f32::from(field.scroll.max_offset().width),
                        12.,
                    );
                    field.reveal_horizontal = false;
                    if (x - f32::from(offset.x)).abs() > 0.5 {
                        field.scroll.set_offset(point(px(x), offset.y));
                        cx.notify();
                    }
                }
            }
            field.lines.insert(self.start, (bounds, line.clone()));
        });
    }
}
impl Render for CodeField {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = self
            .value
            .split('\n')
            .map(|s| s.chars().count())
            .max()
            .unwrap_or(0)
            * 20
            + 64;
        let line_count = self.value.split('\n').count();
        let visible = visible_lines(
            f32::from(self.scroll.offset().y),
            f32::from(self.scroll.bounds().size.height),
            line_count,
        );
        let (first, last) = (visible.start, visible.end);
        let mut start = if first == 0 {
            0
        } else {
            self.value
                .match_indices('\n')
                .nth(first - 1)
                .map_or(0, |(i, _)| i + 1)
        };
        let first_byte = start;
        let active = self.start(self.caret());
        let mut rows = Vec::with_capacity(last - first + 2);
        if first > 0 {
            rows.push(
                div()
                    .h(px(first as f32 * 24.))
                    .w(px(width as f32))
                    .flex_shrink_0(),
            );
        }
        rows.extend(
            self.value[start..]
                .split('\n')
                .take(last - first)
                .enumerate()
                .map(|(index, text)| {
                    let i = first + index;
                    let end = start + text.len();
                    let line_start = start;
                    start = end + 1;
                    div()
                        .flex()
                        .items_center()
                        .h(px(24.))
                        .w(px(width as f32))
                        .min_w_full()
                        .when(active == line_start, |d| d.bg(rgb(0xf4f6fa)))
                        .flex_shrink_0()
                        .child(
                            div()
                                .w(px(52.))
                                .text_right()
                                .pr_3()
                                .text_color(rgb(MUTED))
                                .child(format!("{}", i + 1)),
                        )
                        .child(div().flex_1().child(CodeLine {
                            field: cx.entity(),
                            start: line_start,
                            end,
                        }))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |s, e: &MouseDownEvent, win, cx| {
                                s.dismiss_completion();
                                s.focus.focus(win);
                                let p = s.lines.get(&line_start).map_or(line_start, |(b, l)| {
                                    line_start + l.closest_index_for_x(e.position.x - b.left())
                                });
                                s.dragging = true;
                                if e.click_count >= 3
                                    || s.lines
                                        .get(&line_start)
                                        .is_some_and(|(b, _)| e.position.x < b.left())
                                {
                                    s.selected = line_start..(end + 1).min(s.value.len());
                                    s.backwards = false;
                                } else if e.click_count == 2 {
                                    s.select_word(p)
                                } else {
                                    s.move_to(p, e.modifiers.shift)
                                }
                                cx.notify();
                            }),
                        )
                }),
        );
        self.lines
            .retain(|line_start, _| *line_start >= first_byte && *line_start < start);
        if last < line_count {
            rows.push(
                div()
                    .h(px((line_count - last) as f32 * 24.))
                    .w(px(width as f32))
                    .flex_shrink_0(),
            );
        }
        let entity = cx.entity();
        let focus = self.focus.clone();
        div()
            .relative()
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, w, cx| {
                        w.handle_input(&focus, ElementInputHandler::new(bounds, entity), cx);
                    },
                )
                .absolute()
                .size_full(),
            )
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                if e.keystroke.key == "tab"
                    && let Some(search) = &s.search
                    && !s.focus.is_focused(w)
                {
                    if search.query.read(cx).focused(w) {
                        search.replacement.read(cx).focus(w)
                    } else {
                        search.query.read(cx).focus(w)
                    }
                    cx.stop_propagation();
                } else if s.search.is_some()
                    && matches!(e.keystroke.key.as_str(), "escape" | "enter" | "f3")
                    && (!s.focus.is_focused(w) || e.keystroke.key != "enter")
                {
                    s.command(
                        if e.keystroke.key == "escape" {
                            "close"
                        } else if e.keystroke.modifiers.shift {
                            "prev"
                        } else {
                            "next"
                        },
                        w,
                        cx,
                    );
                    cx.stop_propagation();
                } else if s.focus.is_focused(w) {
                    s.key(e, w, cx)
                }
            }))
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                if !e.dragging() {
                    s.dragging = false;
                    return;
                }
                if !s.dragging {
                    return;
                }
                let Some((&start, (bounds, line))) = s
                    .lines
                    .iter()
                    .find(|(_, (b, _))| e.position.y >= b.top() && e.position.y < b.bottom())
                else {
                    return;
                };
                let p = start + line.closest_index_for_x(e.position.x - bounds.left());
                s.move_to(p, true);
                cx.notify()
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|s, _, _, _| s.dragging = false),
            )
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .border_1()
            .border_color(rgb(LINE))
            .bg(rgb(WHITE))
            .child(self.controls(cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id("code-scroll")
                            .min_h_0()
                            .cursor(CursorStyle::IBeam)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|s, e: &MouseDownEvent, w, cx| {
                                    if let Some((b, _)) = s.lines.get(&s.start(s.value.len()))
                                        && e.position.y >= b.bottom()
                                    {
                                        s.focus.focus(w);
                                        s.move_to(s.value.len(), e.modifiers.shift);
                                        cx.notify()
                                    }
                                }),
                            )
                            .track_scroll(&self.scroll)
                            .overflow_scroll()
                            .flex()
                            .flex_col()
                            .size_full()
                            .font_family("Consolas")
                            .text_size(px(16.))
                            .children(rows),
                    )
                    .children(if self.focus.is_focused(win) {
                        self.completion_popup(win, cx)
                    } else {
                        None
                    }),
            )
            .child(
                crate::row()
                    .px_3()
                    .h(px(30.))
                    .flex_shrink_0()
                    .border_t_1()
                    .border_color(rgb(LINE))
                    .justify_between()
                    .child(crate::label(format!(
                        "{} 行   {} 列",
                        1 + self.value[..self.caret()].matches('\n').count(),
                        1 + self.value[active..self.caret()].chars().count()
                    )))
                    .child(crate::label(if self.selected.is_empty() {
                        format!("{} B / 16 KiB", self.value.len())
                    } else {
                        format!(
                            "{} 文字を選択",
                            self.value[self.selected.clone()].chars().count()
                        )
                    })),
            )
            .when(self.syntax.is_some(), |d| {
                d.child(
                    div()
                        .px_2()
                        .max_h(px(56.))
                        .overflow_hidden()
                        .text_color(rgb(0xac2435))
                        .child(self.syntax.clone().unwrap_or_default()),
                )
            })
            .children(
                self.error
                    .as_ref()
                    .map(|e| div().text_color(rgb(INK)).child(e.clone())),
            )
    }
}

// Color common one-line tokens. The Lua compiler is the authority on syntax.
fn highlight(text: &str, base: TextRun) -> Vec<TextRun> {
    let mut runs = Vec::new();
    let mut input = text;
    while !input.is_empty() {
        let first = input.chars().next().unwrap();
        let (len, color) = if input.starts_with("--") {
            (input.len(), MUTED)
        } else if first == '\'' || first == '"' {
            let mut escape = false;
            let mut n = input.len();
            for (i, c) in input.char_indices().skip(1) {
                if escape {
                    escape = false
                } else if c == '\\' {
                    escape = true
                } else if c == first {
                    n = i + 1;
                    break;
                }
            }
            (n, 0x198159)
        } else if first.is_ascii_alphanumeric() || first == '_' {
            let word = input
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .next()
                .unwrap();
            let color = match word {
                "and" | "break" | "do" | "else" | "elseif" | "end" | "false" | "for"
                | "function" | "goto" | "if" | "in" | "local" | "nil" | "not" | "or" | "repeat"
                | "return" | "then" | "true" | "until" | "while" => BLUE,
                "key" | "action" | "wait" => 0x893aad,
                _ if first.is_ascii_digit() => 0xa04410,
                _ => INK,
            };
            (word.len(), color)
        } else {
            (first.len_utf8(), INK)
        };
        runs.push(TextRun {
            len,
            color: rgb(color).into(),
            ..base.clone()
        });
        input = &input[len..];
    }
    if runs.is_empty() {
        runs.push(base)
    }
    runs
}

#[cfg(test)]
mod scroll_tests {
    use super::{reveal_offset, visible_lines};

    #[test]
    fn renders_only_visible_lines_with_overscan() {
        assert_eq!(visible_lines(0., 240., 1000), 0..27);
        assert_eq!(visible_lines(-2400., 240., 1000), 92..119);
        assert_eq!(visible_lines(-23976., 240., 1000), 982..1000);
        assert_eq!(visible_lines(-100000., 240., 3), 0..3);
        assert_eq!(visible_lines(0., 0., 3), 0..3);
    }

    #[test]
    fn keeps_visible_caret_stationary() {
        assert_eq!(reveal_offset(-200., 260., 262., 300., 900., 12.), -200.);
    }

    #[test]
    fn scrolls_only_as_far_as_needed() {
        assert_eq!(reveal_offset(-200., 500., 502., 300., 900., 12.), -214.);
        assert_eq!(reveal_offset(-200., 205., 207., 300., 900., 12.), -193.);
    }

    #[test]
    fn clamps_after_content_shrinks() {
        assert_eq!(reveal_offset(-600., 20., 22., 300., 0., 12.), 0.);
    }
}
