use iced::widget::{Space, button, column, container, horizontal_rule, row, scrollable, text};
use iced::{Alignment, Element, Length};
use mc_core::{DeletionRecord, ScanIssue};

use crate::app::Message;
use crate::fmt::{file_name, format_bytes, format_relative_time, parent_dir_display};
use crate::theme::{
    AMBER, EMERALD, ROSE_ACCENT, badge_style, banner_success_style, card_style,
    elevated_card_style, muted_text_style, pill_muted_style, secondary_button, subtle_rule,
    subtle_text_style,
};

pub fn view<'a>(issues: &'a [ScanIssue], deletions: &'a [DeletionRecord]) -> Element<'a, Message> {
    let restore_hint = if cfg!(windows) {
        "Files moved to Trash can be restored anytime from File Explorer → Recycle Bin."
    } else {
        "Files moved to Trash can be restored anytime from your desktop Trash."
    };

    let mut issues_col = column![].spacing(8);
    if issues.is_empty() {
        issues_col = issues_col.push(
            text("No unreadable or corrupt files were encountered.")
                .size(13)
                .style(muted_text_style),
        );
    } else {
        for iss in issues {
            issues_col = issues_col.push(
                container(
                    row![
                        column![
                            text(file_name(&iss.path)).size(13),
                            text(parent_dir_display(&iss.path))
                                .size(11)
                                .style(subtle_text_style),
                            text(&iss.error).size(11).color(AMBER),
                        ]
                        .spacing(3)
                        .width(Length::Fill),
                        button(text("Rescan").size(12))
                            .on_press(Message::RescanFile(iss.file_id))
                            .padding([6, 12])
                            .style(secondary_button),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                )
                .padding(12)
                .width(Length::Fill)
                .style(elevated_card_style),
            );
        }
    }

    let mut del_col = column![].spacing(8);
    if deletions.is_empty() {
        del_col = del_col.push(
            text("No files have been removed yet.")
                .size(13)
                .style(muted_text_style),
        );
    } else {
        for d in deletions {
            let is_ok = d.outcome == "deleted";
            let badge_color = if is_ok { EMERALD } else { ROSE_ACCENT };
            let method_label = if d.method == "trash" {
                "Trash"
            } else {
                "Permanent"
            };
            del_col = del_col.push(
                container(
                    column![
                        row![
                            text(file_name(&d.path)).size(13).width(Length::Fill),
                            container(text(method_label).size(10))
                                .padding([2, 7])
                                .style(pill_muted_style),
                            container(text(&d.outcome).size(10))
                                .padding([2, 7])
                                .style(move |_| badge_style(badge_color)),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center),
                        text(parent_dir_display(&d.path))
                            .size(11)
                            .style(subtle_text_style),
                        row![
                            text(format_bytes(d.size)).size(11).style(muted_text_style),
                            text("·").size(11).style(subtle_text_style),
                            text(format_relative_time(d.at))
                                .size(11)
                                .style(subtle_text_style),
                        ]
                        .spacing(6),
                    ]
                    .spacing(4),
                )
                .padding(12)
                .width(Length::Fill)
                .style(elevated_card_style),
            );
        }
    }

    column![
        column![
            text("Activity & Issues").size(26),
            text("Track skipped files and review your deletion history.")
                .size(13)
                .style(muted_text_style),
        ]
        .spacing(4),
        container(text(restore_hint).size(12).color(EMERALD))
            .padding([10, 14])
            .width(Length::Fill)
            .style(banner_success_style),
        row![
            container(
                column![
                    row![
                        text("Scan Issues").size(15),
                        container(text(issues.len().to_string()).size(10))
                            .padding([2, 7])
                            .style(pill_muted_style),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                    horizontal_rule(1).style(subtle_rule),
                    scrollable(issues_col).height(Length::Fill),
                ]
                .spacing(10),
            )
            .padding(16)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(card_style),
            Space::with_width(Length::Fixed(12.0)),
            container(
                column![
                    row![
                        text("Deletion History").size(15),
                        container(text(deletions.len().to_string()).size(10))
                            .padding([2, 7])
                            .style(pill_muted_style),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                    horizontal_rule(1).style(subtle_rule),
                    scrollable(del_col).height(Length::Fill),
                ]
                .spacing(10),
            )
            .padding(16)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(card_style),
        ]
        .height(Length::Fill),
    ]
    .spacing(14)
    .padding(24)
    .height(Length::Fill)
    .into()
}
