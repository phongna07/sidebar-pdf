use super::*;
use icons::{Tip, icon};

fn row() -> Div {
    div().flex().items_center()
}
fn col() -> Div {
    div().flex().flex_col()
}
fn space() -> Div {
    div().flex_1()
}
/// Floats `content` above everything else, hanging below the right edge of the
/// relatively positioned element this is added to, and flips it up when it would
/// run off the bottom of the window.
fn drop_down(content: impl IntoElement) -> Div {
    hang(div().right_0(), Anchor::TopRight, content)
}
/// Like [`drop_down`], but lined up with the element's left edge.
fn drop_down_left(content: impl IntoElement) -> Div {
    hang(div().left_0(), Anchor::TopLeft, content)
}
fn hang(host: Div, anchor: Anchor, content: impl IntoElement) -> Div {
    host.absolute().top(relative(1.)).child(
        deferred(
            anchored()
                .anchor(anchor)
                .offset(point(px(0.), px(4.)))
                .child(content),
        )
        .with_priority(1),
    )
}
impl Palette {
    /// The floating panel that menus and popup inputs are drawn on.
    fn menu(&self) -> Stateful<Div> {
        col()
            .id("menu")
            .occlude()
            .min_w(px(200.))
            .p_1()
            .bg(rgb(self.surface))
            .border_1()
            .border_color(rgb(self.edge))
            .rounded_lg()
            .shadow_lg()
    }
    fn rule(&self) -> Div {
        div().mx_1().h(px(19.)).w(px(1.)).bg(rgb(self.edge))
    }
    fn label(&self, s: impl Into<SharedString>) -> Div {
        div()
            .text_size(px(11.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(self.muted))
            .child(s.into())
    }
    fn action(&self, id: impl Into<ElementId>, title: impl Into<SharedString>) -> Stateful<Div> {
        row()
            .id(id)
            .h(px(31.))
            .px_2()
            .rounded_md()
            .flex_none()
            .gap_2()
            .cursor_pointer()
            .hover(|d| d.bg(rgb(self.hover)))
            .child(title.into())
    }
    fn primary_button(&self, id: &'static str, title: &'static str) -> Stateful<Div> {
        row()
            .id(id)
            .cursor_pointer()
            .justify_center()
            .gap_2()
            .h(px(38.))
            .px_4()
            .rounded_lg()
            .bg(rgb(self.primary))
            .text_color(rgb(self.on_primary))
            .font_weight(FontWeight::SEMIBOLD)
            .hover(|d| d.bg(rgb(self.primary_hover)))
            .child(title)
    }
}
struct DragTab(Id);
struct DragGroup(Id);
impl Reader {
    pub fn button(
        &self,
        key: &'static str,
        title: &'static str,
        active: bool,
        cx: &mut Context<Self>,
        f: impl Fn(&mut Self, &mut Window) + 'static,
    ) -> Stateful<Div> {
        let palette = self.palette;
        row()
            .id(title)
            .justify_center()
            .size(px(29.))
            .flex_none()
            .rounded_md()
            .cursor_pointer()
            .when(active, |d| d.bg(rgb(palette.selected)))
            .hover(|d| d.bg(rgb(palette.hover)))
            .child(icon(
                key,
                if active { palette.accent } else { palette.icon },
                17.,
            ))
            .tooltip(move |_, cx| cx.new(|_| Tip(title.into(), palette.tooltip)).into())
            .on_click(cx.listener(move |s, _, w, cx| {
                cx.stop_propagation();
                f(s, w);
                s.sync(cx);
            }))
    }
    pub fn matches(&self, id: Id, term: &str) -> bool {
        let t = self.state.tab(id);
        let q = term.to_lowercase();
        t.path.to_string_lossy().to_lowercase().contains(&q)
            || self
                .state
                .groups
                .iter()
                .any(|g| Some(g.id) == t.group && g.name.to_lowercase().contains(&q))
    }
    pub fn filtered(&self) -> Vec<Id> {
        let query = if let Some((Input::Tabs, q)) = &self.input {
            q.text.as_str()
        } else {
            ""
        };
        self.state
            .tabs
            .iter()
            .filter(|t| self.matches(t.id, query))
            .map(|t| t.id)
            .collect()
    }
    fn targets(&self, id: Id) -> Vec<Id> {
        if self.selected.contains(&id) {
            self.selected.clone()
        } else {
            vec![id]
        }
    }
    fn tab_row(&self, id: Id, cx: &mut Context<Self>) -> Div {
        let palette = self.palette;
        let t = self.state.tab(id);
        let active = Some(id) == self.state.active();
        let selected = self.selected.contains(&id);
        let pinned = t.pinned;
        let group = t.group;
        let dirty = self
            .state
            .drafts
            .get(&t.path)
            .is_some_and(|d| !d.marks.is_empty());
        let title = t.title();
        let drag = title.clone();
        let path = t.path.display().to_string();
        let tint = if active || selected {
            palette.accent
        } else {
            palette.muted
        };
        let mut r = row()
            .id(("tab", id))
            .w_full()
            .px_1()
            .gap_1()
            .h(px(36.))
            .rounded_md()
            .flex_none()
            .cursor_pointer()
            .when(!active, |d| d.hover(|d| d.bg(rgb(palette.hover))))
            .when(active || selected, |d| {
                d.bg(rgb(palette.selected))
                    .text_color(rgb(palette.accent))
                    .font_weight(FontWeight::SEMIBOLD)
            })
            .when(!active && self.state.panes.contains(&id), |d| {
                d.bg(rgb(palette.secondary))
            })
            .child(
                div()
                    .mx_1()
                    .child(icon(if pinned { "pin" } else { "doc" }, tint, 16.)),
            )
            .child(div().flex_1().min_w_0().truncate().child(title))
            .when(dirty, |d| {
                d.child(div().size(px(6.)).rounded_full().bg(rgb(0xf3933c)))
            })
            .tooltip(move |_, cx| cx.new(|_| Tip(path.clone(), palette.tooltip)).into())
            .on_drag(DragTab(id), move |_, _, _, cx| {
                cx.new(|_| Tip(drag.clone(), palette.tooltip))
            })
            .drag_over::<DragTab>(move |s, _, _, _| {
                s.border_t_2().border_color(rgb(palette.accent))
            })
            .on_drop(cx.listener(move |s, d: &DragTab, _, cx| {
                s.state.move_tabs(&s.targets(d.0), group, Some(id), pinned);
                s.sync(cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                    s.menu = Some(id);
                    s.menu_at = Some(e.position);
                    cx.notify()
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |s, _, w, cx| {
                    s.close_tabs(vec![id], None, w);
                    s.sync(cx)
                }),
            )
            .on_click(cx.listener(move |s, e: &ClickEvent, _, cx| {
                let m = e.modifiers();
                if m.control || m.platform {
                    if s.selected.contains(&id) {
                        s.selected.retain(|i| *i != id)
                    } else {
                        s.selected.push(id)
                    }
                } else if m.shift {
                    let list = s.filtered();
                    let first = s
                        .selected
                        .first()
                        .copied()
                        .or(s.state.active())
                        .unwrap_or(id);
                    let a = list.iter().position(|x| *x == first).unwrap_or(0);
                    let b = list.iter().position(|x| *x == id).unwrap_or(a);
                    s.selected = list[a.min(b)..=a.max(b)].to_vec();
                } else {
                    s.state.select(id);
                    s.selected.clear();
                    s.input = None;
                    s.status.clear();
                }
                s.menu = None;
                s.sync(cx)
            }));
        if active || selected {
            r = r.child(
                div()
                    .relative()
                    .flex_none()
                    .child(
                        self.button(
                            "more",
                            "Tab actions",
                            self.menu == Some(id),
                            cx,
                            move |s, _| {
                                s.menu = (s.menu != Some(id)).then_some(id);
                                s.menu_at = None;
                            },
                        )
                        .size(px(22.)),
                    )
                    .when(self.menu == Some(id) && self.menu_at.is_none(), |d| {
                        d.child(drop_down(self.tab_menu(id, cx)))
                    }),
            );
        }
        r = r.child(
            self.button("close", "Close tab", false, cx, move |s, w| {
                s.close_tabs(vec![id], None, w)
            })
            .size(px(22.)),
        );
        col().flex_none().child(r)
    }
    /// The actions for a tab, or for the whole selection when the tab is part of it.
    fn tab_menu(&self, id: Id, cx: &mut Context<Self>) -> Stateful<Div> {
        let palette = self.palette;
        let pinned = self.state.tab(id).pinned;
        palette
            .menu()
            .child(
                palette
                    .action("beside", "Open beside")
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.state.beside(id);
                        s.menu = None;
                        s.sync(cx)
                    })),
            )
            .child(
                palette
                    .action("pin-item", if pinned { "Unpin" } else { "Pin to top" })
                    .on_click(cx.listener(move |s, _, _, cx| {
                        for i in s.targets(id) {
                            s.state.tab_mut(i).pinned = !pinned;
                        }
                        s.menu = None;
                        s.sync(cx)
                    })),
            )
            .child(
                palette
                    .action("group-new", "Move to new group…")
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.selected = s.targets(id);
                        s.menu = None;
                        s.input = Some((Input::Group(None), field::Field::default()));
                        cx.notify()
                    })),
            )
            .children(self.state.groups.iter().map(|g| {
                let gid = g.id;
                palette
                    .action(("move", gid), format!("Move to {}", g.name))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.state.move_tabs(&s.targets(id), Some(gid), None, false);
                        s.menu = None;
                        s.sync(cx);
                    }))
            }))
            .child(
                palette
                    .action("ungroup", "Move out of group")
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.state.move_tabs(&s.targets(id), None, None, false);
                        s.menu = None;
                        s.sync(cx)
                    })),
            )
            .child(
                palette
                    .action("close-selected", "Close selected")
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.menu = None;
                        s.close_tabs(s.targets(id), None, w);
                        s.sync(cx)
                    })),
            )
    }
    /// The actions for a tab group.
    fn group_menu(&self, gid: Id, cx: &mut Context<Self>) -> Stateful<Div> {
        let palette = self.palette;
        let current = self
            .state
            .groups
            .iter()
            .find(|g| g.id == gid)
            .map(|g| g.color);
        let n = palette.groups.len();
        palette
            .menu()
            .child(
                palette
                    .action("rename", "Rename")
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.input = Some((Input::Group(Some(gid)), field::Field::default()));
                        s.menu = None;
                        cx.notify()
                    })),
            )
            .child(
                row()
                    .h(px(31.))
                    .px_2()
                    .gap_1()
                    .child(div().flex_1().child("Color"))
                    // Groups draw color `i` with the palette entry two along.
                    .children((0..n).map(|i| {
                        row()
                            .id(("group-color", i))
                            .size(px(22.))
                            .justify_center()
                            .rounded_full()
                            .cursor_pointer()
                            .when(current == Some(i), |d| {
                                d.border_2().border_color(rgb(palette.accent))
                            })
                            .when(current != Some(i), |d| {
                                d.hover(|d| d.bg(rgb(palette.hover)))
                            })
                            .child(
                                div()
                                    .size(px(14.))
                                    .rounded_full()
                                    .bg(rgb(palette.groups[(i + 2) % n])),
                            )
                            .on_click(cx.listener(move |s, _, _, cx| {
                                if let Some(g) = s.state.groups.iter_mut().find(|g| g.id == gid) {
                                    g.color = i;
                                }
                                s.menu = None;
                                s.sync(cx)
                            }))
                    })),
            )
            .child(palette.action("dissolve", "Ungroup").on_click(cx.listener(
                move |s, _, _, cx| {
                    for t in &mut s.state.tabs {
                        if t.group == Some(gid) {
                            t.group = None;
                        }
                    }
                    s.state.groups.retain(|g| g.id != gid);
                    s.menu = None;
                    s.sync(cx)
                },
            )))
            .child(
                palette
                    .action("remove-group", "Close group")
                    .on_click(cx.listener(move |s, _, w, cx| {
                        let ids = s
                            .state
                            .tabs
                            .iter()
                            .filter(|t| !t.pinned && t.group == Some(gid))
                            .map(|t| t.id)
                            .collect();
                        s.menu = None;
                        s.close_tabs(ids, Some(gid), w);
                        s.sync(cx)
                    })),
            )
    }
    /// Whether the open input floats under the button that opened it rather than
    /// filling a bar above the document.
    pub fn input_floats(&self) -> bool {
        match &self.input {
            Some((Input::Find | Input::Page, _)) => self.state.active().is_some(),
            Some((Input::Group(_), _)) => self.sidebar_open(),
            Some((Input::Note(..), _)) => self.input_at.is_some(),
            _ => false,
        }
    }
    /// Whether tab search is typed straight into the sidebar's search field.
    pub fn searching_inline(&self) -> bool {
        matches!(self.input, Some((Input::Tabs, _))) && self.sidebar_open()
    }
    fn sidebar_open(&self) -> bool {
        !self.state.collapsed || self.peek
    }
    /// Whether anything floats over the window that a click elsewhere should close.
    pub fn popup_open(&self) -> bool {
        self.menu.is_some() || self.stroke_menu || self.input_floats()
    }
    /// The open input as a popup panel, for [`Reader::input_floats`].
    fn input_popup(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let palette = self.palette;
        let (input, field) = self.input.as_ref().unwrap();
        let panel = palette
            .menu()
            .p_3()
            .gap_2()
            .child(palette.label(input.title()));
        if let Input::Find = input {
            let step = |forward| {
                move |s: &mut Self, _: &mut Window| {
                    if let Some(id) = s.state.active() {
                        s.find(id, forward)
                    }
                }
            };
            let count = self.find_count(field.text.trim());
            return panel.w(px(340.)).child(
                row()
                    .gap_1()
                    .child(self.input_field(cx))
                    .child(
                        div()
                            .flex_none()
                            .min_w(px(44.))
                            .px_1()
                            .text_size(px(12.))
                            .text_color(rgb(palette.muted))
                            .text_right()
                            .child(count),
                    )
                    .child(self.button(
                        "up",
                        "Previous match • Shift+Enter",
                        false,
                        cx,
                        step(false),
                    ))
                    .child(self.button("down", "Next match • Enter", false, cx, step(true))),
            );
        }
        panel.w(px(300.)).child(
            row().gap_1().child(self.input_field(cx)).child(
                palette
                    .action("confirm", "Enter ↵")
                    .text_color(rgb(palette.accent))
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.submit();
                        s.sync(cx)
                    })),
            ),
        )
    }
    /// The find box's "current/total" count, once its text has been searched for.
    fn find_count(&self, query: &str) -> String {
        let Some(id) = self.state.active() else {
            return String::new();
        };
        let path = &self.state.tab(id).path;
        match self.search.as_ref().filter(|s| s.same(path, query)) {
            None => String::new(),
            Some(s) => match s.index() {
                // A trailing "+" while the rest of the document is still being searched.
                Some(i) => format!(
                    "{}/{}{}",
                    i + 1,
                    s.hits.len(),
                    if s.done { "" } else { "+" }
                ),
                None if s.done => "0/0".into(),
                None => "…".into(),
            },
        }
    }
    fn input_field(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let palette = self.palette;
        self.field_text(cx)
            .px_2()
            .py_1()
            .bg(rgb(palette.surface))
            .rounded_md()
            .border_1()
            .border_color(rgb(palette.accent))
    }
    /// The editable text of the open input, without a frame.
    fn field_text(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let accent = self.palette.accent;
        div()
            .id("field")
            .flex_1()
            .min_w_0()
            .cursor(CursorStyle::IBeam)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &MouseDownEvent, _, cx| s.field_mouse_down(e, cx)),
            )
            .child(field::FieldText {
                view: cx.entity(),
                caret: rgb(accent).into(),
                highlight: rgba(accent << 8 | 0x59).into(),
            })
    }
    fn sidebar(&self, cx: &mut Context<Self>) -> Div {
        let palette = self.palette;
        let collapsed = self.state.collapsed && !self.peek;
        let mut side = col()
            .flex_none()
            .w(px(if collapsed { 54. } else { self.state.width }))
            .h_full()
            .bg(rgb(palette.sidebar))
            .border_r_1()
            .border_color(rgb(palette.edge));
        let toggle = self.button("sidebar", "Toggle sidebar • Ctrl+B", false, cx, |s, _| {
            s.peek = false;
            s.state.collapsed = !s.state.collapsed
        });
        let settings = self.button(
            "settings",
            "Settings • Ctrl+,",
            self.settings,
            cx,
            |s, _| s.show_settings(),
        );
        let open = row()
            .id("open-files")
            .justify_center()
            .gap_2()
            .h(px(36.))
            .mx_3()
            .my_2()
            .flex_none()
            .rounded_lg()
            .cursor_pointer()
            .bg(rgb(palette.primary))
            .hover(|d| d.bg(rgb(palette.primary_hover)))
            .child(icon("add", palette.on_primary, 18.))
            .text_color(rgb(palette.on_primary))
            .font_weight(FontWeight::SEMIBOLD)
            .when(!collapsed, |d| {
                d.child("Open PDFs")
                    .child(space())
                    .px_3()
                    .child(div().text_size(px(11.)).child("Ctrl+O"))
            })
            .on_click(cx.listener(|s, _, _, cx| s.pick(cx)));
        if collapsed {
            return side
                .pt_1()
                .child(open)
                .child(
                    col()
                        .id("rail")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .items_center()
                        .gap_1()
                        .children(self.state.tabs.iter().map(|t| {
                            let id = t.id;
                            let title = t.title();
                            row()
                                .id(("rail", id))
                                .cursor_pointer()
                                .justify_center()
                                .size(px(34.))
                                .flex_none()
                                .rounded_md()
                                .when(Some(id) == self.state.active(), |d| {
                                    d.bg(rgb(palette.selected))
                                })
                                .hover(|d| d.bg(rgb(palette.hover)))
                                .child(icon("doc", palette.accent, 18.))
                                .tooltip(move |_, cx| {
                                    cx.new(|_| Tip(title.clone(), palette.tooltip)).into()
                                })
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    s.state.select(id);
                                    s.sync(cx)
                                }))
                        })),
                )
                .child(
                    col()
                        .py_2()
                        .gap_1()
                        .border_t_1()
                        .border_color(rgb(palette.edge))
                        .flex_none()
                        .items_center()
                        .child(toggle)
                        .child(settings),
                );
        }
        side = side.pt_1().child(open).child(
            row()
                .mx_3()
                .mb_2()
                .gap_1()
                .child(
                    row()
                        .id("search-tabs")
                        .flex_1()
                        .cursor_pointer()
                        .h(px(32.))
                        .gap_2()
                        .px_2()
                        .rounded_md()
                        .bg(rgb(palette.surface))
                        .border_1()
                        .map(|d| match &self.input {
                            Some((Input::Tabs, _)) if self.searching_inline() => d
                                .border_color(rgb(palette.accent))
                                .child(icon("search", palette.accent, 15.))
                                .child(self.field_text(cx))
                                .child(
                                    self.button(
                                        "close",
                                        "Clear search • Esc",
                                        false,
                                        cx,
                                        |s, _| s.input = None,
                                    )
                                    .size(px(22.)),
                                )
                                .pr_1(),
                            _ => d
                                .border_color(rgb(palette.edge))
                                .child(icon("search", palette.muted, 15.))
                                .child(div().text_color(rgb(palette.muted)).child("Search tabs")),
                        })
                        .on_click(cx.listener(|s, _, _, cx| {
                            if !matches!(s.input, Some((Input::Tabs, _))) {
                                s.menu = None;
                                s.input = Some((Input::Tabs, field::Field::default()));
                            }
                            cx.notify()
                        })),
                )
                .child(
                    div()
                        .relative()
                        .flex_none()
                        .child(self.button(
                            "group",
                            "New group",
                            matches!(self.input, Some((Input::Group(None), _))),
                            cx,
                            |s, _| {
                                s.menu = None;
                                s.input = if matches!(s.input, Some((Input::Group(None), _))) {
                                    None
                                } else {
                                    Some((Input::Group(None), field::Field::default()))
                                }
                            },
                        ))
                        .when(
                            self.input_floats()
                                && matches!(self.input, Some((Input::Group(None), _))),
                            |d| d.child(drop_down(self.input_popup(cx))),
                        ),
                ),
        );
        let ids = self.filtered();
        let mut list = col()
            .id("tabs")
            .px_2()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(2.));
        if ids.iter().any(|id| self.state.tab(*id).pinned) {
            list = list.child(palette.label("PINNED").ml_2().my_1()).children(
                ids.iter()
                    .filter(|id| self.state.tab(**id).pinned)
                    .map(|id| self.tab_row(*id, cx)),
            );
        }
        for g in &self.state.groups {
            let gid = g.id;
            let title = g.name.clone();
            let drag = title.clone();
            let tabs = ids
                .iter()
                .copied()
                .filter(|id| {
                    let t = self.state.tab(*id);
                    !t.pinned && t.group == Some(gid)
                })
                .collect::<Vec<_>>();
            let header = row()
                .id(("group", gid))
                .flex_none()
                .mt_1()
                .h(px(31.))
                .px_1()
                .gap_1()
                .rounded_md()
                .cursor_pointer()
                .hover(|d| d.bg(rgb(palette.hover)))
                .drag_over::<DragTab>(move |s, _, _, _| s.bg(rgb(palette.selected)))
                .child(icon(
                    if g.collapsed { "right" } else { "down" },
                    palette.muted,
                    13.,
                ))
                .child(
                    div()
                        .size(px(9.))
                        .rounded_full()
                        .bg(rgb(palette.groups[(g.color + 2) % palette.groups.len()])),
                )
                .child(
                    div()
                        .ml_1()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                )
                .child(palette.label(tabs.len().to_string()))
                .child(
                    div()
                        .relative()
                        .flex_none()
                        .child(self.button(
                            "more",
                            "Manage group",
                            self.menu == Some(gid),
                            cx,
                            move |s, _| {
                                s.menu = (s.menu != Some(gid)).then_some(gid);
                                s.menu_at = None;
                            },
                        ))
                        .when(self.menu == Some(gid) && self.menu_at.is_none(), |d| {
                            d.child(drop_down(self.group_menu(gid, cx)))
                        })
                        .when(
                            self.input_floats()
                                && matches!(self.input, Some((Input::Group(Some(g)), _)) if g == gid),
                            |d| d.child(drop_down(self.input_popup(cx))),
                        ),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                        s.menu = Some(gid);
                        s.menu_at = Some(e.position);
                        cx.notify()
                    }),
                )
                .on_click(cx.listener(move |s, _, _, cx| {
                    if let Some(g) = s.state.groups.iter_mut().find(|g| g.id == gid) {
                        g.collapsed = !g.collapsed;
                    }
                    s.sync(cx)
                }))
                .on_drag(DragGroup(gid), move |_, _, _, cx| {
                    cx.new(|_| Tip(drag.clone(), palette.tooltip))
                })
                .on_drop(cx.listener(move |s, d: &DragGroup, _, cx| {
                    let groups = &mut s.state.groups;
                    if let (Some(a), Some(b)) = (
                        groups.iter().position(|g| g.id == d.0),
                        groups.iter().position(|g| g.id == gid),
                    ) {
                        let item = groups.remove(a);
                        groups.insert(b, item);
                    }
                    s.sync(cx)
                }))
                .on_drop(cx.listener(move |s, d: &DragTab, _, cx| {
                    s.state.move_tabs(&s.targets(d.0), Some(gid), None, false);
                    s.sync(cx)
                }));
            list = list.child(header);
            if !g.collapsed || matches!(self.input, Some((Input::Tabs, _))) {
                list = list.child(
                    col()
                        .flex_none()
                        .ml_2()
                        .pl_1()
                        .gap(px(2.))
                        .border_l_2()
                        .border_color(rgb(palette.groups[(g.color + 2) % palette.groups.len()]))
                        .children(tabs.iter().map(|id| self.tab_row(*id, cx))),
                );
            }
        }
        let rest = ids
            .iter()
            .copied()
            .filter(|id| {
                let t = self.state.tab(*id);
                !t.pinned && !self.state.groups.iter().any(|g| Some(g.id) == t.group)
            })
            .collect::<Vec<_>>();
        list = list
            .child(
                row()
                    .id("loose")
                    .mt_1()
                    .h(px(28.))
                    .flex_none()
                    .px_2()
                    .gap_2()
                    .child(palette.label("OPEN TABS"))
                    .child(palette.label(rest.len().to_string()))
                    .drag_over::<DragTab>(move |s, _, _, _| s.bg(rgb(palette.selected)))
                    .on_drop(cx.listener(|s, d: &DragTab, _, cx| {
                        s.state.move_tabs(&s.targets(d.0), None, None, false);
                        s.sync(cx)
                    })),
            )
            .children(rest.iter().map(|id| self.tab_row(*id, cx)));
        if ids.is_empty() {
            list = list.child(div().text_color(rgb(palette.muted)).px_2().py_1().child(
                if self.state.tabs.is_empty() {
                    "No open documents"
                } else {
                    "No matching tabs"
                },
            ));
        }
        side.child(list).child(
            row()
                .h(px(45.))
                .border_t_1()
                .border_color(rgb(palette.edge))
                .flex_none()
                .px_3()
                .gap_1()
                .child(toggle)
                .child(settings)
                .child(palette.label(if self.selected.is_empty() {
                    format!("{} open", self.state.tabs.len())
                } else {
                    format!("{} selected", self.selected.len())
                }))
                .child(space())
                .when(!self.selected.is_empty(), |d| {
                    d.child(self.button("close", "Close selection", false, cx, |s, w| {
                        s.close_tabs(s.selected.clone(), None, w)
                    }))
                })
                .child(self.button(
                    "history",
                    "Reopen closed tabs • Ctrl+Shift+T",
                    false,
                    cx,
                    |s, _| s.state.reopen(),
                )),
        )
    }
}
impl Reader {
    fn welcome(&self, cx: &mut Context<Self>) -> Div {
        let palette = self.palette;
        let recent = self
            .state
            .history
            .iter()
            .take(4)
            .enumerate()
            .map(|(i, (file, pos))| {
                let path = file.clone();
                row()
                    .id(("recent", i))
                    .w_full()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(palette.hover)))
                    .child(icon("doc", palette.accent, 18.))
                    .child(
                        div().flex_1().truncate().child(
                            file.file_stem()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned(),
                        ),
                    )
                    .child(palette.label(format!("Page {}", pos.page + 1)))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.open(vec![path.clone()]);
                        s.sync(cx)
                    }))
            });
        col()
            .size_full()
            .bg(rgb(palette.welcome))
            .items_center()
            .justify_center()
            .gap_3()
            .child(
                row()
                    .size(px(78.))
                    .rounded(px(22.))
                    .justify_center()
                    .bg(rgb(palette.selected))
                    .child(icon("library", palette.accent, 44.)),
            )
            .child(
                div()
                    .mt_2()
                    .text_size(px(25.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Open a PDF to start reading"),
            )
            .child(
                div()
                    .text_color(rgb(palette.muted))
                    .text_size(px(14.))
                    .child("Drop files here or pick documents from your computer."),
            )
            .child(
                palette
                    .primary_button("choose", "Choose PDFs")
                    .mt_2()
                    .on_click(cx.listener(|s, _, _, cx| s.pick(cx))),
            )
            .when(!self.state.history.is_empty(), |d| {
                d.child(
                    col()
                        .mt_6()
                        .w(px(390.))
                        .child(
                            row()
                                .px_3()
                                .child(palette.label("RECENTLY CLOSED"))
                                .child(space())
                                .child(
                                    palette
                                        .action("clear", "Clear history")
                                        .text_color(rgb(palette.muted))
                                        .on_click(cx.listener(|s, _, _, cx| {
                                            s.state.clear_history();
                                            s.sync(cx)
                                        })),
                                ),
                        )
                        .children(recent),
                )
            })
    }
    fn toolbar(&self, id: Id, cx: &mut Context<Self>) -> Div {
        let palette = self.palette;
        let tab = self.state.tab(id);
        let (page, step, spread) = (tab.pos.page, tab.pos.step(), tab.pos.spread);
        let total = self.info.get(&tab.path).map(|m| m.0);
        let count = total.map_or("–".into(), |n| n.to_string());
        // A spread shows "3–4"; a lone last page shows just its number.
        let shown = match total {
            Some(n) if spread && page + 1 < n => format!("{}–{}", page + 1, page + 2),
            _ => (page + 1).to_string(),
        };
        let split = self.state.panes.len() == 2;
        row()
            .h(px(52.))
            .flex_none()
            .px_3()
            .gap(px(2.))
            .border_b_1()
            .border_color(rgb(palette.edge))
            .bg(rgb(palette.surface))
            .child(self.button(
                "refresh",
                "Refresh PDF from disk • Ctrl+R",
                false,
                cx,
                move |s, w| s.refresh(id, w),
            ))
            .child(self.button("up", "Previous page", false, cx, move |s, _| {
                s.jump(id, page.saturating_sub(step))
            }))
            .child({
                let jumping = matches!(self.input, Some((Input::Page, _)));
                div()
                    .relative()
                    .flex_none()
                    .child(
                        palette
                            .action("jump", format!("{shown}  /  {count}"))
                            .when(jumping, |d| {
                                d.bg(rgb(palette.selected)).text_color(rgb(palette.accent))
                            })
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.menu = None;
                                s.input =
                                    (!jumping).then(|| (Input::Page, field::Field::default()));
                                cx.notify()
                            })),
                    )
                    .when(jumping && self.input_floats(), |d| {
                        d.child(drop_down_left(self.input_popup(cx).w(px(240.))))
                    })
            })
            .child(self.button("down", "Next page", false, cx, move |s, _| {
                s.jump(id, page + step)
            }))
            .child(palette.rule())
            .child(self.button("minus", "Zoom out", false, cx, move |s, _| {
                s.zoom(id, 1. / 1.15)
            }))
            .child(
                palette
                    .action(
                        "reset",
                        if tab.pos.fit_page {
                            "Page".into()
                        } else if tab.pos.zoom == 1. {
                            "Width".into()
                        } else {
                            format!("{:.0}%", tab.pos.zoom * 100.)
                        },
                    )
                    .on_click(cx.listener(move |s, _, _, cx| {
                        let p = &mut s.state.tab_mut(id).pos;
                        p.zoom = 1.;
                        p.fit_page = false;
                        p.pan = 0.;
                        s.sync(cx)
                    })),
            )
            .child(self.button("add", "Zoom in", false, cx, move |s, _| s.zoom(id, 1.15)))
            .child(self.button(
                "fit",
                "Fit page or width",
                tab.pos.fit_page,
                cx,
                move |s, _| {
                    let p = &mut s.state.tab_mut(id).pos;
                    p.zoom = 1.;
                    p.fit_page = !p.fit_page;
                    p.offset = 0.;
                    p.pan = 0.;
                },
            ))
            .child(
                self.button("rotate", "Rotate clockwise", false, cx, move |s, _| {
                    let p = &mut s.state.tab_mut(id).pos;
                    p.rotation = (p.rotation + 1) % 4;
                    p.offset = 0.;
                }),
            )
            .child(space())
            .child(self.button(
                "spread",
                "Two pages side by side • Ctrl+2",
                spread,
                cx,
                move |s, _| s.toggle_spread(id),
            ))
            .child({
                let finding = matches!(self.input, Some((Input::Find, _)));
                div()
                    .relative()
                    .flex_none()
                    .child(self.button(
                        "search",
                        "Find in PDF • Ctrl+F",
                        finding,
                        cx,
                        move |s, _| {
                            s.menu = None;
                            if finding {
                                s.input = None;
                            } else {
                                s.open_find();
                            }
                        },
                    ))
                    .when(finding && self.input_floats(), |d| {
                        d.child(drop_down(self.input_popup(cx)))
                    })
            })
            .child(self.button(
                "split",
                "Duplicate view or exit split",
                split,
                cx,
                move |s, _| {
                    if split {
                        s.state.panes = vec![id];
                        s.state.focus = 0;
                    } else {
                        s.state.beside(id);
                    }
                },
            ))
            .child(palette.rule())
            .child(
                self.button("ink", "Annotation tools", self.tools, cx, |s, _| {
                    s.tools = !s.tools;
                    if !s.tools {
                        s.tool = Tool::Select;
                    }
                }),
            )
            .child(
                self.button(
                    "save",
                    "Save PDF • Ctrl+S",
                    self.state
                        .drafts
                        .get(&tab.path)
                        .is_some_and(|d| !d.marks.is_empty()),
                    cx,
                    move |s, _| s.save(vec![s.state.tab(id).path.clone()]),
                ),
            )
    }
    fn annotations(&self, cx: &mut Context<Self>) -> Div {
        let palette = self.palette;
        let mut bar = row()
            .flex_none()
            .h(px(42.))
            .px_2()
            .gap(px(2.))
            .bg(rgb(palette.surface))
            .border_b_1()
            .border_color(rgb(palette.edge));
        for (tool, key, title) in [
            (Tool::Select, "select", "Select & copy"),
            (Tool::Highlight, "highlight", "Highlight text"),
            (Tool::Underline, "underline", "Underline text"),
            (Tool::Note, "note", "Sticky note"),
            (Tool::Ink, "ink", "Freehand ink"),
            (Tool::Rect, "rect", "Rectangle"),
            (Tool::Oval, "oval", "Ellipse"),
            (Tool::Erase, "erase", "Erase unsaved mark"),
        ] {
            bar = bar.child(self.button(key, title, self.tool == tool, cx, move |s, _| {
                s.tool = tool;
                s.selection = None;
                s.status = title.into();
            }));
        }
        bar = bar.child(palette.rule());
        for (i, c) in COLORS.into_iter().enumerate() {
            bar = bar.child(
                row()
                    .id(("swatch", i))
                    .cursor_pointer()
                    .size(px(21.))
                    .rounded_full()
                    .justify_center()
                    .when(self.color == i, |d| {
                        d.border_1().border_color(rgb(palette.ink))
                    })
                    .child(
                        div()
                            .size(px(15.))
                            .rounded_full()
                            .bg(rgb(c))
                            .border_1()
                            .border_color(rgba(palette.swatch_edge)),
                    )
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.color = i;
                        cx.notify()
                    })),
            );
        }
        let widths = [1., 2., 4., 6.].map(|w: f32| {
            let current = self.stroke == w;
            palette
                .action(("stroke", w as usize), format!("{w} pt"))
                .when(current, |d| d.text_color(rgb(palette.accent)))
                .child(space())
                .child(div().w(px(36.)).h(px(w)).rounded_full().bg(rgb(if current {
                    palette.accent
                } else {
                    palette.ink
                })))
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.stroke = w;
                    s.stroke_menu = false;
                    cx.notify()
                }))
        });
        bar.child(
            div()
                .relative()
                .flex_none()
                .child(
                    palette
                        .action("weight", format!("{} pt", self.stroke))
                        .when(self.stroke_menu, |d| {
                            d.bg(rgb(palette.selected)).text_color(rgb(palette.accent))
                        })
                        .child(icon("down", palette.muted, 11.))
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.stroke_menu = !s.stroke_menu;
                            cx.notify()
                        })),
                )
                .when(self.stroke_menu, |d| {
                    d.child(drop_down_left(
                        palette.menu().min_w(px(140.)).children(widths),
                    ))
                }),
        )
        .child(space())
        .child(self.button("undo", "Undo • Ctrl+Z", false, cx, |s, _| s.undo(false)))
        .child(self.button("redo", "Redo • Ctrl+Y", false, cx, |s, _| s.undo(true)))
    }
    fn input_bar(&self, cx: &mut Context<Self>) -> Div {
        let palette = self.palette;
        let (input, _) = self.input.as_ref().unwrap();
        row()
            .flex_none()
            .gap_3()
            .h(px(50.))
            .px_3()
            .bg(rgb(palette.secondary))
            .child(palette.label(input.title()))
            .child(self.input_field(cx))
            .child(
                palette
                    .action("confirm", "Enter ↵")
                    .text_color(rgb(palette.accent))
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.submit();
                        s.sync(cx)
                    })),
            )
            .child(self.button("close", "Cancel • Esc", false, cx, |s, _| s.input = None))
    }
    fn settings_dialog(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let palette = self.palette;
        let choices = Theme::OPTIONS.map(|theme| {
            let (key, title) = match theme {
                Theme::System => ("system", "Use system default"),
                Theme::Light => ("light", "Light"),
                Theme::Dark => ("dark", "Dark"),
            };
            let selected = self.state.theme == theme;
            let tint = if selected {
                palette.accent
            } else {
                palette.icon
            };
            row()
                .id(key)
                .h(px(44.))
                .gap_3()
                .px_3()
                .rounded_lg()
                .cursor_pointer()
                .when(selected, |d| {
                    d.bg(rgb(palette.selected))
                        .text_color(rgb(palette.accent))
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .when(!selected, |d| d.hover(|d| d.bg(rgb(palette.hover))))
                .child(icon(key, tint, 18.))
                .child(title)
                .child(space())
                .child(
                    row()
                        .size(px(16.))
                        .rounded_full()
                        .justify_center()
                        .border_1()
                        .border_color(rgb(tint))
                        .when(selected, |d| {
                            d.child(div().size(px(9.)).rounded_full().bg(rgb(tint)))
                        }),
                )
                .on_click(
                    cx.listener(move |s, _, w, cx| s.set_appearance(theme, s.state.accent, w, cx)),
                )
        });
        let swatches = Accent::OPTIONS.map(|accent| {
            let (name, color) = accent.swatch();
            let selected = self.state.accent == accent;
            row()
                .id(name)
                .size(px(36.))
                .justify_center()
                .rounded_full()
                .cursor_pointer()
                .when(selected, |d| d.border_2().border_color(rgb(palette.accent)))
                .when(!selected, |d| d.hover(|d| d.bg(rgb(palette.hover))))
                .child(
                    row()
                        .size(px(26.))
                        .rounded_full()
                        .justify_center()
                        .bg(rgb(color))
                        .when(selected, |d| {
                            d.child(icon("check", palette.on_primary, 19.))
                        }),
                )
                .tooltip(move |_, cx| cx.new(|_| Tip(name.into(), palette.tooltip)).into())
                .on_click(
                    cx.listener(move |s, _, w, cx| s.set_appearance(s.state.theme, accent, w, cx)),
                )
        });
        row()
            .id("settings-cover")
            .occlude()
            .absolute()
            .inset_0()
            .size_full()
            .justify_center()
            .bg(rgba(palette.overlay))
            .on_click(cx.listener(|s, _, _, cx| {
                s.settings = false;
                cx.notify();
            }))
            .child(
                col()
                    .id("settings-dialog")
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .w(px(370.))
                    .rounded_xl()
                    .bg(rgb(palette.surface))
                    .border_1()
                    .border_color(rgb(palette.edge))
                    .shadow_lg()
                    .p_4()
                    .gap_1()
                    .child(
                        row()
                            .pl_1()
                            .child(
                                div()
                                    .text_size(px(19.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Settings"),
                            )
                            .child(space())
                            .child(self.button(
                                "close",
                                "Close settings • Esc",
                                false,
                                cx,
                                |s, _| s.settings = false,
                            )),
                    )
                    .child(palette.label("THEME").ml_1().mt_3().mb_1())
                    .children(choices)
                    .child(
                        row()
                            .mt_3()
                            .mb_1()
                            .mx_1()
                            .child(palette.label("ACCENT COLOR"))
                            .child(space())
                            .child(palette.label(self.state.accent.swatch().0)),
                    )
                    .child(row().justify_between().children(swatches)),
            )
    }
    fn confirm(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let palette = self.palette;
        let files = self.closing();
        row()
            .id("cover")
            .occlude()
            .absolute()
            .inset_0()
            .size_full()
            .justify_center()
            .bg(rgba(palette.overlay))
            .child(
                col()
                    .w(px(440.))
                    .rounded_xl()
                    .bg(rgb(palette.surface))
                    .shadow_lg()
                    .p_5()
                    .gap_3()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(19.))
                            .child("Save changes to these PDFs?"),
                    )
                    .child(
                        col()
                            .id("changed")
                            .max_h(px(220.))
                            .overflow_y_scroll()
                            .children(files.iter().map(|p| {
                                div()
                                    .truncate()
                                    .text_color(rgb(palette.muted))
                                    .child(p.display().to_string())
                            })),
                    )
                    .when(self.saving.is_empty(), |d| {
                        d.child(
                            row()
                                .gap_2()
                                .child(
                                    palette
                                        .action("discard", "Discard")
                                        .text_color(rgb(palette.danger))
                                        .on_click(cx.listener(|s, _, w, cx| {
                                            s.complete_close(w);
                                            s.sync(cx)
                                        })),
                                )
                                .child(space())
                                .child(palette.action("cancel", "Cancel").on_click(cx.listener(
                                    |s, _, _, cx| {
                                        s.close = None;
                                        cx.notify()
                                    },
                                )))
                                .child(palette.primary_button("commit", "Save").on_click(
                                    cx.listener(|s, _, _, cx| {
                                        s.save(s.closing());
                                        cx.notify()
                                    }),
                                )),
                        )
                    })
                    .when(!self.saving.is_empty(), |d| d.child("Saving…")),
            )
    }
    fn divider(&self, split: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let palette = self.palette;
        div()
            .id(if split {
                "split-divider"
            } else {
                "side-divider"
            })
            .h_full()
            .flex_none()
            .w(px(if split { 5. } else { 3. }))
            .bg(rgb(palette.edge))
            .cursor_col_resize()
            .hover(|d| d.bg(rgb(palette.accent)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, _, _, _| s.resize = Some(split)),
            )
    }
}
impl Render for Reader {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette;
        self.scale = w.scale_factor();
        self.schedule();
        let side = if self.state.collapsed {
            54.
        } else {
            self.state.width + 3.
        };
        let avail = f32::from(w.viewport_size().width) - side;
        let mut body = col().flex_1().min_w_0().h_full();
        if let Some(id) = self.state.active() {
            body = body.child(self.toolbar(id, cx));
            if self.tools {
                body = body.child(self.annotations(cx));
            }
        }
        if self.input.is_some() && !self.input_floats() && !self.searching_inline() {
            body = body.child(self.input_bar(cx));
        }
        let popup = self.popup_open();
        let at_cursor = self.menu.zip(self.menu_at).map(|(id, p)| {
            let menu = if self.state.tabs.iter().any(|t| t.id == id) {
                self.tab_menu(id, cx)
            } else {
                self.group_menu(id, cx)
            };
            deferred(anchored().position(p).child(menu)).with_priority(1)
        });
        // A sticky note's text box opens beside the spot that was clicked.
        let note = match (&self.input, self.input_at) {
            (Some((Input::Note(..), _)), Some(p)) => Some(
                deferred(
                    anchored()
                        .position(p)
                        .offset(point(px(12.), px(12.)))
                        .child(self.input_popup(cx)),
                )
                .with_priority(1),
            ),
            _ => None,
        };
        if self.state.panes.is_empty() {
            body = body.child(self.welcome(cx));
        } else {
            let mut panes = row().flex_1().min_h_0().overflow_hidden();
            for (i, id) in self.state.panes.clone().into_iter().enumerate() {
                if i == 1 {
                    panes = panes.child(self.divider(true, cx));
                }
                let title = self.state.tab(id).title();
                let active = self.state.focus == i;
                let mut pane = col()
                    .h_full()
                    .overflow_hidden()
                    .when(i == 0 && self.state.panes.len() == 2, |d| {
                        d.flex_none().w(px((avail - 5.) * self.state.split))
                    })
                    .when(i != 0 || self.state.panes.len() == 1, |d| d.flex_1());
                if self.state.panes.len() == 2 {
                    pane = pane.child(
                        row()
                            .id(("header", id))
                            .cursor_pointer()
                            .flex_none()
                            .w_full()
                            .h(px(31.))
                            .px_3()
                            .bg(rgb(if active {
                                palette.selected
                            } else {
                                palette.secondary
                            }))
                            .text_color(rgb(if active {
                                palette.accent
                            } else {
                                palette.muted
                            }))
                            .child(div().truncate().child(title))
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.state.focus = i;
                                s.sync(cx)
                            })),
                    );
                }
                panes = panes.child(pane.child(div().flex_1().min_h_0().child(self.pane(id, cx))));
            }
            body = body.child(panes);
        }
        let status = if !self.status.is_empty() {
            self.status.clone()
        } else if let Some(id) = self.state.active() {
            self.state.tab(id).path.display().to_string()
        } else {
            "Ctrl+O   Open PDFs      •      Ctrl+Shift+T   Reopen closed tabs".into()
        };
        body = body.child(
            row()
                .flex_none()
                .h(px(28.))
                .border_t_1()
                .border_color(rgb(palette.edge))
                .px_3()
                .bg(rgb(palette.surface))
                .child(
                    div()
                        .truncate()
                        .text_size(px(11.))
                        .text_color(rgb(palette.muted))
                        .child(status),
                ),
        );
        row()
            .id("app")
            .relative()
            .track_focus(&self.focus)
            .size_full()
            .overflow_hidden()
            .bg(rgb(palette.surface))
            .text_size(px(13.))
            .text_color(rgb(palette.ink))
            .when(!self.state.collapsed, |d| d.child(self.sidebar(cx)))
            .when(self.state.collapsed, |d| {
                d.child(div().w(px(54.)).flex_none())
            })
            .when(!self.state.collapsed, |d| d.child(self.divider(false, cx)))
            .child(body)
            .when(self.state.collapsed, |d| {
                d.child(
                    div()
                        .id("peek")
                        .occlude()
                        .absolute()
                        .left_0()
                        .top_0()
                        .h_full()
                        .w(px(if self.peek { self.state.width } else { 54. }))
                        .shadow_md()
                        .child(self.sidebar(cx))
                        .on_hover(cx.listener(|s, over: &bool, _, cx| {
                            // An open popup covers the window, so the pointer leaves the
                            // sidebar without moving; keep it out until the popup closes.
                            s.peek = *over || s.popup_open();
                            cx.notify()
                        })),
                )
            })
            .when(popup, |d| {
                // Like a context menu, any click outside the popup closes it and does
                // nothing else.
                let dismiss = move |s: &mut Self,
                                    e: &MouseDownEvent,
                                    _: &mut Window,
                                    cx: &mut Context<Self>| {
                    s.menu = None;
                    s.menu_at = None;
                    s.stroke_menu = false;
                    if s.input_floats() {
                        s.input = None;
                    }
                    if f32::from(e.position.x) > s.state.width {
                        s.peek = false;
                    }
                    cx.notify()
                };
                d.child(
                    div()
                        .id("dismiss")
                        .occlude()
                        .absolute()
                        .inset_0()
                        .on_mouse_down(MouseButton::Left, cx.listener(dismiss))
                        .on_mouse_down(MouseButton::Right, cx.listener(dismiss))
                        .on_mouse_down(MouseButton::Middle, cx.listener(dismiss)),
                )
            })
            .children(at_cursor)
            .children(note)
            .when(self.settings, |d| d.child(self.settings_dialog(cx)))
            .when(self.close.is_some(), |d| d.child(self.confirm(cx)))
            .on_drop(cx.listener(|s, paths: &ExternalPaths, _, cx| {
                s.open(paths.paths().to_vec());
                s.sync(cx)
            }))
            .on_key_down(cx.listener(Self::keypress))
            .capture_any_mouse_down(cx.listener(|s, e: &MouseDownEvent, _, cx| {
                if e.button == MouseButton::Left && s.selection.take().is_some() {
                    cx.notify();
                }
            }))
            .on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, w, cx| {
                if let Some(split) = s.resize {
                    let x = f32::from(e.position.x);
                    if split {
                        s.state.split = ((x - side) / avail).clamp(0.25, 0.75);
                    } else {
                        s.state.width = x.clamp(
                            190.,
                            (f32::from(w.viewport_size().width) - 520.).clamp(190., 460.),
                        );
                    }
                    cx.notify()
                }
                if s.scrollbar.is_some() {
                    s.drag_bar(e.position);
                    cx.notify()
                }
                if s.drawing.is_some() {
                    s.motion(e.position);
                    cx.notify()
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::release))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::release))
    }
}
