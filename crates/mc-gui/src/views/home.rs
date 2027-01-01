use iced::widget::{Space, button, column, container, row, scrollable, text};
use iced::{Alignment, Element, Length};
use mc_core::{AppConfig, CatalogSummary, DetectionMode, FfmpegState, SourceRoot};

use crate::app::{Message, Screen};
use crate::fmt::{file_name, format_bytes, format_relative_time};
use crate::theme::{
    AMBER, EMERALD, ROSE_ACCENT, accent_text_style, badge_style, banner_warn_style, card_style,
    dropzone_style, ghost_button, mode_card_button, muted_text_style, primary_button,
    secondary_button, subtle_text_style,
};

pub fn view<'a>(
    sources: &'a [SourceRoot],
    config: &'a AppConfig,
    summary: &'a CatalogSummary,
    ffmpeg: &'a FfmpegState,
    scanning: bool,
) -> Element<'a, Message> {
    let cta_label = if scanning {
        "View Live Scan →"
    } else {
        "Start Scan"
    };
    let cta_msg = if sources.is_empty() && !scanning {
        None
    } else if scanning {
        Some(Message::Navigate(Screen::Scan))
    } else {
        Some(Message::StartScan)
    };

    let header = row![
        column![
            text("Choose Folders to Scan").size(26),
            text("Find exact and visually similar photos and videos — 100% private and offline.")
                .size(13)
                .style(muted_text_style),
        ]
        .spacing(4),
        Space::with_width(Length::Fill),
        button(text(cta_label).size(14))
            .on_press_maybe(cta_msg)
            .padding([11, 24])
            .style(primary_button),
    ]
    .align_y(Alignment::Center);

    let ffmpeg_banner: Element<'a, Message> = if !ffmpeg.available {
        container(
            row![
                container(text("!").size(13))
                    .padding([3, 9])
                    .style(|_| badge_style(AMBER)),
                column![
                    text("FFmpeg is not installed yet — visual video matching is paused").size(13),
                    text(
                        "Exact duplicates and photo matching still work. Install FFmpeg to compare video frames and animated GIFs."
                    )
                    .size(12)
                    .style(muted_text_style),
                ]
                .spacing(2)
                .width(Length::Fill),
                button(text("Set Up FFmpeg").size(12))
                    .on_press(Message::Navigate(Screen::Settings))
                    .padding([8, 14])
                    .style(secondary_button),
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
        stat_card("Indexed Files", summary.total_files.to_string(), None,),
        stat_card(
            "Duplicate Groups",
            summary.total_groups.to_string(),
            (summary.total_groups > 0).then_some(ROSE_ACCENT),
        ),
        stat_card(
            "Space to Free",
            format_bytes(summary.total_reclaimable_bytes),
            (summary.total_reclaimable_bytes > 0).then_some(ROSE_ACCENT),
        ),
        stat_card(
            "Already Freed",
            format_bytes(summary.reclaimed_bytes_total),
            (summary.reclaimed_bytes_total > 0).then_some(EMERALD),
        ),
    ]
    .spacing(12);

    let mode_section = column![
        text("How closely should files match?").size(14),
        row![
            mode_card(
                config.mode,
                DetectionMode::ExactOnly,
                "Exact Only",
                "Byte-for-byte identical copies only. Fastest & 100% certain.",
                None,
            ),
            mode_card(
                config.mode,
                DetectionMode::Balanced,
                "Balanced",
                "Finds exact, resized & re-encoded copies with low false matches.",
                Some("Recommended"),
            ),
            mode_card(
                config.mode,
                DetectionMode::Loose,
                "Loose",
                "Wider matching for heavily compressed or transcoded media.",
                None,
            ),
        ]
        .spacing(10),
    ]
    .spacing(8);

    let folders_header = row![
        text(format!("Folders ({})", sources.len())).size(15),
        Space::with_width(Length::Fill),
        button(text("+ Add Folder").size(13))
            .on_press(Message::PickSourceFolder)
            .padding([8, 16])
            .style(secondary_button),
    ]
    .align_y(Alignment::Center);

    let source_list: Element<'a, Message> = if sources.is_empty() {
        container(
            column![
                container(text("+").size(26).style(accent_text_style))
                    .padding([8, 18])
                    .style(|_| badge_style(ROSE_ACCENT)),
                text("Add your photo or video folders").size(18),
                text("Click the button below or drag and drop folders anywhere onto this window.")
                    .size(13)
                    .style(muted_text_style),
                Space::with_height(6),
                button(text("Choose Folder to Scan").size(14))
                    .on_press(Message::PickSourceFolder)
                    .padding([11, 24])
                    .style(primary_button),
            ]
            .spacing(10)
            .align_x(Alignment::Center),
        )
        .padding(44)
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .style(dropzone_style)
        .into()
    } else {
        let mut col = column![].spacing(8);
        for s in sources {
            let sid = s.id;
            let full = s.root.to_string_lossy().into_owned();
            let folder_name = file_name(&full).to_string();
            let status_str = match s.last_scan_at {
                Some(ts) => format!("Scanned {}", format_relative_time(ts)),
                None => "Not scanned yet".to_string(),
            };
            let row_el = container(
                row![
                    container(text("DIR").size(10))
                        .padding([4, 8])
                        .style(|_| badge_style(ROSE_ACCENT)),
                    column![
                        text(folder_name).size(14),
                        text(full).size(11).style(subtle_text_style),
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                    text(status_str).size(12).style(muted_text_style),
                    button(text("Remove").size(12))
                        .on_press(Message::RemoveSource(sid))
                        .padding([6, 12])
                        .style(ghost_button),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            )
            .padding([12, 16])
            .width(Length::Fill)
            .style(card_style);
            col = col.push(row_el);
        }
        scrollable(col).height(Length::Fill).into()
    };

    column![
        header,
        ffmpeg_banner,
        stats_row,
        mode_section,
        folders_header,
        source_list,
    ]
    .spacing(16)
    .padding(24)
    .height(Length::Fill)
    .into()
}

fn stat_card<'a>(
    label: &'a str,
    value: String,
    value_color: Option<iced::Color>,
) -> Element<'a, Message> {
    let val_el = match value_color {
        Some(c) => text(value).size(20).color(c),
        None => text(value).size(20),
    };
    container(
        column![text(label).size(11).style(muted_text_style), val_el]
            .spacing(4)
            .align_x(Alignment::Start),
    )
    .padding([12, 16])
    .width(Length::Fill)
    .style(card_style)
    .into()
}

fn mode_card<'a>(
    active_mode: DetectionMode,
    mode: DetectionMode,
    title: &'a str,
    desc: &'a str,
    badge: Option<&'a str>,
) -> Element<'a, Message> {
    let active = active_mode == mode;
    let mut top = row![text(title).size(14).width(Length::Fill)].align_y(Alignment::Center);
    if let Some(b) = badge {
        top = top.push(
            container(text(b).size(10))
                .padding([2, 7])
                .style(|_| badge_style(ROSE_ACCENT)),
        );
    } else if active {
        top = top.push(text("●").size(10).color(ROSE_ACCENT));
    }
    button(
        column![top, text(desc).size(11).style(muted_text_style)]
            .spacing(6)
            .width(Length::Fill),
    )
    .on_press(Message::SetDetectionMode(mode))
    .padding([12, 14])
    .width(Length::Fill)
    .style(mode_card_button(active))
    .into()
}
