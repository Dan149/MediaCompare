use std::collections::HashMap;
use std::path::PathBuf;

use iced::widget::{
    Space, button, checkbox, column, container, image as img_widget, pick_list, row, scrollable,
    text, text_input,
};
use iced::{Alignment, Element, Length};
use mc_core::{
    CatalogSummary, DuplicateGroup, GroupDetail, GroupFilter, GroupId, GroupSort, GroupTier,
    MediaKind,
};

use crate::app::Message;
use crate::fmt::{file_name, format_bytes, format_duration_ms};
use crate::theme::{badge_style, card_style, tier_color};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SortOption(pub GroupSort);

impl std::fmt::Display for SortOption {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self.0 {
            GroupSort::ReclaimableDesc => "Reclaimable (high→low)",
            GroupSort::SizeDesc => "Total size (high→low)",
            GroupSort::CountDesc => "Member count",
            GroupSort::ConfidenceDesc => "Confidence (high→low)",
            GroupSort::ConfidenceAsc => "Confidence (low→high)",
            GroupSort::Kind => "Kind",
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
    let filter_bar = row![
        text_input("Filter by path...", search_input)
            .on_input(Message::SearchChanged)
            .width(Length::Fixed(220.0)),
        kind_btn(filter.kind, None, "All"),
        kind_btn(filter.kind, Some(MediaKind::Image), "Images"),
        kind_btn(filter.kind, Some(MediaKind::Video), "Videos"),
        tier_btn(filter.tier, None, "All Tiers"),
        tier_btn(filter.tier, Some(GroupTier::Exact), "Exact"),
        tier_btn(filter.tier, Some(GroupTier::Visual), "Visual"),
        tier_btn(filter.tier, Some(GroupTier::Mixed), "Mixed"),
        checkbox("Hide 0 B", filter.hide_zero_byte).on_toggle(Message::ToggleHideZeroByte),
        Space::with_width(Length::Fill),
        pick_list(SORT_OPTIONS, Some(SortOption(sort)), |opt| {
            Message::SetSort(opt.0)
        }),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let summary_bar = text(format!(
        "{} groups shown  |  {} reclaimable  |  {} reclaimed so far",
        groups.len(),
        format_bytes(summary.total_reclaimable_bytes),
        format_bytes(summary.reclaimed_bytes_total),
    ))
    .size(12);

    let list_pane: Element<'a, Message> = if groups.is_empty() {
        container(text("No duplicate groups match the current filters.").size(14))
            .padding(24)
            .width(Length::FillPortion(4))
            .height(Length::Fill)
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
                    .width(Length::Fixed(64.0))
                    .height(Length::Fixed(64.0))
                    .into()
            } else {
                container(text(g.kind.as_str()).size(11))
                    .width(Length::Fixed(64.0))
                    .height(Length::Fixed(64.0))
                    .center_x(Length::Fixed(64.0))
                    .center_y(Length::Fixed(64.0))
                    .style(card_style)
                    .into()
            };

            let badge = container(text(format!("{} {}%", g.tier.as_str(), g.confidence)).size(11))
                .padding([2, 6])
                .style(move |_| badge_style(tier_color(g.tier)));

            let card_inner = row![
                thumb_el,
                column![
                    row![
                        text(format!("{} #{}", g.kind.as_str(), g.id.0)).size(13),
                        badge,
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                    text(format!(
                        "{} files  |  total {}",
                        g.member_count,
                        format_bytes(g.total_size)
                    ))
                    .size(12),
                    text(format!("Reclaimable: {}", format_bytes(g.reclaimable_size))).size(12),
                ]
                .spacing(4)
                .width(Length::Fill),
            ]
            .spacing(10)
            .align_y(Alignment::Center);

            let btn = button(card_inner)
                .on_press(Message::SelectGroup(g.id))
                .padding(8)
                .width(Length::Fill);
            let wrap = if selected {
                container(btn).style(card_style)
            } else {
                container(btn)
            };
            list_col = list_col.push(wrap);
        }
        scrollable(list_col)
            .width(Length::FillPortion(4))
            .height(Length::Fill)
            .into()
    };

    let detail_pane: Element<'a, Message> = match detail {
        None => container(text("Select a group to inspect members and compare files.").size(14))
            .padding(24)
            .width(Length::FillPortion(6))
            .height(Length::Fill)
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
    .padding(16)
    .height(Length::Fill)
    .into()
}

fn build_detail_pane<'a>(
    d: &'a GroupDetail,
    thumbs: &'a HashMap<i64, PathBuf>,
) -> Element<'a, Message> {
    let can_compare = d.members.len() >= 2;
    let only_one_left = d.members.len() <= 1;

    let header = row![
        column![
            text(format!(
                "{} Group #{} — {} ({}%)",
                d.group.kind.as_str(),
                d.group.id.0,
                d.group.tier.as_str(),
                d.group.confidence
            ))
            .size(18),
            text(format!(
                "{} members  |  total {}  |  reclaimable {}",
                d.group.member_count,
                format_bytes(d.group.total_size),
                format_bytes(d.group.reclaimable_size)
            ))
            .size(12),
        ]
        .spacing(2),
        Space::with_width(Length::Fill),
        button(text("Compare"))
            .on_press_maybe(can_compare.then(|| Message::OpenComparePair(d.group.id, 0))),
    ]
    .align_y(Alignment::Center);

    let mut members_col = column![].spacing(8);
    for (idx, m) in d.members.iter().enumerate() {
        let thumb_el: Element<'a, Message> = if let Some(tp) = thumbs.get(&m.file.id.0) {
            img_widget(img_widget::Handle::from_path(tp))
                .width(Length::Fixed(52.0))
                .height(Length::Fixed(52.0))
                .into()
        } else {
            container(text("...").size(10))
                .width(Length::Fixed(52.0))
                .height(Length::Fixed(52.0))
                .center_x(Length::Fixed(52.0))
                .center_y(Length::Fixed(52.0))
                .style(card_style)
                .into()
        };

        let dim_str = match (m.file.meta.width, m.file.meta.height) {
            (Some(w), Some(h)) => format!("{w}×{h}"),
            _ => "—".to_string(),
        };
        let dur_str = m
            .file
            .meta
            .duration_ms
            .map(format_duration_ms)
            .unwrap_or_default();
        let codec_str = m.file.meta.codec.as_deref().unwrap_or("");
        let hash_str = m.full_hash_prefix.as_deref().unwrap_or("—");

        let mut tags = row![].spacing(6);
        if m.suggested_keep {
            tags = tags.push(
                container(text("Suggested keep").size(10))
                    .padding([1, 5])
                    .style(|_| badge_style(iced::Color::from_rgb(0.18, 0.68, 0.42))),
            );
        }
        if m.is_hardlink {
            tags = tags.push(
                container(text("Hard link (0 B reclaimed)").size(10))
                    .padding([1, 5])
                    .style(|_| badge_style(iced::Color::from_rgb(0.84, 0.55, 0.16))),
            );
        }

        let card = container(
            row![
                thumb_el,
                column![
                    row![text(file_name(&m.file.path)).size(13), tags]
                        .spacing(8)
                        .align_y(Alignment::Center),
                    text(&m.file.path).size(11),
                    text(format!(
                        "{}  |  {}  {}  {}  |  hash: {}",
                        format_bytes(m.file.size),
                        dim_str,
                        dur_str,
                        codec_str,
                        hash_str
                    ))
                    .size(11),
                ]
                .spacing(2)
                .width(Length::Fill),
                column![
                    button(text(if m.keep { "Keep ✓" } else { "Keep" }))
                        .on_press(Message::ToggleMemberKeep(d.group.id, m.file.id, !m.keep)),
                    button(text("Delete")).on_press_maybe((!only_one_left).then(|| {
                        Message::RequestDelete {
                            file_id: m.file.id,
                            group_id: Some(d.group.id),
                            path: m.file.path.clone(),
                            size: m.file.size,
                            remaining_copies: d.members.len().saturating_sub(1),
                        }
                    })),
                ]
                .spacing(4),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        )
        .padding(10)
        .width(Length::Fill)
        .style(card_style);

        let _ = idx;
        members_col = members_col.push(card);
    }

    let mut pairs_col = column![text("Pairs").size(14)].spacing(4);
    for (pidx, p) in d.pairs.iter().enumerate() {
        let label = if p.is_exact {
            format!("Pair #{}: Exact (100%)", pidx + 1)
        } else if let Some(ssim) = p.ssim {
            format!(
                "Pair #{}: {}%  |  pHash dist {}  |  SSIM {:.3}",
                pidx + 1,
                p.confidence,
                p.phash_distance.unwrap_or(0),
                ssim
            )
        } else {
            format!(
                "Pair #{}: {}%  |  video match {:.0}%  |  median dist {:.1}",
                pidx + 1,
                p.confidence,
                p.video_match_fraction.unwrap_or(0.0) * 100.0,
                p.video_median_distance.unwrap_or(0.0)
            )
        };
        pairs_col = pairs_col.push(
            row![
                text(label).size(12).width(Length::Fill),
                button(text("Compare")).on_press(Message::OpenComparePair(d.group.id, pidx)),
                button(text("Not duplicate"))
                    .on_press(Message::IgnorePair(d.group.id, p.file_a, p.file_b)),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        );
    }

    container(
        column![
            header,
            scrollable(column![members_col, pairs_col].spacing(14)).height(Length::Fill),
        ]
        .spacing(12),
    )
    .padding(14)
    .width(Length::FillPortion(6))
    .height(Length::Fill)
    .style(card_style)
    .into()
}

fn kind_btn<'a>(
    active: Option<MediaKind>,
    val: Option<MediaKind>,
    label: &'a str,
) -> Element<'a, Message> {
    let text_lbl = if active == val {
        format!("[{label}]")
    } else {
        label.to_string()
    };
    button(text(text_lbl))
        .on_press(Message::SetFilterKind(val))
        .into()
}

fn tier_btn<'a>(
    active: Option<GroupTier>,
    val: Option<GroupTier>,
    label: &'a str,
) -> Element<'a, Message> {
    let text_lbl = if active == val {
        format!("[{label}]")
    } else {
        label.to_string()
    };
    button(text(text_lbl))
        .on_press(Message::SetFilterTier(val))
        .into()
}
