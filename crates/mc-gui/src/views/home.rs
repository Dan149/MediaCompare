use iced::widget::{Space, button, column, container, row, scrollable, text};
use iced::{Alignment, Element, Length};
use mc_core::{AppConfig, CatalogSummary, DetectionMode, FfmpegState, SourceRoot};

use crate::app::{Message, Screen};
use crate::fmt::format_bytes;
use crate::theme::{banner_warn_style, card_style};

pub fn view<'a>(
    sources: &'a [SourceRoot],
    config: &'a AppConfig,
    summary: &'a CatalogSummary,
    ffmpeg: &'a FfmpegState,
    scanning: bool,
) -> Element<'a, Message> {
    let header = row![
        column![
            text("MediaCompare").size(28),
            text("Local, privacy-first duplicate image & video finder").size(13),
        ]
        .spacing(2),
        Space::with_width(Length::Fill),
        button(text(if scanning { "View Scan" } else { "Start Scan" }))
            .on_press_maybe(if sources.is_empty() && !scanning {
                None
            } else if scanning {
                Some(Message::Navigate(Screen::Scan))
            } else {
                Some(Message::StartScan)
            })
            .padding([10, 22]),
    ]
    .align_y(Alignment::Center);

    let ffmpeg_banner: Element<'a, Message> = if !ffmpeg.available {
        container(
            row![
                column![
                    text("FFmpeg not detected — visual video matching is disabled").size(14),
                    text(
                        "Exact byte-level deduplication for all files and native image matching still work. \
                         Install FFmpeg (`winget install Gyan.FFmpeg` on Windows) or pick the folder in Settings."
                    )
                    .size(12),
                ]
                .spacing(4)
                .width(Length::Fill),
                button(text("Open Settings")).on_press(Message::Navigate(Screen::Settings)),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        )
        .padding(14)
        .width(Length::Fill)
        .style(banner_warn_style)
        .into()
    } else {
        Space::with_height(0).into()
    };

    let stats_row = row![
        stat_card("Files", summary.total_files.to_string()),
        stat_card("Groups", summary.total_groups.to_string()),
        stat_card("Reclaimable", format_bytes(summary.total_reclaimable_bytes)),
        stat_card("Reclaimed", format_bytes(summary.reclaimed_bytes_total)),
        stat_card("Issues", summary.issue_count.to_string()),
    ]
    .spacing(12);

    let mode_row = row![
        text("Detection mode:").size(14),
        mode_btn(config.mode, DetectionMode::ExactOnly),
        mode_btn(config.mode, DetectionMode::Balanced),
        mode_btn(config.mode, DetectionMode::Loose),
        Space::with_width(Length::Fill),
        button(text("+ Add Folder")).on_press(Message::PickSourceFolder),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let source_list: Element<'a, Message> = if sources.is_empty() {
        container(
            column![
                text("No source folders added yet").size(16),
                text("Click \"+ Add Folder\" or drag and drop folders anywhere onto this window.")
                    .size(13),
            ]
            .spacing(6)
            .align_x(Alignment::Center),
        )
        .padding(40)
        .width(Length::Fill)
        .style(card_style)
        .into()
    } else {
        let mut col = column![].spacing(8);
        for s in sources {
            let sid = s.id;
            let row_el = container(
                row![
                    column![
                        text(s.root.to_string_lossy().into_owned()).size(14),
                        text(match s.last_scan_at {
                            Some(ts) => format!("Last scanned (unix): {ts}"),
                            None => "Never scanned".to_string(),
                        })
                        .size(11),
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                    button(text("Remove")).on_press(Message::RemoveSource(sid)),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            )
            .padding(12)
            .width(Length::Fill)
            .style(card_style);
            col = col.push(row_el);
        }
        scrollable(col).height(Length::Fill).into()
    };

    column![header, ffmpeg_banner, stats_row, mode_row, source_list]
        .spacing(16)
        .padding(20)
        .height(Length::Fill)
        .into()
}

fn stat_card<'a>(label: &'a str, value: String) -> Element<'a, Message> {
    container(
        column![text(label).size(12), text(value).size(18)]
            .spacing(4)
            .align_x(Alignment::Start),
    )
    .padding(12)
    .width(Length::Fill)
    .style(card_style)
    .into()
}

fn mode_btn<'a>(active: DetectionMode, mode: DetectionMode) -> Element<'a, Message> {
    let label = if active == mode {
        format!("[{}]", mode.label())
    } else {
        mode.label().to_string()
    };
    button(text(label))
        .on_press(Message::SetDetectionMode(mode))
        .into()
}
