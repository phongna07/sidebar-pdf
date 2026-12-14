#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod field;
mod icons;
mod model;
mod pdf;
mod reader;
mod theme;
mod ui;
mod worker;
use gpui::{prelude::*, *};
use model::{Id, Mark, Pt, Session, Tool};
use reader::PageImage;
use std::{
    cell::Cell,
    collections::{HashMap, HashSet, VecDeque},
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};
use theme::{Accent, Palette, Theme};
use worker::{Event, Job, Key, Store, Worker};

const COLORS: [u32; 6] = [0xffc536, 0xf46066, 0x7255db, 0x288adb, 0x18ad82, 0x30384a];

enum Input {
    Tabs,
    Group(Option<Id>),
    Page,
    Find,
    Note(Id, Mark),
}
impl Input {
    fn title(&self) -> &'static str {
        match self {
            Input::Tabs => "Search tabs",
            Input::Page => "Go to page",
            Input::Find => "Find in document",
            Input::Note(..) => "Sticky note",
            Input::Group(None) => "New group",
            Input::Group(Some(_)) => "Rename group",
        }
    }
}
/// The last search run from the find box and the hit it is on.
struct Search {
    path: PathBuf,
    query: String,
    /// Hits found so far, in page order.
    hits: Vec<pdf::Hit>,
    /// The hit shown, by page and first glyph, so it holds while more hits arrive.
    current: Option<(usize, usize)>,
    /// The page in view when the search began, and whether it ran backwards from there.
    from: usize,
    back: bool,
    /// Whether the whole document was searched.
    done: bool,
    /// Whether the current hit stays highlighted after the find box closes.
    shown: bool,
}
impl Search {
    fn index(&self) -> Option<usize> {
        let c = self.current?;
        self.hits.iter().position(|h| (h.page, h.start) == c)
    }
    fn same(&self, path: &PathBuf, query: &str) -> bool {
        self.path == *path && self.query.to_lowercase() == query.to_lowercase()
    }
}
enum Close {
    Tabs(Vec<Id>, Option<Id>),
    Quit,
}
struct Reader {
    state: Session,
    palette: Palette,
    settings: bool,
    store: Store,
    worker: Worker,
    focus: FocusHandle,
    cache: HashMap<Key, Rc<PageImage>>,
    order: VecDeque<Key>,
    /// Device pixels per logical pixel, so pages render at exactly the size they show.
    scale: f32,
    requested: Vec<Key>,
    reloading: HashSet<PathBuf>,
    info: HashMap<PathBuf, (usize, String)>,
    errors: HashMap<PathBuf, String>,
    rects: HashMap<Id, Rc<Cell<Bounds<Pixels>>>>,
    status: String,
    tool: Tool,
    color: usize,
    stroke: f32,
    tools: bool,
    drawing: Option<(Id, reader::Sheet, Mark)>,
    selection: Option<(Id, String, Vec<Mark>)>,
    input: Option<(Input, field::Field)>,
    selected: Vec<Id>,
    menu: Option<Id>,
    /// Where the open menu was summoned by a right click; `None` attaches it to its button.
    menu_at: Option<Point<Pixels>>,
    /// Where a sticky note was placed, for its text box to open beside it.
    input_at: Option<Point<Pixels>>,
    stroke_menu: bool,
    resize: Option<bool>,
    peek: bool,
    close: Option<Close>,
    saving: Vec<PathBuf>,
    revision: u64,
    search: Option<Search>,
    /// The touchpad scroll gesture in progress, including the glide after the fingers lift.
    scroll_gesture: Option<ScrollGesture>,
    /// The scrollbar being dragged: its pane, whether it is the vertical one, and where along
    /// the thumb the pointer grabbed it, plus a page to measure by while the pages it scrolls
    /// to are still rendering.
    scrollbar: Option<(Id, bool, Pixels, reader::Sheet)>,
    /// The pane whose link is under the pointer, for the hand cursor.
    link_hover: Option<Id>,
}
#[derive(Clone, Copy)]
struct ScrollGesture {
    /// Whether it zooms, decided when it starts.
    zoom: bool,
    /// When its last event arrived.
    last: Instant,
    /// The pane it started on, and the focused pane at that moment.
    pane: Id,
    active: Option<Id>,
    /// Set once the tab or the focused pane changes; the rest of the gesture is dropped.
    dead: bool,
}
impl Reader {
    fn new(mut state: Session, store: Store, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let initial = std::env::args_os().skip(1).map(PathBuf::from).collect();
        let (worker, events) = Worker::start();
        let incoming = store.1.clone();
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(paths) = incoming.recv().await {
                if cx
                    .update(|w, cx| {
                        this.update(cx, |s, cx| {
                            w.activate_window();
                            if !paths.is_empty() {
                                s.open(paths);
                                s.sync(cx);
                            }
                        })
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let entity = cx.weak_entity();
        window.on_window_should_close(cx, move |_, cx| {
            entity
                .update(cx, |this, cx| {
                    if !this.saving.is_empty() {
                        return false;
                    }
                    if this.dirty().is_empty() {
                        return this.flush();
                    }
                    this.close = Some(Close::Quit);
                    cx.notify();
                    false
                })
                .unwrap_or(true)
        });
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = events.recv().await {
                if cx
                    .update(|window, cx| this.update(cx, |s, cx| s.event(event, window, cx)))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        state.drafts.retain(|_, d| !d.marks.is_empty());
        let recovered = !state.drafts.is_empty();
        cx.observe_window_appearance(window, |s, w, cx| {
            s.palette = s.state.theme.apply(s.state.accent, w);
            cx.notify();
        })
        .detach();
        let mut s = Self {
            palette: state.theme.apply(state.accent, window),
            settings: false,
            state,
            store,
            worker,
            focus,
            cache: HashMap::new(),
            order: VecDeque::new(),
            scale: window.scale_factor(),
            requested: vec![],
            reloading: HashSet::new(),
            info: HashMap::new(),
            errors: HashMap::new(),
            rects: HashMap::new(),
            status: String::new(),
            tool: Tool::Select,
            color: 0,
            stroke: 2.,
            tools: false,
            drawing: None,
            selection: None,
            input: None,
            selected: vec![],
            menu: None,
            menu_at: None,
            input_at: None,
            stroke_menu: false,
            resize: None,
            peek: false,
            close: None,
            saving: vec![],
            revision: 0,
            search: None,
            scroll_gesture: None,
            scrollbar: None,
            link_hover: None,
        };
        s.open(initial);
        if recovered {
            s.status = "Recovered unsaved marks. Review before saving.".into();
        }
        s.sync(cx);
        #[cfg(feature = "visual-test")]
        if let (Some(dest), Some(_)) = (
            std::env::var_os("SIDEBAR_CAPTURE"),
            std::env::var_os("SIDEBAR_PDF_HOME"),
        ) {
            s.tools = true;
            cx.spawn_in(window, async move |this, cx| {
                for _ in 0..100 {
                    cx.background_executor()
                        .timer(Duration::from_millis(100))
                        .await;
                    let ready = this
                        .read_with(cx, |s, _| {
                            s.state.visible().all(|id| {
                                s.cache.contains_key(&s.key(id, s.state.tab(id).pos.page))
                            })
                        })
                        .unwrap_or(false);
                    if ready {
                        break;
                    }
                }
                cx.background_executor()
                    .timer(Duration::from_millis(350))
                    .await;
                cx.update(|w, cx| {
                    w.render_to_image().unwrap().save(dest).unwrap();
                    let _ = this.update(cx, |s, _| s.flush());
                    w.remove_window();
                })
                .unwrap();
            })
            .detach();
        }
        s
    }
    fn open(&mut self, paths: Vec<PathBuf>) {
        for p in paths {
            if p.extension().is_some_and(|s| s.eq_ignore_ascii_case("pdf")) {
                let path = std::path::absolute(&p).unwrap_or(p);
                self.state.open(path);
            }
        }
        self.menu = None;
        self.selected.clear();
        self.input = None;
    }
    fn pick(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            if let Some(files) = rfd::AsyncFileDialog::new()
                .add_filter("PDF documents", &["pdf"])
                .pick_files()
                .await
            {
                let paths = files.into_iter().map(|f| f.path().to_owned()).collect();
                let _ = this.update(cx, |s, cx| {
                    s.open(paths);
                    s.sync(cx);
                });
            }
        })
        .detach()
    }
    fn persist(&mut self) {
        self.revision += 1;
        if let Err(e) = self.store.put(&self.state) {
            self.status = e.to_string();
        }
    }
    fn persist_later(&mut self, cx: &mut Context<Self>) {
        self.revision += 1;
        let rev = self.revision;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(280))
                .await;
            let _ = this.update(cx, |s, _| {
                if s.revision == rev {
                    s.persist()
                }
            });
        })
        .detach();
    }
    fn flush(&mut self) -> bool {
        if let Err(e) = self.store.put(&self.state).and_then(|_| self.store.flush()) {
            self.status = format!("Could not save session: {e}");
            false
        } else {
            true
        }
    }
    fn sync(&mut self, cx: &mut Context<Self>) {
        self.persist();
        self.schedule();
        cx.notify()
    }
    fn dirty(&self) -> Vec<PathBuf> {
        self.state
            .drafts
            .iter()
            .filter(|(_, d)| !d.marks.is_empty())
            .map(|(p, _)| p.clone())
            .collect()
    }
    fn closing(&self) -> Vec<PathBuf> {
        let mut files = self.dirty();
        if let Some(Close::Tabs(ids, _)) = &self.close {
            files.retain(|p| {
                !self
                    .state
                    .tabs
                    .iter()
                    .any(|t| t.path == *p && !ids.contains(&t.id))
            });
        }
        files
    }
    fn close_tabs(&mut self, ids: Vec<Id>, group: Option<Id>, window: &mut Window) {
        if !self.saving.is_empty() {
            self.status = "Wait for Save to finish before closing tabs.".into();
            return;
        }
        self.close = Some(Close::Tabs(ids, group));
        if self.closing().is_empty() {
            self.complete_close(window)
        }
    }
    fn complete_close(&mut self, window: &mut Window) {
        for p in self.closing() {
            self.state.drafts.remove(&p);
        }
        match self.close.take() {
            Some(Close::Tabs(ids, group)) => {
                let paths = ids
                    .iter()
                    .filter_map(|id| {
                        self.state
                            .tabs
                            .iter()
                            .find(|t| t.id == *id)
                            .map(|t| t.path.clone())
                    })
                    .collect::<Vec<_>>();
                self.state.close(&ids, group);
                for path in paths {
                    if !self.state.tabs.iter().any(|t| t.path == path) {
                        self.state.drafts.remove(&path);
                        self.reload(path, window);
                    }
                }
                self.drawing = None;
                self.selection = None;
                self.selected.clear();
                self.menu = None;
                self.input = None;
                self.rects.retain(|id, _| !ids.contains(id));
            }
            Some(Close::Quit) if self.flush() => window.remove_window(),
            _ => {}
        }
    }
    fn refresh(&mut self, id: Id, window: &mut Window) {
        let path = self.state.tab(id).path.clone();
        if self.saving.contains(&path) {
            return;
        }
        if self
            .state
            .drafts
            .get(&path)
            .is_some_and(|d| !d.marks.is_empty())
        {
            self.status = "Save or discard unsaved annotations before refreshing.".into();
            return;
        }
        // Redo history and selections refer to the old document's pages.
        self.state.drafts.remove(&path);
        self.selection = None;
        self.drawing = None;
        self.status.clear();
        self.reload(path, window);
    }
    fn reload(&mut self, path: PathBuf, window: &mut Window) {
        self.errors.remove(&path);
        self.invalidate(&path, window);
        // Ignore in-flight renders until the worker has dropped the old document.
        if self.reloading.insert(path.clone())
            && self.worker.tx.send(Job::Reload(path.clone())).is_err()
        {
            self.reloading.remove(&path);
            self.errors.insert(path, "PDF worker unavailable".into());
        }
    }
    fn invalidate(&mut self, path: &PathBuf, window: &mut Window) {
        if self.search.as_ref().is_some_and(|s| &s.path == path) {
            self.search = None;
        }
        self.info.remove(path);
        self.order.retain(|k| &k.path != path);
        self.cache.retain(|k, v| {
            if &k.path != path {
                return true;
            }
            let _ = window.drop_image(v.image.clone());
            false
        });
        self.requested.clear();
    }
    fn save(&mut self, files: Vec<PathBuf>) {
        if !self.saving.is_empty() {
            return;
        }
        for p in files {
            if let Some(d) = self.state.drafts.get(&p).filter(|d| !d.marks.is_empty()) {
                self.saving.push(p.clone());
                let _ = self
                    .worker
                    .tx
                    .send(Job::Save(p, d.base.clone(), d.marks.clone()));
            }
        }
        self.status = if self.saving.is_empty() {
            "No unsaved annotations"
        } else {
            "Saving…"
        }
        .into();
    }
    fn event(&mut self, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Invalidated(path) => {
                self.reloading.remove(&path);
            }
            Event::Ready(k, count, hash, r) => {
                if self.reloading.contains(&k.path)
                    || !self.state.tabs.iter().any(|t| t.path == k.path)
                {
                    return;
                }
                for t in self.state.tabs.iter_mut().filter(|t| t.path == k.path) {
                    t.pos.page = t.pos.row_start(t.pos.page.min(count - 1));
                }
                if self
                    .state
                    .drafts
                    .get(&k.path)
                    .is_some_and(|d| !d.marks.is_empty() && d.base != hash)
                {
                    self.errors.insert(
                        k.path.clone(),
                        "The PDF changed since these edits. Close and discard the draft to reload."
                            .into(),
                    );
                }
                self.info.insert(k.path.clone(), (count, hash));
                self.requested.retain(|x| x != &k);
                if !self.cache.contains_key(&k) {
                    let buf = image::RgbaImage::from_raw(r.width, r.height, r.data).unwrap();
                    let image = Arc::new(RenderImage::new([image::Frame::new(buf)]));
                    self.cache.insert(
                        k.clone(),
                        Rc::new(PageImage {
                            image,
                            size: [r.width as f32, r.height as f32],
                            glyphs: r.glyphs,
                            notes: r.notes,
                            links: r.links,
                        }),
                    );
                    self.order.push_back(k);
                }
                // Never evict a page that is on screen (or just below it) in either pane.
                let visible = self
                    .state
                    .visible()
                    .flat_map(|id| {
                        let page = self.state.tab(id).pos.page;
                        (page..page + self.ahead(id)).map(move |n| (id, n))
                    })
                    .map(|(id, n)| self.key(id, n))
                    .collect::<Vec<_>>();
                // Until a page's image at its current size arrives, the older sizes of it
                // stand in on screen, so they stay too.
                let pending: Vec<_> = visible
                    .iter()
                    .filter(|v| !self.cache.contains_key(*v))
                    .cloned()
                    .collect();
                let kept = |k: &Key| {
                    visible.contains(k)
                        || pending.iter().any(|v| {
                            v.path == k.path && v.page == k.page && v.rotation == k.rotation
                        })
                };
                while self
                    .cache
                    .values()
                    .map(|p| p.size[0] * p.size[1] * 4.)
                    .sum::<f32>()
                    > 384. * 1024. * 1024.
                {
                    let Some(i) = self.order.iter().position(|k| !kept(k)) else {
                        break;
                    };
                    let old = self.order.remove(i).unwrap();
                    if let Some(data) = self.cache.remove(&old) {
                        let _ = window.drop_image(data.image.clone());
                    }
                }
            }
            Event::Error(p, e) => {
                if self.reloading.contains(&p) {
                    return;
                }
                self.errors.insert(p, e);
            }
            Event::Fatal(e) => self.status = format!("PDF engine unavailable: {e}"),
            Event::Found(p, q, hits, done) => {
                if let Some(s) = self.search.as_mut().filter(|s| s.path == p && s.query == q) {
                    s.hits = hits;
                    s.done = done;
                    // Hits arrive from the page in view onwards, so a forward search can
                    // show the first one at once; a backward one waits for the rest.
                    let first = if s.current.is_some() || s.hits.is_empty() {
                        None
                    } else if s.back {
                        done.then(|| {
                            s.hits
                                .iter()
                                .rposition(|h| h.page < s.from)
                                .unwrap_or(s.hits.len() - 1)
                        })
                    } else {
                        Some(s.hits.iter().position(|h| h.page >= s.from).unwrap_or(0))
                    };
                    let none = s.hits.is_empty();
                    let hit = first.map(|i| s.hits[i]);
                    if let Some(hit) = hit {
                        s.current = Some((hit.page, hit.start));
                    }
                    if done {
                        self.status = if none {
                            format!("No matches for “{q}”")
                        } else {
                            String::new()
                        };
                    }
                    if let Some(hit) = hit
                        && let Some(id) = self
                            .state
                            .active()
                            .filter(|id| self.state.tab(*id).path == p)
                    {
                        self.reveal(id, hit);
                        self.persist();
                    }
                }
            }
            Event::Saved(p, res) => {
                self.saving.retain(|x| x != &p);
                match res {
                    Ok(_) => {
                        self.state.drafts.remove(&p);
                        self.errors.remove(&p);
                        self.invalidate(&p, window);

                        self.status = "Saved to PDF".into();
                        if self.saving.is_empty() && self.close.is_some() {
                            self.complete_close(window);
                        }
                        self.persist();
                    }
                    Err(e) => {
                        self.status = format!("Save failed: {e:#}");
                        self.close = None;
                    }
                }
            }
        }
        self.schedule();
        cx.notify();
    }
    fn edit(&mut self, id: Id, f: impl FnOnce(&mut Vec<Mark>)) {
        let path = self.state.tab(id).path.clone();
        if self.saving.contains(&path) {
            return;
        }
        let Some((_, hash)) = self.info.get(&path) else {
            return;
        };
        let d = self.state.drafts.entry(path).or_default();
        if d.marks.is_empty() {
            d.base = hash.clone();
        }
        d.edit(f);
        self.status.clear();
    }
    fn undo(&mut self, redo: bool) {
        if let Some(id) = self.state.active() {
            let p = self.state.tab(id).path.clone();
            if !self.saving.contains(&p)
                && let Some(d) = self.state.drafts.get_mut(&p)
            {
                d.undo(redo);
            }
        }
    }
    fn zoom(&mut self, id: Id, factor: f32) {
        self.state.tab_mut(id).pos.zoom_by(factor);
    }
    fn jump(&mut self, id: Id, n: usize) {
        let t = self.state.tab_mut(id);
        if let Some((count, _)) = self.info.get(&t.path) {
            t.pos.page = t.pos.row_start(n.min(count - 1));
            t.pos.offset = 0.;
        }
    }
    /// Switches between one page per row and two pages side by side, keeping the page in
    /// view.
    fn toggle_spread(&mut self, id: Id) {
        let p = &mut self.state.tab_mut(id).pos;
        p.spread = !p.spread;
        p.page = p.row_start(p.page);
        p.pan = 0.;
        self.status = if p.spread {
            "Two pages side by side"
        } else {
            "Single page"
        }
        .into();
    }
    /// Opens the find box with the last search's text selected.
    fn open_find(&mut self) {
        let last = self.search.as_ref().map(|s| s.query.clone());
        self.input = Some((Input::Find, field::Field::filled(last.unwrap_or_default())));
    }
    /// Searches the document for the find box's text, or once that search has run, moves to
    /// its next hit (or previous one, going backwards), wrapping around at either end.
    fn find(&mut self, id: Id, forward: bool) {
        let query = match &self.input {
            Some((Input::Find, f)) => f.text.trim().to_owned(),
            _ => self
                .search
                .as_ref()
                .map(|s| s.query.clone())
                .unwrap_or_default(),
        };
        if query.is_empty() {
            return;
        }
        let t = self.state.tab(id);
        let (path, page) = (t.path.clone(), t.pos.page);
        if let Some(s) = self.search.as_mut().filter(|s| s.same(&path, &query)) {
            s.shown = true;
            // Until the first hit arrives there is nowhere to move to.
            if let Some(i) = s.index() {
                let n = s.hits.len();
                let hit = s.hits[if forward {
                    (i + 1) % n
                } else {
                    (i + n - 1) % n
                }];
                s.current = Some((hit.page, hit.start));
                self.reveal(id, hit);
            }
            return;
        }
        let _ = self
            .worker
            .tx
            .send(Job::Find(path.clone(), page, query.clone()));
        self.search = Some(Search {
            path,
            query,
            hits: vec![],
            current: None,
            from: page,
            back: !forward,
            done: false,
            shown: true,
        });
        self.status = "Searching…".into();
    }
    fn submit(&mut self) {
        let Some((input, value)) = self.input.take() else {
            return;
        };
        let text = value.text.trim().to_owned();
        let active = self.state.active();
        match input {
            Input::Tabs => {
                if let Some(id) = self
                    .filtered()
                    .into_iter()
                    .find(|id| self.matches(*id, &text))
                {
                    self.state.select(id)
                }
            }
            Input::Group(Some(g)) => {
                if !text.is_empty()
                    && let Some(group) = self.state.groups.iter_mut().find(|x| x.id == g)
                {
                    group.name = text
                }
            }
            Input::Group(None) => {
                if !text.is_empty() {
                    let g = self.state.group(text);
                    self.state.move_tabs(&self.selected, Some(g), None, false);
                    self.selected.clear();
                }
            }
            Input::Page => {
                if let (Some(id), Ok(n)) = (active, text.parse::<usize>()) {
                    self.jump(id, n.saturating_sub(1));
                }
            }
            // Enter steps through hits in the find box instead; see `Reader::find`.
            Input::Find => {}
            Input::Note(id, mut m) => {
                if !text.is_empty() {
                    m.text = text;
                    self.edit(id, |v| v.push(m));
                }
            }
        }
    }
    fn set_appearance(&mut self, theme: Theme, accent: Accent, w: &Window, cx: &mut Context<Self>) {
        if self.state.theme != theme || self.state.accent != accent {
            self.state.theme = theme;
            self.state.accent = accent;
            self.palette = theme.apply(accent, w);
            self.persist();
            cx.notify();
        }
    }
    fn show_settings(&mut self) {
        self.menu = None;
        self.peek = false;
        self.settings = true;
    }
    fn keypress(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        let key = k.key.as_str();
        let ctrl = k.modifiers.control || k.modifiers.platform;
        let shift = k.modifiers.shift;
        if self.close.is_some() {
            if key == "escape" && self.saving.is_empty() {
                self.close = None;
                cx.notify()
            }
            return;
        }
        if self.settings {
            match key {
                "escape" | "enter" => {
                    self.settings = false;
                    cx.notify();
                }
                "up" | "down" => {
                    let next = self.state.theme.step(key == "down");
                    self.set_appearance(next, self.state.accent, w, cx);
                }
                "left" | "right" => {
                    let next = self.state.accent.step(key == "right");
                    self.set_appearance(self.state.theme, next, w, cx);
                }
                _ => {}
            }
            return;
        }
        if ctrl && key == "," {
            self.show_settings();
            cx.notify();
            return;
        }
        if self.input.is_some() {
            match key {
                "escape" => self.input = None,
                "enter" | "f3" if matches!(self.input, Some((Input::Find, _))) => {
                    if let Some(id) = self.state.active() {
                        self.find(id, !shift)
                    }
                }
                "enter" => self.submit(),
                // Typed characters go on to the field's platform text input.
                _ if !self.field_key(k, cx) => return,
                _ => {}
            }
            cx.stop_propagation();
            self.sync(cx);
            return;
        }
        match (ctrl, key) {
            (_, "escape") => {
                self.drawing = None;
                self.menu = None;
                self.stroke_menu = false;
                self.selected.clear();
                self.status.clear();
                self.selection = None;
                self.tool = Tool::Select;
                if let Some(s) = &mut self.search {
                    s.shown = false;
                }
            }
            (true, "o") => self.pick(cx),
            (true, "b") => self.state.collapsed = !self.state.collapsed,
            (true, "t") if shift => self.state.reopen(),
            (true, "a") if shift => {
                self.state.collapsed = false;
                self.input = Some((Input::Tabs, field::Field::default()));
            }
            (true, "z") => self.undo(shift),
            (true, "y") => self.undo(true),
            (true, "c") => {
                if let Some((_, text, _)) = &self.selection {
                    cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                    self.status = "Copied selection".into();
                }
            }
            _ => {
                if let Some(id) = self.state.active() {
                    let t = self.state.tab(id);
                    let (page, step) = (t.pos.page, t.pos.step());
                    match (ctrl, key) {
                        (true, "tab") => {
                            let n = self.state.tabs.len();
                            let i = self.state.tabs.iter().position(|x| x.id == id).unwrap();
                            self.state.select(
                                self.state.tabs[(i + if shift { n - 1 } else { 1 }) % n].id,
                            );
                        }
                        (true, "w") => self.close_tabs(vec![id], None, w),
                        (true, "r") => self.refresh(id, w),
                        (true, "s") => self.save(vec![t.path.clone()]),
                        (true, "g") => self.input = Some((Input::Page, field::Field::default())),
                        (true, "f") => self.open_find(),
                        (_, "f3") => self.find(id, !shift),
                        (true, "=" | "+") => self.zoom(id, 1.15),
                        (true, "-") => self.zoom(id, 1. / 1.15),
                        (true, "0") => {
                            self.state.tab_mut(id).pos.zoom = 1.;
                            self.state.tab_mut(id).pos.fit_page = false;
                        }
                        (true, "2") => self.toggle_spread(id),
                        (_, "pagedown" | "right" | "space") => self.jump(id, page + step),
                        (_, "pageup" | "left") => self.jump(id, page.saturating_sub(step)),
                        (_, "down") => self.scroll(id, 64., 0.),
                        (_, "up") => self.scroll(id, -64., 0.),
                        (_, "home") => self.jump(id, 0),
                        (_, "end") => self.jump(id, usize::MAX),
                        _ => return,
                    }
                }
            }
        }
        self.sync(cx);
    }
}

fn main() {
    let (state, store) = match Store::open() {
        Ok(Some(v)) => v,
        Ok(None) => return,
        Err(e) => {
            rfd::MessageDialog::new()
                .set_title("Cannot load workspace")
                .set_description(format!("{e:#}"))
                .show();
            return;
        }
    };
    gpui_platform::application()
        .with_assets(icons::Icons)
        .run(move |cx| {
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit()
                }
            })
            .detach();
            let bounds = Bounds::centered(None, size(px(1210.), px(810.)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Maximized(bounds)),
                    window_min_size: Some(size(px(790.), px(510.))),
                    ..Default::default()
                },
                move |w, cx| {
                    w.set_window_title("Sidebar PDF");
                    #[cfg(windows)]
                    set_window_icons(w);
                    cx.new(|cx| Reader::new(state, store, w, cx))
                },
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}

/// Sets title bar and taskbar icons sized for the window's display scaling.
///
/// GPUI registers the executable's icon resource 1 (embedded by build.rs) at the system's
/// default size, which Windows then stretches on scaled displays. The icons stay loaded for
/// the life of the process, which matches the single main window.
#[cfg(windows)]
fn set_window_icons(window: &Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::{
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi},
            WindowsAndMessaging::{
                ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW, SM_CXICON,
                SM_CXSMICON, SendMessageW, WM_SETICON,
            },
        },
    };

    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::Win32(win) = handle.as_raw() else {
        return;
    };
    let hwnd = win.hwnd.get() as _;
    // SAFETY: The window handle is valid for these calls, the module handle refers to this
    // executable, and resource 1 is passed as an integer resource identifier.
    unsafe {
        let dpi = GetDpiForWindow(hwnd);
        let module = GetModuleHandleW(std::ptr::null());
        for (kind, metric) in [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)] {
            let edge = GetSystemMetricsForDpi(metric, dpi);
            let icon = LoadImageW(module, 1 as _, IMAGE_ICON, edge, edge, LR_DEFAULTCOLOR);
            if !icon.is_null() {
                SendMessageW(hwnd, WM_SETICON, kind as usize, icon as isize);
            }
        }
    }
}
