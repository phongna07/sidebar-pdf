use serde::{Deserialize, Serialize};
use std::{collections::HashMap, path::PathBuf};

pub type Id = u64;
pub type Pt = [f32; 2];
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Tool {
    Select,
    Highlight,
    Underline,
    Note,
    Ink,
    Rect,
    Oval,
    Erase,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Mark {
    pub page: usize,
    pub tool: Tool,
    pub color: u32,
    pub width: f32,
    // Fractions of the displayed crop box before user rotation, origin at top left.
    pub points: Vec<Pt>,
    pub text: String,
}

impl Mark {
    pub fn bounds(&self) -> (Pt, Pt) {
        self.points
            .iter()
            .fold(([1., 1.], [0., 0.]), |(mut a, mut b), p| {
                for i in 0..2 {
                    a[i] = a[i].min(p[i]);
                    b[i] = b[i].max(p[i]);
                }
                (a, b)
            })
    }
    pub fn hit(&self, p: Pt) -> bool {
        let (a, b) = self.bounds();
        if self.tool == Tool::Ink {
            return self.points.windows(2).any(|v| {
                let (x, y) = (v[1][0] - v[0][0], v[1][1] - v[0][1]);
                let (u, w) = (p[0] - v[0][0], p[1] - v[0][1]);
                let t = ((u * x + w * y) / (x * x + y * y).max(1e-10)).clamp(0., 1.);
                (u - x * t).hypot(w - y * t) < 0.012
            });
        }
        let margin = if self.tool == Tool::Note {
            0.035
        } else {
            0.006
        };
        (0..2).all(|i| p[i] >= a[i] - margin && p[i] <= b[i] + margin)
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Draft {
    pub base: String,
    pub marks: Vec<Mark>,
    #[serde(skip)]
    pub undo: Vec<Vec<Mark>>,
    #[serde(skip)]
    pub redo: Vec<Vec<Mark>>,
}
impl Draft {
    pub fn edit(&mut self, f: impl FnOnce(&mut Vec<Mark>)) {
        if self.undo.len() >= 64 {
            self.undo.remove(0);
        }
        self.undo.push(self.marks.clone());
        self.redo.clear();
        f(&mut self.marks);
    }
    pub fn undo(&mut self, redo: bool) {
        let (from, to) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        if let Some(m) = from.pop() {
            to.push(std::mem::replace(&mut self.marks, m));
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Position {
    pub page: usize,
    pub offset: f32,
    pub pan: f32,
    pub zoom: f32,
    pub fit_page: bool,
    pub rotation: u8,
    /// Two pages side by side per row instead of one. `page` then always starts a row.
    #[serde(default)]
    pub spread: bool,
}
impl Default for Position {
    fn default() -> Self {
        Self {
            page: 0,
            offset: 0.,
            pan: 0.,
            zoom: 1.,
            fit_page: false,
            rotation: 0,
            spread: false,
        }
    }
}
impl Position {
    /// Pages per row.
    pub fn step(&self) -> usize {
        if self.spread { 2 } else { 1 }
    }
    /// The first page of the row that holds page `n`.
    pub fn row_start(&self, n: usize) -> usize {
        n / self.step() * self.step()
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Tab {
    pub id: Id,
    pub path: PathBuf,
    pub group: Option<Id>,
    pub pinned: bool,
    pub pos: Position,
}
impl Tab {
    pub fn title(&self) -> String {
        self.path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Group {
    pub id: Id,
    pub name: String,
    pub color: usize,
    pub collapsed: bool,
}
#[derive(Default, Clone, Serialize, Deserialize)]
struct Batch {
    tabs: Vec<(usize, Tab)>,
    group: Option<(usize, Group)>,
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub theme: crate::theme::Theme,
    pub accent: crate::theme::Accent,
    pub tabs: Vec<Tab>,
    pub groups: Vec<Group>,
    pub panes: Vec<Id>,
    pub focus: usize,
    pub width: f32,
    pub collapsed: bool,
    pub split: f32,
    pub drafts: HashMap<PathBuf, Draft>,
    pub history: Vec<(PathBuf, Position)>,
    closed: Vec<Batch>,
    next: Id,
}
impl Default for Session {
    fn default() -> Self {
        Self {
            theme: Default::default(),
            accent: Default::default(),
            tabs: vec![],
            groups: vec![],
            panes: vec![],
            focus: 0,
            width: 258.,
            collapsed: false,
            split: 0.5,
            drafts: HashMap::new(),
            history: vec![],
            closed: vec![],
            next: 1,
        }
    }
}
impl Session {
    pub fn clear_history(&mut self) {
        self.history.clear();
        self.closed.clear();
    }
    fn alloc(&mut self) -> Id {
        let id = self.next;
        self.next += 1;
        id
    }
    pub fn tab(&self, id: Id) -> &Tab {
        self.tabs.iter().find(|t| t.id == id).expect("visible tab")
    }
    pub fn tab_mut(&mut self, id: Id) -> &mut Tab {
        self.tabs
            .iter_mut()
            .find(|t| t.id == id)
            .expect("visible tab")
    }
    pub fn active(&self) -> Option<Id> {
        self.panes.get(self.focus).copied()
    }
    pub fn visible(&self) -> impl Iterator<Item = Id> + '_ {
        self.active().into_iter().chain(
            self.panes
                .iter()
                .copied()
                .filter(|id| Some(*id) != self.active()),
        )
    }
    pub fn select(&mut self, id: Id) {
        if let Some(i) = self.panes.iter().position(|p| *p == id) {
            self.focus = i;
        } else if self.panes.is_empty() {
            self.panes.push(id);
            self.focus = 0;
        } else {
            self.panes[self.focus] = id;
        }
    }
    pub fn open(&mut self, path: PathBuf) -> Id {
        if let Some(id) = self.tabs.iter().find(|t| t.path == path).map(|t| t.id) {
            self.select(id);
            return id;
        }
        let pos = self
            .history
            .iter()
            .find(|(p, _)| p == &path)
            .map(|(_, v)| *v)
            .unwrap_or_default();
        let id = self.alloc();
        self.tabs.push(Tab {
            id,
            path,
            group: None,
            pinned: false,
            pos,
        });
        self.select(id);
        id
    }
    pub fn beside(&mut self, id: Id) {
        let Some(current) = self.active() else { return };
        let other = if current == id {
            let mut t = self.tab(id).clone();
            t.id = self.alloc();
            t.pinned = false;
            let copy = t.id;
            self.tabs.push(t);
            copy
        } else {
            id
        };
        self.panes = vec![current, other];
        self.focus = 1;
    }
    pub fn group(&mut self, name: String) -> Id {
        let id = self.alloc();
        self.groups.push(Group {
            id,
            name,
            color: self.groups.len() % 6,
            collapsed: false,
        });
        id
    }
    pub fn move_tabs(&mut self, ids: &[Id], group: Option<Id>, before: Option<Id>, pin: bool) {
        if before.is_some_and(|id| ids.contains(&id)) {
            return;
        }
        let mut moved = vec![];
        self.tabs.retain(|t| {
            if !ids.contains(&t.id) {
                return true;
            }
            let mut t = t.clone();
            t.pinned = pin;
            if !pin {
                t.group = group;
            }
            moved.push(t);
            false
        });
        let at = self
            .tabs
            .iter()
            .position(|t| Some(t.id) == before)
            .unwrap_or(self.tabs.len());
        self.tabs.splice(at..at, moved);
        if let Some(g) = self.groups.iter_mut().find(|g| Some(g.id) == group) {
            g.collapsed = false;
        }
    }
    pub fn close(&mut self, ids: &[Id], group: Option<Id>) {
        let active = self.active();
        let mut batch = Batch::default();
        if let Some(i) = self.groups.iter().position(|g| Some(g.id) == group) {
            batch.group = Some((i, self.groups.remove(i)));
        }
        for (i, t) in self.tabs.iter().enumerate() {
            if ids.contains(&t.id) {
                batch.tabs.push((i, t.clone()));
            }
        }
        self.tabs.retain(|t| !ids.contains(&t.id));
        for (_, t) in batch
            .tabs
            .iter()
            .filter(|(_, t)| Some(t.id) != active)
            .chain(batch.tabs.iter().filter(|(_, t)| Some(t.id) == active))
        {
            self.history.retain(|(p, _)| *p != t.path);
            self.history.insert(0, (t.path.clone(), t.pos));
        }
        self.panes.retain(|p| !ids.contains(p));
        self.focus = self
            .panes
            .iter()
            .position(|p| Some(*p) == active)
            .unwrap_or(0);
        if self.panes.is_empty() && !self.tabs.is_empty() {
            let i = batch
                .tabs
                .first()
                .map_or(0, |(i, _)| *i)
                .min(self.tabs.len() - 1);
            self.panes.push(self.tabs[i].id);
        }
        if self.closed.len() >= 32 {
            self.closed.remove(0);
        }
        self.closed.push(batch);
    }
    pub fn reopen(&mut self) {
        if let Some(batch) = self.closed.pop() {
            if let Some((i, g)) = batch.group {
                self.groups.insert(i.min(self.groups.len()), g);
            }
            let first = batch.tabs.first().map(|(_, t)| t.id);
            for (i, mut t) in batch.tabs {
                if !self.groups.iter().any(|g| Some(g.id) == t.group) {
                    t.group = None;
                }
                self.tabs.insert(i.min(self.tabs.len()), t);
            }
            if let Some(id) = first {
                self.select(id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{Accent, Theme};
    #[test]
    fn accent_preference() {
        assert_eq!(Session::default().accent, Accent::Blue);
        let mut session: Session = serde_json::from_str(r#"{"theme":"Dark"}"#).unwrap();
        assert_eq!(session.accent, Accent::Blue);
        for accent in Accent::OPTIONS {
            session.accent = accent;
            let restored: Session =
                serde_json::from_slice(&serde_json::to_vec(&session).unwrap()).unwrap();
            assert_eq!(restored.accent, accent);
            assert_eq!(restored.theme, Theme::Dark);
        }
    }

    #[test]
    fn theme_preference() {
        assert_eq!(Session::default().theme, Theme::System);
        let mut session: Session = serde_json::from_str(r#"{"width":234}"#).unwrap();
        assert_eq!(session.theme, Theme::System);
        for theme in [Theme::Light, Theme::Dark, Theme::System] {
            session.theme = theme;
            let restored: Session =
                serde_json::from_slice(&serde_json::to_vec(&session).unwrap()).unwrap();
            assert_eq!(restored.theme, theme);
            assert_eq!(restored.width, 234.);
        }
    }
    #[test]
    fn lazy_restore() {
        let mut s = Session::default();
        for i in 0..20 {
            s.open(format!("offline/{i}.pdf").into());
        }
        s.beside(3);
        let loaded: Session = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(loaded.visible().collect::<Vec<_>>(), [3, 20]);
        assert_eq!(loaded.tabs.len(), 20);
    }
    #[test]
    fn two_views_history() {
        let mut s = Session::default();
        let a = s.open("paper.pdf".into());
        s.beside(a);
        let b = s.active().unwrap();
        s.tab_mut(b).pos.offset = 0.42;
        assert_eq!(s.tab(a).pos.offset, 0.);
        s.close(&[a, b], None);
        let c = s.open("paper.pdf".into());
        assert_eq!(s.tab(c).pos.offset, 0.42);
    }
    #[test]
    fn group_roundtrip() {
        let mut s = Session::default();
        let g = s.group("Study".into());
        let a = s.open("a.pdf".into());
        let b = s.open("b.pdf".into());
        s.move_tabs(&[a, b], Some(g), None, false);
        s.close(&[a, b], Some(g));
        s.reopen();
        assert_eq!(s.groups[0].name, "Study");
        assert_eq!(s.tab(b).group, Some(g));
    }
}
