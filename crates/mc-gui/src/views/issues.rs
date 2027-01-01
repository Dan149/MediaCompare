use iced::widget::{Space, button, column, container, row, scrollable, text};
use iced::{Alignment, Element, Length};
use mc_core::{DeletionRecord, ScanIssue};

use crate::app::Message;
use crate::fmt::format_bytes;
use crate::theme::card_style;

pub fn view<'a>(issues: &'a [ScanIssue], deletions: &'a [DeletionRecord]) -> Element<'a, Message> {
    let restore_hint = if cfg!(windows) {
        "Items moved to Trash can be restored from File Explorer → Recycle Bin."
    } else {
        "Items moved to Trash can be restored from your desktop Trash."
    };

    let mut issues_col = column![].spacing(6);
    if issues.is_empty() {
        issues_col = issues_col.push(text("No scan or decode issues recorded.").size(13));
    } else {
        for iss in issues {
            issues_col = issues_col.push(
                container(
                    row![
                        column![text(&iss.path).size(12), text(&iss.error).size(11),]
                            .spacing(2)
                            .width(Length::Fill),
                        button(text("Rescan")).on_press(Message::RescanFile(iss.file_id)),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .padding(10)
                .width(Length::Fill)
                .style(card_style),
            );
        }
    }

    let mut del_col = column![].spacing(6);
    if deletions.is_empty() {
        del_col = del_col.push(text("No deletion activity yet.").size(13));
    } else {
        for d in deletions {
            del_col = del_col.push(
                container(
                    column![
                        text(&d.path).size(12),
                        text(format!(
                            "{}  |  method: {}  |  outcome: {}",
                            format_bytes(d.size),
                            d.method,
                            d.outcome
                        ))
                        .size(11),
                    ]
                    .spacing(2),
                )
                .padding(10)
                .width(Length::Fill)
                .style(card_style),
            );
        }
    }

    column![
        text("Issues & Activity Log").size(24),
        text(restore_hint).size(12),
        row![
            column![
                text(format!("Scan Issues ({})", issues.len())).size(16),
                scrollable(issues_col).height(Length::Fill),
            ]
            .spacing(8)
            .width(Length::Fill),
            Space::with_width(Length::Fixed(12.0)),
            column![
                text(format!("Deletion Log ({})", deletions.len())).size(16),
                scrollable(del_col).height(Length::Fill),
            ]
            .spacing(8)
            .width(Length::Fill),
        ]
        .height(Length::Fill),
    ]
    .spacing(12)
    .padding(20)
    .height(Length::Fill)
    .into()
}
