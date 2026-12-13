use super::*;
use crate::pdf::Glyph;
use std::rc::Rc;

pub struct PageImage {
    pub image: Arc<RenderImage>,
    pub size: Pt,
    pub glyphs: Vec<Glyph>,
    pub notes: Vec<(Pt, String)>,
}
impl PageImage {
    pub fn lines(&self, p: Pt, q: Pt) -> (String, Vec<Vec<Pt>>) {
        let nearest = |pt: Pt| {
            self.glyphs
                .iter()
                .enumerate()
                .filter(|(_, g)| g.b[1] > g.a[1])
                .min_by_key(|(_, g)| {
                    (((g.a[0] + g.b[0]) * 0.5 - pt[0]).hypot((g.a[1] + g.b[1]) - pt[1] * 2.)
                        * 100000.) as u32
                })
                .map(|(i, _)| i)
        };
        let (Some(i), Some(j)) = (nearest(p), nearest(q)) else {
            return Default::default();
        };
        let mut lines: Vec<Vec<Pt>> = vec![];
        let mut text = String::new();
        for g in &self.glyphs[i.min(j)..=i.max(j)] {
            text.push(g.ch);
            if g.ch.is_whitespace() || g.b[1] <= g.a[1] {
                continue;
            }
            if let Some(prev) = lines.last_mut().filter(|prev| {
                g.a[1] < prev[1][1] && g.b[1] > prev[0][1] && g.a[0] + 0.02 >= prev[0][0]
            }) {
                for k in 0..2 {
                    prev[0][k] = prev[0][k].min(g.a[k]);
                    prev[1][k] = prev[1][k].max(g.b[k]);
                }
            } else {
                lines.push(vec![g.a, g.b]);
            }
        }
        (text, lines)
    }
}

fn rotate([x, y]: Pt, r: u8) -> Pt {
    match r % 4 {
        1 => [1. - y, x],
        2 => [1. - x, 1. - y],
        3 => [y, 1. - x],
        _ => [x, y],
    }
}
#[derive(Clone)]
pub struct Sheet {
    pub page: usize,
    pub rect: Bounds<Pixels>,
    pub rotation: u8,
    pub raster: Rc<PageImage>,
}
impl Sheet {
    fn pos(&self, pt: Pt) -> Point<Pixels> {
        let p = rotate(pt, self.rotation);
        self.rect.origin + point(self.rect.size.width * p[0], self.rect.size.height * p[1])
    }
    pub fn local(&self, pt: Point<Pixels>) -> Pt {
        let v = pt - self.rect.origin;
        rotate(
            [
                (v.x / self.rect.size.width).clamp(0., 1.),
                (v.y / self.rect.size.height).clamp(0., 1.),
            ],
            4 - self.rotation,
        )
    }
    fn paint_mark(&self, m: &Mark, window: &mut Window) {
        let (a, b) = m.bounds();
        let p = self.pos(a);
        let q = self.pos(b);
        let tl = point(p.x.min(q.x), p.y.min(q.y));
        let br = point(p.x.max(q.x), p.y.max(q.y));
        let width = px((m.width * f32::from(self.rect.size.width) / 610.).max(1.));
        let mut path = PathBuilder::stroke(width);
        match m.tool {
            Tool::Select | Tool::Highlight => {
                window.paint_quad(fill(
                    Bounds::from_corners(tl, br),
                    rgba((m.color << 8) | 90),
                ));
                return;
            }
            Tool::Underline => {
                path.move_to(self.pos([a[0], b[1]]));
                path.line_to(q);
            }
            Tool::Note => {
                window.paint_quad(
                    fill(Bounds::new(p, size(px(20.), px(20.))), rgb(m.color)).corner_radii(px(3.)),
                );
                return;
            }
            Tool::Rect => {
                path.move_to(tl);
                path.line_to(point(br.x, tl.y));
                path.line_to(br);
                path.line_to(point(tl.x, br.y));
                path.close();
            }
            Tool::Oval => {
                for i in 0..=64 {
                    let t = i as f32 * std::f32::consts::TAU / 64.;
                    let pt = self.pos([
                        a[0] + (b[0] - a[0]) * (1. + t.cos()) * 0.5,
                        a[1] + (b[1] - a[1]) * (1. + t.sin()) * 0.5,
                    ]);
                    if i == 0 {
                        path.move_to(pt)
                    } else {
                        path.line_to(pt)
                    }
                }
            }
            Tool::Ink => {
                path.move_to(self.pos(m.points[0]));
                for pt in &m.points[1..] {
                    path.line_to(self.pos(*pt));
                }
            }
            Tool::Erase => return,
        }
        if let Ok(path) = path.build() {
            window.paint_path(path, rgb(m.color));
        }
    }
}

impl Reader {
    pub fn key(&self, id: Id, page: usize) -> Key {
        let t = self.state.tab(id);
        Key {
            path: t.path.clone(),
            page,
            width: if t.pos.zoom > 1.3 { 2200 } else { 1440 },
            rotation: t.pos.rotation,
        }
    }
    pub fn schedule(&mut self) {
        let mut wanted = vec![];
        for delta in 0..3 {
            for id in self.state.visible() {
                let t = self.state.tab(id);
                if self.errors.contains_key(&t.path) {
                    continue;
                }
                let n = t.pos.page + delta;
                if delta != 0 && self.info.get(&t.path).is_none_or(|(len, _)| n >= *len) {
                    continue;
                }
                let key = self.key(id, n);
                if !self.cache.contains_key(&key) && !wanted.contains(&key) {
                    wanted.push(key)
                }
            }
        }
        if wanted != self.requested {
            self.requested = wanted.clone();
            let _ = self.worker.tx.send(Job::Show(wanted));
        }
    }
    pub fn sheets(&self, id: Id, area: Bounds<Pixels>) -> Vec<Sheet> {
        let t = self.state.tab(id);
        let pos = t.pos;
        let mut sheets = vec![];
        let mut y = area.origin.y + px(16.);
        for n in pos.page..pos.page + 3 {
            let key = self.key(id, n);
            let Some(data) = self.cache.get(&key).or_else(|| {
                self.cache.get(&Key {
                    width: if key.width == 1440 { 2200 } else { 1440 },
                    ..key.clone()
                })
            }) else {
                break;
            };
            let ratio = data.size[1] / data.size[0];
            let mut w = (area.size.width - px(36.)).max(px(60.)) * pos.zoom;
            if pos.fit_page {
                w = w.min((area.size.height - px(32.)).max(px(60.)) / ratio);
            }
            let h = w * ratio;
            if n == pos.page {
                y -= (h + px(16.)) * pos.offset;
            }
            let x = area.origin.x + (area.size.width - w) * 0.5
                - (w - area.size.width).max(px(0.)) * pos.pan;
            let rect = Bounds::new(point(x, y), size(w, h));
            sheets.push(Sheet {
                page: n,
                rect,
                rotation: pos.rotation,
                raster: data.clone(),
            });
            y += h + px(16.);
            if y >= area.bottom() {
                break;
            }
        }
        sheets
    }
    pub fn scroll(&mut self, id: Id, dy: f32, dx: f32) {
        let area = self.rects[&id].get();
        let sheet = self.sheets(id, area);
        let Some(first) = sheet.first() else { return };
        let height = f32::from(first.rect.size.height) + 16.;
        let width = f32::from(first.rect.size.width - area.size.width);
        let count = self.info[&self.state.tab(id).path].0;
        let pos = &mut self.state.tab_mut(id).pos;
        if width > 0. {
            pos.pan = (pos.pan + dx / width).clamp(-0.5, 0.5);
        }
        pos.offset += dy / height;
        if pos.offset < 0. && pos.page > 0 {
            pos.page -= 1;
            pos.offset += 1.;
        }
        if pos.offset >= 1. && pos.page + 1 < count {
            pos.page += 1;
            pos.offset -= 1.;
        }
        let max = if pos.page + 1 == count {
            (1. - (f32::from(area.size.height) - 16.) / height).clamp(0., 0.999)
        } else {
            0.999
        };
        pos.offset = pos.offset.clamp(0., max);
    }
    pub fn press(&mut self, id: Id, pt: Point<Pixels>) {
        self.state.select(id);
        self.selection = None;
        let Some(sheet) = self
            .sheets(id, self.rects[&id].get())
            .into_iter()
            .find(|p| p.rect.contains(&pt))
        else {
            return;
        };
        let p = sheet.local(pt);
        let path = self.state.tab(id).path.clone();
        let mark = Mark {
            tool: self.tool,
            page: sheet.page,
            color: if self.tool == Tool::Select {
                0x5393eb
            } else {
                COLORS[self.color]
            },
            width: self.stroke,
            points: vec![p],
            text: String::new(),
        };
        let hit = self.state.drafts.get(&path).and_then(|d| {
            d.marks
                .iter()
                .rposition(|m| m.page == sheet.page && m.hit(p))
        });
        match self.tool {
            Tool::Erase => {
                if let Some(i) = hit {
                    self.edit(id, |v| {
                        v.remove(i);
                    });
                }
            }
            Tool::Note => self.input = Some((Input::Note(id, mark), String::new())),
            _ => {
                if self.tool == Tool::Select {
                    if let Some(i) = hit {
                        let m = &self.state.drafts[&path].marks[i];
                        if m.tool == Tool::Note {
                            self.status = m.text.clone();
                            return;
                        }
                    }
                    if let Some((_, text)) = sheet
                        .raster
                        .notes
                        .iter()
                        .find(|(q, _)| (q[0] - p[0]).hypot(q[1] - p[1]) < 0.045)
                    {
                        self.status = text.clone();
                        return;
                    }
                }
                self.drawing = Some((id, sheet, mark));
            }
        }
    }
    pub fn motion(&mut self, pt: Point<Pixels>) {
        if let Some((_, sheet, m)) = &mut self.drawing {
            let p = sheet.local(pt);
            if m.tool != Tool::Ink {
                m.points.truncate(1);
            }
            if m.points.last() != Some(&p) {
                m.points.push(p);
            }
        }
    }
    pub fn finish(&mut self) {
        let Some((id, sheet, m)) = self.drawing.take() else {
            return;
        };
        if m.points.len() < 2 {
            return;
        }
        let tool = m.tool;
        if matches!(tool, Tool::Select | Tool::Highlight | Tool::Underline) {
            let (text, lines) = sheet.raster.lines(m.points[0], m.points[1]);
            if lines.is_empty() {
                self.status = "No selectable text here".into();
                return;
            }
            let marks = lines
                .into_iter()
                .map(|points| Mark {
                    points,
                    ..m.clone()
                })
                .collect::<Vec<_>>();
            if tool == Tool::Select {
                self.selection = Some((id, text, marks));
            } else {
                self.edit(id, |v| v.extend(marks));
            }
        } else {
            self.edit(id, |v| v.push(m))
        }
    }
    pub fn pane(&mut self, id: Id, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.state.tab(id);
        let path = t.path.clone();
        let slot = self.rects.entry(id).or_default().clone();
        let area = slot.get();
        let pages = self.sheets(id, area);
        let mut marks = self
            .state
            .drafts
            .get(&path)
            .map(|d| d.marks.clone())
            .unwrap_or_default();
        if let Some((selected, _, lines)) = &self.selection
            && *selected == id
        {
            marks.extend(lines.clone());
        }
        if let Some((active, _, mark)) = &self.drawing
            && *active == id
        {
            marks.push(mark.clone());
        }
        let entity = cx.weak_entity();
        let mut pane = div()
            .id(("pane", id))
            .size_full()
            .min_w_0()
            .overflow_hidden()
            .relative()
            .bg(rgb(self.palette.canvas))
            .flex()
            .items_center()
            .justify_center()
            .on_scroll(cx.listener(move |this, e: &ScrollEvent, _, cx| {
                let d = e.delta.pixel_delta(px(36.));
                if e.modifiers.control || e.modifiers.platform {
                    this.zoom(id, if d.y > px(0.) { 1.1 } else { 1. / 1.1 });
                } else {
                    this.scroll(id, -f32::from(d.y), -f32::from(d.x));
                }
                this.persist_later(cx);
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                    this.press(id, e.position);
                    this.sync(cx);
                }),
            );
        if let Some(err) = self.errors.get(&path) {
            return pane.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .items_center()
                    .max_w(px(380.))
                    .child(err.clone())
                    .child(self.button("history", "Retry", false, cx, move |s, _| {
                        s.errors.remove(&path);
                        let _ = s.worker.tx.send(Job::Reload(path.clone()));
                        s.requested.clear();
                    })),
            );
        }
        if pages.is_empty() {
            pane = pane.child(
                div()
                    .text_color(rgb(self.palette.muted))
                    .child("Opening page…"),
            );
        }
        pane.child(
            canvas(
                move |bounds, window, _| {
                    if slot.replace(bounds) != bounds {
                        window.on_next_frame(move |_, cx| {
                            let _ = entity.update(cx, |_, cx| cx.notify());
                        });
                    }
                },
                move |bounds, _, window, _| {
                    window.with_content_mask(Some(ContentMask { bounds }), |window| {
                        for sheet in pages {
                            let r = sheet.rect;
                            window.paint_quad(fill(r, white()));
                            let _ = window.paint_image(
                                r,
                                r,
                                Corners::default(),
                                sheet.raster.image.clone(),
                                0,
                                false,
                            );
                            for m in marks.iter().filter(|m| m.page == sheet.page) {
                                sheet.paint_mark(m, window);
                            }
                        }
                    });
                },
            )
            .absolute()
            .inset_0()
            .size_full(),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::{Arc, Glyph, PageImage, RenderImage, rotate};
    #[test]
    fn rotation_roundtrip() {
        for turn in 0..4 {
            let p = [0.21, 0.63];
            let result = rotate(rotate(p, turn), 4 - turn);
            for axis in 0..2 {
                assert!((p[axis] - result[axis]).abs() < 0.0001);
            }
        }
    }
    #[test]
    fn reverse_selection_wraps_lines() {
        let glyphs = "abcd"
            .chars()
            .enumerate()
            .map(|(i, ch)| {
                let x = 0.10 + (i % 2) as f32 * 0.02;
                let y = 0.10 + (i / 2) as f32 * 0.08;
                Glyph {
                    ch,
                    a: [x, y],
                    b: [x + 0.019, y + 0.03],
                }
            })
            .collect();
        let page = PageImage {
            image: Arc::new(RenderImage::new([image::Frame::new(
                image::RgbaImage::new(2, 2),
            )])),
            size: [2., 2.],
            glyphs,
            notes: vec![],
        };
        let (text, lines) = page.lines([0.13, 0.20], [0.11, 0.11]);
        assert_eq!(text, "abcd");
        assert_eq!(lines.len(), 2);
    }
}
