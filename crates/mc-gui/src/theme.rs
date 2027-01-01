use iced::theme::Palette;
use iced::widget::{
    button, checkbox, container, pick_list, progress_bar, rule, slider, text_input,
};
use iced::{Background, Border, Color, Shadow, Theme, Vector};
use mc_core::{GroupTier, ThemeMode};

// Semantic status accents (high contrast on both dark-red and light surfaces).
pub const CRIMSON: Color = Color::from_rgb(0.863, 0.149, 0.149); // #DC2626
pub const CRIMSON_HOVER: Color = Color::from_rgb(0.937, 0.267, 0.267); // #EF4444
pub const CRIMSON_PRESSED: Color = Color::from_rgb(0.725, 0.110, 0.110); // #B91C1C
pub const ROSE_ACCENT: Color = Color::from_rgb(0.973, 0.443, 0.443); // #F87171
pub const EMERALD: Color = Color::from_rgb(0.133, 0.773, 0.369); // #22C55E
pub const EMERALD_DARK: Color = Color::from_rgb(0.082, 0.502, 0.239); // #15803D
pub const AMBER: Color = Color::from_rgb(0.961, 0.620, 0.043); // #F59E0B
pub const VISUAL_ROSE: Color = Color::from_rgb(0.957, 0.247, 0.369); // #F43F5E

#[derive(Debug, Clone, Copy)]
pub struct UiColors {
    pub is_dark: bool,
    pub sidebar_bg: Color,
    pub surface: Color,
    pub surface_elevated: Color,
    pub surface_hover: Color,
    pub surface_selected: Color,
    pub border: Color,
    pub border_strong: Color,
    pub border_accent: Color,
    pub text: Color,
    pub text_muted: Color,
    pub text_subtle: Color,
    pub accent: Color,
    pub accent_soft: Color,
    pub success: Color,
    pub input_bg: Color,
    pub chart_bg: Color,
}

pub fn colors(theme: &Theme) -> UiColors {
    if theme.extended_palette().is_dark {
        UiColors {
            is_dark: true,
            sidebar_bg: Color::from_rgb(0.071, 0.047, 0.055), // #120C0E
            surface: Color::from_rgb(0.102, 0.067, 0.078),    // #1A1114
            surface_elevated: Color::from_rgb(0.133, 0.086, 0.102), // #22161A
            surface_hover: Color::from_rgb(0.176, 0.114, 0.137), // #2D1D23
            surface_selected: Color::from_rgb(0.192, 0.078, 0.106), // #31141B
            border: Color::from_rgb(0.220, 0.133, 0.161),     // #382229
            border_strong: Color::from_rgb(0.302, 0.180, 0.216), // #4D2E37
            border_accent: CRIMSON,
            text: Color::from_rgb(0.965, 0.937, 0.945), // #F6EFF1
            text_muted: Color::from_rgb(0.761, 0.663, 0.694), // #C2A9B1
            text_subtle: Color::from_rgb(0.569, 0.467, 0.502), // #917780
            accent: CRIMSON,
            accent_soft: Color::from_rgba(0.863, 0.149, 0.149, 0.18),
            success: EMERALD,
            input_bg: Color::from_rgb(0.082, 0.055, 0.063), // #150E10
            chart_bg: Color::from_rgb(0.078, 0.051, 0.059), // #140D0F
        }
    } else {
        UiColors {
            is_dark: false,
            sidebar_bg: Color::from_rgb(0.953, 0.929, 0.937), // #F3EDF0
            surface: Color::WHITE,
            surface_elevated: Color::from_rgb(0.988, 0.976, 0.980), // #FCF9FA
            surface_hover: Color::from_rgb(0.961, 0.925, 0.933),    // #F5ECEE
            surface_selected: Color::from_rgb(0.992, 0.922, 0.929), // #FDEBED
            border: Color::from_rgb(0.890, 0.831, 0.847),           // #E3D4D8
            border_strong: Color::from_rgb(0.808, 0.722, 0.745),    // #CEB8BE
            border_accent: CRIMSON_PRESSED,
            text: Color::from_rgb(0.114, 0.067, 0.082), // #1D1115
            text_muted: Color::from_rgb(0.396, 0.298, 0.329), // #654C54
            text_subtle: Color::from_rgb(0.541, 0.435, 0.467), // #8A6F77
            accent: CRIMSON_PRESSED,
            accent_soft: Color::from_rgba(0.725, 0.110, 0.110, 0.11),
            success: EMERALD_DARK,
            input_bg: Color::WHITE,
            chart_bg: Color::from_rgb(0.957, 0.937, 0.941), // #F4EFF0
        }
    }
}

pub fn resolve_theme(mode: ThemeMode) -> Theme {
    match mode {
        ThemeMode::DarkRed | ThemeMode::System => Theme::custom(
            "Crimson Dark".to_string(),
            Palette {
                background: Color::from_rgb(0.055, 0.039, 0.047), // #0E0A0C
                text: Color::from_rgb(0.965, 0.937, 0.945),       // #F6EFF1
                primary: CRIMSON,
                success: EMERALD,
                danger: CRIMSON_HOVER,
            },
        ),
        ThemeMode::Dark => Theme::custom(
            "Obsidian Dark".to_string(),
            Palette {
                background: Color::from_rgb(0.063, 0.063, 0.078), // #101014
                text: Color::from_rgb(0.953, 0.957, 0.965),       // #F3F4F6
                primary: CRIMSON_PRESSED,
                success: EMERALD,
                danger: CRIMSON_HOVER,
            },
        ),
        ThemeMode::Light => Theme::custom(
            "Light Crimson".to_string(),
            Palette {
                background: Color::from_rgb(0.980, 0.969, 0.973), // #FAF7F8
                text: Color::from_rgb(0.114, 0.067, 0.082),       // #1D1115
                primary: CRIMSON_PRESSED,
                success: EMERALD_DARK,
                danger: CRIMSON,
            },
        ),
    }
}

pub fn tier_color(tier: GroupTier) -> Color {
    match tier {
        GroupTier::Exact => EMERALD,
        GroupTier::Visual => VISUAL_ROSE,
        GroupTier::Mixed => AMBER,
    }
}

pub fn muted_text_style(theme: &Theme) -> iced::widget::text::Style {
    iced::widget::text::Style {
        color: Some(colors(theme).text_muted),
    }
}

pub fn subtle_text_style(theme: &Theme) -> iced::widget::text::Style {
    iced::widget::text::Style {
        color: Some(colors(theme).text_subtle),
    }
}

pub fn accent_text_style(theme: &Theme) -> iced::widget::text::Style {
    iced::widget::text::Style {
        color: Some(if colors(theme).is_dark {
            ROSE_ACCENT
        } else {
            CRIMSON_PRESSED
        }),
    }
}

// ---- Container styles ----

pub fn sidebar_style(theme: &Theme) -> container::Style {
    let c = colors(theme);
    container::Style {
        background: Some(Background::Color(c.sidebar_bg)),
        border: Border {
            radius: 0.0.into(),
            width: 1.0,
            color: c.border,
        },
        ..Default::default()
    }
}

pub fn brand_dot_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(CRIMSON)),
        border: Border {
            radius: 7.0.into(),
            width: 0.0,
            color: Color::TRANSPARENT,
        },
        shadow: Shadow {
            color: Color::from_rgba(0.863, 0.149, 0.149, 0.45),
            offset: Vector::new(0.0, 2.0),
            blur_radius: 10.0,
        },
        ..Default::default()
    }
}

pub fn card_style(theme: &Theme) -> container::Style {
    let c = colors(theme);
    container::Style {
        background: Some(Background::Color(c.surface)),
        border: Border {
            radius: 10.0.into(),
            width: 1.0,
            color: c.border,
        },
        ..Default::default()
    }
}

pub fn elevated_card_style(theme: &Theme) -> container::Style {
    let c = colors(theme);
    container::Style {
        background: Some(Background::Color(c.surface_elevated)),
        border: Border {
            radius: 10.0.into(),
            width: 1.0,
            color: c.border_strong,
        },
        ..Default::default()
    }
}

pub fn dropzone_style(theme: &Theme) -> container::Style {
    let c = colors(theme);
    container::Style {
        background: Some(Background::Color(c.surface)),
        border: Border {
            radius: 14.0.into(),
            width: 1.5,
            color: Color::from_rgba(0.863, 0.149, 0.149, if c.is_dark { 0.45 } else { 0.35 }),
        },
        ..Default::default()
    }
}

pub fn banner_warn_style(theme: &Theme) -> container::Style {
    let c = colors(theme);
    container::Style {
        background: Some(Background::Color(Color::from_rgba(
            0.961,
            0.620,
            0.043,
            if c.is_dark { 0.13 } else { 0.10 },
        ))),
        border: Border {
            radius: 10.0.into(),
            width: 1.0,
            color: Color::from_rgba(0.961, 0.620, 0.043, 0.50),
        },
        ..Default::default()
    }
}

pub fn banner_error_style(theme: &Theme) -> container::Style {
    let c = colors(theme);
    container::Style {
        background: Some(Background::Color(Color::from_rgba(
            0.863,
            0.149,
            0.149,
            if c.is_dark { 0.16 } else { 0.10 },
        ))),
        border: Border {
            radius: 10.0.into(),
            width: 1.0,
            color: Color::from_rgba(0.937, 0.267, 0.267, 0.60),
        },
        ..Default::default()
    }
}

pub fn banner_success_style(theme: &Theme) -> container::Style {
    let c = colors(theme);
    container::Style {
        background: Some(Background::Color(Color::from_rgba(
            0.133,
            0.773,
            0.369,
            if c.is_dark { 0.13 } else { 0.10 },
        ))),
        border: Border {
            radius: 10.0.into(),
            width: 1.0,
            color: Color::from_rgba(0.133, 0.773, 0.369, 0.50),
        },
        ..Default::default()
    }
}

pub fn badge_style(color: Color) -> container::Style {
    container::Style {
        background: Some(Background::Color(Color::from_rgba(
            color.r, color.g, color.b, 0.16,
        ))),
        border: Border {
            radius: 99.0.into(),
            width: 1.0,
            color: Color::from_rgba(color.r, color.g, color.b, 0.55),
        },
        text_color: Some(color),
        ..Default::default()
    }
}

pub fn pill_muted_style(theme: &Theme) -> container::Style {
    let c = colors(theme);
    container::Style {
        background: Some(Background::Color(c.surface_elevated)),
        border: Border {
            radius: 99.0.into(),
            width: 1.0,
            color: c.border,
        },
        text_color: Some(c.text_muted),
        ..Default::default()
    }
}

pub fn step_chip_style(active: bool, done: bool) -> impl Fn(&Theme) -> container::Style {
    move |theme: &Theme| {
        let c = colors(theme);
        if active {
            container::Style {
                background: Some(Background::Color(c.accent_soft)),
                border: Border {
                    radius: 99.0.into(),
                    width: 1.0,
                    color: c.border_accent,
                },
                text_color: Some(if c.is_dark {
                    ROSE_ACCENT
                } else {
                    CRIMSON_PRESSED
                }),
                ..Default::default()
            }
        } else if done {
            container::Style {
                background: Some(Background::Color(Color::from_rgba(
                    0.133, 0.773, 0.369, 0.12,
                ))),
                border: Border {
                    radius: 99.0.into(),
                    width: 1.0,
                    color: Color::from_rgba(0.133, 0.773, 0.369, 0.45),
                },
                text_color: Some(c.success),
                ..Default::default()
            }
        } else {
            pill_muted_style(theme)
        }
    }
}

pub fn modal_backdrop_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(Color::from_rgba(0.03, 0.01, 0.02, 0.72))),
        ..Default::default()
    }
}

pub fn modal_card_style(theme: &Theme) -> container::Style {
    let c = colors(theme);
    container::Style {
        background: Some(Background::Color(c.surface)),
        border: Border {
            radius: 14.0.into(),
            width: 1.5,
            color: c.border_strong,
        },
        shadow: Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.55),
            offset: Vector::new(0.0, 12.0),
            blur_radius: 32.0,
        },
        ..Default::default()
    }
}

pub fn toast_style(theme: &Theme) -> container::Style {
    let c = colors(theme);
    container::Style {
        background: Some(Background::Color(c.surface_elevated)),
        border: Border {
            radius: 0.0.into(),
            width: 1.0,
            color: c.border_accent,
        },
        text_color: Some(c.text),
        ..Default::default()
    }
}

// ---- Button styles ----

pub fn primary_button(theme: &Theme, status: button::Status) -> button::Style {
    let c = colors(theme);
    let base = button::Style {
        background: Some(Background::Color(c.accent)),
        text_color: Color::WHITE,
        border: Border {
            radius: 8.0.into(),
            width: 0.0,
            color: Color::TRANSPARENT,
        },
        shadow: Shadow {
            color: Color::from_rgba(0.863, 0.149, 0.149, 0.25),
            offset: Vector::new(0.0, 2.0),
            blur_radius: 6.0,
        },
    };
    match status {
        button::Status::Active => base,
        button::Status::Hovered => button::Style {
            background: Some(Background::Color(CRIMSON_HOVER)),
            ..base
        },
        button::Status::Pressed => button::Style {
            background: Some(Background::Color(CRIMSON_PRESSED)),
            shadow: Shadow::default(),
            ..base
        },
        button::Status::Disabled => button::Style {
            background: Some(Background::Color(c.surface_elevated)),
            text_color: c.text_subtle,
            border: Border {
                radius: 8.0.into(),
                width: 1.0,
                color: c.border,
            },
            shadow: Shadow::default(),
        },
    }
}

pub fn secondary_button(theme: &Theme, status: button::Status) -> button::Style {
    let c = colors(theme);
    let base = button::Style {
        background: Some(Background::Color(c.surface_elevated)),
        text_color: c.text,
        border: Border {
            radius: 8.0.into(),
            width: 1.0,
            color: c.border_strong,
        },
        shadow: Shadow::default(),
    };
    match status {
        button::Status::Active => base,
        button::Status::Hovered => button::Style {
            background: Some(Background::Color(c.surface_hover)),
            border: Border {
                color: Color::from_rgba(0.973, 0.443, 0.443, 0.45),
                ..base.border
            },
            ..base
        },
        button::Status::Pressed => button::Style {
            background: Some(Background::Color(c.surface_selected)),
            ..base
        },
        button::Status::Disabled => button::Style {
            background: Some(Background::Color(c.surface)),
            text_color: c.text_subtle,
            border: Border {
                color: c.border,
                ..base.border
            },
            ..base
        },
    }
}

pub fn ghost_button(theme: &Theme, status: button::Status) -> button::Style {
    let c = colors(theme);
    let base = button::Style {
        background: None,
        text_color: c.text_muted,
        border: Border {
            radius: 8.0.into(),
            width: 0.0,
            color: Color::TRANSPARENT,
        },
        shadow: Shadow::default(),
    };
    match status {
        button::Status::Active => base,
        button::Status::Hovered => button::Style {
            background: Some(Background::Color(c.surface_hover)),
            text_color: c.text,
            ..base
        },
        button::Status::Pressed => button::Style {
            background: Some(Background::Color(c.surface_selected)),
            text_color: c.text,
            ..base
        },
        button::Status::Disabled => button::Style {
            text_color: c.text_subtle,
            ..base
        },
    }
}

pub fn nav_button(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme: &Theme, status: button::Status| {
        let c = colors(theme);
        if active {
            let bg = match status {
                button::Status::Hovered => Color::from_rgba(0.863, 0.149, 0.149, 0.24),
                _ => c.surface_selected,
            };
            button::Style {
                background: Some(Background::Color(bg)),
                text_color: if c.is_dark {
                    Color::WHITE
                } else {
                    CRIMSON_PRESSED
                },
                border: Border {
                    radius: 8.0.into(),
                    width: 1.0,
                    color: Color::from_rgba(0.863, 0.149, 0.149, 0.55),
                },
                shadow: Shadow::default(),
            }
        } else {
            let (bg, fg) = match status {
                button::Status::Hovered => (Some(Background::Color(c.surface_hover)), c.text),
                button::Status::Pressed => (Some(Background::Color(c.surface_selected)), c.text),
                _ => (None, c.text_muted),
            };
            button::Style {
                background: bg,
                text_color: fg,
                border: Border {
                    radius: 8.0.into(),
                    width: 0.0,
                    color: Color::TRANSPARENT,
                },
                shadow: Shadow::default(),
            }
        }
    }
}

pub fn chip_button(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme: &Theme, status: button::Status| {
        let c = colors(theme);
        if active {
            button::Style {
                background: Some(Background::Color(match status {
                    button::Status::Hovered => CRIMSON_HOVER,
                    button::Status::Pressed => CRIMSON_PRESSED,
                    _ => c.accent,
                })),
                text_color: Color::WHITE,
                border: Border {
                    radius: 99.0.into(),
                    width: 1.0,
                    color: Color::TRANSPARENT,
                },
                shadow: Shadow::default(),
            }
        } else {
            button::Style {
                background: Some(Background::Color(match status {
                    button::Status::Hovered => c.surface_hover,
                    button::Status::Pressed => c.surface_selected,
                    _ => c.surface_elevated,
                })),
                text_color: c.text_muted,
                border: Border {
                    radius: 99.0.into(),
                    width: 1.0,
                    color: c.border,
                },
                shadow: Shadow::default(),
            }
        }
    }
}

pub fn mode_card_button(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme: &Theme, status: button::Status| {
        let c = colors(theme);
        let border_color = if active {
            c.border_accent
        } else if matches!(status, button::Status::Hovered) {
            Color::from_rgba(0.973, 0.443, 0.443, 0.50)
        } else {
            c.border
        };
        let bg = if active {
            c.surface_selected
        } else if matches!(status, button::Status::Hovered) {
            c.surface_hover
        } else {
            c.surface
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: c.text,
            border: Border {
                radius: 10.0.into(),
                width: if active { 1.5 } else { 1.0 },
                color: border_color,
            },
            shadow: Shadow::default(),
        }
    }
}

pub fn group_row_button(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme: &Theme, status: button::Status| {
        let c = colors(theme);
        let bg = if selected {
            c.surface_selected
        } else if matches!(status, button::Status::Hovered) {
            c.surface_hover
        } else {
            c.surface
        };
        let border_color = if selected {
            c.border_accent
        } else if matches!(status, button::Status::Hovered) {
            c.border_strong
        } else {
            c.border
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: c.text,
            border: Border {
                radius: 10.0.into(),
                width: if selected { 1.5 } else { 1.0 },
                color: border_color,
            },
            shadow: Shadow::default(),
        }
    }
}

pub fn danger_button(theme: &Theme, status: button::Status) -> button::Style {
    primary_button(theme, status)
}

pub fn danger_outline_button(theme: &Theme, status: button::Status) -> button::Style {
    let c = colors(theme);
    match status {
        button::Status::Active => button::Style {
            background: Some(Background::Color(Color::from_rgba(
                0.863, 0.149, 0.149, 0.08,
            ))),
            text_color: if c.is_dark {
                ROSE_ACCENT
            } else {
                CRIMSON_PRESSED
            },
            border: Border {
                radius: 8.0.into(),
                width: 1.0,
                color: Color::from_rgba(0.937, 0.267, 0.267, 0.55),
            },
            shadow: Shadow::default(),
        },
        button::Status::Hovered => button::Style {
            background: Some(Background::Color(CRIMSON)),
            text_color: Color::WHITE,
            border: Border {
                radius: 8.0.into(),
                width: 1.0,
                color: CRIMSON,
            },
            shadow: Shadow::default(),
        },
        button::Status::Pressed => button::Style {
            background: Some(Background::Color(CRIMSON_PRESSED)),
            text_color: Color::WHITE,
            border: Border {
                radius: 8.0.into(),
                width: 1.0,
                color: CRIMSON_PRESSED,
            },
            shadow: Shadow::default(),
        },
        button::Status::Disabled => button::Style {
            background: Some(Background::Color(c.surface)),
            text_color: c.text_subtle,
            border: Border {
                radius: 8.0.into(),
                width: 1.0,
                color: c.border,
            },
            shadow: Shadow::default(),
        },
    }
}

pub fn success_button(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme: &Theme, status: button::Status| {
        let c = colors(theme);
        if active {
            button::Style {
                background: Some(Background::Color(Color::from_rgba(
                    0.133, 0.773, 0.369, 0.20,
                ))),
                text_color: c.success,
                border: Border {
                    radius: 8.0.into(),
                    width: 1.0,
                    color: Color::from_rgba(0.133, 0.773, 0.369, 0.65),
                },
                shadow: Shadow::default(),
            }
        } else {
            secondary_button(theme, status)
        }
    }
}

// ---- Control styles ----

pub fn crimson_progress_bar(theme: &Theme) -> progress_bar::Style {
    let c = colors(theme);
    progress_bar::Style {
        background: Background::Color(c.surface_elevated),
        bar: Background::Color(c.accent),
        border: Border {
            radius: 99.0.into(),
            width: 0.0,
            color: Color::TRANSPARENT,
        },
    }
}

pub fn search_input_style(theme: &Theme, status: text_input::Status) -> text_input::Style {
    let c = colors(theme);
    let border_color = match status {
        text_input::Status::Focused => c.border_accent,
        text_input::Status::Hovered => c.border_strong,
        _ => c.border,
    };
    text_input::Style {
        background: Background::Color(c.input_bg),
        border: Border {
            radius: 8.0.into(),
            width: 1.0,
            color: border_color,
        },
        icon: c.text_muted,
        placeholder: c.text_subtle,
        value: c.text,
        selection: c.accent_soft,
    }
}

pub fn crimson_checkbox(theme: &Theme, status: checkbox::Status) -> checkbox::Style {
    let c = colors(theme);
    let (is_checked, hovered) = match status {
        checkbox::Status::Active { is_checked } => (is_checked, false),
        checkbox::Status::Hovered { is_checked } => (is_checked, true),
        checkbox::Status::Disabled { is_checked } => (is_checked, false),
    };
    checkbox::Style {
        background: Background::Color(if is_checked { c.accent } else { c.input_bg }),
        icon_color: Color::WHITE,
        border: Border {
            radius: 4.0.into(),
            width: 1.0,
            color: if is_checked || hovered {
                c.border_accent
            } else {
                c.border_strong
            },
        },
        text_color: Some(c.text),
    }
}

pub fn crimson_slider(theme: &Theme, status: slider::Status) -> slider::Style {
    let c = colors(theme);
    let handle_color = match status {
        slider::Status::Dragged => CRIMSON_PRESSED,
        slider::Status::Hovered => CRIMSON_HOVER,
        slider::Status::Active => c.accent,
    };
    slider::Style {
        rail: slider::Rail {
            backgrounds: (
                Background::Color(c.accent),
                Background::Color(c.surface_elevated),
            ),
            width: 4.0,
            border: Border {
                radius: 99.0.into(),
                width: 0.0,
                color: Color::TRANSPARENT,
            },
        },
        handle: slider::Handle {
            shape: slider::HandleShape::Circle { radius: 7.0 },
            background: Background::Color(handle_color),
            border_width: 2.0,
            border_color: Color::WHITE,
        },
    }
}

pub fn crimson_pick_list(theme: &Theme, status: pick_list::Status) -> pick_list::Style {
    let c = colors(theme);
    let border_color = match status {
        pick_list::Status::Opened => c.border_accent,
        pick_list::Status::Hovered => c.border_strong,
        pick_list::Status::Active => c.border,
    };
    pick_list::Style {
        text_color: c.text,
        placeholder_color: c.text_subtle,
        handle_color: c.text_muted,
        background: Background::Color(c.surface_elevated),
        border: Border {
            radius: 8.0.into(),
            width: 1.0,
            color: border_color,
        },
    }
}

pub fn subtle_rule(theme: &Theme) -> rule::Style {
    let c = colors(theme);
    rule::Style {
        color: c.border,
        width: 1,
        radius: 0.0.into(),
        fill_mode: rule::FillMode::Full,
    }
}
