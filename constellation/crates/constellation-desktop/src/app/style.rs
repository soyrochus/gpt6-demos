use iced::{
    Background, Color, Theme, border, color,
    theme::Palette,
    widget::{button, container},
};
use std::sync::LazyLock;

pub fn dark_theme() -> Theme {
    static DARK: LazyLock<Theme> = LazyLock::new(|| {
        Theme::custom(
            "Constellation",
            Palette {
                background: color!(0x191922),
                text: color!(0xf0eef9),
                primary: color!(0xcab1f6),
                success: color!(0xa3dcc7),
                warning: color!(0xf1b47a),
                danger: color!(0xf09c9c),
            },
        )
    });
    DARK.clone()
}
pub fn surface(t: &Theme) -> container::Style {
    let bg = if t.extended_palette().is_dark {
        color!(0x252431)
    } else {
        color!(0xf2eff8)
    };
    container::Style::default()
        .background(bg)
        .border(border::rounded(14))
}
pub fn elevated(t: &Theme) -> container::Style {
    let bg = if t.extended_palette().is_dark {
        color!(0x33313f)
    } else {
        Color::WHITE
    };
    container::Style::default()
        .background(bg)
        .border(border::rounded(12))
}
pub fn pill(t: &Theme, s: button::Status) -> button::Style {
    let mut style = button::secondary(t, s);
    if s != button::Status::Disabled {
        style.text_color = t.palette().text;
        style.background = Some(Background::Color(match (t.extended_palette().is_dark, s) {
            (true, button::Status::Hovered | button::Status::Pressed) => color!(0x4a4659),
            (true, _) => color!(0x373543),
            (false, button::Status::Hovered | button::Status::Pressed) => color!(0xd8cfea),
            (false, _) => color!(0xe6e1ef),
        }));
    }
    style.border = border::rounded(18);
    style
}
pub fn selected(t: &Theme, s: button::Status) -> button::Style {
    let mut style = button::primary(t, s);
    style.border = border::rounded(18);
    style
}
pub fn run(t: &Theme, s: button::Status) -> button::Style {
    let mut style = button::success(t, s);
    style.border = border::rounded(18);
    style
}
