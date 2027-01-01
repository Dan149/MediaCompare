use iced::widget::{Space, button, column, container, progress_bar, row, text};
use iced::{Alignment, Element, Length};
use mc_core::{ScanProgress, ScanStage};

use crate::app::{Message, Screen};
use crate::fmt::format_bytes;
use crate::theme::{banner_warn_style, card_style};

pub fn view<'a>(
    progress: &'a ScanProgress,
    scanning: bool,
    background_mode: bool,
) -> Element<'a, Message> {
    let ratio = if progress.files_total > 0 {
        (progress.files_done as f32 / progress.files_total as f32).clamp(0.0, 1.0)
    } else if matches!(progress.stage, ScanStage::Done) {
        1.0
    } else {
        0.0
    };

    let controls: Element<'a, Message> = if scanning {
        row![
            button(text(if progress.paused { "Resume" } else { "Pause" })).on_press(
                if progress.paused {
                    Message::ResumeScan
                } else {
                    Message::PauseScan
                }
            ),
            button(text("Cancel")).on_press(Message::CancelScan),
            button(text(if background_mode {
                "Background mode: ON"
            } else {
                "Background mode: OFF"
            }))
            .on_press(Message::ToggleBackgroundMode),
        ]
        .spacing(10)
        .into()
    } else {
        row![
            button(text("View Results")).on_press(Message::Navigate(Screen::Results)),
            button(text("Run Again")).on_press(Message::StartScan),
        ]
        .spacing(10)
        .into()
    };

    let eta_str = progress
        .eta_secs
        .map(|s| format!("{:.0}s", s.max(0.0)))
        .unwrap_or_else(|| "—".to_string());

    let skip_banner: Element<'a, Message> = if progress.video_visual_skipped {
        container(
            text(
                "FFmpeg was unavailable during this scan, so visual video/animated-GIF matching was skipped. \
                 Exact matching still ran; configure FFmpeg in Settings and rescan to process pending videos.",
            )
            .size(13),
        )
        .padding(12)
        .width(Length::Fill)
        .style(banner_warn_style)
        .into()
    } else {
        Space::with_height(0).into()
    };

    column![
        row![
            text("Scan Progress").size(24),
            Space::with_width(Length::Fill),
            controls,
        ]
        .align_y(Alignment::Center),
        container(
            column![
                text(progress.stage.label()).size(18),
                progress_bar(0.0..=1.0, ratio).height(18),
                row![
                    text(format!(
                        "{} / {} items",
                        progress.files_done, progress.files_total
                    ))
                    .size(13),
                    Space::with_width(Length::Fill),
                    text(format!("{:.0}%", ratio * 100.0)).size(13),
                ],
            ]
            .spacing(10),
        )
        .padding(18)
        .width(Length::Fill)
        .style(card_style),
        row![
            metric_box("Elapsed", format!("{:.1}s", progress.elapsed_secs)),
            metric_box("ETA", eta_str),
            metric_box(
                "Throughput",
                format!(
                    "{}/s",
                    format_bytes(progress.throughput_bps.max(0.0) as u64)
                )
            ),
            metric_box("Exact groups", progress.exact_groups.to_string()),
            metric_box("Visual groups", progress.visual_groups.to_string()),
            metric_box("Issues", progress.issues.to_string()),
        ]
        .spacing(12),
        skip_banner,
    ]
    .spacing(16)
    .padding(20)
    .into()
}

fn metric_box<'a>(label: &'a str, val: String) -> Element<'a, Message> {
    container(column![text(label).size(12), text(val).size(16)].spacing(4))
        .padding(12)
        .width(Length::Fill)
        .style(card_style)
        .into()
}
