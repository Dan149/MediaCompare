use iced::widget::{Space, button, column, container, progress_bar, row, text};
use iced::{Alignment, Element, Length};
use mc_core::{ScanProgress, ScanStage};

use crate::app::{Message, Screen};
use crate::fmt::format_bytes;
use crate::theme::{
    EMERALD, ROSE_ACCENT, banner_success_style, banner_warn_style, card_style,
    crimson_progress_bar, muted_text_style, primary_button, secondary_button, step_chip_style,
};

fn stage_order(stage: ScanStage) -> u8 {
    match stage {
        ScanStage::Idle => 0,
        ScanStage::Discovering => 1,
        ScanStage::QuickHashing | ScanStage::FullHashing | ScanStage::ExactGrouping => 2,
        ScanStage::ImageIndexing | ScanStage::VideoIndexing => 3,
        ScanStage::Matching => 4,
        ScanStage::Done => 5,
        ScanStage::Cancelled => 0,
    }
}

pub fn view<'a>(
    progress: &'a ScanProgress,
    scanning: bool,
    background_mode: bool,
    total_groups: u64,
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
            button(text(if progress.paused { "Resume" } else { "Pause" }).size(13))
                .on_press(if progress.paused {
                    Message::ResumeScan
                } else {
                    Message::PauseScan
                })
                .padding([8, 16])
                .style(secondary_button),
            button(
                text(if background_mode {
                    "Background: ON"
                } else {
                    "Background: OFF"
                })
                .size(13)
            )
            .on_press(Message::ToggleBackgroundMode)
            .padding([8, 14])
            .style(secondary_button),
            button(text("Cancel").size(13))
                .on_press(Message::CancelScan)
                .padding([8, 16])
                .style(secondary_button),
        ]
        .spacing(8)
        .into()
    } else {
        row![
            button(text("Scan Again").size(13))
                .on_press(Message::StartScan)
                .padding([9, 18])
                .style(secondary_button),
            button(text("Review Duplicates →").size(13))
                .on_press(Message::Navigate(Screen::Results))
                .padding([9, 20])
                .style(primary_button),
        ]
        .spacing(8)
        .into()
    };

    let cur = stage_order(progress.stage);
    let stepper = row![
        step_chip("1  Discovering", cur == 1, cur > 1),
        step_chip("2  Hashing", cur == 2, cur > 2),
        step_chip("3  Analyzing", cur == 3, cur > 3),
        step_chip("4  Matching", cur == 4, cur > 4),
        step_chip("5  Done", cur == 5, false),
    ]
    .spacing(8);

    let eta_str = progress
        .eta_secs
        .map(|s| format!("{:.0}s", s.max(0.0)))
        .unwrap_or_else(|| "—".to_string());

    let completion_banner: Element<'a, Message> =
        if !scanning && matches!(progress.stage, ScanStage::Done) {
            if total_groups > 0 {
                container(
                    row![
                        column![
                        text(format!("Found {total_groups} duplicate groups ready to review"))
                            .size(15)
                            .color(EMERALD),
                        text("Inspect copies side-by-side and move unwanted ones safely to Trash.")
                            .size(12)
                            .style(muted_text_style),
                    ]
                        .spacing(2)
                        .width(Length::Fill),
                        button(text("Review Now →").size(13))
                            .on_press(Message::Navigate(Screen::Results))
                            .padding([9, 20])
                            .style(primary_button),
                    ]
                    .spacing(12)
                    .align_y(Alignment::Center),
                )
                .padding(16)
                .width(Length::Fill)
                .style(banner_success_style)
                .into()
            } else {
                container(
                    text("No duplicate files were found in your selected folders.")
                        .size(14)
                        .color(EMERALD),
                )
                .padding(16)
                .width(Length::Fill)
                .style(banner_success_style)
                .into()
            }
        } else {
            Space::with_height(0).into()
        };

    let skip_banner: Element<'a, Message> = if progress.video_visual_skipped {
        container(
            row![
                text(
                    "FFmpeg was unavailable, so visual video & animated-GIF matching was skipped. Exact duplicate matching still completed — configure FFmpeg in Settings and scan again to analyze videos."
                )
                .size(12)
                .width(Length::Fill),
                button(text("Open Settings").size(12))
                    .on_press(Message::Navigate(Screen::Settings))
                    .padding([6, 12])
                    .style(secondary_button),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        )
        .padding(14)
        .width(Length::Fill)
        .style(banner_warn_style)
        .into()
    } else {
        Space::with_height(0).into()
    };

    let stage_subtitle = if progress.paused {
        "Paused — click Resume to continue"
    } else if scanning {
        "Working in the background — your interface stays responsive."
    } else if matches!(progress.stage, ScanStage::Cancelled) {
        "Scan was stopped. Progress so far is saved — scan again to resume."
    } else if matches!(progress.stage, ScanStage::Idle) {
        "Add folders and click Start Scan to look for duplicates."
    } else {
        "All selected folders have been analyzed."
    };

    column![
        row![
            column![
                text("Scan Progress").size(26),
                text(stage_subtitle).size(13).style(muted_text_style),
            ]
            .spacing(4),
            Space::with_width(Length::Fill),
            controls,
        ]
        .align_y(Alignment::Center),
        stepper,
        container(
            column![
                row![
                    text(progress.stage.label()).size(18),
                    Space::with_width(Length::Fill),
                    text(format!("{:.0}%", ratio * 100.0))
                        .size(20)
                        .color(ROSE_ACCENT),
                ]
                .align_y(Alignment::Center),
                progress_bar(0.0..=1.0, ratio)
                    .height(14)
                    .style(crimson_progress_bar),
                row![
                    text(format!(
                        "{} of {} items processed",
                        progress.files_done, progress.files_total
                    ))
                    .size(12)
                    .style(muted_text_style),
                    Space::with_width(Length::Fill),
                    text(format!("{} remaining", eta_str))
                        .size(12)
                        .style(muted_text_style),
                ],
            ]
            .spacing(12),
        )
        .padding(20)
        .width(Length::Fill)
        .style(card_style),
        row![
            metric_box("Elapsed", format!("{:.1}s", progress.elapsed_secs)),
            metric_box("Time Left", eta_str),
            metric_box(
                "Read Speed",
                format!(
                    "{}/s",
                    format_bytes(progress.throughput_bps.max(0.0) as u64)
                )
            ),
            metric_box(
                "Groups Found",
                (progress.exact_groups + progress.visual_groups).to_string()
            ),
            metric_box("Issues", progress.issues.to_string()),
        ]
        .spacing(12),
        completion_banner,
        skip_banner,
    ]
    .spacing(16)
    .padding(24)
    .into()
}

fn step_chip<'a>(label: &'a str, active: bool, done: bool) -> Element<'a, Message> {
    let prefix = if done { "✓ " } else { "" };
    container(text(format!("{prefix}{label}")).size(11))
        .padding([5, 12])
        .style(step_chip_style(active, done))
        .into()
}

fn metric_box<'a>(label: &'a str, val: String) -> Element<'a, Message> {
    container(
        column![
            text(label).size(11).style(muted_text_style),
            text(val).size(18)
        ]
        .spacing(4),
    )
    .padding([12, 16])
    .width(Length::Fill)
    .style(card_style)
    .into()
}
