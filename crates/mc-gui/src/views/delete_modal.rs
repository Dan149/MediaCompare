use std::path::PathBuf;

use iced::widget::{Space, button, column, container, image as img_widget, row, text};
use iced::{Alignment, Element, Length};
use mc_core::{DeletionMethod, FileId, GroupId};

use crate::app::Message;
use crate::fmt::{file_name, format_bytes};
use crate::theme::{modal_backdrop_style, modal_card_style};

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
            .width(Length::Fixed(96.0))
            .height(Length::Fixed(96.0))
            .into()
    } else {
        Space::with_width(0).into()
    };

    let restore_note = if cfg!(windows) {
        "Moves to the Windows Recycle Bin (forced recycle: fails safely if the bin cannot accept it)."
    } else {
        "Moves to your desktop Trash so it can be restored."
    };

    let actions: Element<'a, Message> = if pending.permanent_confirm_stage {
        column![
            text("Permanent Delete — This cannot be undone!").size(14),
            row![
                button(text("Cancel")).on_press(Message::CancelDeleteModal),
                Space::with_width(Length::Fill),
                button(text("Permanently Delete"))
                    .on_press(Message::ConfirmDelete(DeletionMethod::Permanent)),
            ]
            .spacing(8),
        ]
        .spacing(8)
        .into()
    } else {
        row![
            button(text("Cancel")).on_press(Message::CancelDeleteModal),
            button(text("Permanent delete...")).on_press(Message::ArmPermanentDelete),
            Space::with_width(Length::Fill),
            button(text("Move to Trash")).on_press(Message::ConfirmDelete(DeletionMethod::Trash)),
        ]
        .spacing(8)
        .into()
    };

    let card = container(
        column![
            text("Confirm Deletion").size(20),
            row![
                thumb_el,
                column![
                    text(file_name(&pending.path)).size(15),
                    text(&pending.path).size(11),
                    text(format!("Size to reclaim: {}", format_bytes(pending.size))).size(13),
                    text(format!(
                        "Remaining copies in group: {}",
                        pending.remaining_copies
                    ))
                    .size(13),
                ]
                .spacing(4)
                .width(Length::Fill),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
            text(restore_note).size(12),
            actions,
        ]
        .spacing(14),
    )
    .padding(22)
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
