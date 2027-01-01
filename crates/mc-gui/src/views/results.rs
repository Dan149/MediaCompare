use std::collections::HashMap;
use std::path::PathBuf;

use iced::widget::{
    Space, button, checkbox, column, container, horizontal_rule, image as img_widget, pick_list,
    row, scrollable, text, text_input,
};
use iced::{Alignment, Element, Length};
use mc_core::{
    CatalogSummary, DuplicateGroup, GroupDetail, GroupFilter, GroupId, GroupSort, GroupTier,
    MediaKind,
};

use crate::app::{Message, Screen};
use crate::fmt::{
    file_name, format_bytes, format_duration_ms, parent_dir_display, tier_label, verdict_text,
};
use crate::theme::{
    AMBER, EMERALD, accent_text_style, badge_style, card_style, chip_button, crimson_checkbox,
    crimson_pick_list, danger_outline_button, elevated_card_style, ghost_button, group_row_button,
    muted_text_style, pill_muted_style, primary_button, search_input_style, secondary_button,
    subtle_rule, subtle_text_style, success_button, tier_color,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SortOption(pub GroupSort);

impl std::fmt::Display for SortOption {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self.0 {
            GroupSort::ReclaimableDesc => "Most space to free",
            GroupSort::SizeDesc => "Largest total size",
            GroupSort::CountDesc => "Most copies",
            GroupSort::ConfidenceDesc => "Highest confidence",
            GroupSort::ConfidenceAsc => "Lowest confidence",
            GroupSort::Kind => "Type (Images / Videos)",
        })
    }
}

pub const SORT_OPTIONS: &[SortOption] = &[
    SortOption(GroupSort::ReclaimableDesc),
    SortOption(GroupSort::SizeDesc),
    SortOption(GroupSort::CountDesc),
    SortOption(GroupSort::ConfidenceDesc),
    SortOption(GroupSort::ConfidenceAsc),
    SortOption(GroupSort::Kind),
];

#[allow(clippy::too_many_arguments)]
pub fn view<'a>(
    summary: &'a CatalogSummary,
    groups: &'a [DuplicateGroup],
    selected_group: Option<GroupId>,
    detail: Option<&'a GroupDetail>,
    filter: &'a GroupFilter,
    sort: GroupSort,
    search_input: &'a str,
    thumbs: &'a HashMap<i64, PathBuf>,
) -> Element<'a, Message> {
    let filter_bar = container(
        row![
            text_input("Search by file name or folder…", search_input)
                .on_input(Message::SearchChanged)
                .padding([7, 12])
                .width(Length::Fixed(230.0))
                .style(search_input_style),
            row![
                kind_chip(filter.kind, None, "All"),
                kind_chip(filter.kind, Some(MediaKind::Image), "Images"),
                kind_chip(filter.kind, Some(MediaKind::Video), "Videos"),
            ]
            .spacing(4),
            row![
                tier_chip(filter.tier, None, "Any Match"),
                tier_chip(filter.tier, Some(GroupTier::Exact), "Exact"),
                tier_chip(filter.tier, Some(GroupTier::Visual), "Visual"),
                tier_chip(filter.tier, Some(GroupTier::Mixed), "Mixed"),
            ]
            .spacing(4),
            checkbox("Hide empty files", filter.hide_zero_byte)
                .on_toggle(Message::ToggleHideZeroByte)
                .size(15)
                .text_size(12)
                .style(crimson_checkbox),
            Space::with_width(Length::Fill),
            pick_list(SORT_OPTIONS, Some(SortOption(sort)), |opt| {
                Message::SetSort(opt.0)
            })
            .padding([6, 10])
            .text_size(12)
            .style(crimson_pick_list),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .padding([10, 14])
    .width(Length::Fill)
    .style(card_style);

    let summary_bar = row![
        text(format!("{} duplicate groups", groups.len()))
            .size(12)
            .style(muted_text_style),
        text("·").size(12).style(subtle_text_style),
        text(format!(
            "{} can be freed",
            format_bytes(summary.total_reclaimable_bytes)
        ))
        .size(12)
        .style(accent_text_style),
        if summary.reclaimed_bytes_total > 0 {
            row![
                text("·").size(12).style(subtle_text_style),
                text(format!(
                    "{} already freed",
                    format_bytes(summary.reclaimed_bytes_total)
                ))
                .size(12)
                .color(EMERALD),
            ]
            .spacing(6)
        } else {
            row![]
        },
        Space::with_width(Length::Fill),
        text("↑/↓ Select group  ·  Enter Compare")
            .size(11)
            .style(subtle_text_style),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    let list_pane: Element<'a, Message> = if groups.is_empty() {
        container(
            column![
                text("No duplicates to show").size(16),
                text(if summary.total_groups == 0 {
                    "Run a scan from Folders to find duplicate photos and videos."
                } else {
                    "Try clearing your search or switching filters."
                })
                .size(12)
                .style(muted_text_style),
                Space::with_height(4),
                if summary.total_groups == 0 {
                    button(text("Go to Folders").size(12))
                        .on_press(Message::Navigate(Screen::Home))
                        .padding([8, 14])
                        .style(primary_button)
                } else {
                    button(text("Reset Filters").size(12))
                        .on_press(Message::SetFilterKind(None))
                        .padding([8, 14])
                        .style(secondary_button)
                },
            ]
            .spacing(8)
            .align_x(Alignment::Center),
        )
        .padding(32)
        .width(Length::FillPortion(38))
        .height(Length::Fill)
        .center_x(Length::FillPortion(38))
        .center_y(Length::Fill)
        .style(card_style)
        .into()
    } else {
        let mut list_col = column![].spacing(8);
        for g in groups {
            let selected = selected_group == Some(g.id);
            let thumb_el: Element<'a, Message> = if let Some(fid) = g.preview_file_id
                && let Some(tp) = thumbs.get(&fid.0)
            {
                img_widget(img_widget::Handle::from_path(tp))
                    .width(Length::Fixed(62.0))
                    .height(Length::Fixed(62.0))
                    .into()
            } else {
                container(
                    text(if g.kind == MediaKind::Image {
                        "IMG"
                    } else {
                        "VID"
                    })
                    .size(10)
                    .style(subtle_text_style),
                )
                .width(Length::Fixed(62.0))
                .height(Length::Fixed(62.0))
                .center_x(Length::Fixed(62.0))
                .center_y(Length::Fixed(62.0))
                .style(elevated_card_style)
                .into()
            };

            let display_name = g
                .preview_path
                .as_deref()
                .map(file_name)
                .unwrap_or("Duplicate group");
            let tc = tier_color(g.tier);
            let badge_txt = if g.tier == GroupTier::Exact {
                "Exact".to_string()
            } else {
                format!("{} {}%", tier_label(g.tier), g.confidence)
            };

            let card_inner = row![
                thumb_el,
                column![
                    text(display_name).size(13),
                    row![
                        container(text(badge_txt).size(10))
                            .padding([1, 7])
                            .style(move |_| badge_style(tc)),
                        text(format!("{} copies", g.member_count))
                            .size(11)
                            .style(muted_text_style),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                    text(if g.reclaimable_size > 0 {
                        format!("{} to free", format_bytes(g.reclaimable_size))
                    } else {
                        "0 B to free (linked/empty)".to_string()
                    })
                    .size(11)
                    .style(if g.reclaimable_size > 0 {
                        accent_text_style
                    } else {
                        subtle_text_style
                    }),
                ]
                .spacing(4)
                .width(Length::Fill),
            ]
            .spacing(10)
            .align_y(Alignment::Center);

            list_col = list_col.push(
                button(card_inner)
                    .on_press(Message::SelectGroup(g.id))
                    .padding(10)
                    .width(Length::Fill)
                    .style(group_row_button(selected)),
            );
        }
        scrollable(list_col)
            .width(Length::FillPortion(38))
            .height(Length::Fill)
            .into()
    };

    let detail_pane: Element<'a, Message> = match detail {
        None => container(
            text("Select a duplicate group on the left to inspect copies and compare them.")
                .size(13)
                .style(muted_text_style),
        )
        .padding(32)
        .width(Length::FillPortion(62))
        .height(Length::Fill)
        .center_x(Length::FillPortion(62))
        .center_y(Length::Fill)
        .style(card_style)
        .into(),
        Some(d) => build_detail_pane(d, thumbs),
    };

    column![
        filter_bar,
        summary_bar,
        row![list_pane, detail_pane]
            .spacing(12)
            .height(Length::Fill),
    ]
    .spacing(10)
    .padding(18)
    .height(Length::Fill)
    .into()
}

fn build_detail_pane<'a>(
    d: &'a GroupDetail,
    thumbs: &'a HashMap<i64, PathBuf>,
) -> Element<'a, Message> {
    let can_compare = d.members.len() >= 2;
    let only_one_left = d.members.len() <= 1;
    let tc = tier_color(d.group.tier);

    let file_names_by_id: HashMap<mc_core::FileId, &str> = d
        .members
        .iter()
        .map(|m| (m.file.id, file_name(&m.file.path)))
        .collect();

    let header = row![
        column![
            row![
                text(verdict_text(d.group.tier, d.group.confidence)).size(20),
                container(text(tier_label(d.group.tier)).size(10))
                    .padding([2, 8])
                    .style(move |_| badge_style(tc)),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            text(format!(
                "{} copies  ·  {} total  ·  {} can be freed",
                d.group.member_count,
                format_bytes(d.group.total_size),
                format_bytes(d.group.reclaimable_size)
            ))
            .size(12)
            .style(muted_text_style),
        ]
        .spacing(4),
        Space::with_width(Length::Fill),
        button(text("Compare Side-by-Side").size(13))
            .on_press_maybe(can_compare.then(|| Message::OpenComparePair(d.group.id, 0)))
            .padding([9, 18])
            .style(primary_button),
    ]
    .align_y(Alignment::Center);

    let mut members_col = column![].spacing(8);
    for m in &d.members {
        let thumb_el: Element<'a, Message> = if let Some(tp) = thumbs.get(&m.file.id.0) {
            img_widget(img_widget::Handle::from_path(tp))
                .width(Length::Fixed(56.0))
                .height(Length::Fixed(56.0))
                .into()
        } else {
            container(text("…").size(12).style(subtle_text_style))
                .width(Length::Fixed(56.0))
                .height(Length::Fixed(56.0))
                .center_x(Length::Fixed(56.0))
                .center_y(Length::Fixed(56.0))
                .style(elevated_card_style)
                .into()
        };

        let mut tags = row![].spacing(6).align_y(Alignment::Center);
        if m.suggested_keep {
            tags = tags.push(
                container(text("Recommended").size(10))
                    .padding([1, 7])
                    .style(|_| badge_style(EMERALD)),
            );
        }
        if m.is_hardlink {
            tags = tags.push(
                container(text("Hard link").size(10))
                    .padding([1, 7])
                    .style(|_| badge_style(AMBER)),
            );
        }

        let mut meta_pills = row![
            container(text(format_bytes(m.file.size)).size(11))
                .padding([2, 7])
                .style(pill_muted_style),
        ]
        .spacing(6);
        if let (Some(w), Some(h)) = (m.file.meta.width, m.file.meta.height) {
            meta_pills = meta_pills.push(
                container(text(format!("{w}×{h}")).size(11))
                    .padding([2, 7])
                    .style(pill_muted_style),
            );
        }
        if let Some(dur) = m.file.meta.duration_ms {
            meta_pills = meta_pills.push(
                container(text(format_duration_ms(dur)).size(11))
                    .padding([2, 7])
                    .style(pill_muted_style),
            );
        }
        if let Some(codec) = &m.file.meta.codec {
            meta_pills = meta_pills.push(
                container(text(codec.as_str()).size(11))
                    .padding([2, 7])
                    .style(pill_muted_style),
            );
        }

        let card = container(
            row![
                thumb_el,
                column![
                    row![text(file_name(&m.file.path)).size(13), tags]
                        .spacing(8)
                        .align_y(Alignment::Center),
                    text(parent_dir_display(&m.file.path))
                        .size(11)
                        .style(subtle_text_style),
                    meta_pills,
                ]
                .spacing(5)
                .width(Length::Fill),
                column![
                    button(text(if m.keep { "Keep ✓" } else { "Keep" }).size(12))
                        .on_press(Message::ToggleMemberKeep(d.group.id, m.file.id, !m.keep))
                        .padding([6, 12])
                        .width(Length::Fixed(116.0))
                        .style(success_button(m.keep)),
                    button(
                        text(if only_one_left {
                            "Last copy"
                        } else {
                            "Move to Trash"
                        })
                        .size(12)
                    )
                    .on_press_maybe((!only_one_left).then(|| Message::RequestDelete {
                        file_id: m.file.id,
                        group_id: Some(d.group.id),
                        path: m.file.path.clone(),
                        size: m.file.size,
                        remaining_copies: d.members.len().saturating_sub(1),
                    }))
                    .padding([6, 12])
                    .width(Length::Fixed(116.0))
                    .style(danger_outline_button),
                ]
                .spacing(6),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        )
        .padding(12)
        .width(Length::Fill)
        .style(elevated_card_style);

        members_col = members_col.push(card);
    }

    let mut pairs_col = column![text("Matched Pairs").size(14)].spacing(6);
    for (pidx, p) in d.pairs.iter().enumerate() {
        let name_a = file_names_by_id.get(&p.file_a).copied().unwrap_or("File A");
        let name_b = file_names_by_id.get(&p.file_b).copied().unwrap_or("File B");
        let summary = if p.is_exact {
            "Identical bytes · 100%".to_string()
        } else if let Some(ssim) = p.ssim {
            format!("{}% match  ·  SSIM {:.3}", p.confidence, ssim)
        } else {
            format!(
                "{}% match  ·  {:.0}% frames aligned",
                p.confidence,
                p.video_match_fraction.unwrap_or(0.0) * 100.0
            )
        };
        pairs_col = pairs_col.push(
            container(
                row![
                    column![
                        text(format!("{name_a}  ↔  {name_b}")).size(12),
                        text(summary).size(11).style(muted_text_style),
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                    button(text("Compare").size(12))
                        .on_press(Message::OpenComparePair(d.group.id, pidx))
                        .padding([6, 12])
                        .style(secondary_button),
                    button(text("Not a duplicate").size(11))
                        .on_press(Message::IgnorePair(d.group.id, p.file_a, p.file_b))
                        .padding([6, 10])
                        .style(ghost_button),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding([8, 12])
            .width(Length::Fill)
            .style(elevated_card_style),
        );
    }

    container(
        column![
            header,
            horizontal_rule(1).style(subtle_rule),
            scrollable(column![members_col, pairs_col].spacing(16)).height(Length::Fill),
        ]
        .spacing(12),
    )
    .padding(16)
    .width(Length::FillPortion(62))
    .height(Length::Fill)
    .style(card_style)
    .into()
}

fn kind_chip<'a>(
    active: Option<MediaKind>,
    val: Option<MediaKind>,
    label: &'a str,
) -> Element<'a, Message> {
    button(text(label).size(12))
        .on_press(Message::SetFilterKind(val))
        .padding([6, 12])
        .style(chip_button(active == val))
        .into()
}

fn tier_chip<'a>(
    active: Option<GroupTier>,
    val: Option<GroupTier>,
    label: &'a str,
) -> Element<'a, Message> {
    button(text(label).size(12))
        .on_press(Message::SetFilterTier(val))
        .padding([6, 12])
        .style(chip_button(active == val))
        .into()
}
