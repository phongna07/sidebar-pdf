//! A single-line text field that edits like a browser input: a caret that moves with the
//! arrow keys, mouse and keyboard selection, clipboard shortcuts and IME composition.
use super::*;
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

/// The text and editing state of the open input.
#[derive(Default)]
pub struct Field {
    pub text: String,
    /// The selected byte range; empty when only the caret shows.
    selected: Range<usize>,
    /// Whether the caret sits at the start of the selection rather than its end.
    reversed: bool,
    /// Text an IME is still composing.
    marked: Option<Range<usize>>,
    /// Where the text was last painted, for mapping mouse positions to offsets.
    layout: Option<ShapedLine>,
    bounds: Option<Bounds<Pixels>>,
    /// How far the text is scrolled left to keep the caret in view.
    scroll: Pixels,
    /// Whether a mouse drag is extending the selection.
    selecting: bool,
}

impl Field {
    /// A field holding `text`, all of it selected so typing replaces it.
    pub fn filled(text: String) -> Self {
        Self {
            selected: 0..text.len(),
            text,
            ..Default::default()
        }
    }
    fn caret(&self) -> usize {
        if self.reversed {
            self.selected.start
        } else {
            self.selected.end
        }
    }
    fn move_to(&mut self, offset: usize) {
        self.selected = offset..offset;
        self.reversed = false;
    }
    fn select_to(&mut self, offset: usize) {
        if self.reversed {
            self.selected.start = offset
        } else {
            self.selected.end = offset
        }
        if self.selected.end < self.selected.start {
            self.reversed = !self.reversed;
            self.selected = self.selected.end..self.selected.start;
        }
    }
    fn select(&mut self, range: Range<usize>) {
        self.selected = range;
        self.reversed = false;
    }
    fn replace(&mut self, range: Range<usize>, text: &str) {
        self.text.replace_range(range.clone(), text);
        self.move_to(range.start + text.len());
        self.marked = None;
    }
    fn selection(&self) -> &str {
        &self.text[self.selected.clone()]
    }
    fn prev_char(&self, offset: usize) -> usize {
        self.text
            .grapheme_indices(true)
            .rev()
            .find_map(|(i, _)| (i < offset).then_some(i))
            .unwrap_or(0)
    }
    fn next_char(&self, offset: usize) -> usize {
        self.text
            .grapheme_indices(true)
            .find_map(|(i, _)| (i > offset).then_some(i))
            .unwrap_or(self.text.len())
    }
    /// The start of the word before `offset`, as Ctrl+Left moves.
    fn prev_word(&self, offset: usize) -> usize {
        self.text
            .split_word_bound_indices()
            .filter(|(i, w)| *i < offset && !w.trim().is_empty())
            .last()
            .map_or(0, |(i, _)| i)
    }
    /// The start of the word after `offset`, as Ctrl+Right moves on Windows.
    fn next_word(&self, offset: usize) -> usize {
        let mut words = self
            .text
            .split_word_bound_indices()
            .skip_while(|(i, w)| i + w.len() <= offset);
        // Leave the word the caret is in, then any spaces after it.
        let mut end = self.text.len();
        if let Some((i, w)) = words.next() {
            end = i + w.len();
        }
        for (i, w) in words {
            if !w.trim().is_empty() {
                return i;
            }
            end = i + w.len();
        }
        end
    }
    /// The word, run of spaces or symbol under `offset`, for a double click.
    fn word_at(&self, offset: usize) -> Range<usize> {
        self.text
            .split_word_bound_indices()
            .map(|(i, w)| i..i + w.len())
            .find(|r| r.contains(&offset))
            .or_else(|| {
                self.text
                    .split_word_bound_indices()
                    .last()
                    .map(|(i, w)| i..i + w.len())
            })
            .unwrap_or(0..0)
    }
    fn index_at(&self, position: Point<Pixels>) -> usize {
        let (Some(bounds), Some(line)) = (self.bounds, &self.layout) else {
            return 0;
        };
        if line.text != self.text.as_str() {
            return self.caret();
        }
        line.closest_index_for_x(position.x - bounds.left() + self.scroll)
    }

    fn to_utf16(&self, offset: usize) -> usize {
        self.text[..offset.min(self.text.len())]
            .chars()
            .map(char::len_utf16)
            .sum()
    }
    fn from_utf16(&self, offset: usize) -> usize {
        let mut units = 0;
        for (i, ch) in self.text.char_indices() {
            if units >= offset {
                return i;
            }
            units += ch.len_utf16();
        }
        self.text.len()
    }
    fn range_to_utf16(&self, r: &Range<usize>) -> Range<usize> {
        self.to_utf16(r.start)..self.to_utf16(r.end)
    }
    fn range_from_utf16(&self, r: &Range<usize>) -> Range<usize> {
        self.from_utf16(r.start)..self.from_utf16(r.end)
    }
}

impl Reader {
    fn field(&mut self) -> Option<&mut Field> {
        self.input.as_mut().map(|(_, f)| f)
    }
    /// Applies an editing key to the open input. Returns false for keys that type a
    /// character, which reach the field through the platform's text input instead.
    pub fn field_key(&mut self, k: &Keystroke, cx: &mut Context<Self>) -> bool {
        let Some(f) = self.field() else {
            return false;
        };
        let m = k.modifiers;
        // AltGr arrives as Ctrl+Alt and types characters on many layouts.
        let ctrl = (m.control || m.platform) && !m.alt;
        let shift = m.shift;
        let caret = f.caret();
        let go = |f: &mut Field, to: usize| {
            if shift {
                f.select_to(to)
            } else {
                f.move_to(to)
            }
        };
        match k.key.as_str() {
            "left" => {
                let to = if ctrl {
                    f.prev_word(caret)
                } else if !shift && !f.selected.is_empty() {
                    f.selected.start
                } else {
                    f.prev_char(caret)
                };
                go(f, to)
            }
            "right" => {
                let to = if ctrl {
                    f.next_word(caret)
                } else if !shift && !f.selected.is_empty() {
                    f.selected.end
                } else {
                    f.next_char(caret)
                };
                go(f, to)
            }
            "home" | "up" => go(f, 0),
            "end" | "down" => {
                let len = f.text.len();
                go(f, len)
            }
            "backspace" | "delete" => {
                if f.selected.is_empty() {
                    let to = match (k.key == "delete", ctrl) {
                        (false, false) => f.prev_char(caret),
                        (false, true) => f.prev_word(caret),
                        (true, false) => f.next_char(caret),
                        (true, true) => f.next_word(caret),
                    };
                    f.select_to(to);
                }
                if shift && k.key == "delete" && !f.selected.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(f.selection().into()));
                }
                let range = f.selected.clone();
                f.replace(range, "");
            }
            "a" if ctrl => {
                f.move_to(0);
                let len = f.text.len();
                f.select_to(len);
            }
            "c" | "x" | "insert" if ctrl => {
                if !f.selected.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(f.selection().into()));
                    if k.key == "x" {
                        let range = f.selected.clone();
                        f.replace(range, "");
                    }
                }
            }
            "v" if ctrl => paste(f, cx),
            "insert" if shift => paste(f, cx),
            // Other shortcuts do nothing while typing.
            _ if ctrl => {}
            _ => return false,
        }
        cx.notify();
        true
    }
    /// Places the caret where the field was clicked: a double click selects a word and a
    /// triple click everything.
    pub fn field_mouse_down(&mut self, e: &MouseDownEvent, cx: &mut Context<Self>) {
        let Some(f) = self.field() else {
            return;
        };
        let at = f.index_at(e.position);
        match e.click_count {
            2 => f.select(f.word_at(at)),
            n if n >= 3 => f.select(0..f.text.len()),
            _ if e.modifiers.shift => f.select_to(at),
            _ => f.move_to(at),
        }
        f.selecting = e.click_count == 1;
        cx.notify();
    }
}

fn paste(f: &mut Field, cx: &mut Context<Reader>) {
    if let Some(text) = cx.read_from_clipboard().and_then(|i| i.text()) {
        let range = f.selected.clone();
        f.replace(range, &text.replace(['\r', '\n'], " "));
    }
}

impl EntityInputHandler for Reader {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let f = self.field()?;
        let range = f.range_from_utf16(&range);
        adjusted.replace(f.range_to_utf16(&range));
        Some(f.text[range].to_owned())
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let f = self.field()?;
        Some(UTF16Selection {
            range: f.range_to_utf16(&f.selected),
            reversed: f.reversed,
        })
    }
    fn set_selected_text_range(
        &mut self,
        range: Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(f) = self.field() {
            f.select(f.range_from_utf16(&range));
            cx.notify();
        }
    }
    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.field()?.text.encode_utf16().count())
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let (_, f) = self.input.as_ref()?;
        f.marked.as_ref().map(|r| f.range_to_utf16(r))
    }
    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(f) = self.field() {
            f.marked = None;
            cx.notify();
        }
    }
    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(f) = self.field() else {
            return;
        };
        let range = range
            .map(|r| f.range_from_utf16(&r))
            .or(f.marked.clone())
            .unwrap_or(f.selected.clone());
        f.replace(range, text);
        cx.notify();
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(f) = self.field() else {
            return;
        };
        let range = range
            .map(|r| f.range_from_utf16(&r))
            .or(f.marked.clone())
            .unwrap_or(f.selected.clone());
        f.text.replace_range(range.clone(), text);
        f.marked = (!text.is_empty()).then(|| range.start..range.start + text.len());
        let start = f.to_utf16(range.start);
        let len = text.encode_utf16().count();
        let selected = match selected {
            Some(s) => f.range_from_utf16(&(start + s.start.min(len)..start + s.end.min(len))),
            None => range.start + text.len()..range.start + text.len(),
        };
        f.select(selected);
        cx.notify();
    }
    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let f = self.field()?;
        let line = f.layout.as_ref()?;
        if line.text != f.text.as_str() {
            return None;
        }
        let range = f.range_from_utf16(&range);
        let left = bounds.left() - f.scroll;
        Some(Bounds::from_corners(
            point(left + line.x_for_index(range.start), bounds.top()),
            point(left + line.x_for_index(range.end), bounds.bottom()),
        ))
    }
    fn character_index_for_point(
        &mut self,
        p: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let f = self.field()?;
        f.bounds?.localize(&p)?;
        let at = f.index_at(p);
        Some(f.to_utf16(at))
    }
}

/// Paints the open input's text, selection and caret, and receives its typed text.
pub struct FieldText {
    pub view: Entity<Reader>,
    pub caret: Hsla,
    pub highlight: Hsla,
}

pub struct FieldPaint {
    line: ShapedLine,
    scroll: Pixels,
    selection: Option<PaintQuad>,
    caret: Option<PaintQuad>,
}

impl Element for FieldText {
    type RequestLayoutState = ();
    type PrepaintState = FieldPaint;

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
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> FieldPaint {
        let style = window.text_style();
        let empty = Field::default();
        let f = self.view.read(cx).input.as_ref().map_or(&empty, |(_, f)| f);
        let run = TextRun {
            len: f.text.len(),
            font: style.font(),
            color: style.color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let runs = match &f.marked {
            Some(m) => [
                TextRun {
                    len: m.start,
                    ..run.clone()
                },
                TextRun {
                    len: m.len(),
                    underline: Some(UnderlineStyle {
                        color: Some(run.color),
                        thickness: px(1.),
                        wavy: false,
                    }),
                    ..run.clone()
                },
                TextRun {
                    len: f.text.len() - m.end,
                    ..run
                },
            ]
            .into_iter()
            .filter(|r| r.len > 0)
            .collect(),
            None => vec![run],
        };
        let size = style.font_size.to_pixels(window.rem_size());
        let line = window
            .text_system()
            .shape_line(f.text.clone().into(), size, &runs, None);

        // Scroll just enough to keep the caret inside the field.
        let caret = line.x_for_index(f.caret());
        let width = bounds.size.width - px(1.5);
        let mut scroll = f.scroll;
        if caret - scroll > width {
            scroll = caret - width;
        }
        if caret < scroll {
            scroll = caret;
        }
        scroll = scroll.min(line.width - width).max(px(0.));

        let left = bounds.left() - scroll;
        let selection = (!f.selected.is_empty()).then(|| {
            fill(
                Bounds::from_corners(
                    point(left + line.x_for_index(f.selected.start), bounds.top()),
                    point(left + line.x_for_index(f.selected.end), bounds.bottom()),
                ),
                self.highlight,
            )
        });
        let caret = f.selected.is_empty().then(|| {
            fill(
                Bounds::new(point(left + caret, bounds.top()), size_of(bounds)),
                self.caret,
            )
        });
        FieldPaint {
            line,
            scroll,
            selection,
            caret,
        }
    }
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        state: &mut FieldPaint,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus = self.view.read(cx).focus.clone();
        window.handle_input(
            &focus,
            ElementInputHandler::new(bounds, self.view.clone()),
            cx,
        );
        let line_height = window.line_height();
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            if let Some(q) = state.selection.take() {
                window.paint_quad(q)
            }
            let origin = point(bounds.left() - state.scroll, bounds.top());
            let _ = state
                .line
                .paint(origin, line_height, TextAlign::Left, None, window, cx);
            if focus.is_focused(window)
                && let Some(q) = state.caret.take()
            {
                window.paint_quad(q)
            }
        });
        // A drag that started in the field keeps selecting wherever the mouse goes.
        let view = self.view.clone();
        window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
            if phase == DispatchPhase::Bubble {
                view.update(cx, |s, cx| {
                    if let Some(f) = s.field()
                        && f.selecting
                    {
                        let at = f.index_at(e.position);
                        f.select_to(at);
                        cx.notify()
                    }
                })
            }
        });
        let view = self.view.clone();
        window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
            if phase == DispatchPhase::Capture && e.button == MouseButton::Left {
                view.update(cx, |s, _| {
                    if let Some(f) = s.field() {
                        f.selecting = false
                    }
                })
            }
        });
        let line = std::mem::take(&mut state.line);
        let scroll = state.scroll;
        self.view.update(cx, |s, _| {
            if let Some(f) = s.field() {
                f.layout = Some(line);
                f.bounds = Some(bounds);
                f.scroll = scroll;
            }
        });
    }
}

/// The caret's size: thin and as tall as the line.
fn size_of(bounds: Bounds<Pixels>) -> Size<Pixels> {
    size(px(1.5), bounds.size.height)
}

#[cfg(test)]
mod tests {
    use super::Field;

    fn field(text: &str) -> Field {
        Field {
            text: text.into(),
            ..Default::default()
        }
    }

    #[test]
    fn words_move_like_windows() {
        let f = field("open the  file.pdf");
        assert_eq!(f.next_word(0), 5);
        assert_eq!(f.next_word(5), 10);
        assert_eq!(f.prev_word(10), 5);
        assert_eq!(f.prev_word(7), 5);
        assert_eq!(f.prev_word(5), 0);
        assert_eq!(f.next_word(18), 18);
        assert_eq!(f.word_at(6), 5..8);
    }

    #[test]
    fn selection_extends_both_ways() {
        let mut f = field("hello");
        f.move_to(3);
        f.select_to(1);
        assert_eq!((f.selected.clone(), f.caret()), (1..3, 1));
        f.select_to(5);
        assert_eq!((f.selected.clone(), f.caret()), (3..5, 5));
        f.replace(f.selected.clone(), "p!");
        assert_eq!((f.text.as_str(), f.caret()), ("help!", 5));
    }

    #[test]
    fn utf16_offsets_round_trip() {
        let f = field("e🙂漢");
        assert_eq!(f.to_utf16(5), 3);
        assert_eq!(f.from_utf16(3), 5);
        assert_eq!(f.from_utf16(99), 8);
    }
}
