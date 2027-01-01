use std::path::PathBuf;

use iced::widget::{Space, button, column, container, image as img_widget, row, text};
use iced::{Alignment, Element, Length};
use mc_core::{DeletionMethod, FileId, GroupId};

use crate::app::Message;
use crate::fmt::{file_name, format_bytes, parent_dir_display};
use crate::theme::{
    CRIMSON_HOVER, ROSE_ACCENT, banner_error_style, danger_button, elevated_card_style,
    ghost_button, modal_backdrop_style, modal_card_style, muted_text_style, primary_button,
    secondary_button, subtle_text_style,
};

#[derive(Debug, Clone)]
pub struct PendingDelete {
    pub file_id: FileId,
    pub group_id: Option<GroupId>,
    pub path: String,
    pub size: u64,
    pub remaining_copies: usize,
    pub thumb: Option<PathBuf>,
    pub permanent_confirm_stage: bool,
}

pub fn view<'a>(pending: &'a PendingDelete) -> Element<'a, Message> {
    let thumb_el: Element<'a, Message> = if let Some(tp) = &pending.thumb {
        img_widget(img_widget::Handle::from_path(tp))
            .width(Length::Fixed(88.0))
            .height(Length::Fixed(88.0))
            .into()
    } else {
        Space::with_width(0).into()
    };

    let restore_note = if cfg!(windows) {
        "Safe default: moves this file to the Windows Recycle Bin. If the bin cannot accept it, nothing is deleted."
    } else {
        "Safe default: moves this file to your desktop Trash so you can restore it anytime."
    };

    let body_section: Element<'a, Message> = if pending.permanent_confirm_stage {
        column![
            container(
                column![
                    text("Permanent Deletion — Cannot Be Undone")
                        .size(14)
                        .color(CRIMSON_HOVER),
                    text("This bypasses Trash / Recycle Bin and erases the file immediately.")
                        .size(12)
                        .style(muted_text_style),
                ]
                .spacing(4),
            )
            .padding(12)
            .width(Length::Fill)
            .style(banner_error_style),
            row![
                button(text("Cancel").size(13))
                    .on_press(Message::CancelDeleteModal)
                    .padding([9, 18])
                    .style(secondary_button),
                Space::with_width(Length::Fill),
                button(text("Permanently Delete").size(13))
                    .on_press(Message::ConfirmDelete(DeletionMethod::Permanent))
                    .padding([9, 20])
                    .style(danger_button),
            ]
            .spacing(10),
        ]
        .spacing(14)
        .into()
    } else {
        column![
            text(restore_note).size(12).style(muted_text_style),
            row![
                button(text("Cancel").size(13))
                    .on_press(Message::CancelDeleteModal)
                    .padding([9, 16])
                    .style(secondary_button),
                button(text("Delete permanently…").size(12))
                    .on_press(Message::ArmPermanentDelete)
                    .padding([9, 12])
                    .style(ghost_button),
                Space::with_width(Length::Fill),
                button(text("Move to Trash").size(13))
                    .on_press(Message::ConfirmDelete(DeletionMethod::Trash))
                    .padding([9, 20])
                    .style(primary_button),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ]
        .spacing(14)
        .into()
    };

    let card = container(
        column![
            column![
                text(if pending.permanent_confirm_stage {
                    "Confirm Permanent Delete"
                } else {
                    "Move Copy to Trash?"
                })
                .size(20),
                text(format!(
                    "{} copy(s) will remain safe in this group.",
                    pending.remaining_copies
                ))
                .size(12)
                .style(muted_text_style),
            ]
            .spacing(3),
            container(
                row![
                    thumb_el,
                    column![
                        text(file_name(&pending.path)).size(14),
                        text(parent_dir_display(&pending.path))
                            .size(11)
                            .style(subtle_text_style),
                        Space::with_height(4),
                        text(format!("Space freed: {}", format_bytes(pending.size)))
                            .size(13)
                            .color(ROSE_ACCENT),
                    ]
                    .spacing(3)
                    .width(Length::Fill),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            )
            .padding(12)
            .width(Length::Fill)
            .style(elevated_card_style),
            body_section,
        ]
        .spacing(14),
    )
    .padding(24)
    .width(Length::Fixed(560.0))
    .style(modal_card_style);

    container(card)
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .style(modal_backdrop_style)
        .into()
}
