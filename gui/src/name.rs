use super::{BLUE, INK, WHITE, rgb};
use gpui::{prelude::*, *};
use std::ops::Range;

pub struct NameField {
    focus: FocusHandle,
    value: String,
    selected: Range<usize>,
    marked: Option<Range<usize>>,
    layout: Option<ShapedLine>,
    bounds: Option<Bounds<Pixels>>,
    limit: usize,
    anchor: Option<usize>,
    reversed: bool,
    scroll: Pixels,
    dragging: bool,
}
impl NameField {
    pub fn new(text: String, win: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::input(text, 32, win, cx)
    }
    pub fn input(text: String, limit: usize, win: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        let end = text.len();
        let field = Self {
            focus,
            value: text,
            selected: 0..end,
            marked: None,
            layout: None,
            bounds: None,
            limit,
            anchor: None,
            reversed: false,
            scroll: px(0.),
            dragging: false,
        };
        field.focus(win);
        field
    }
    pub fn focus(&self, win: &mut Window) {
        self.focus.focus(win);
    }
    pub fn focused(&self, w: &Window) -> bool {
        self.focus.is_focused(w)
    }
    fn index_at(&self, x: Pixels) -> usize {
        match (self.bounds, self.layout.as_ref()) {
            (Some(bounds), Some(line)) => line.closest_index_for_x(x - bounds.left()),
            _ => self.value.len(),
        }
    }
    pub fn text(&self) -> String {
        self.value.clone()
    }
    fn byte_at(&self, utf16: usize) -> usize {
        let mut count = 0;
        for (i, c) in self.value.char_indices() {
            if count + c.len_utf16() > utf16 {
                return i;
            }
            count += c.len_utf16();
        }
        self.value.len()
    }
    fn utf16_at(&self, byte: usize) -> usize {
        self.value[..byte].encode_utf16().count()
    }
    fn bytes(&self, range: Range<usize>) -> Range<usize> {
        self.byte_at(range.start)..self.byte_at(range.end)
    }
    fn replace(&mut self, range: Range<usize>, text: &str) {
        let clean: String = text.chars().filter(|c| !c.is_control()).collect();
        let remaining = self.limit.saturating_sub(
            self.value[..range.start].chars().count() + self.value[range.end..].chars().count(),
        );
        let clean: String = clean.chars().take(remaining).collect();
        self.value.replace_range(range.clone(), &clean);
        let end = range.start + clean.len();
        self.selected = end..end;
        self.marked = None;
        self.reversed = false;
        self.anchor = None;
        self.layout = None;
        self.bounds = None;
    }
    fn key(&mut self, e: &KeyDownEvent, win: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        let ctrl = k.modifiers.control || k.modifiers.platform;
        let key = k.key.as_str();
        if ctrl {
            match key {
                "a" => {
                    self.selected = 0..self.value.len();
                    self.anchor = Some(0);
                    self.reversed = false;
                }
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
                    if let Some(text) = cx.read_from_clipboard().and_then(|i| i.text()) {
                        self.replace(self.selected.clone(), &text);
                    }
                }
                _ => return,
            }
        } else {
            match key {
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
                "left" | "right" | "home" | "end" => {
                    let cursor = if self.reversed {
                        self.selected.start
                    } else {
                        self.selected.end
                    };
                    let p = match key {
                        "home" => 0,
                        "end" => self.value.len(),
                        "left" if !self.selected.is_empty() && !k.modifiers.shift => {
                            self.selected.start
                        }
                        "right" if !self.selected.is_empty() && !k.modifiers.shift => {
                            self.selected.end
                        }
                        "left" => self.value[..cursor]
                            .char_indices()
                            .next_back()
                            .map_or(0, |(i, _)| i),
                        _ => self.value[cursor..]
                            .chars()
                            .next()
                            .map_or(cursor, |c| cursor + c.len_utf8()),
                    };
                    if k.modifiers.shift {
                        let anchor = *self.anchor.get_or_insert(cursor);
                        self.selected = anchor.min(p)..anchor.max(p);
                        self.reversed = p < anchor;
                    } else {
                        self.selected = p..p;
                        self.anchor = None;
                        self.reversed = false;
                    }
                }
                "enter" | "escape" | "tab" => return,
                _ => return,
            }
        }
        cx.stop_propagation();
        cx.notify();
        let _ = win;
    }
}
impl EntityInputHandler for NameField {
    fn text_for_range(
        &mut self,
        r: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let b = self.bytes(r);
        *actual = Some(self.utf16_at(b.start)..self.utf16_at(b.end));
        Some(self.value[b].to_owned())
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.utf16_at(self.selected.start)..self.utf16_at(self.selected.end),
            reversed: self.reversed,
        })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked
            .as_ref()
            .map(|r| self.utf16_at(r.start)..self.utf16_at(r.end))
    }
    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        cx.notify();
    }
    fn replace_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = r
            .map(|r| self.bytes(r))
            .or(self.marked.clone())
            .unwrap_or(self.selected.clone());
        self.replace(range, text);
        cx.notify();
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        text: &str,
        selection: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = r
            .map(|r| self.bytes(r))
            .or(self.marked.clone())
            .unwrap_or(self.selected.clone());
        let start = range.start;
        self.replace(range, text);
        let end = self.selected.end;
        self.marked = (end > start).then_some(start..end);
        if let Some(s) = selection {
            let base = self.utf16_at(start);
            let max = self.utf16_at(end);
            self.selected =
                self.byte_at((base + s.start).min(max))..self.byte_at((base + s.end).min(max));
        }
        cx.notify();
    }
    fn bounds_for_range(
        &mut self,
        r: Range<usize>,
        _bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let line = self.layout.as_ref()?;
        let bounds = self.bounds?;
        let b = self.bytes(r);
        Some(Bounds::from_corners(
            point(bounds.left() + line.x_for_index(b.start), bounds.top()),
            point(bounds.left() + line.x_for_index(b.end), bounds.bottom()),
        ))
    }
    fn character_index_for_point(
        &mut self,
        p: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let bounds = self.bounds?;
        let local = bounds.localize(&p)?;
        let index = self.layout.as_ref()?.index_for_x(local.x)?;
        Some(self.utf16_at(index))
    }
}
struct NameLine(Entity<NameField>);
impl IntoElement for NameLine {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}
impl Element for NameLine {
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
        _: Option<&InspectorElementId>,
        win: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = win.line_height().into();
        (win.request_layout(style, [], cx), ())
    }
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        win: &mut Window,
        cx: &mut App,
    ) -> ShapedLine {
        let field = self.0.read(cx);
        let style = win.text_style();
        let run = TextRun {
            len: field.value.len(),
            font: style.font(),
            color: rgb(INK).into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let runs = if let Some(m) = &field.marked {
            vec![
                TextRun {
                    len: m.start,
                    ..run.clone()
                },
                TextRun {
                    len: m.end - m.start,
                    underline: Some(UnderlineStyle {
                        color: Some(run.color),
                        thickness: px(1.),
                        wavy: false,
                    }),
                    ..run.clone()
                },
                TextRun {
                    len: field.value.len() - m.end,
                    ..run
                },
            ]
        } else {
            vec![run]
        };
        win.text_system().shape_line(
            field.value.clone().into(),
            style.font_size.to_pixels(win.rem_size()),
            &runs,
            None,
        )
    }
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        line: &mut ShapedLine,
        win: &mut Window,
        cx: &mut App,
    ) {
        let field = self.0.read(cx);
        let focus = field.focus.clone();
        win.handle_input(&focus, ElementInputHandler::new(bounds, self.0.clone()), cx);
        let cursor = if field.reversed {
            field.selected.start
        } else {
            field.selected.end
        };
        let cursor_x = line.x_for_index(cursor);
        let mut scroll = field.scroll;
        if cursor_x < scroll {
            scroll = cursor_x;
        } else if cursor_x - scroll > bounds.size.width - px(3.) {
            scroll = cursor_x - bounds.size.width + px(3.);
        }
        let bounds = Bounds::new(point(bounds.left() - scroll, bounds.top()), bounds.size);
        if focus.is_focused(win) && !field.selected.is_empty() {
            win.paint_quad(fill(
                Bounds::from_corners(
                    point(
                        bounds.left() + line.x_for_index(field.selected.start),
                        bounds.top(),
                    ),
                    point(
                        bounds.left() + line.x_for_index(field.selected.end),
                        bounds.bottom(),
                    ),
                ),
                rgba(0x5186ed55),
            ));
        } else if focus.is_focused(win) {
            win.paint_quad(fill(
                Bounds::new(
                    point(
                        bounds.left() + line.x_for_index(field.selected.end),
                        bounds.top(),
                    ),
                    size(px(2.), bounds.size.height),
                ),
                rgb(BLUE),
            ));
        }
        let _ = line.paint(bounds.origin, win.line_height(), win, cx);
        self.0.update(cx, |field, _| {
            field.layout = Some(line.clone());
            field.bounds = Some(bounds);
            field.scroll = scroll;
        });
    }
}
impl Render for NameField {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .track_focus(&self.focus)
            .cursor(CursorStyle::IBeam)
            .w_full()
            .px_3()
            .py_2()
            .border_1()
            .border_color(rgb(if self.focus.is_focused(win) {
                BLUE
            } else {
                super::LINE
            }))
            .bg(rgb(WHITE))
            .overflow_hidden()
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &MouseDownEvent, win, cx| {
                    let focused = s.focus.is_focused(win);
                    s.focus.focus(win);
                    if !focused {
                        s.selected = 0..s.value.len();
                        s.anchor = Some(0);
                        s.reversed = false;
                        s.dragging = false;
                    } else {
                        let p = s.index_at(e.position.x);
                        let anchor = if e.modifiers.shift {
                            s.anchor.unwrap_or(if s.reversed {
                                s.selected.end
                            } else {
                                s.selected.start
                            })
                        } else {
                            p
                        };
                        s.anchor = Some(anchor);
                        s.selected = anchor.min(p)..anchor.max(p);
                        s.reversed = p < anchor;
                        s.dragging = true;
                    }
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                if s.dragging
                    && let Some(anchor) = s.anchor
                {
                    let p = s.index_at(e.position.x);
                    s.selected = anchor.min(p)..anchor.max(p);
                    s.reversed = p < anchor;
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|s, _, _, _| s.dragging = false),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|s, _, _, _| s.dragging = false),
            )
            .child(NameLine(cx.entity()))
    }
}
