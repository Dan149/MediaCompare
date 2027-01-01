use iced::widget::{Space, button, checkbox, column, container, row, scrollable, text, text_input};
use iced::{Alignment, Element, Length};
use mc_core::{AppConfig, AppPaths, DetectionMode, FfmpegState, ThemeMode};

use crate::app::Message;
use crate::theme::{banner_warn_style, card_style};

pub fn view<'a>(
    config: &'a AppConfig,
    paths: &'a AppPaths,
    ffmpeg: &'a FfmpegState,
    ffmpeg_dir_input: &'a str,
) -> Element<'a, Message> {
    let ff_section = container(
        column![
            text("FFmpeg (external, never bundled)").size(16),
            text(if ffmpeg.available {
                format!(
                    "Status: Available ({}) — {}",
                    ffmpeg.source_step.as_deref().unwrap_or("detected"),
                    ffmpeg.version.as_deref().unwrap_or("unknown version")
                )
            } else {
                format!(
                    "Status: Missing — {}",
                    ffmpeg.message.as_deref().unwrap_or("Install FFmpeg to enable visual video matching")
                )
            })
            .size(13),
            if let Some(p) = &ffmpeg.ffmpeg_path {
                text(format!("ffmpeg: {}", p.display())).size(11)
            } else {
                text("Install on Windows with: winget install Gyan.FFmpeg  (or download from ffmpeg.org)").size(11)
            },
            if let Some(p) = &ffmpeg.ffprobe_path {
                text(format!("ffprobe: {}", p.display())).size(11)
            } else {
                text("MediaCompare never downloads or bundles FFmpeg automatically.").size(11)
            },
            row![
                text_input("Optional custom FFmpeg folder...", ffmpeg_dir_input)
                    .on_input(Message::FfmpegDirChanged)
                    .width(Length::Fill),
                button(text("Browse...")).on_press(Message::BrowseFfmpegDir),
                button(text("Test")).on_press(Message::TestFfmpeg),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ]
        .spacing(6),
    )
    .padding(14)
    .width(Length::Fill)
    .style(if ffmpeg.available {
        card_style
    } else {
        banner_warn_style
    });

    let detect_section = container(
        column![
            text("Detection & Scan").size(16),
            row![
                text("Mode:").size(13),
                mode_btn(config.mode, DetectionMode::ExactOnly),
                mode_btn(config.mode, DetectionMode::Balanced),
                mode_btn(config.mode, DetectionMode::Loose),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            checkbox("Follow symlinks (default off)", config.scan.follow_symlinks)
                .on_toggle(Message::ToggleFollowSymlinks),
            checkbox(
                "Thorough rescan (ignore mtime)",
                config.scan.thorough_rescan
            )
            .on_toggle(Message::ToggleThoroughRescan),
            checkbox(
                "Paranoid byte-verify before exact delete",
                config.scan.paranoid_verify,
            )
            .on_toggle(Message::ToggleParanoidVerify),
            checkbox(
                "Low-priority background mode",
                config.resources.background_mode,
            )
            .on_toggle(|_| Message::ToggleBackgroundMode),
        ]
        .spacing(8),
    )
    .padding(14)
    .width(Length::Fill)
    .style(card_style);

    let ui_section = container(
        column![
            text("Appearance & Cache").size(16),
            row![
                text("Theme:").size(13),
                theme_btn(config.ui.theme, ThemeMode::System),
                theme_btn(config.ui.theme, ThemeMode::Light),
                theme_btn(config.ui.theme, ThemeMode::Dark),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            text(format!("Config file: {}", paths.config_file.display())).size(11),
            text(format!("Catalog DB: {}", paths.catalog_db.display())).size(11),
            text(format!("Thumbnails cache: {}", paths.thumbs_dir.display())).size(11),
            row![
                button(text("Clear Cache")).on_press(Message::ClearCache),
                Space::with_width(Length::Fill),
                button(text("Save Settings")).on_press(Message::SaveSettings),
            ]
            .align_y(Alignment::Center),
        ]
        .spacing(8),
    )
    .padding(14)
    .width(Length::Fill)
    .style(card_style);

    scrollable(
        column![
            text("Settings").size(24),
            ff_section,
            detect_section,
            ui_section
        ]
        .spacing(14)
        .padding(20),
    )
    .height(Length::Fill)
    .into()
}

fn mode_btn<'a>(active: DetectionMode, val: DetectionMode) -> Element<'a, Message> {
    button(text(if active == val {
        format!("[{}]", val.label())
    } else {
        val.label().to_string()
    }))
    .on_press(Message::SetDetectionMode(val))
    .into()
}

fn theme_btn<'a>(active: ThemeMode, val: ThemeMode) -> Element<'a, Message> {
    button(text(if active == val {
        format!("[{}]", val.label())
    } else {
        val.label().to_string()
    }))
    .on_press(Message::SetTheme(val))
    .into()
}
