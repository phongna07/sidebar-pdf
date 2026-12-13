use gpui::{Window, WindowAppearance};
use serde::{Deserialize, Serialize};

fn step<T: Copy + Eq>(options: &[T], current: T, forward: bool) -> T {
    let index = options.iter().position(|&item| item == current).unwrap();
    let count = options.len();
    options[(index + if forward { 1 } else { count - 1 }) % count]
}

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
        step(&Self::OPTIONS, self, forward)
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

    pub fn apply(self, accent: Accent, window: &Window) -> Palette {
        let dark = self.is_dark(window.appearance());
        #[cfg(windows)]
        set_title_bar(window, dark);
        accent.palette(dark)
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

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Accent {
    #[default]
    Blue,
    Teal,
    Green,
    Yellow,
    Orange,
    Red,
    Pink,
    Purple,
    Slate,
}

impl Accent {
    pub const OPTIONS: [Self; 9] = [
        Self::Blue,
        Self::Teal,
        Self::Green,
        Self::Yellow,
        Self::Orange,
        Self::Red,
        Self::Pink,
        Self::Purple,
        Self::Slate,
    ];

    pub fn step(self, forward: bool) -> Self {
        step(&Self::OPTIONS, self, forward)
    }

    pub fn swatch(self) -> (&'static str, u32) {
        match self {
            Self::Blue => ("Blue", 0x2878db),
            Self::Teal => ("Teal", 0x009a9b),
            Self::Green => ("Green", 0x329749),
            Self::Yellow => ("Yellow", 0xe9ab12),
            Self::Orange => ("Orange", 0xe86a19),
            Self::Red => ("Red", 0xe03d48),
            Self::Pink => ("Pink", 0xd84087),
            Self::Purple => ("Purple", 0x7052d4),
            Self::Slate => ("Slate", 0x68788d),
        }
    }

    fn palette(self, dark: bool) -> Palette {
        let on_primary = if self == Self::Yellow {
            0x362600
        } else {
            0xffffff
        };
        // Text and icons, filled buttons, hovered buttons, active and inactive selections.
        let (accent, primary, primary_hover, selected, secondary) = match (self, dark) {
            (Self::Blue, false) => (0x1555a2, 0x1967c5, 0x1257ae, 0xddebff, 0xedf4ff),
            (Self::Blue, true) => (0x9ecaff, 0x246ac8, 0x2a70d0, 0x263f61, 0x243147),
            (Self::Teal, false) => (0x006465, 0x007879, 0x006667, 0xd5f2f0, 0xe9f8f7),
            (Self::Teal, true) => (0x7bdfd8, 0x007c7d, 0x008082, 0x1c4548, 0x203538),
            (Self::Green, false) => (0x17622f, 0x22783d, 0x166631, 0xddf2e1, 0xedf8ef),
            (Self::Green, true) => (0x94dfa4, 0x287b41, 0x2d8045, 0x26452f, 0x24352d),
            (Self::Yellow, false) => (0x765300, 0xf0b51d, 0xdda10b, 0xffefbd, 0xfff7df),
            (Self::Yellow, true) => (0xffda77, 0xf0ba32, 0xffcb49, 0x4c3f20, 0x383125),
            (Self::Orange, false) => (0x953e08, 0xb64a08, 0x9c3e03, 0xffe6d4, 0xfff2e8),
            (Self::Orange, true) => (0xffbb88, 0xbe4e0a, 0xc55310, 0x533523, 0x3b2d28),
            (Self::Red, false) => (0xa12333, 0xc12e40, 0xa82434, 0xffdfe3, 0xffeff1),
            (Self::Red, true) => (0xffabb2, 0xc53245, 0xd0394b, 0x552d3a, 0x3c2833),
            (Self::Pink, false) => (0x9b1e60, 0xb92b73, 0xa01f62, 0xfde0ef, 0xfdf0f7),
            (Self::Pink, true) => (0xffadd7, 0xbd327b, 0xc73b83, 0x512e48, 0x39293a),
            (Self::Purple, false) => (0x5141bd, 0x5545c8, 0x4839b1, 0xe6e4fc, 0xf0f0fa),
            (Self::Purple, true) => (0xc2b6ff, 0x6452d4, 0x705cdd, 0x3c365f, 0x2a2c3d),
            (Self::Slate, false) => (0x425369, 0x52657c, 0x43556b, 0xe2e9f1, 0xeff3f7),
            (Self::Slate, true) => (0xc4d2e3, 0x576c84, 0x60748b, 0x364251, 0x2c333f),
        };
        if dark {
            const BACKGROUND: u32 = 0x333333;
            Palette {
                accent,
                primary,
                on_primary,
                primary_hover,
                selected,
                secondary,
                surface: BACKGROUND,
                sidebar: BACKGROUND,
                canvas: BACKGROUND,
                welcome: BACKGROUND,
                ink: 0xf0f1f8,
                muted: 0xafb5c9,
                icon: 0xc6cbe0,
                edge: 0x595959,
                hover: 0x494949,
                danger: 0xff949e,
                overlay: 0x00000099,
                tooltip: 0x45495e,
                swatch_edge: 0xffffff66,
                groups: [0xffc536, 0xff767e, 0x9b84ff, 0x53aaff, 0x32c89b, 0x93a0bb],
            }
        } else {
            Palette {
                accent,
                primary,
                on_primary,
                primary_hover,
                selected,
                secondary,
                surface: 0xffffff,
                sidebar: 0xf7f8fc,
                canvas: 0xe6e9ef,
                welcome: 0xfdfdff,
                ink: 0x24273a,
                muted: 0x60697e,
                icon: 0x51596d,
                edge: 0xe0e3eb,
                hover: 0xe8eaf2,
                danger: 0xbb3945,
                overlay: 0x181c3877,
                tooltip: 0x202535,
                swatch_edge: 0x15192920,
                groups: crate::COLORS,
            }
        }
    }
}

#[derive(Clone, Copy)]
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
    pub on_primary: u32,
    pub primary_hover: u32,
    pub danger: u32,
    pub overlay: u32,
    pub tooltip: u32,
    pub swatch_edge: u32,
    pub groups: [u32; 6],
}

#[cfg(test)]
mod tests {
    use super::*;
    use WindowAppearance::*;

    #[test]
    fn accent_keys_follow_swatch_order_and_wrap() {
        let mut current = Accent::default();
        for accent in Accent::OPTIONS {
            assert_eq!(current, accent);
            current = accent.step(true);
            assert_eq!(current.step(false), accent);
        }
        assert_eq!(current, Accent::default());
    }

    #[test]
    fn accent_text_contrast() {
        fn luminance(rgb: u32) -> f64 {
            let channel = |shift: u32| {
                let v = ((rgb >> shift) & 255) as f64 / 255.;
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
        }
        for accent in Accent::OPTIONS {
            for dark in [false, true] {
                let p = accent.palette(dark);
                for (fg, bg) in [
                    (p.on_primary, p.primary),
                    (p.on_primary, p.primary_hover),
                    (p.accent, p.selected),
                    (p.accent, p.secondary),
                ] {
                    let a = luminance(fg) + 0.05;
                    let b = luminance(bg) + 0.05;
                    assert!(
                        a.max(b) / a.min(b) >= 4.5,
                        "{accent:?} {fg:06x} on {bg:06x}"
                    );
                }
            }
        }
    }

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
