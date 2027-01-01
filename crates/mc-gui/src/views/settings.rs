use iced::widget::{
    Space, button, checkbox, column, container, horizontal_rule, row, scrollable, text, text_input,
};
use iced::{Alignment, Element, Length};
use mc_core::{AppConfig, AppPaths, DetectionMode, FfmpegState, ThemeMode};

use crate::app::Message;
use crate::theme::{
    AMBER, EMERALD, badge_style, banner_warn_style, card_style, chip_button, crimson_checkbox,
    muted_text_style, primary_button, search_input_style, secondary_button, subtle_rule,
    subtle_text_style,
};

pub fn view<'a>(
    config: &'a AppConfig,
    paths: &'a AppPaths,
    ffmpeg: &'a FfmpegState,
    ffmpeg_dir_input: &'a str,
) -> Element<'a, Message> {
    let appearance_section = container(
        column![
            text("Appearance").size(16),
            text("Choose your preferred color theme. Changes apply and save immediately.")
                .size(12)
                .style(muted_text_style),
            row![
                theme_chip(config.ui.theme, ThemeMode::DarkRed),
                theme_chip(config.ui.theme, ThemeMode::Dark),
                theme_chip(config.ui.theme, ThemeMode::Light),
                theme_chip(config.ui.theme, ThemeMode::System),
            ]
            .spacing(8),
            horizontal_rule(1).style(subtle_rule),
            row![
                column![
                    text("Thumbnail & frame cache").size(13),
                    text(paths.thumbs_dir.display().to_string())
                        .size(11)
                        .style(subtle_text_style),
                ]
                .spacing(2)
                .width(Length::Fill),
                button(text("Clear Cache").size(12))
                    .on_press(Message::ClearCache)
                    .padding([7, 14])
                    .style(secondary_button),
            ]
            .align_y(Alignment::Center),
        ]
        .spacing(12),
    )
    .padding(18)
    .width(Length::Fill)
    .style(card_style);

    let ff_badge_color = if ffmpeg.available { EMERALD } else { AMBER };
    let ff_section = container(
        column![
            row![
                text("FFmpeg Video Engine").size(16).width(Length::Fill),
                container(
                    text(if ffmpeg.available {
                        "Ready"
                    } else {
                        "Not Installed"
                    })
                    .size(11)
                )
                .padding([3, 10])
                .style(move |_| badge_style(ff_badge_color)),
            ]
            .align_y(Alignment::Center),
            text(if ffmpeg.available {
                format!(
                    "Detected via {} — {}",
                    ffmpeg.source_step.as_deref().unwrap_or("system"),
                    ffmpeg.version.as_deref().unwrap_or("unknown version")
                )
            } else {
                "Optional external tool for visual video & animated-GIF matching, plus AVIF/HEIC image decoding. MediaCompare never downloads or bundles FFmpeg."
                    .to_string()
            })
            .size(12)
            .style(muted_text_style),
            if let Some(p) = &ffmpeg.ffmpeg_path {
                text(format!("ffmpeg: {}", p.display()))
                    .size(11)
                    .style(subtle_text_style)
            } else {
                text("Windows quick install: winget install Gyan.FFmpeg  (or download from ffmpeg.org)")
                    .size(12)
                    .color(AMBER)
            },
            if let Some(p) = &ffmpeg.ffprobe_path {
                text(format!("ffprobe: {}", p.display()))
                    .size(11)
                    .style(subtle_text_style)
            } else {
                text("After installing, click Test — or Browse to the folder containing ffmpeg.exe & ffprobe.exe.")
                    .size(11)
                    .style(subtle_text_style)
            },
            row![
                text_input("Optional custom FFmpeg folder path…", ffmpeg_dir_input)
                    .on_input(Message::FfmpegDirChanged)
                    .padding([8, 12])
                    .width(Length::Fill)
                    .style(search_input_style),
                button(text("Browse…").size(12))
                    .on_press(Message::BrowseFfmpegDir)
                    .padding([8, 14])
                    .style(secondary_button),
                button(text("Test").size(12))
                    .on_press(Message::TestFfmpeg)
                    .padding([8, 16])
                    .style(primary_button),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ]
        .spacing(10),
    )
    .padding(18)
    .width(Length::Fill)
    .style(if ffmpeg.available {
        card_style
    } else {
        banner_warn_style
    });

    let detect_section = container(
        column![
            text("Scanning & Safety").size(16),
            row![
                text("Default match mode:").size(13).style(muted_text_style),
                mode_chip(config.mode, DetectionMode::ExactOnly),
                mode_chip(config.mode, DetectionMode::Balanced),
                mode_chip(config.mode, DetectionMode::Loose),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            horizontal_rule(1).style(subtle_rule),
            setting_toggle(
                "Follow symbolic links",
                "Off by default to prevent scanning the same folders twice or leaving your chosen folders.",
                config.scan.follow_symlinks,
                Message::ToggleFollowSymlinks,
            ),
            setting_toggle(
                "Deep rescan (ignore file dates)",
                "Re-checks file contents even if size and modified date haven't changed. Slower on large libraries.",
                config.scan.thorough_rescan,
                Message::ToggleThoroughRescan,
            ),
            setting_toggle(
                "Extra byte-by-byte check before deleting exact copies",
                "Reads both files completely one final time before moving an exact duplicate to Trash.",
                config.scan.paranoid_verify,
                Message::ToggleParanoidVerify,
            ),
            column![
                checkbox(
                    "Low-priority background mode",
                    config.resources.background_mode,
                )
                .on_toggle(|_| Message::ToggleBackgroundMode)
                .size(16)
                .text_size(13)
                .style(crimson_checkbox),
                row![
                    Space::with_width(Length::Fixed(26.0)),
                    text("Keeps your PC snappy while scanning huge libraries.")
                        .size(11)
                        .style(subtle_text_style),
                ],
            ]
            .spacing(3),
        ]
        .spacing(12),
    )
    .padding(18)
    .width(Length::Fill)
    .style(card_style);

    let footer = row![
        column![
            text(format!("Settings file: {}", paths.config_file.display()))
                .size(11)
                .style(subtle_text_style),
            text(format!("Catalog database: {}", paths.catalog_db.display()))
                .size(11)
                .style(subtle_text_style),
        ]
        .spacing(2)
        .width(Length::Fill),
        button(text("Save Settings").size(13))
            .on_press(Message::SaveSettings)
            .padding([9, 20])
            .style(primary_button),
    ]
    .align_y(Alignment::Center);

    scrollable(
        column![
            column![
                text("Settings").size(26),
                text("Customize appearance, video analysis, and deletion safeguards.")
                    .size(13)
                    .style(muted_text_style),
            ]
            .spacing(4),
            appearance_section,
            ff_section,
            detect_section,
            footer,
        ]
        .spacing(16)
        .padding(24),
    )
    .height(Length::Fill)
    .into()
}

fn setting_toggle<'a>(
    title: &'a str,
    helper: &'a str,
    checked: bool,
    on_toggle: impl Fn(bool) -> Message + 'a,
) -> Element<'a, Message> {
    column![
        checkbox(title, checked)
            .on_toggle(on_toggle)
            .size(16)
            .text_size(13)
            .style(crimson_checkbox),
        row![
            Space::with_width(Length::Fixed(26.0)),
            text(helper).size(11).style(subtle_text_style),
        ],
    ]
    .spacing(3)
    .into()
}

fn mode_chip<'a>(active: DetectionMode, val: DetectionMode) -> Element<'a, Message> {
    button(text(val.label()).size(12))
        .on_press(Message::SetDetectionMode(val))
        .padding([6, 14])
        .style(chip_button(active == val))
        .into()
}

fn theme_chip<'a>(active: ThemeMode, val: ThemeMode) -> Element<'a, Message> {
    button(text(val.label()).size(12))
        .on_press(Message::SetTheme(val))
        .padding([7, 16])
        .style(chip_button(active == val))
        .into()
}
