//! Tokens of `src/styles/tokens.css`, embedded fonts and icons, text helpers.

use freya::prelude::*;

use crate::prefs::{self, Mode};

pub type Rgb = (u8, u8, u8);

/// Keyboard focus ring: visible on both the dark and the white surfaces.
pub const ORANGE: Rgb = (234, 111, 32);

/// What changes between the two themes. The log terminal stays black in both.
pub struct Colors {
    pub base: Rgb,
    pub surface: Rgb,
    pub hover: Rgb,
    pub border: Rgb,
    /// Also the accent of the web interface.
    pub text: Rgb,
    pub on_accent: Rgb,
    pub accent_hover: Rgb,
    pub accent_muted: (u8, u8, u8, u8),
    pub dim: Rgb,
    pub muted: Rgb,
    pub input: Rgb,
    pub deep: Rgb,
    pub offline: Rgb,
    pub connecting: Rgb,
    pub online: Rgb,
    pub danger: Rgb,
    pub placeholder: Rgb,
    /// Ring the web view draws around a focused field.
    pub focus: Rgb,
    /// Secondary texts of the selected row, and the hover of its pencil.
    pub row_status: Rgb,
    pub row_key: Rgb,
    pub row_edit_hover: (u8, u8, u8, u8),
    pub shadow: u8,
}

const DARK: Colors = Colors {
    base: (10, 10, 10),
    surface: (18, 18, 18),
    hover: (31, 31, 31),
    border: (38, 38, 38),
    text: (255, 255, 255),
    on_accent: (0, 0, 0),
    accent_hover: (229, 229, 229),
    accent_muted: (255, 255, 255, 36),
    dim: (163, 163, 163),
    muted: (82, 82, 91),
    input: (23, 23, 23),
    deep: (15, 15, 15),
    offline: (115, 115, 115),
    connecting: (234, 179, 8),
    online: (34, 197, 94),
    danger: (248, 113, 113),
    placeholder: (117, 117, 117),
    focus: (21, 70, 130),
    row_status: (26, 26, 26),
    row_key: (51, 51, 51),
    row_edit_hover: (0, 0, 0, 26),
    shadow: 128,
};

const LIGHT: Colors = Colors {
    base: (244, 244, 245),
    surface: (255, 255, 255),
    hover: (244, 244, 245),
    border: (228, 228, 231),
    text: (9, 9, 11),
    on_accent: (255, 255, 255),
    accent_hover: (39, 39, 42),
    accent_muted: (9, 9, 11, 31),
    dim: (82, 82, 91),
    muted: (161, 161, 170),
    input: (244, 244, 245),
    deep: (250, 250, 250),
    offline: (161, 161, 170),
    connecting: (202, 138, 4),
    online: (22, 163, 74),
    danger: (220, 38, 38),
    placeholder: (117, 117, 117),
    focus: (21, 70, 130),
    row_status: (230, 230, 231),
    row_key: (206, 206, 206),
    row_edit_hover: (255, 255, 255, 36),
    shadow: 20,
};

pub fn c() -> &'static Colors {
    match prefs::mode() {
        Mode::Dark => &DARK,
        Mode::Light => &LIGHT,
    }
}

pub const MONO: &str = "JetBrains Mono";

macro_rules! font {
    ($config:ident, $family:expr, $($file:literal),*) => {
        $($config = $config.with_font($family, &include_bytes!(concat!("../../assets/fonts/", $file))[..]);)*
    };
}

pub fn fonts(mut config: LaunchConfig) -> LaunchConfig {
    font!(
        config,
        "Inter",
        "inter-400.ttf",
        "inter-500.ttf",
        "inter-600.ttf",
        "inter-700.ttf"
    );
    font!(
        config,
        MONO,
        "jetbrains-mono-400.ttf",
        "jetbrains-mono-500.ttf"
    );
    config.with_default_font("Inter")
}

pub fn theme() -> Theme {
    let mut theme = match prefs::mode() {
        Mode::Dark => dark_theme(),
        Mode::Light => light_theme(),
    };
    theme.set_theme(
        "scrollbar",
        ScrollBarThemePreference {
            background: Preference::Specific(Color::TRANSPARENT),
            thumb_background: Preference::Specific(c().border.into()),
            hover_thumb_background: Preference::Specific(c().muted.into()),
            active_thumb_background: Preference::Specific(c().muted.into()),
            thumb_cross_size: Preference::Specific(8.),
            expanded_thumb_cross_size: Preference::Specific(8.),
            opacity: Preference::Specific(255.),
            expanded_opacity: Preference::Specific(255.),
            cross_gap: Preference::Specific(0.),
            expanded_cross_gap: Preference::Specific(0.),
        },
    );
    theme.set_theme(
        "input",
        InputColorsThemePreference {
            background: Preference::Specific(c().input.into()),
            focus_background: Preference::Specific(c().input.into()),
            border_fill: Preference::Specific(c().border.into()),
            focus_border_fill: Preference::Specific(c().focus.into()),
            color: Preference::Specific(c().text.into()),
            placeholder_color: Preference::Specific(c().placeholder.into()),
        },
    );
    theme.set_theme(
        "input_layout",
        InputLayoutThemePreference {
            font_size: Preference::Specific(14.),
            corner_radius: Preference::Specific(8.0.into()),
            padding: Preference::Specific(Gaps::new(11., 13., 11., 13.)),
        },
    );
    theme
}

/// A line of text with the line height of the web interface.
pub fn text(content: impl Into<String>, size: f32, color: Rgb) -> Label {
    label()
        .text(content.into())
        .font_size(size)
        .color(color)
        .line_height(1.5)
}

/// A line of text cut with an ellipsis.
pub fn line(content: impl Into<String>, size: f32, color: Rgb) -> Label {
    text(content, size, color)
        .max_lines(1)
        .text_overflow(TextOverflow::Ellipsis)
}

macro_rules! icons {
    ($($name:ident => $file:literal),*) => {
        $(pub const $name: &[u8] = include_bytes!(concat!("../../assets/icons/", $file));)*
    };
}

icons!(
    CHEVRON => "chevron.svg",
    FILE => "file.svg",
    FOLDER => "folder.svg",
    GEAR => "gear.svg",
    KEY => "key.svg",
    LOCK => "lock.svg",
    MOON => "moon.svg",
    PENCIL => "pencil.svg",
    POWER => "power.svg",
    SUN => "sun.svg",
    TRASH => "trash.svg",
    UPLOAD => "upload.svg",
    CLOSE => "close.svg"
);

pub fn icon(source: &'static [u8], size: f32, color: Rgb) -> SvgViewer {
    SvgViewer::new(source)
        .color(color)
        .show_loader(false)
        .width(Size::px(size))
        .height(Size::px(size))
}
