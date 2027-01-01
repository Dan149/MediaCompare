use iced::widget::container;
use iced::{Background, Border, Color, Theme};
use mc_core::{GroupTier, ThemeMode};

pub fn resolve_theme(mode: ThemeMode) -> Theme {
    match mode {
        ThemeMode::Light => Theme::Light,
        ThemeMode::Dark => Theme::Dark,
        ThemeMode::System => Theme::TokyoNight,
    }
}

pub fn tier_color(tier: GroupTier) -> Color {
    match tier {
        GroupTier::Exact => Color::from_rgb(0.18, 0.68, 0.42),
        GroupTier::Visual => Color::from_rgb(0.24, 0.52, 0.90),
        GroupTier::Mixed => Color::from_rgb(0.84, 0.55, 0.16),
    }
}

pub fn card_style(theme: &Theme) -> container::Style {
    let p = theme.extended_palette();
    container::Style {
        background: Some(Background::Color(p.background.weak.color)),
        border: Border {
            radius: 8.0.into(),
            width: 1.0,
            color: p.background.strong.color,
        },
        ..Default::default()
    }
}

pub fn banner_warn_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(Color::from_rgba(0.90, 0.60, 0.12, 0.16))),
        border: Border {
            radius: 8.0.into(),
            width: 1.0,
            color: Color::from_rgba(0.90, 0.60, 0.12, 0.65),
        },
        ..Default::default()
    }
}

pub fn banner_error_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(Color::from_rgba(0.88, 0.25, 0.25, 0.16))),
        border: Border {
            radius: 8.0.into(),
            width: 1.0,
            color: Color::from_rgba(0.88, 0.25, 0.25, 0.65),
        },
        ..Default::default()
    }
}

pub fn badge_style(color: Color) -> container::Style {
    container::Style {
        background: Some(Background::Color(Color::from_rgba(
            color.r, color.g, color.b, 0.20,
        ))),
        border: Border {
            radius: 4.0.into(),
            width: 1.0,
            color,
        },
        text_color: Some(color),
        ..Default::default()
    }
}

pub fn modal_backdrop_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(Color::from_rgba(0.0, 0.0, 0.0, 0.58))),
        ..Default::default()
    }
}

pub fn modal_card_style(theme: &Theme) -> container::Style {
    let p = theme.extended_palette();
    container::Style {
        background: Some(Background::Color(p.background.base.color)),
        border: Border {
            radius: 10.0.into(),
            width: 1.0,
            color: p.primary.base.color,
        },
        ..Default::default()
    }
}
