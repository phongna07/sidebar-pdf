use super::*;
use crate::{
    model::Position,
    pdf::{Glyph, Hit, Link, Target},
};
use std::{ops::Range, rc::Rc};
use unicode_segmentation::UnicodeSegmentation;

pub struct PageImage {
    pub image: Arc<RenderImage>,
    pub size: Pt,
    pub glyphs: Vec<Glyph>,
    pub notes: Vec<(Pt, String)>,
    pub links: Vec<Link>,
}
impl PageImage {
    fn link_at(&self, p: Pt) -> Option<&Link> {
        // A hair of slack so thin underlined links are still easy to hit.
        const SLACK: f32 = 0.002;
        self.links.iter().find(|l| {
            p[0] >= l.a[0] - SLACK
                && p[0] <= l.b[0] + SLACK
                && p[1] >= l.a[1] - SLACK
                && p[1] <= l.b[1] + SLACK
        })
    }

    fn nearest(&self, pt: Pt) -> Option<usize> {
        self.glyphs
            .iter()
            .enumerate()
            .filter(|(_, g)| g.selectable())
            .min_by_key(|(_, g)| {
                // A point inside a wide letter should beat a nearby narrow letter.
                let dx = (g.a[0] - pt[0]).max(pt[0] - g.b[0]).max(0.);
                let dy = (g.a[1] - pt[1]).max(pt[1] - g.b[1]).max(0.);
                (dx * dx + 4. * dy * dy).to_bits()
            })
            .map(|(i, _)| i)
    }

    fn line_at(&self, index: usize) -> Range<usize> {
        // PDFium may give us a visual line break without a newline character.
        let anchor = &self.glyphs[index];
        let same_line = |g: &Glyph| {
            !matches!(g.ch, '\r' | '\n')
                && (!g.selectable() || (g.a[1] < anchor.b[1] && g.b[1] > anchor.a[1]))
        };
        let mut line = index..index + 1;
        while line.start > 0 && same_line(&self.glyphs[line.start - 1]) {
            line.start -= 1;
        }
        while line.end < self.glyphs.len() && same_line(&self.glyphs[line.end]) {
            line.end += 1;
        }
        while line.start < index && self.glyphs[line.start].ch.is_whitespace() {
            line.start += 1;
        }
        while line.end > index + 1 && self.glyphs[line.end - 1].ch.is_whitespace() {
            line.end -= 1;
        }
        line
    }

    fn word_at(&self, index: usize, line: Range<usize>) -> Range<usize> {
        let text: String = self.glyphs[line.clone()].iter().map(|g| g.ch).collect();
        // Each glyph stores one Unicode scalar, not one UTF-8 byte.
        let mut start = line.start;
        for part in text.split_word_bounds() {
            let end = start + part.chars().count();
            if index < end {
                return start..end;
            }
            start = end;
        }
        index..index + 1
    }

    // Preview and commit the same glyph-aligned marks, even for a perfectly horizontal drag.
    fn drag_marks(&self, mark: Mark) -> (String, Vec<Mark>) {
        if !matches!(mark.tool, Tool::Select | Tool::Highlight | Tool::Underline) {
            return (String::new(), vec![mark]);
        }
        let &[p, q] = mark.points.as_slice() else {
            return Default::default();
        };
        let (Some(i), Some(j)) = (self.nearest(p), self.nearest(q)) else {
            return Default::default();
        };
        self.text_marks(&mark, i.min(j)..i.max(j) + 1)
    }

    fn text_marks(&self, mark: &Mark, range: Range<usize>) -> (String, Vec<Mark>) {
        let mut lines: Vec<Mark> = vec![];
        let mut text = String::new();
        for g in &self.glyphs[range] {
            text.push(g.ch);
            if !g.selectable() {
                continue;
            }
            if let Some(prev) = lines.last_mut().map(|m| &mut m.points).filter(|prev| {
                g.a[1] < prev[1][1] && g.b[1] > prev[0][1] && g.a[0] + 0.02 >= prev[0][0]
            }) {
                for k in 0..2 {
                    prev[0][k] = prev[0][k].min(g.a[k]);
                    prev[1][k] = prev[1][k].max(g.b[k]);
                }
            } else {
                lines.push(Mark {
                    points: vec![g.a, g.b],
                    ..mark.clone()
                });
            }
        }
        (text, lines)
    }
}

impl Glyph {
    fn selectable(&self) -> bool {
        !self.ch.is_whitespace()
            && !self.ch.is_control()
            && self.b[1] > self.a[1]
            && self.b[0] > self.a[0]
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
    /// None while the page is still rendering: it keeps its place as a placeholder.
    pub raster: Option<Rc<PageImage>>,
}
impl Sheet {
    fn click_selection(&self, mark: &Mark, clicks: usize) -> Option<(String, Vec<Mark>)> {
        let raster = self.raster.as_deref()?;
        let p = mark.points[0];
        let index = raster.nearest(p)?;
        let glyph = &raster.glyphs[index];
        // Allow small gaps between letters, but never snap a blank margin to distant text.
        let closest = [
            p[0].clamp(glyph.a[0], glyph.b[0]),
            p[1].clamp(glyph.a[1], glyph.b[1]),
        ];
        if (self.pos(p) - self.pos(closest)).magnitude() > 4. {
            return None;
        }
        let line = raster.line_at(index);
        let range = if clicks == 2 {
            raster.word_at(index, line)
        } else {
            line
        };
        Some(raster.text_marks(mark, range))
    }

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
    fn update_drag(&self, mark: &mut Mark, pt: Point<Pixels>) {
        if mark.tool != Tool::Ink {
            mark.points.truncate(1);
        }
        // Ignore click jitter in window pixels, independent of page zoom and rotation.
        if mark.tool == Tool::Select && (pt - self.pos(mark.points[0])).magnitude() <= 2. {
            return;
        }
        let p = self.local(pt);
        if mark.points.last() != Some(&p) {
            mark.points.push(p);
        }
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

/// Normalize a link's URI and refuse anything but web and mail links, so a PDF can't
/// launch programs or open local files.
fn web_uri(uri: &str) -> Option<String> {
    let uri = uri.trim();
    let lower = uri.to_ascii_lowercase();
    if ["http://", "https://", "mailto:"]
        .iter()
        .any(|s| lower.starts_with(s))
    {
        Some(uri.to_owned())
    } else if lower.starts_with("www.") {
        Some(format!("https://{uri}"))
    } else {
        None
    }
    .filter(|u| !u.chars().any(char::is_control))
}

fn open_uri(uri: &str) -> Result<String, String> {
    let url = web_uri(uri).ok_or_else(|| format!("Blocked unsupported link: {uri}"))?;
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (verb, file) = (wide("open"), wide(&url));
        // Both strings are NUL-terminated and outlive the call.
        let code = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                file.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            )
        } as isize;
        if code <= 32 {
            return Err(format!("Cannot open {url}"));
        }
    }
    #[cfg(not(windows))]
    {
        let opener = if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        std::process::Command::new(opener)
            .arg(&url)
            .spawn()
            .map_err(|e| format!("Cannot open {url}: {e}"))?;
    }
    Ok(url)
}

const PAGE_GAP: Pixels = px(16.);

/// A soft ambient shadow plus a tighter contact shadow, so pages lift off the canvas.
fn page_shadow() -> [BoxShadow; 2] {
    let shadow = |alpha: f32, y: f32, blur: f32| BoxShadow {
        color: hsla(0., 0., 0., alpha),
        offset: point(px(0.), px(y)),
        blur_radius: px(blur),
        spread_radius: px(0.),
        inset: false,
    };
    [shadow(0.18, 2., 10.), shadow(0.12, 1., 2.)]
}
const MIN_ZOOM: f32 = 0.4;

/// The top row of pages as one sheet: what scrolling, zooming and the scrollbars measure.
/// In single page mode it is simply the first page.
fn lead(pages: &[Sheet]) -> Option<Sheet> {
    let first = pages.first()?;
    let mut lead = first.clone();
    for s in &pages[1..] {
        if s.rect.origin.y == first.rect.origin.y {
            lead.rect = lead.rect.union(&s.rect);
        }
    }
    Some(lead)
}

fn fit_width(area: Bounds<Pixels>) -> Pixels {
    (area.size.width - px(36.)).max(px(60.))
}

/// How wide each page of a row shows, for a row whose tallest page is `tallest` times as
/// tall as it is wide.
fn page_width(pos: &Position, area: Bounds<Pixels>, tallest: f32) -> Pixels {
    let step = pos.step();
    let gaps = PAGE_GAP * (step - 1) as f32;
    let w = ((fit_width(area) * pos.zoom - gaps) / step as f32).max(px(30.));
    if pos.fit_page {
        w.min((area.size.height - PAGE_GAP * 2.).max(px(60.)) / tallest)
    } else {
        w
    }
}

impl Position {
    pub fn zoom_by(&mut self, factor: f32) {
        self.fit_page = false;
        self.zoom = (self.zoom * factor).clamp(MIN_ZOOM, 4.);
        if self.zoom <= 1. {
            self.pan = 0.;
        }
    }

    fn pinch(&mut self, event: &PinchEvent, area: Bounds<Pixels>, pages: &[Sheet], count: usize) {
        let Some(first) = lead(pages) else { return };
        let factor = 1. + event.delta;
        if !factor.is_finite() || factor <= 0. || factor == 1. {
            return;
        }
        let width = fit_width(area);
        // Fit page stores 100% even when the height constraint shrinks the page.
        let current = if self.fit_page {
            first.rect.size.width / width
        } else {
            self.zoom
        };
        if current <= MIN_ZOOM && factor < 1. {
            return;
        }
        self.zoom = current;
        self.zoom_by(factor);
        if self.zoom == current {
            return;
        }
        let new_width = width * self.zoom;
        let scale = new_width / first.rect.size.width;
        let height = first.rect.size.height * scale + PAGE_GAP;

        // Keep the document point under the pointer fixed. Page gaps don't scale.
        let mut anchor = event.position - first.rect.origin;
        let step = self.step();
        for page in pages
            .iter()
            .filter(|p| p.page != first.page && p.page % step == 0)
        {
            if page.rect.origin.y <= event.position.y {
                anchor.y -= PAGE_GAP;
            }
        }
        let overflow = new_width - area.size.width;
        self.pan = if overflow > px(0.) {
            let left = event.position.x - anchor.x * scale;
            ((area.origin.x - left) / overflow - 0.5).clamp(-0.5, 0.5)
        } else {
            0.
        };
        let top = first.rect.origin.y - anchor.y * (scale - 1.);
        self.offset = (area.origin.y + PAGE_GAP - top) / height;
        self.normalize_offset(height, area, count);
    }

    /// Keeps the offset within the top row, moving to the row above or below as needed.
    /// `height` is one row plus its gap; `count` is the number of pages.
    fn normalize_offset(&mut self, height: Pixels, area: Bounds<Pixels>, count: usize) {
        let step = self.step();
        let rows = count.div_ceil(step);
        let mut row = self.page / step;
        if self.offset < 0. && row > 0 {
            row -= 1;
            self.offset += 1.;
        }
        if self.offset >= 1. && row + 1 < rows {
            row += 1;
            self.offset -= 1.;
        }
        self.page = row * step;
        let max = if row + 1 >= rows {
            (1. - (area.size.height - PAGE_GAP) / height).clamp(0., 0.999)
        } else {
            0.999
        };
        self.offset = self.offset.clamp(0., max);
    }
}

const BAR: Pixels = px(8.);
const BAR_INSET: Pixels = px(3.);
const MIN_THUMB: Pixels = px(28.);

/// A scrollbar's track and thumb in window pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bar {
    pub vertical: bool,
    pub track: Bounds<Pixels>,
    pub thumb: Bounds<Pixels>,
}
impl Bar {
    fn along(&self, p: Point<Pixels>) -> Pixels {
        if self.vertical { p.y } else { p.x }
    }
    fn start(&self, b: Bounds<Pixels>) -> Pixels {
        if self.vertical { b.top() } else { b.left() }
    }
    fn len(&self, b: Bounds<Pixels>) -> Pixels {
        if self.vertical {
            b.size.height
        } else {
            b.size.width
        }
    }
    /// Where the thumb's start sits along the track, from 0 to 1.
    fn fraction(&self, thumb_start: Pixels) -> f32 {
        let room = self.len(self.track) - self.len(self.thumb);
        if room <= px(0.) {
            return 0.;
        }
        ((thumb_start - self.start(self.track)) / room).clamp(0., 1.)
    }
}

/// Lay out the vertical and horizontal scrollbars for a pane showing `count` pages, using
/// the first visible sheet's size for every page.
fn bars(pos: &Position, area: Bounds<Pixels>, first: &Sheet, count: usize) -> [Option<Bar>; 2] {
    let page = first.rect.size.height + PAGE_GAP;
    let rows = count.div_ceil(pos.step());
    let total = page * rows as f32 + PAGE_GAP;
    let wide = first.rect.size.width > area.size.width;
    let tall = total > area.size.height;
    let room = |b: bool| if b { BAR + BAR_INSET } else { px(0.) };
    let mut out = [None, None];
    if tall {
        let track = Bounds::new(
            point(area.right() - BAR - BAR_INSET, area.top() + BAR_INSET),
            size(BAR, area.size.height - BAR_INSET * 2. - room(wide)),
        );
        let len = (track.size.height * (area.size.height / total))
            .max(MIN_THUMB)
            .min(track.size.height);
        let top = page * ((pos.page / pos.step()) as f32 + pos.offset);
        let max = total - area.size.height;
        let frac = (top / max).clamp(0., 1.);
        let thumb = Bounds::new(
            point(track.left(), track.top() + (track.size.height - len) * frac),
            size(BAR, len),
        );
        out[0] = Some(Bar {
            vertical: true,
            track,
            thumb,
        });
    }
    if wide {
        let track = Bounds::new(
            point(area.left() + BAR_INSET, area.bottom() - BAR - BAR_INSET),
            size(area.size.width - BAR_INSET * 2. - room(tall), BAR),
        );
        let len = (track.size.width * (area.size.width / first.rect.size.width))
            .max(MIN_THUMB)
            .min(track.size.width);
        let frac = (pos.pan + 0.5).clamp(0., 1.);
        let thumb = Bounds::new(
            point(track.left() + (track.size.width - len) * frac, track.top()),
            size(len, BAR),
        );
        out[1] = Some(Bar {
            vertical: false,
            track,
            thumb,
        });
    }
    out
}

impl Position {
    /// Move so the scrollbar's thumb starts at `thumb_start`.
    fn scroll_to(
        &mut self,
        bar: &Bar,
        thumb_start: Pixels,
        area: Bounds<Pixels>,
        first: &Sheet,
        count: usize,
    ) {
        let frac = bar.fraction(thumb_start);
        if !bar.vertical {
            self.pan = frac - 0.5;
            return;
        }
        let page = first.rect.size.height + PAGE_GAP;
        let rows = count.div_ceil(self.step());
        let total = page * rows as f32 + PAGE_GAP;
        let top = (total - area.size.height).max(px(0.)) * frac / page;
        let row = (top.floor() as usize).min(rows.saturating_sub(1));
        self.page = row * self.step();
        self.offset = top - row as f32;
        self.normalize_offset(page, area, count);
    }
}

impl Reader {
    /// The page that sizes the scrollbars: the first one shown, or while a scrollbar drag
    /// waits on unrendered pages, the one measured when it began.
    fn measure(&self, id: Id, pages: &[Sheet]) -> Option<Sheet> {
        lead(pages).or_else(|| match &self.scrollbar {
            Some((d, _, _, sheet)) if *d == id => Some(sheet.clone()),
            _ => None,
        })
    }

    fn bars(&self, id: Id, area: Bounds<Pixels>, pages: &[Sheet]) -> [Option<Bar>; 2] {
        let t = self.state.tab(id);
        match (self.measure(id, pages), self.info.get(&t.path)) {
            (Some(first), Some(&(count, _))) => bars(&t.pos, area, &first, count),
            _ => [None, None],
        }
    }

    /// Start dragging a scrollbar under the pointer; a press on the track outside the thumb
    /// first centers the thumb there. Returns whether the press hit a scrollbar.
    fn press_bar(&mut self, id: Id, pt: Point<Pixels>) -> bool {
        let area = self.rects[&id].get();
        let pages = self.sheets(id, area);
        let Some(first) = lead(&pages) else {
            return false;
        };
        let Some(bar) = self
            .bars(id, area, &pages)
            .into_iter()
            .flatten()
            .find(|b| b.track.contains(&pt))
        else {
            return false;
        };
        let grab = if bar.thumb.contains(&pt) {
            bar.along(pt) - bar.start(bar.thumb)
        } else {
            bar.len(bar.thumb) * 0.5
        };
        self.scrollbar = Some((id, bar.vertical, grab, first));
        self.state.select(id);
        self.drag_bar(pt);
        true
    }

    pub fn drag_bar(&mut self, pt: Point<Pixels>) {
        let Some((id, vertical, grab, _)) = self.scrollbar else {
            return;
        };
        let area = self.rects[&id].get();
        let pages = self.sheets(id, area);
        let Some(first) = self.measure(id, &pages) else {
            return;
        };
        let Some(bar) = self.bars(id, area, &pages)[usize::from(!vertical)] else {
            return;
        };
        let count = self.info[&self.state.tab(id).path].0;
        let start = bar.along(pt) - grab;
        self.state
            .tab_mut(id)
            .pos
            .scroll_to(&bar, start, area, &first, count);
    }

    /// The image of page `page` in pane `id`, as wide in device pixels as its sheet shows, so
    /// it reaches the screen pixel for pixel rather than resampled. Pages below the screen
    /// take the width of the last one shown.
    pub fn key(&self, id: Id, page: usize) -> Key {
        let t = self.state.tab(id);
        let width = self.rects.get(&id).map(|r| {
            let area = r.get();
            let sheets = self.sheets(id, area);
            match sheets.iter().find(|s| s.page == page).or(sheets.last()) {
                Some(s) => self.pixels(s.rect.size.width),
                // Nothing to measure yet: guess a portrait page about A4 or Letter in shape.
                None => self.pixels(page_width(&t.pos, area, 1.35)),
            }
        });
        Key {
            path: t.path.clone(),
            page,
            width: width.unwrap_or(1440),
            rotation: t.pos.rotation,
        }
    }
    /// How many device pixels span `w`.
    fn pixels(&self, w: Pixels) -> u32 {
        (f32::from(w) * self.scale).round().max(1.) as u32
    }
    /// The cached image of a page nearest `width` device pixels wide, preferably exactly it.
    fn raster(&self, key: &Key) -> Option<&Rc<PageImage>> {
        self.cache.get(key).or_else(|| {
            self.cache
                .iter()
                .filter(|(k, _)| {
                    k.path == key.path && k.page == key.page && k.rotation == key.rotation
                })
                .min_by_key(|(k, _)| k.width.abs_diff(key.width))
                .map(|(_, v)| v)
        })
    }
    pub fn schedule(&mut self) {
        let mut wanted = vec![];
        let ahead: Vec<_> = self
            .state
            .visible()
            .map(|id| (id, self.ahead(id)))
            .collect();
        let most = ahead.iter().map(|a| a.1).max().unwrap_or(0);
        for delta in 0..most {
            for &(id, ahead) in &ahead {
                let t = self.state.tab(id);
                if delta >= ahead {
                    continue;
                }
                if self.errors.contains_key(&t.path) || self.reloading.contains(&t.path) {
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
    /// How many pages from the top of pane `id` to render and keep cached: every page on
    /// screen plus the next row, and at least three rows.
    pub fn ahead(&self, id: Id) -> usize {
        let pos = self.state.tab(id).pos;
        let shown = self
            .rects
            .get(&id)
            .and_then(|r| {
                self.sheets(id, r.get())
                    .last()
                    .map(|s| s.page + 1 - pos.page)
            })
            .unwrap_or(0);
        let step = pos.step();
        (shown.div_ceil(step) * step + step).max(3 * step)
    }
    pub fn sheets(&self, id: Id, area: Bounds<Pixels>) -> Vec<Sheet> {
        let t = self.state.tab(id);
        let pos = t.pos;
        let count = self.info.get(&t.path).map_or(0, |&(count, _)| count);
        let step = pos.step();
        let mut sheets = vec![];
        let mut y = area.origin.y + PAGE_GAP;
        // Lay out rows until the pane is filled; the cap only guards against absurd sizes.
        'rows: for row in 0..256 {
            let start = pos.page + row * step;
            let mut cells = vec![];
            for n in start..start + step {
                let key = Key {
                    path: t.path.clone(),
                    page: n,
                    width: 0,
                    rotation: pos.rotation,
                };
                // A page still rendering borrows the shape of the nearest rendered page, so
                // the pages around it stay in place while it loads.
                let shape = match self.raster(&key) {
                    Some(data) => data.size,
                    None if n < count => match self
                        .cache
                        .iter()
                        .filter(|(k, _)| k.path == key.path && k.rotation == key.rotation)
                        .min_by_key(|(k, _)| k.page.abs_diff(n))
                    {
                        Some((_, near)) => near.size,
                        None => break,
                    },
                    None => break,
                };
                cells.push((key, shape[1] / shape[0]));
            }
            if cells.is_empty() {
                break 'rows;
            }
            // Pages in a row share one width; the row fits the pane's width (or height).
            let gaps = PAGE_GAP * (step - 1) as f32;
            let tallest = cells.iter().map(|c| c.1).fold(0., f32::max);
            let w = page_width(&pos, area, tallest);
            let h = w * tallest;
            if row == 0 {
                y -= (h + PAGE_GAP) * pos.offset;
            }
            let row_w = w * step as f32 + gaps;
            let x = area.origin.x + (area.size.width - row_w) * 0.5
                - (row_w - area.size.width).max(px(0.)) * pos.pan;
            // Sheets start on a device pixel and span whole device pixels, exactly as many as
            // their image has, so the GPU copies it to the screen without resampling.
            let pixels = self.pixels(w);
            let snap = |v: Pixels| px((f32::from(v) * self.scale).round() / self.scale);
            let width = px(pixels as f32 / self.scale);
            for (i, (mut key, ratio)) in cells.into_iter().enumerate() {
                key.width = pixels;
                let raster = self.raster(&key).cloned();
                let height = match &raster {
                    Some(r) if r.size[0] == pixels as f32 => px(r.size[1] / self.scale),
                    _ => width * ratio,
                };
                sheets.push(Sheet {
                    page: key.page,
                    rect: Bounds::new(
                        point(snap(x + (w + PAGE_GAP) * i as f32), snap(y)),
                        size(width, height),
                    ),
                    rotation: pos.rotation,
                    raster,
                });
            }
            y += h + PAGE_GAP;
            if y >= area.bottom() {
                break;
            }
        }
        sheets
    }
    /// Scrolls a search hit into view, a third of the way down the pane, unless it already
    /// shows.
    pub fn reveal(&mut self, id: Id, hit: Hit) {
        let area = self.rects.get(&id).map(|r| r.get());
        let pages = area.map(|a| self.sheets(id, a)).unwrap_or_default();
        let shown = |a: Bounds<Pixels>| {
            pages.iter().any(|s| {
                s.page == hit.page && [hit.a, hit.b].iter().all(|&p| a.contains(&s.pos(p)))
            })
        };
        if area.is_some_and(shown) {
            return;
        }
        let t = self.state.tab_mut(id);
        let Some(&(count, _)) = self.info.get(&t.path) else {
            return;
        };
        let pos = &mut t.pos;
        pos.page = pos.row_start(hit.page.min(count - 1));
        pos.offset = 0.;
        let (Some(area), Some(first), Some(lead)) = (area, pages.first(), lead(&pages)) else {
            return;
        };
        // Pages share the first shown page's size, as the scrollbars assume too.
        let (page, row) = (first.rect.size, lead.rect.size);
        let [a, b] = [hit.a, hit.b].map(|p| rotate(p, pos.rotation));
        let y = page.height * a[1].min(b[1]) - area.size.height / 3.;
        pos.offset = y / (row.height + PAGE_GAP);
        pos.normalize_offset(row.height + PAGE_GAP, area, count);
        let room = row.width - area.size.width;
        if room > px(0.) {
            // The hit's page may be the right-hand one of a spread.
            let left = (page.width + PAGE_GAP) * (hit.page % pos.step()) as f32;
            let x = left + page.width * (a[0] + b[0]) / 2. - area.size.width / 2.;
            pos.pan = (x / room).clamp(0., 1.) - 0.5;
        }
    }
    pub fn scroll(&mut self, id: Id, dy: f32, dx: f32) {
        let area = self.rects[&id].get();
        let Some(first) = lead(&self.sheets(id, area)) else {
            return;
        };
        let height = first.rect.size.height + PAGE_GAP;
        let width = f32::from(first.rect.size.width - area.size.width);
        let count = self.info[&self.state.tab(id).path].0;
        let pos = &mut self.state.tab_mut(id).pos;
        if width > 0. {
            pos.pan = (pos.pan + dx / width).clamp(-0.5, 0.5);
        }
        pos.offset += px(dy) / height;
        pos.normalize_offset(height, area, count);
    }
    fn press(&mut self, id: Id, event: &MouseDownEvent) {
        let pt = event.position;
        self.state.select(id);
        self.drawing = None;
        let Some(sheet) = self
            .sheets(id, self.rects[&id].get())
            .into_iter()
            .find(|p| p.rect.contains(&pt))
        else {
            return;
        };
        let Some(raster) = sheet.raster.clone() else {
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
            Tool::Note => {
                self.input = Some((Input::Note(id, mark), field::Field::default()));
                self.input_at = Some(pt);
            }
            _ => {
                if self.tool == Tool::Select {
                    if let Some(i) = hit {
                        let m = &self.state.drafts[&path].marks[i];
                        if m.tool == Tool::Note {
                            self.status = m.text.clone();
                            return;
                        }
                    }
                    if let Some((_, text)) = raster
                        .notes
                        .iter()
                        .find(|(q, _)| (q[0] - p[0]).hypot(q[1] - p[1]) < 0.045)
                    {
                        self.status = text.clone();
                        return;
                    }
                    if event.click_count >= 2 {
                        self.selection = sheet
                            .click_selection(&mark, event.click_count)
                            .map(|(text, marks)| (id, text, marks));
                    }
                }
                self.drawing = Some((id, sheet, mark));
            }
        }
    }
    pub fn motion(&mut self, pt: Point<Pixels>) {
        if let Some((_, sheet, m)) = &mut self.drawing {
            sheet.update_drag(m, pt);
            if m.tool == Tool::Select && m.points.len() > 1 {
                self.selection = None;
            }
        }
    }
    pub fn release(&mut self, e: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.scrollbar.is_some() {
            self.drag_bar(e.position);
            self.scrollbar = None;
            self.persist_later(cx);
            cx.notify();
        }
        if self.resize.take().is_some() || self.drawing.is_some() {
            self.motion(e.position);
            self.finish();
            self.sync(cx);
        }
    }
    /// The link under a window point in pane `id`, with the page it sits on.
    fn link_at(&self, id: Id, pt: Point<Pixels>) -> Option<(Sheet, Target)> {
        let area = self.rects.get(&id)?.get();
        if !area.contains(&pt) {
            return None;
        }
        let sheet = self
            .sheets(id, area)
            .into_iter()
            .find(|s| s.rect.contains(&pt))?;
        let target = sheet
            .raster
            .as_ref()?
            .link_at(sheet.local(pt))?
            .target
            .clone();
        Some((sheet, target))
    }

    pub fn hover(&mut self, id: Id, pt: Point<Pixels>) -> bool {
        let over = (self.tool == Tool::Select && self.drawing.is_none())
            .then(|| self.link_at(id, pt))
            .flatten()
            .is_some();
        let hover = over.then_some(id);
        let changed = hover != self.link_hover;
        self.link_hover = hover;
        changed
    }

    fn follow(&mut self, id: Id, sheet: &Sheet, target: Target) {
        match target {
            Target::Page(n, at) => {
                let area = self.rects[&id].get();
                let Some(&(count, _)) = self.info.get(&self.state.tab(id).path) else {
                    return;
                };
                // Destination pages are assumed to share this page's size, as in `sheets`.
                let h = sheet.rect.size.height;
                let pos = &mut self.state.tab_mut(id).pos;
                pos.page = n.min(count - 1);
                pos.offset = at.map_or(0., |p| {
                    let y = rotate(p, pos.rotation)[1];
                    // Leave a little room above the destination so it doesn't sit flush.
                    ((h * y - PAGE_GAP) / (h + PAGE_GAP)).max(0.)
                });
                pos.normalize_offset(h + PAGE_GAP, area, count);
                self.status = format!("Page {}", pos.page + 1);
            }
            Target::Uri(uri) => {
                self.status = match open_uri(&uri) {
                    Ok(url) => format!("Opened {url}"),
                    Err(e) => e,
                };
            }
        }
    }

    fn finish(&mut self) {
        let Some((id, sheet, m)) = self.drawing.take() else {
            return;
        };
        if m.points.len() < 2 {
            // A plain click, not a drag: follow a link under it.
            if m.tool == Tool::Select
                && self.selection.is_none()
                && let Some(target) = sheet
                    .raster
                    .as_ref()
                    .and_then(|r| r.link_at(m.points[0]))
                    .map(|l| l.target.clone())
            {
                self.follow(id, &sheet, target);
            }
            return;
        }
        let tool = m.tool;
        let Some(raster) = &sheet.raster else {
            return;
        };
        let (text, marks) = raster.drag_marks(m);
        if marks.is_empty() {
            self.status = "No selectable text here".into();
        } else if tool == Tool::Select {
            self.selection = Some((id, text, marks));
        } else {
            self.edit(id, |v| v.extend(marks));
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
        // Search hits: all of them while the find box is open, otherwise just the current one.
        if let Some(s) = self.search.as_ref().filter(|s| s.path == path) {
            let all = matches!(self.input, Some((Input::Find, _)));
            for sheet in &pages {
                let Some(raster) = &sheet.raster else {
                    continue;
                };
                for h in s.hits.iter().filter(|h| h.page == sheet.page) {
                    let current = s.current == Some((h.page, h.start));
                    if !(all || current && s.shown) || h.start + h.len > raster.glyphs.len() {
                        continue;
                    }
                    let mark = Mark {
                        page: h.page,
                        tool: Tool::Highlight,
                        color: if current { 0xf46a1f } else { 0xffc536 },
                        width: 1.,
                        points: vec![],
                        text: String::new(),
                    };
                    marks.extend(raster.text_marks(&mark, h.start..h.start + h.len).1);
                }
            }
        }
        if let Some((active, sheet, mark)) = &self.drawing
            && *active == id
            && let Some(raster) = &sheet.raster
        {
            let (_, preview) = raster.drag_marks(mark.clone());
            marks.extend(preview);
        }
        let bars = self.bars(id, area, &pages);
        let dragging = self
            .scrollbar
            .as_ref()
            .and_then(|(d, v, _, _)| (*d == id).then_some(*v));
        let (thumb, thumb_active) = (self.palette.muted, self.palette.icon);
        let entity = cx.weak_entity();
        let mut pane = div()
            .id(("pane", id))
            .when(
                matches!(self.tool, Tool::Select | Tool::Highlight | Tool::Underline)
                    && pages
                        .iter()
                        .filter_map(|p| p.raster.as_ref())
                        .any(|r| r.glyphs.iter().any(Glyph::selectable)),
                |d| d.cursor_text(),
            )
            .when(self.link_hover == Some(id), |d| d.cursor_pointer())
            .on_mouse_move(cx.listener(move |this, e: &MouseMoveEvent, _, cx| {
                if this.hover(id, e.position) {
                    cx.notify();
                }
            }))
            .size_full()
            .min_w_0()
            .overflow_hidden()
            .relative()
            .bg(rgb(self.palette.canvas))
            .flex()
            .items_center()
            .justify_center()
            .on_pinch(cx.listener(move |this, e: &PinchEvent, _, cx| {
                let area = this.rects[&id].get();
                let pages = this.sheets(id, area);
                let tab = this.state.tab_mut(id);
                let Some(&(count, _)) = this.info.get(&tab.path) else {
                    return;
                };
                let before = tab.pos;
                tab.pos.pinch(e, area, &pages, count);
                if before != tab.pos {
                    this.persist_later(cx);
                    cx.notify();
                }
            }))
            .on_scroll(cx.listener(move |this, e: &ScrollEvent, _, cx| {
                let d = e.delta.pixel_delta(px(36.));
                let held = e.modifiers.control || e.modifiers.platform;
                let zoom = match e.delta {
                    // Each mouse wheel notch stands alone.
                    ScrollDelta::Lines(_) => held,
                    // A touchpad gesture keeps reporting scroll deltas through its inertia
                    // after the fingers lift, with the modifiers held at that moment. Decide
                    // once per gesture, so pressing Ctrl (as in Ctrl+Tab) while a scroll is
                    // still gliding doesn't turn the rest of it into a zoom.
                    // Likewise, switching tabs (Ctrl+Tab) or clicking into the other pane
                    // stops the glide instead of carrying it over to the newly shown view.
                    ScrollDelta::Pixels(_) => {
                        let now = Instant::now();
                        let active = this.state.active();
                        let ongoing = this.scroll_gesture.filter(|g| {
                            e.touch_phase != TouchPhase::Started
                                && now - g.last < Duration::from_millis(250)
                        });
                        let gesture = match ongoing {
                            Some(mut g) => {
                                g.dead |= g.pane != id || g.active != active;
                                g.last = now;
                                g
                            }
                            None => crate::ScrollGesture {
                                zoom: held,
                                last: now,
                                pane: id,
                                active,
                                dead: false,
                            },
                        };
                        this.scroll_gesture =
                            (e.touch_phase != TouchPhase::Ended).then_some(gesture);
                        if gesture.dead {
                            return;
                        }
                        gesture.zoom
                    }
                };
                if d.y == px(0.) && d.x == px(0.) {
                    return;
                }
                if zoom {
                    if d.y != px(0.) {
                        let factor = match e.delta {
                            ScrollDelta::Lines(_) => 1.1f32.powf(f32::from(d.y).signum()),
                            // Zoom in proportion to the distance, one notch per 36 px.
                            ScrollDelta::Pixels(_) => 1.1f32.powf(f32::from(d.y) / 36.),
                        };
                        this.zoom(id, factor);
                    }
                } else {
                    this.scroll(id, -f32::from(d.y), -f32::from(d.x));
                }
                this.persist_later(cx);
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                    if this.press_bar(id, e.position) {
                        cx.stop_propagation();
                        cx.notify();
                        return;
                    }
                    this.press(id, e);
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
                    .child(self.button("refresh", "Retry", false, cx, move |s, w| {
                        s.refresh(id, w);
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
        // Label each page that is still rendering in its own spot, over its blank sheet.
        let loading: Vec<_> = pages
            .iter()
            .filter(|s| s.raster.is_none())
            .map(|s| {
                let r = s.rect;
                div()
                    .absolute()
                    .left(r.origin.x - area.origin.x)
                    .top(r.origin.y - area.origin.y)
                    .w(r.size.width)
                    .h(r.size.height)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(rgb(self.palette.muted))
                    .child(format!("Loading page {}…", s.page + 1))
            })
            .collect();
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
                            window.paint_drop_shadows(r, Corners::default(), &page_shadow());
                            window.paint_quad(fill(r, white()));
                            if let Some(raster) = &sheet.raster {
                                let _ = window.paint_image(
                                    r,
                                    r,
                                    Corners::default(),
                                    raster.image.clone(),
                                    0,
                                    false,
                                );
                            }
                            for m in marks.iter().filter(|m| m.page == sheet.page) {
                                sheet.paint_mark(m, window);
                            }
                        }
                        for bar in bars.into_iter().flatten() {
                            let active = dragging == Some(bar.vertical);
                            let (color, alpha) = if active {
                                (thumb_active, 0xdd)
                            } else {
                                (thumb, 0x99)
                            };
                            window.paint_quad(
                                fill(bar.thumb, rgba((color << 8) | alpha)).corner_radii(BAR * 0.5),
                            );
                        }
                    });
                },
            )
            .absolute()
            .inset_0()
            .size_full(),
        )
        .children(loading)
    }
}
#[cfg(test)]
mod tests {
    use super::{
        Arc, Bounds, Glyph, Mark, PageImage, PinchEvent, Position, Pt, Rc, RenderImage, Sheet,
        Tool, bars, point, px, rotate, size,
    };
    #[test]
    fn only_web_links_open() {
        use super::web_uri;
        assert_eq!(web_uri(" https://a.b/c ").as_deref(), Some("https://a.b/c"));
        assert_eq!(web_uri("www.a.b").as_deref(), Some("https://www.a.b"));
        assert_eq!(web_uri("MAILTO:x@y.z").as_deref(), Some("MAILTO:x@y.z"));
        assert_eq!(web_uri("file:///C:/Windows/notepad.exe"), None);
        assert_eq!(web_uri("javascript:alert(1)"), None);
        assert_eq!(web_uri("http://a\nb"), None);
    }

    #[test]
    fn pinch_keeps_the_point_under_the_cursor_and_reverses() {
        let area = Bounds::new(point(px(100.), px(50.)), size(px(836.), px(632.)));
        let mut page = Sheet {
            page: 0,
            rect: Bounds::new(point(px(118.), px(66.)), size(px(800.), px(800.))),
            rotation: 0,
            raster: Some(Rc::new(sample_page())),
        };
        let mut pos = Position::default();
        let mut event = PinchEvent {
            position: page.pos([0.75, 0.5]),
            delta: 0.25,
            ..Default::default()
        };
        pos.pinch(&event, area, &[page.clone()], 1);
        assert_eq!(pos.zoom, 1.25);
        page.rect = Bounds::new(
            point(px(18. - 164. * pos.pan), px(66. - 1016. * pos.offset)),
            size(px(1000.), px(1000.)),
        );
        assert!((page.pos([0.75, 0.5]) - event.position).magnitude() < 0.001);
        event.delta = -0.2;
        pos.pinch(&event, area, &[page], 1);
        assert_eq!(pos.zoom, 1.);
        assert_eq!(pos.pan, 0.);
        assert!(pos.offset.abs() < 0.0001);
    }

    #[test]
    fn pinch_starts_from_displayed_fit_page_size_and_respects_limits() {
        let area = Bounds::new(point(px(0.), px(0.)), size(px(836.), px(432.)));
        let pages = [Sheet {
            page: 0,
            rect: Bounds::new(point(px(218.), px(16.)), size(px(400.), px(400.))),
            rotation: 0,
            raster: Some(Rc::new(sample_page())),
        }];
        let mut pos = Position {
            fit_page: true,
            ..Default::default()
        };
        let mut event = PinchEvent {
            position: area.center(),
            ..Default::default()
        };
        pos.pinch(&event, area, &pages, 1);
        assert!(pos.fit_page);
        event.delta = -0.1;
        pos.pinch(&event, area, &pages, 1);
        assert!(!pos.fit_page);
        assert_eq!(pos.zoom, 0.45);
        assert_eq!(pos.offset, 0.);
        pos.zoom_by(0.5);
        assert_eq!(pos.zoom, 0.4);
        pos.zoom_by(20.);
        assert_eq!(pos.zoom, 4.);
    }
    #[test]
    fn scrollbars_follow_position_and_drag_back() {
        let area = Bounds::new(point(px(0.), px(0.)), size(px(600.), px(500.)));
        let first = Sheet {
            page: 0,
            rect: Bounds::new(point(px(-100.), px(16.)), size(px(800.), px(1000.))),
            rotation: 0,
            raster: Some(Rc::new(sample_page())),
        };
        let mut pos = Position {
            page: 4,
            offset: 0.25,
            pan: 0.2,
            zoom: 1.5,
            ..Default::default()
        };
        let [Some(v), Some(h)] = bars(&pos, area, &first, 10) else {
            panic!("both scrollbars should show");
        };
        assert!(v.vertical && !h.vertical);
        assert!(v.track.bottom() < h.track.top() && h.track.right() < v.track.left());
        assert!(v.thumb.size.height < v.track.size.height);

        let before = pos;
        pos.scroll_to(&v, v.thumb.top(), area, &first, 10);
        pos.scroll_to(&h, h.thumb.left(), area, &first, 10);
        assert_eq!(pos.page, before.page);
        assert!((pos.offset - before.offset).abs() < 0.001);
        assert!((pos.pan - before.pan).abs() < 0.001);

        pos.scroll_to(&v, v.track.bottom(), area, &first, 10);
        assert_eq!(pos.page, 9);
        pos.scroll_to(&v, v.track.top() - px(50.), area, &first, 10);
        assert_eq!((pos.page, pos.offset), (0, 0.));

        let small = Sheet {
            rect: Bounds::new(point(px(50.), px(16.)), size(px(500.), px(200.))),
            ..first
        };
        assert_eq!(bars(&Position::default(), area, &small, 2), [None, None]);
    }
    #[test]
    fn spread_scrolls_by_rows_of_two() {
        let area = Bounds::new(point(px(0.), px(0.)), size(px(600.), px(500.)));
        let row = px(400.) + super::PAGE_GAP;
        let mut pos = Position {
            spread: true,
            page: 2,
            offset: 1.2,
            ..Default::default()
        };
        pos.normalize_offset(row, area, 7);
        assert_eq!(pos.page, 4);
        pos.offset = -0.5;
        pos.normalize_offset(row, area, 7);
        assert_eq!(pos.page, 2);
        // Seven pages make four rows; the last row starts at page 6.
        pos.page = 6;
        pos.offset = 5.;
        pos.normalize_offset(row, area, 7);
        assert_eq!(pos.page, 6);
        assert!(pos.offset < 1.);
        assert_eq!(pos.row_start(5), 4);

        let first = Sheet {
            page: 0,
            rect: Bounds::new(point(px(16.), px(16.)), size(px(560.), px(400.))),
            rotation: 0,
            raster: Some(Rc::new(sample_page())),
        };
        let [Some(v), None] = bars(&pos, area, &first, 7) else {
            panic!("only a vertical scrollbar should show");
        };
        // At the bottom the last row shows, below most of the row before it.
        pos.scroll_to(&v, v.track.bottom(), area, &first, 7);
        assert_eq!(pos.page, 4);
        assert!(pos.offset > 0.8);
    }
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
    fn sample_page() -> PageImage {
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
        PageImage {
            image: Arc::new(RenderImage::new([image::Frame::new(
                image::RgbaImage::new(2, 2),
            )])),
            size: [2., 2.],
            glyphs,
            notes: vec![],
            links: vec![],
        }
    }
    fn drag(tool: Tool, points: Vec<Pt>) -> Mark {
        Mark {
            tool,
            points,
            page: 3,
            color: 0x5393eb,
            width: 2.,
            text: String::new(),
        }
    }
    #[test]
    fn double_click_selects_unicode_word_and_triple_click_selects_line() {
        let mut page = sample_page();
        page.glyphs = "  déjà l’été, ici.  \r\nNext"
            .chars()
            .enumerate()
            .map(|(i, ch)| {
                let x = 0.1 + i as f32 * 0.02;
                Glyph {
                    ch,
                    a: [x, 0.1],
                    b: [x + 0.019, 0.13],
                }
            })
            .collect();
        let sheet = Sheet {
            page: 3,
            rect: Bounds::new(point(px(30.), px(50.)), size(px(800.), px(600.))),
            rotation: 1,
            raster: Some(Rc::new(page)),
        };
        let mark = drag(Tool::Select, vec![[0.29, 0.11]]);
        let (word, marks) = sheet.click_selection(&mark, 2).unwrap();
        assert_eq!(word, "l’été");
        assert_eq!(
            marks[0].points,
            [
                sheet.raster.as_ref().unwrap().glyphs[7].a,
                sheet.raster.as_ref().unwrap().glyphs[11].b
            ]
        );
        let (line, marks) = sheet.click_selection(&mark, 3).unwrap();
        assert_eq!(line, "déjà l’été, ici.");
        assert_eq!(marks.len(), 1);
        let blank = drag(Tool::Select, vec![[0.75, 0.75]]);
        assert!(sheet.click_selection(&blank, 2).is_none());
        assert!(sheet.click_selection(&blank, 3).is_none());
    }
    #[test]
    fn visual_line_break_stops_word_and_line_selection_without_newline() {
        let page = sample_page();
        assert_eq!(page.line_at(1), 0..2);
        assert_eq!(page.line_at(2), 2..4);
        assert_eq!(page.word_at(2, page.line_at(2)), 2..4);
    }
    #[test]
    fn click_jitter_does_not_reselect_nearest_text() {
        let sheet = Sheet {
            page: 3,
            rect: Bounds::new(point(px(30.), px(50.)), size(px(800.), px(600.))),
            rotation: 1,
            raster: Some(Rc::new(sample_page())),
        };
        let blank = [0.7, 0.8];
        let mut mark = drag(Tool::Select, vec![blank]);
        sheet.update_drag(&mut mark, sheet.pos(blank) + point(px(1.), px(1.)));
        assert!(sheet.raster.as_ref().unwrap().drag_marks(mark).1.is_empty());

        let start = [0.11, 0.11];
        let mut mark = drag(Tool::Select, vec![start]);
        sheet.update_drag(&mut mark, sheet.pos([0.13, 0.11]));
        assert_eq!(
            sheet.raster.as_ref().unwrap().drag_marks(mark.clone()).0,
            "ab"
        );
        sheet.update_drag(&mut mark, sheet.pos(start));
        assert!(sheet.raster.as_ref().unwrap().drag_marks(mark).1.is_empty());
    }
    #[test]
    fn horizontal_drag_previews_full_text_height() {
        let page = sample_page();
        for tool in [Tool::Select, Tool::Highlight, Tool::Underline] {
            let mut mark = drag(tool, vec![[0.11, 0.11]]);
            assert!(page.drag_marks(mark.clone()).1.is_empty());
            mark.points.push([0.13, 0.11]);
            let (text, lines) = page.drag_marks(mark);
            assert_eq!(text, "ab");
            assert_eq!(lines.len(), 1);
            assert_eq!(lines[0].points, [page.glyphs[0].a, page.glyphs[1].b]);
            assert_eq!(lines[0].tool, tool);
            assert_eq!(lines[0].page, 3);
        }
    }
    #[test]
    fn reverse_selection_wraps_lines() {
        let page = sample_page();
        let (text, lines) = page.drag_marks(drag(Tool::Select, vec![[0.13, 0.20], [0.11, 0.11]]));
        assert_eq!(text, "abcd");
        assert_eq!(lines.len(), 2);
    }
    #[test]
    fn selection_keeps_internal_spaces_and_ignores_empty_pages() {
        let mut page = sample_page();
        page.glyphs[1].ch = ' ';
        let mark = drag(Tool::Select, vec![[0.11, 0.11], [0.11, 0.20]]);
        assert_eq!(page.drag_marks(mark.clone()).0, "a c");
        page.glyphs.clear();
        assert_eq!(page.drag_marks(mark).0, "");
        let rect = drag(Tool::Rect, vec![[0.11, 0.11], [0.13, 0.20]]);
        assert_eq!(page.drag_marks(rect.clone()).1[0].points, rect.points);
    }
}
