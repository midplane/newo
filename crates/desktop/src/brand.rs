//! newo's look: peacock teal used sparingly on plain neutral surfaces, and Hind (Indian Type
//! Foundry, SIL OFL) throughout, with its digits made tabular for money so amounts line up.
//!
//! Teal has three jobs only: the focus ring, the text caret and the primary button. Selection is
//! a neutral fill, liabilities are red, and nothing else is coloured but the mark itself.

use rune::{Color, El, Family, TextStyle, col, row};
use rune_kit::Kit;

/// Hind in the weights the app uses (the wordmark is SemiBold), and "Hind Figures": the same
/// digits made tabular, built by `assets/fonts/make-figures.py`.
pub static FONTS: &[&[u8]] = &[
    include_bytes!("../assets/fonts/Hind-Regular.ttf"),
    include_bytes!("../assets/fonts/Hind-Medium.ttf"),
    include_bytes!("../assets/fonts/Hind-SemiBold.ttf"),
    include_bytes!("../assets/fonts/HindFigures-Regular.ttf"),
    include_bytes!("../assets/fonts/HindFigures-Medium.ttf"),
    include_bytes!("../assets/fonts/HindFigures-SemiBold.ttf"),
];

pub const FAMILY: &str = "Hind";

/// The app icon: a rangoli dot grid on peacock teal (`assets/icon.svg`, rendered at 1024).
pub static ICON: &[u8] = include_bytes!("../assets/icon.png");

/// Height of the band across the top that holds the window buttons and the wordmark.
pub const TITLEBAR: f32 = 44.0;

/// The mark at the size of text: the icon's grid with three dots a side, as four blur together.
pub fn mark() -> El {
    let dot = || row().w(3.0).h(3.0).radius(1.5).fill(Color::srgb(0xf3f6f5));
    let rows = (1..=3).map(|n| row().w_full().gap(2.0).justify_end().children((0..n).map(|_| dot())));
    col()
        .w(19.0)
        .h(19.0)
        .padding(3.0)
        .gap(2.0)
        .radius(4.5)
        .fill(Color::srgb(0x0b6e70))
        .children(rows)
}

/// Money: every digit the same width, so amounts line up down a column. Anything that isn't
/// part of an amount falls back to Hind.
pub fn figures(style: TextStyle) -> TextStyle {
    TextStyle { family: Family::Named("Hind Figures"), ..style }
}

pub fn kit(dark: bool) -> Kit {
    // Hind is drawn small for its size, so the kit's 13-point text is set at 14.
    let mut k = Kit::neutral(dark).with_text_scale(14.0 / 13.0);
    let hex = Color::srgb;
    let (bg, layer_01, layer_02, layer_03, hover, line) = if dark {
        (hex(0x111314), hex(0x181b1c), hex(0x202426), hex(0x2a2f31), hex(0x1a1d1f), hex(0x24292b))
    } else {
        (hex(0xffffff), hex(0xf5f6f6), hex(0xeceeee), hex(0xe1e5e5), hex(0xf3f4f4), hex(0xe6e9e9))
    };
    let (text, muted, faint) = if dark {
        (hex(0xe9ecec), hex(0x8a9294), hex(0x6e7678))
    } else {
        (hex(0x141718), hex(0x636b6e), hex(0x81888b))
    };
    // Peacock teal: lighter on dark so it reads, deeper on light so it holds contrast.
    let (teal, on_teal) = if dark { (hex(0x2aa39a), hex(0x05201e)) } else { (hex(0x0b6e70), hex(0xffffff)) };
    let (red, red_bg) = if dark { (hex(0xee6a64), hex(0x3a201f)) } else { (hex(0xc23a34), hex(0xfbe9e7)) };

    let c = &mut k.c;
    c.page = bg;
    c.bg_base = bg;
    c.bg_deep = bg;
    c.layer_01 = layer_01;
    c.layer_02 = layer_02;
    c.layer_03 = layer_03;
    c.hover = hover;
    c.surface_hover = hover;
    c.surface_raised_hover = hover;
    c.surface_base = layer_02;
    c.surface_weak = layer_02;
    c.surface_raised = layer_01;
    c.surface_raised_base = layer_01;
    c.bg_button_neutral = layer_01;

    c.text_base = text;
    c.text_strong = text;
    c.std_text = text;
    c.icon_base = text;
    c.std_icon_strong = text;
    c.text_muted = muted;
    c.text_weak = muted;
    c.icon_muted = muted;
    c.std_icon = muted;
    c.text_faint = faint;
    c.icon_faint = faint;
    c.icon_weaker = faint;

    c.border_muted = line;
    c.border_weak = line;
    c.border_strong = line;

    c.bg_accent = teal;
    c.text_accent = teal;
    c.icon_accent = teal;
    c.border_focus = teal;
    c.border_active = teal;
    c.bg_icon_button_contrast = teal;
    c.submit_fg = on_teal;
    c.submit_icon = on_teal;
    // A flat button: no top sheen, no drop shadow.
    c.submit_highlight = Color::TRANSPARENT;
    k.elevation.button_contrast = Vec::new();
    let c = &mut k.c;

    c.danger.fg = red;
    c.danger.icon = red;
    c.danger.bg = red_bg;
    k
}
