use gpui::{prelude::*, *};
use std::borrow::Cow;
pub struct Icons;
impl AssetSource for Icons {
    fn list(&self, _: &str) -> anyhow::Result<Vec<SharedString>> {
        Ok(vec![])
    }
    fn load(&self, key: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        let d = match key {
            "library" => "M3 4v16h4V4z M11 4v16h3V4z M17 5l4 14",
            "sidebar" => "M5 3h14q2 0 2 2v14q0 2-2 2H5q-2 0-2-2V5q0-2 2-2z M9 3v18",
            "add" => "M12 5v14M5 12h14",
            "open" => "M2 19V5q0-1 1-1h6l3 3h7q1 0 1 1v2 M2 19l3-8h17l-3 9H3z",
            "doc" => "M5 3q0-1 1-1h8l5 5v14q0 1-1 1H6q-1 0-1-1z M13 2v6h6 M8.5 12h7 M8.5 16h5",
            "search" => "M18 10.5a7.5 7.5 0 1 0-15 0a7.5 7.5 0 1 0 15 0 M16 16l5 5",
            "group" => "M3 7V5q0-1 1-1h5l3 3h8q1 0 1 1v11q0 1-1 1H4q-1 0-1-1z M12 10v7 M8.5 13.5h7",
            "down" => "M5 9l7 7 7-7",
            "up" => "M5 15l7-7 7 7",
            "right" => "M9 5l7 7-7 7",
            "close" => "M6 6l12 12M6 18L18 6",
            "check" => "M5 12l4.5 4.5L19 7",
            "pin" => "M8 3h8M9 3l-1 8-3 4h14l-3-4-1-8M12 15v6",
            "spread" => "M2.5 5h8v14h-8z M13.5 5h8v14h-8z",
            "split" => "M3 4h18v16H3z M12 4v16",
            "copy" => "M9 8h12v13H9z M5 16H3V3h12v2",
            "minus" => "M5 12h14",
            "fit" => "M3 8V4h4 M17 4h4v4 M21 16v4h-4 M7 20H3v-4 M7 12h10",
            "rotate" => "M20 9a8 8 0 1 0 0 6 M20 3v6h-6",
            "refresh" => {
                "M3 10a9 9 0 0 1 15-4l3 3 M21 3v6h-6 M21 14a9 9 0 0 1-15 4l-3-3 M3 21v-6h6"
            }
            "undo" => "M4 10h11a5 5 0 1 1 0 10h-2 M9 5l-5 5 5 5",
            "redo" => "M20 10H9a5 5 0 1 0 0 10h2 M15 5l5 5-5 5",
            "save" => "M4 3h12l5 5v13H3V3z M8 3v6h7V3 M8 21v-8h8v8",
            "ink" => "M4 16L17 3l4 4-13 13-5 1z M14 6l4 4",
            "highlight" => "M4 16l3-3 4 4-3 3H4z M6 12l10-10 6 6-10 10z M3 22h16",
            "select" => "M4 3l16 9-7 2-3 7z",
            "underline" => "M6 3v8a6 6 0 0 0 12 0V3 M4 21h16",
            "note" => "M4 3h16v12l-6 6H4z M14 21v-6h6 M8 8h8 M8 12h4",
            "rect" => "M3 5h18v14H3z",
            "oval" => "M22 12a10 8 0 1 0-20 0a10 8 0 1 0 20 0",
            "erase" => "M3 14L15 2l7 7-12 12H9z M8 9l7 7 M10 21h11",
            "more" => "M5 12h.5 M11.75 12h.5 M18.5 12h.5",
            "settings" => {
                "M10 2h4l.6 2.5 2.4 1.4 2.5-.7 2 3.5-1.9 1.8v3l1.9 1.8-2 3.5-2.5-.7-2.4 1.4L14 22h-4l-.6-2.5L7 18.1l-2.5.7-2-3.5 1.9-1.8v-3L2.5 8.7l2-3.5 2.5.7 2.4-1.4z M15.5 12a3.5 3.5 0 1 0-7 0 3.5 3.5 0 1 0 7 0"
            }
            "system" => "M4 4h16q2 0 2 2v9q0 2-2 2H4q-2 0-2-2V6q0-2 2-2z M12 17v4 M8 21h8",
            "light" => {
                "M17 12a5 5 0 1 0-10 0 5 5 0 1 0 10 0 M12 1v2 M12 21v2 M1 12h2 M21 12h2 M4.2 4.2l1.5 1.5 M18.3 18.3l1.5 1.5 M4.2 19.8l1.5-1.5 M18.3 5.7l1.5-1.5"
            }
            "dark" => "M21 13A9 9 0 0 1 11 3a9 9 0 1 0 10 10z",
            "history" => "M3 5v6h6 M3 11a9 9 0 1 1 2 7 M12 7v6l4 2",
            _ => return Ok(None),
        };
        Ok(Some(Cow::Owned(format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24"><path d="{d}" fill="none" stroke="white" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>"#).into_bytes())))
    }
}
pub fn icon(key: &'static str, color: u32, sz: f32) -> impl IntoElement {
    svg()
        .path(key)
        .size(px(sz))
        .flex_none()
        .text_color(rgb(color))
}
pub struct Tip(pub String, pub u32);
impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_2()
            .py_1()
            .rounded_md()
            .bg(rgb(self.1))
            .text_color(white())
            .text_size(px(12.))
            .child(self.0.clone())
    }
}
