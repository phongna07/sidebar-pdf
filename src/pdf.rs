//! Single-threaded PDFium adapter. Native handles never leave the worker.
use crate::model::{Mark, Pt, Tool};
use anyhow::{Context, Result, ensure};
use pdfium_render::prelude::*;
use std::{
    ffi::{c_ulong, c_void},
    fs,
    io::Write,
    path::Path,
};

pub struct Engine(Box<dyn PdfiumLibraryBindings>);
impl Engine {
    pub fn init() -> Result<Self> {
        let lib = Pdfium::bind_to_library(pdfium_bundled::ensure_pdfium_bundled()?)?;
        // One engine per process, initialized and destroyed on its owner thread.
        unsafe {
            lib.FPDF_InitLibrary();
        }
        Ok(Self(lib))
    }
    pub fn load(&self, bytes: Vec<u8>) -> Result<Document<'_>> {
        // The allocation backing bytes remains live and immutable until CloseDocument.
        unsafe {
            let raw = self.0.FPDF_LoadMemDocument64(&bytes, None);
            ensure!(!raw.is_null(), "Invalid or password-protected PDF");
            let count = self.0.FPDF_GetPageCount(raw).max(0) as usize;
            let doc = Document {
                engine: self,
                raw,
                count,
                hash: blake3::hash(&bytes).to_hex().to_string(),
                _bytes: bytes,
            };
            ensure!(count > 0, "No readable pages");
            Ok(doc)
        }
    }
}
impl Drop for Engine {
    fn drop(&mut self) {
        unsafe { self.0.FPDF_DestroyLibrary() }
    }
}

pub struct Document<'a> {
    engine: &'a Engine,
    raw: FPDF_DOCUMENT,
    pub count: usize,
    pub hash: String,
    _bytes: Vec<u8>,
}
impl Drop for Document<'_> {
    fn drop(&mut self) {
        unsafe { self.engine.0.FPDF_CloseDocument(self.raw) }
    }
}

struct Page<'a> {
    api: &'a dyn PdfiumLibraryBindings,
    raw: FPDF_PAGE,
}
impl Drop for Page<'_> {
    fn drop(&mut self) {
        unsafe { self.api.FPDF_ClosePage(self.raw) }
    }
}
pub struct Glyph {
    pub ch: char,
    pub a: Pt,
    pub b: Pt,
}
/// Where a link leads: a page of the same document, optionally a point on it, or a URI.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Page(usize, Option<Pt>),
    Uri(String),
}
/// A clickable area in page coordinates (0..1, unrotated), like a glyph box.
#[derive(Clone, Debug)]
pub struct Link {
    pub a: Pt,
    pub b: Pt,
    pub target: Target,
}
/// One occurrence of a search term: glyphs `start..start + len` of a page, which line up
/// with [`Raster::glyphs`], and the corners of its first and last glyph.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub page: usize,
    pub start: usize,
    pub len: usize,
    pub a: Pt,
    pub b: Pt,
}
fn fold(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}
/// Glyph ranges matching `query`, ignoring case. A space in the query matches any run of
/// whitespace, so a phrase still matches where the PDF breaks its line.
pub fn matches(glyphs: &[Glyph], query: &str) -> Vec<std::ops::Range<usize>> {
    let words: Vec<Vec<char>> = query
        .split_whitespace()
        .map(|w| w.chars().map(fold).collect())
        .collect();
    let mut out = vec![];
    if words.is_empty() {
        return out;
    }
    let mut i = 0;
    'start: while i < glyphs.len() {
        let mut j = i;
        for (n, word) in words.iter().enumerate() {
            if n > 0 {
                let gap = j;
                while j < glyphs.len() && glyphs[j].ch.is_whitespace() {
                    j += 1;
                }
                if j == gap {
                    i += 1;
                    continue 'start;
                }
            }
            for &c in word {
                if j >= glyphs.len() || fold(glyphs[j].ch) != c {
                    i += 1;
                    continue 'start;
                }
                j += 1;
            }
        }
        out.push(i..j);
        i = j;
    }
    out
}
pub struct Raster {
    pub data: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub glyphs: Vec<Glyph>,
    pub notes: Vec<(Pt, String)>,
    pub links: Vec<Link>,
}

impl Document<'_> {
    fn page(&self, n: usize) -> Result<Page<'_>> {
        ensure!(n < self.count, "Page {} is outside this file", n + 1);
        let raw = unsafe { self.engine.0.FPDF_LoadPage(self.raw, n as i32) };
        ensure!(!raw.is_null(), "Cannot open page {}", n + 1);
        Ok(Page {
            api: &*self.engine.0,
            raw,
        })
    }
    #[cfg(test)]
    pub fn text(&self, n: usize) -> Result<String> {
        Ok(self.page(n)?.glyphs(false).iter().map(|g| g.ch).collect())
    }
    /// Every case-insensitive occurrence of `query` on page `n`.
    pub fn find(&self, n: usize, query: &str) -> Result<Vec<Hit>> {
        let glyphs = self.page(n)?.glyphs(true);
        Ok(matches(&glyphs, query)
            .into_iter()
            .map(|range| Hit {
                page: n,
                start: range.start,
                len: range.len(),
                a: glyphs[range.start].a,
                b: glyphs[range.end - 1].b,
            })
            .collect())
    }
    pub fn render(&self, n: usize, target: u32, rotation: u8) -> Result<Raster> {
        let page = self.page(n)?;
        let api = page.api;
        // The bitmap borrows exactly width * height * 4 initialized BGRA bytes.
        unsafe {
            let (mut w, mut h) = (
                api.FPDF_GetPageWidthF(page.raw),
                api.FPDF_GetPageHeightF(page.raw),
            );
            if rotation % 2 == 1 {
                std::mem::swap(&mut w, &mut h);
            }
            ensure!(
                w.is_finite() && h.is_finite() && w > 0. && h > 0.,
                "Invalid page dimensions"
            );
            let scale = (target as f32 / w)
                .min(4096. / h)
                .min(4096. / w)
                // At most two panes with three resident pages each. Their worst
                // case must fit the 384 MiB cache, or prefetch evicts itself.
                // 12 MP still covers a full-width Letter page on a 4K screen.
                .min((12_000_000. / (w * h)).sqrt());
            let width = (w * scale).round().clamp(1., 4096.) as u32;
            let height = (h * scale).round().clamp(1., 4096.) as u32;
            let mut data = vec![255; (width * height * 4) as usize];
            let bitmap = api.FPDFBitmap_CreateEx(
                width as _,
                height as _,
                4,
                data.as_mut_ptr().cast(),
                (width * 4) as _,
            );
            ensure!(!bitmap.is_null(), "Bitmap allocation failed");
            api.FPDF_RenderPageBitmap(
                bitmap,
                page.raw,
                0,
                0,
                width as _,
                height as _,
                rotation as _,
                1,
            );
            api.FPDFBitmap_Destroy(bitmap);
            Ok(Raster {
                data,
                width,
                height,
                glyphs: page.glyphs(true),
                notes: page.notes(),
                links: self.links(n, &page),
            })
        }
    }
    /// Link annotations first, then URLs PDFium recognizes in the plain text, so an
    /// explicit link wins where both cover the same spot.
    fn links(&self, n: usize, page: &Page) -> Vec<Link> {
        let api = page.api;
        let mut links = vec![];
        let mut pages = std::collections::HashMap::new();
        let rect = |p: Pt, q: Pt| {
            (
                [p[0].min(q[0]), p[1].min(q[1])],
                [p[0].max(q[0]), p[1].max(q[1])],
            )
        };
        unsafe {
            let mut start = 0;
            let mut link: FPDF_LINK = std::ptr::null_mut();
            while links.len() < 5000 && api.FPDFLink_Enumerate(page.raw, &mut start, &mut link) != 0
            {
                let mut r = FS_RECTF {
                    left: 0.,
                    right: 0.,
                    top: 0.,
                    bottom: 0.,
                };
                if link.is_null() || api.FPDFLink_GetAnnotRect(link, &mut r) == 0 {
                    continue;
                }
                let Some(target) = self.target(link, n, page, &mut pages) else {
                    continue;
                };
                let (a, b) = rect(
                    page.screen(r.left as _, r.top as _),
                    page.screen(r.right as _, r.bottom as _),
                );
                links.push(Link { a, b, target });
            }
            let text = api.FPDFText_LoadPage(page.raw);
            if text.is_null() {
                return links;
            }
            let web = api.FPDFLink_LoadWebLinks(text);
            if !web.is_null() {
                for i in 0..api.FPDFLink_CountWebLinks(web).min(2000) {
                    let len = api.FPDFLink_GetURL(web, i, std::ptr::null_mut(), 0);
                    if !(2..=8192).contains(&len) {
                        continue;
                    }
                    let mut buf = vec![0u16; len as usize];
                    let got = api.FPDFLink_GetURL(web, i, buf.as_mut_ptr(), len);
                    if got < 2 {
                        continue;
                    }
                    let url = String::from_utf16_lossy(&buf[..got as usize - 1]);
                    for j in 0..api.FPDFLink_CountRects(web, i).min(50) {
                        let (mut l, mut t, mut r, mut b) = (0., 0., 0., 0.);
                        if api.FPDFLink_GetRect(web, i, j, &mut l, &mut t, &mut r, &mut b) != 0 {
                            let (a, b) = rect(page.screen(l, t), page.screen(r, b));
                            links.push(Link {
                                a,
                                b,
                                target: Target::Uri(url.clone()),
                            });
                        }
                    }
                }
                api.FPDFLink_CloseWebLinks(web);
            }
            api.FPDFText_ClosePage(text);
        }
        links
    }
    /// Resolve a link annotation. `pages` caches destination pages opened to place targets.
    unsafe fn target<'p>(
        &'p self,
        link: FPDF_LINK,
        current: usize,
        page: &Page,
        pages: &mut std::collections::HashMap<usize, Option<Page<'p>>>,
    ) -> Option<Target> {
        let api = page.api;
        unsafe {
            let mut dest = api.FPDFLink_GetDest(self.raw, link);
            if dest.is_null() {
                let action = api.FPDFLink_GetAction(link);
                if action.is_null() {
                    return None;
                }
                // PDFACTION_GOTO and PDFACTION_URI from fpdf_doc.h.
                match api.FPDFAction_GetType(action) {
                    1 => dest = api.FPDFAction_GetDest(self.raw, action),
                    3 => {
                        let len =
                            api.FPDFAction_GetURIPath(self.raw, action, std::ptr::null_mut(), 0);
                        if !(2..=65536).contains(&len) {
                            return None;
                        }
                        let mut buf = vec![0u8; len as usize];
                        let got = api.FPDFAction_GetURIPath(
                            self.raw,
                            action,
                            buf.as_mut_ptr().cast(),
                            len,
                        );
                        if got != len {
                            return None;
                        }
                        buf.truncate(len as usize - 1);
                        let uri = String::from_utf8_lossy(&buf).trim().to_owned();
                        return (!uri.is_empty()).then_some(Target::Uri(uri));
                    }
                    _ => return None,
                }
            }
            if dest.is_null() {
                return None;
            }
            let n = usize::try_from(api.FPDFDest_GetDestPageIndex(self.raw, dest)).ok()?;
            if n >= self.count {
                return None;
            }
            let (mut has_x, mut has_y, mut has_zoom) = (0, 0, 0);
            let (mut x, mut y, mut zoom) = (0., 0., 0.);
            let located = api.FPDFDest_GetLocationInPage(
                dest,
                &mut has_x,
                &mut has_y,
                &mut has_zoom,
                &mut x,
                &mut y,
                &mut zoom,
            ) != 0
                && has_y != 0;
            let at = if !located {
                None
            } else if n == current {
                Some(page.screen(x as _, y as _))
            } else {
                pages
                    .entry(n)
                    .or_insert_with(|| self.page(n).ok())
                    .as_ref()
                    .map(|p| p.screen(x as _, y as _))
            };
            Some(Target::Page(n, at))
        }
    }
    fn write_marks(&self, marks: &[Mark]) -> Result<Vec<u8>> {
        let lib = &self.engine.0;
        unsafe {
            ensure!(
                lib.FPDF_GetSignatureCount(self.raw) == 0,
                "Signed PDF — saving disabled"
            );
            ensure!(
                lib.FPDF_GetDocPermissions(self.raw) & 32 != 0,
                "Annotations aren't permitted in this PDF"
            );
        }
        let mut expected = std::collections::BTreeMap::new();
        for (i, m) in marks.iter().enumerate() {
            let p = self.page(m.page)?;
            let count = unsafe { lib.FPDFPage_GetAnnotCount(p.raw) };
            ensure!(count >= 0, "Cannot inspect existing annotations");
            let id = format!("sidebar-{}-{i}", &self.hash[..20]);
            p.add(m, &id)?;
            expected.insert(m.page, count + 1);
        }
        let mut out = Writer {
            header: FPDF_FILEWRITE {
                version: 1,
                WriteBlock: Some(write_block),
            },
            data: vec![],
        };
        // PDFium calls write_block synchronously with the address of this header.
        ensure!(
            unsafe { lib.FPDF_SaveAsCopy(self.raw, &mut out.header, 0) } != 0,
            "PDFium could not write this file"
        );
        let check = self.engine.load(out.data)?;
        ensure!(check.count == self.count, "Page count changed during save");
        for (n, total) in expected {
            let p = check.page(n)?;
            ensure!(
                unsafe { lib.FPDFPage_GetAnnotCount(p.raw) } == total,
                "Missing annotations after saving page {}",
                n + 1
            );
        }
        Ok(check._bytes.clone())
    }
}

#[repr(C)]
struct Writer {
    header: FPDF_FILEWRITE,
    data: Vec<u8>,
}
unsafe extern "C" fn write_block(
    header: *mut FPDF_FILEWRITE,
    data: *const c_void,
    size: c_ulong,
) -> i32 {
    if size == 0 {
        return 1;
    }
    if data.is_null() || header.is_null() || size as usize > isize::MAX as usize {
        return 0;
    }
    // repr(C) puts the PDFium header at offset zero. Buffer is valid only during this call.
    unsafe {
        let writer = &mut *header.cast::<Writer>();
        if writer.data.try_reserve(size as usize).is_err() {
            return 0;
        }
        writer
            .data
            .extend_from_slice(std::slice::from_raw_parts(data.cast(), size as usize));
    }
    1
}

const GRID: i32 = 100_000;
impl Page<'_> {
    fn to_pdf(&self, [x, y]: Pt) -> Result<FS_POINTF> {
        let (mut u, mut v) = (0., 0.);
        ensure!(
            unsafe {
                self.api.FPDF_DeviceToPage(
                    self.raw,
                    0,
                    0,
                    GRID,
                    GRID,
                    0,
                    (x * GRID as f32).round() as _,
                    (y * GRID as f32).round() as _,
                    &mut u,
                    &mut v,
                )
            } != 0,
            "Bad page transform"
        );
        Ok(FS_POINTF {
            x: u as _,
            y: v as _,
        })
    }
    fn screen(&self, x: f64, y: f64) -> Pt {
        let (mut u, mut v) = (0, 0);
        unsafe {
            self.api
                .FPDF_PageToDevice(self.raw, 0, 0, GRID, GRID, 0, x, y, &mut u, &mut v);
        }
        [u as f32 / GRID as f32, v as f32 / GRID as f32]
    }
    fn glyphs(&self, geometry: bool) -> Vec<Glyph> {
        let api = self.api;
        let mut result = vec![];
        unsafe {
            let text = api.FPDFText_LoadPage(self.raw);
            if text.is_null() {
                return result;
            }
            for i in 0..api.FPDFText_CountChars(text).min(250_000) {
                let Some(ch) = char::from_u32(api.FPDFText_GetUnicode(text, i)) else {
                    continue;
                };
                let (mut l, mut r, mut b, mut t) = (0., 0., 0., 0.);
                let (a, z) = if geometry
                    && api.FPDFText_GetCharBox(text, i, &mut l, &mut r, &mut b, &mut t) != 0
                {
                    let (p, q) = (self.screen(l, t), self.screen(r, b));
                    (
                        [p[0].min(q[0]), p[1].min(q[1])],
                        [p[0].max(q[0]), p[1].max(q[1])],
                    )
                } else {
                    ([0., 0.], [0., 0.])
                };
                result.push(Glyph { ch, a, b: z });
            }
            api.FPDFText_ClosePage(text);
        }
        result
    }
    fn notes(&self) -> Vec<(Pt, String)> {
        let mut notes = vec![];
        let api = self.api;
        unsafe {
            for i in 0..api.FPDFPage_GetAnnotCount(self.raw).min(10000) {
                let annot = api.FPDFPage_GetAnnot(self.raw, i);
                if annot.is_null() {
                    continue;
                }
                if api.FPDFAnnot_GetSubtype(annot) == 1 {
                    let mut r = FS_RECTF {
                        left: 0.,
                        right: 0.,
                        top: 0.,
                        bottom: 0.,
                    };
                    let mut buf = vec![0u16; 4096];
                    let n = api.FPDFAnnot_GetStringValue(annot, "Contents", buf.as_mut_ptr(), 8192);
                    if (2..=8192).contains(&n) && api.FPDFAnnot_GetRect(annot, &mut r) != 0 {
                        notes.push((
                            self.screen(r.left as _, r.top as _),
                            String::from_utf16_lossy(&buf[..n as usize / 2 - 1]),
                        ));
                    }
                }
                api.FPDFPage_CloseAnnot(annot);
            }
        }
        notes
    }
    fn add(&self, m: &Mark, id: &str) -> Result<()> {
        let kind = match m.tool {
            Tool::Highlight => 9,
            Tool::Underline => 10,
            Tool::Note => 1,
            Tool::Ink => 15,
            Tool::Rect => 5,
            Tool::Oval => 6,
            _ => anyhow::bail!("Unsupported tool"),
        };
        let api = self.api;
        let annot = unsafe { api.FPDFPage_CreateAnnot(self.raw, kind) };
        ensure!(!annot.is_null(), "Unsupported PDF annotation");
        let result = self.configure(annot, m, id);
        unsafe {
            api.FPDFPage_CloseAnnot(annot);
        }
        result
    }
    fn configure(&self, annot: FPDF_ANNOTATION, m: &Mark, id: &str) -> Result<()> {
        let api = self.api;
        let pts = m
            .points
            .iter()
            .map(|p| self.to_pdf(*p))
            .collect::<Result<Vec<_>>>()?;
        ensure!(!pts.is_empty(), "Empty annotation");
        let mut r = FS_RECTF {
            left: f32::MAX,
            right: f32::MIN,
            bottom: f32::MAX,
            top: f32::MIN,
        };
        for p in &pts {
            r.left = r.left.min(p.x);
            r.right = r.right.max(p.x);
            r.top = r.top.max(p.y);
            r.bottom = r.bottom.min(p.y);
        }
        let c = m.color;
        unsafe {
            ensure!(
                api.FPDFAnnot_SetStringValue_str(annot, "NM", id) != 0,
                "Missing mark identifier"
            );
            ensure!(
                api.FPDFAnnot_SetFlags(annot, 4) != 0,
                "Cannot set annotation flags"
            );
            if m.tool == Tool::Note {
                r.right = r.left + 20.;
                r.bottom = r.top - 20.;
                ensure!(
                    api.FPDFAnnot_SetStringValue_str(annot, "Contents", &m.text) != 0,
                    "Note failed"
                );
            }
            if m.tool == Tool::Ink {
                ensure!(
                    api.FPDFAnnot_AddInkStroke(annot, pts.as_ptr(), pts.len() as _) >= 0,
                    "Ink failed"
                );
                r.left -= m.width;
                r.bottom -= m.width;
                r.top += m.width;
                r.right += m.width;
            }
            if matches!(m.tool, Tool::Ink | Tool::Rect | Tool::Oval) {
                ensure!(
                    api.FPDFAnnot_SetBorder(annot, 0., 0., m.width) != 0,
                    "Border failed"
                );
            }
            ensure!(api.FPDFAnnot_SetRect(annot, &r) != 0, "Bounds failed");
            if matches!(m.tool, Tool::Highlight | Tool::Underline) {
                let q = FS_QUADPOINTSF {
                    x1: r.left,
                    y1: r.top,
                    x2: r.right,
                    y2: r.top,
                    x3: r.left,
                    y3: r.bottom,
                    x4: r.right,
                    y4: r.bottom,
                };
                ensure!(
                    api.FPDFAnnot_AppendAttachmentPoints(annot, &q) != 0,
                    "Text markup failed"
                );
            }
            ensure!(
                api.FPDFAnnot_SetColor(
                    annot,
                    0,
                    c >> 16,
                    (c >> 8) & 255,
                    c & 255,
                    if m.tool == Tool::Highlight { 105 } else { 255 }
                ) != 0,
                "Color failed"
            );
        }
        Ok(())
    }
}

/// Always edit a fresh private document. Neither a partial failure nor a retry
/// can mutate the reader's cached document or duplicate a previously added mark.
pub fn save(engine: &Engine, path: &Path, base: &str, marks: &[Mark]) -> Result<String> {
    let meta = fs::symlink_metadata(path)?;
    ensure!(
        meta.is_file() && !meta.permissions().readonly(),
        "Cannot replace a link or read-only file"
    );
    let doc = engine.load(fs::read(path)?)?;
    ensure!(
        doc.hash == base,
        "File changed outside Sidebar PDF. Original left untouched."
    );
    let output = doc.write_marks(marks)?;
    let hash = blake3::hash(&output).to_hex().to_string();
    let dir = path.parent().context("Missing directory")?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(&output)?;
    tmp.as_file().set_permissions(meta.permissions())?;
    tmp.as_file().sync_all()?;
    ensure!(
        blake3::hash(&fs::read(tmp.path())?).to_hex().as_str() == hash,
        "Write verification failed"
    );
    ensure!(
        blake3::hash(&fs::read(path)?).to_hex().as_str() == base,
        "Source changed while saving"
    );
    let mut backup = tempfile::Builder::new()
        .prefix(".sidebar-original-")
        .suffix(".pdf")
        .tempfile_in(dir)?;
    backup.write_all(&doc._bytes)?;
    backup.as_file().sync_all()?;
    let (_, backup_path) = backup.keep()?;
    tmp.persist(path)
        .with_context(|| format!("Cannot replace file. Backup at {}", backup_path.display()))?;
    ensure!(
        fs::read(path).is_ok_and(|v| v == output),
        "Check backup at {}",
        backup_path.display()
    );
    let _ = fs::remove_file(backup_path);
    Ok(hash)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matches_ignore_case_and_line_breaks() {
        let glyphs = |s: &str| {
            s.chars()
                .map(|ch| Glyph {
                    ch,
                    a: [0., 0.],
                    b: [0., 0.],
                })
                .collect::<Vec<_>>()
        };
        let page = glyphs("Find the find\r\nthe finder; FIND");
        assert_eq!(matches(&page, "find"), [0..4, 9..13, 19..23, 27..31]);
        assert_eq!(matches(&page, "find the"), [0..8, 9..18]);
        assert!(matches(&page, "  ").is_empty());
        assert_eq!(matches(&glyphs("aaaa"), "aa"), [0..2, 2..4]);
    }
    #[test]
    fn roundtrip() -> Result<()> {
        let e = Engine::init()?;
        let bytes = include_bytes!("../tests/reader.pdf").to_vec();
        let doc = e.load(bytes.clone())?;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("two views ü.pdf");
        fs::write(&path, &bytes)?;
        let before = doc.render(0, 900, 0)?;
        assert!(doc.text(0)?.contains("long documents"));
        let hits = doc.find(0, "LONG   documents")?;
        assert!(!hits.is_empty() && hits.iter().all(|h| h.page == 0 && h.len >= 14));
        let tools = [
            Tool::Highlight,
            Tool::Underline,
            Tool::Note,
            Tool::Ink,
            Tool::Rect,
            Tool::Oval,
        ];
        let marks = tools
            .iter()
            .enumerate()
            .map(|(i, tool)| {
                let y = 0.1 + 0.13 * i as f32;
                Mark {
                    tool: *tool,
                    page: 0,
                    points: vec![[0.15, y], [0.52, y + 0.055]],
                    color: 0xe17f24,
                    width: 3.,
                    text: "Hello ✓".into(),
                }
            })
            .collect::<Vec<_>>();
        assert!(save(&e, &path, "stale", &marks).is_err());
        assert_eq!(fs::read(&path)?, bytes);
        save(&e, &path, &doc.hash, &marks)?;
        let out = fs::read(&path)?;
        if let Some(to) = std::env::var_os("SIDEBAR_TEST_COPY") {
            fs::write(to, &out)?;
        }
        #[cfg(feature = "pdf_oxide")]
        {
            use pdf_oxide::{
                document::PdfDocument,
                rendering::{RenderOptions, render_page},
            };
            let original = PdfDocument::from_bytes(bytes)?;
            let saved = PdfDocument::from_bytes(out.clone())?;
            assert!(original.extract_text(0)?.contains("long documents"));
            assert_eq!(saved.page_count()?, doc.count);
            let mut options = RenderOptions::default();
            options.dpi = 109;
            let original =
                image::load_from_memory(&render_page(&original, 0, &options)?.data)?.into_rgba8();
            let saved =
                image::load_from_memory(&render_page(&saved, 0, &options)?.data)?.into_rgba8();
            assert_eq!(original.dimensions(), saved.dimensions());
            for m in &marks {
                let y = ((m.points[0][1] - 0.01) * saved.height() as f32) as u32;
                let different = (y..y + saved.height() / 10).any(|row| {
                    (0..saved.width())
                        .any(|x| original.get_pixel(x, row) != saved.get_pixel(x, row))
                });
                eprintln!("PDF Oxide rendered {:?}: {different}", m.tool);
            }
        }
        let check = e.load(out)?;
        let after = check.render(0, 900, 0)?;
        assert_eq!(after.notes[0].1, "Hello ✓");
        assert_eq!(doc.text(0)?, check.text(0)?);
        for m in marks {
            let start = ((m.points[0][1] - 0.01) * after.height as f32) as usize * 3600;
            let end = start + ((after.height as f32 * 0.09) as usize) * 3600;
            assert!(
                before.data[start..end] != after.data[start..end],
                "missing {:?}",
                m.tool
            );
        }
        // PDFium is initialized once per process, so the link checks share this engine.
        links(&e)
    }

    /// Two 200x400 pages: page 1 links to a point on page 2 and to a website, and prints
    /// a bare URL that PDFium should detect in the text.
    fn links(e: &Engine) -> Result<()> {
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>",
            "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 400] /Annots [5 0 R 6 0 R] \
             /Contents 7 0 R /Resources << /Font << /F1 8 0 R >> >> >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 400] >>",
            "<< /Type /Annot /Subtype /Link /Rect [20 300 100 340] /Border [0 0 0] \
             /Dest [4 0 R /XYZ 0 100 null] >>",
            "<< /Type /Annot /Subtype /Link /Rect [20 200 100 240] /Border [0 0 0] \
             /A << /S /URI /URI (https://example.com/a) >> >>",
            "<< /Length 52 >>\nstream\nBT /F1 10 Tf 20 100 Td (https://example.org/b) Tj ET\nendstream",
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
        ];
        let mut pdf = String::from("%PDF-1.4\n");
        let mut offsets = vec![];
        for (i, o) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            pdf += &format!("{} 0 obj\n{o}\nendobj\n", i + 1);
        }
        let xref = pdf.len();
        pdf += &format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
        for o in offsets {
            pdf += &format!("{o:010} 00000 n \n");
        }
        pdf += &format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        );
        let doc = e.load(pdf.into_bytes())?;
        let links = doc.render(0, 200, 0)?.links;
        let near = |a: Pt, b: Pt| (a[0] - b[0]).abs() < 0.01 && (a[1] - b[1]).abs() < 0.01;
        assert_eq!(links.len(), 3, "{links:?}");
        let Target::Page(1, Some(at)) = links[0].target else {
            panic!("{:?}", links[0].target)
        };
        assert!(near(at, [0., 0.75]), "{at:?}");
        assert!(near(links[0].a, [0.1, 0.15]) && near(links[0].b, [0.5, 0.25]));
        assert_eq!(links[1].target, Target::Uri("https://example.com/a".into()));
        assert_eq!(links[2].target, Target::Uri("https://example.org/b".into()));
        assert!(links[2].a[1] > 0.7 && links[2].b[1] < 0.8, "{:?}", links[2]);
        Ok(())
    }
}
