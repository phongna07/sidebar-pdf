use gpui::{Window, WindowAppearance};
use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

impl Theme {
    pub const OPTIONS: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    pub fn step(self, forward: bool) -> Self {
        let index = Self::OPTIONS.iter().position(|&item| item == self).unwrap();
        let count = Self::OPTIONS.len();
        Self::OPTIONS[(index + if forward { 1 } else { count - 1 }) % count]
    }

    fn is_dark(self, system: WindowAppearance) -> bool {
        match self {
            Self::System => matches!(
                system,
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
            Self::Light => false,
            Self::Dark => true,
        }
    }

    pub fn apply(self, window: &Window) -> &'static Palette {
        let dark = self.is_dark(window.appearance());
        #[cfg(windows)]
        set_title_bar(window, dark);
        if dark { &DARK } else { &LIGHT }
    }
}

// GPUI sets the native Windows title bar to the OS preference on every appearance change.
#[cfg(windows)]
fn set_title_bar(window: &Window, dark: bool) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};

    if let Ok(handle) = HasWindowHandle::window_handle(window)
        && let RawWindowHandle::Win32(win) = handle.as_raw()
    {
        let enabled = i32::from(dark);
        // SAFETY: The window handle is borrowed for this call and enabled is a Win32 BOOL.
        unsafe {
            DwmSetWindowAttribute(
                win.hwnd.get() as _,
                DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                (&raw const enabled).cast(),
                std::mem::size_of_val(&enabled) as u32,
            );
        }
    }
}

pub struct Palette {
    pub surface: u32,
    pub sidebar: u32,
    pub canvas: u32,
    pub welcome: u32,
    pub ink: u32,
    pub muted: u32,
    pub icon: u32,
    pub edge: u32,
    pub hover: u32,
    pub selected: u32,
    pub secondary: u32,
    pub accent: u32,
    pub primary: u32,
    pub primary_hover: u32,
    pub danger: u32,
    pub overlay: u32,
    pub tooltip: u32,
    pub swatch_edge: u32,
    pub groups: [u32; 6],
}

const LIGHT: Palette = Palette {
    surface: 0xffffff,
    sidebar: 0xf7f8fc,
    canvas: 0xe6e9ef,
    welcome: 0xfdfdff,
    ink: 0x24273a,
    muted: 0x60697e,
    icon: 0x51596d,
    edge: 0xe0e3eb,
    hover: 0xe8eaf2,
    selected: 0xe6e4fc,
    secondary: 0xf0f0fa,
    accent: 0x5141bd,
    primary: 0x5545c8,
    primary_hover: 0x4839b1,
    danger: 0xbb3945,
    overlay: 0x181c3877,
    tooltip: 0x202535,
    swatch_edge: 0x15192920,
    groups: crate::COLORS,
};

const DARK: Palette = Palette {
    surface: 0x22242f,
    sidebar: 0x1c1e28,
    canvas: 0x101118,
    welcome: 0x171921,
    ink: 0xf0f1f8,
    muted: 0xafb5c9,
    icon: 0xc6cbe0,
    edge: 0x383c4c,
    hover: 0x333646,
    selected: 0x3c365f,
    secondary: 0x2a2c3d,
    accent: 0xc2b6ff,
    primary: 0x6452d4,
    primary_hover: 0x705cdd,
    danger: 0xff949e,
    overlay: 0x06071099,
    tooltip: 0x45495e,
    swatch_edge: 0xffffff66,
    groups: [0xffc536, 0xff767e, 0x9b84ff, 0x53aaff, 0x32c89b, 0x93a0bb],
};

#[cfg(test)]
mod tests {
    use super::*;
    use WindowAppearance::*;

    #[test]
    fn only_system_follows_appearance() {
        for system in [Light, VibrantLight, Dark, VibrantDark] {
            assert_eq!(
                Theme::System.is_dark(system),
                matches!(system, Dark | VibrantDark)
            );
            assert!(!Theme::Light.is_dark(system));
            assert!(Theme::Dark.is_dark(system));
        }
    }
}
