use iced::widget::{Space, button, column, container, image as img_widget, row, slider, text};
use iced::{Alignment, Element, Length};
use mc_core::{GroupId, MediaFile, PairScore};

use crate::app::Message;
use crate::fmt::{file_name, format_bytes, parent_dir_display};
use crate::theme::{
    ROSE_ACCENT, badge_style, banner_error_style, card_style, chip_button, crimson_slider,
    danger_outline_button, ghost_button, muted_text_style, pill_muted_style, secondary_button,
    subtle_text_style,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImageCompareMode {
    #[default]
    SideBySide,
    Overlay,
    DiffHeatmap,
}

#[derive(Debug, Clone)]
pub struct ImageCompareState {
    pub group_id: GroupId,
    pub pair_index: usize,
    pub pair_count: usize,
    pub file_a: MediaFile,
    pub file_b: MediaFile,
    pub score: PairScore,
    pub mode: ImageCompareMode,
    pub zoom: f32,
    pub opacity: f32,
    pub loading: bool,
    pub error: Option<String>,
    pub handle_a: Option<img_widget::Handle>,
    pub handle_b: Option<img_widget::Handle>,
    pub handle_diff: Option<img_widget::Handle>,
    pub handle_overlay: Option<img_widget::Handle>,
    pub rgba_a: Option<(u32, u32, Vec<u8>)>,
    pub rgba_b: Option<(u32, u32, Vec<u8>)>,
    pub computed_ssim: Option<f64>,
    pub computed_rmse: Option<f64>,
    pub remaining_copies: usize,
}

pub fn view<'a>(st: &'a ImageCompareState) -> Element<'a, Message> {
    let header = row![
        button(text("← Back to Results").size(13))
            .on_press(Message::CloseCompare)
            .padding([7, 14])
            .style(secondary_button),
        text(format!(
            "Image Comparison  ·  Pair {} of {}",
            st.pair_index + 1,
            st.pair_count.max(1)
        ))
        .size(18),
        container(text(format!("{}% match", st.score.confidence)).size(11))
            .padding([2, 8])
            .style(|_| badge_style(ROSE_ACCENT)),
        Space::with_width(Length::Fill),
        button(text("← Prev").size(12))
            .on_press_maybe((st.pair_index > 0).then(|| Message::StepComparePair(-1)))
            .padding([6, 12])
            .style(secondary_button),
        button(text("Next →").size(12))
            .on_press_maybe(
                (st.pair_index + 1 < st.pair_count).then(|| Message::StepComparePair(1))
            )
            .padding([6, 12])
            .style(secondary_button),
        button(text("Not a duplicate").size(12))
            .on_press(Message::IgnorePair(st.group_id, st.file_a.id, st.file_b.id))
            .padding([6, 12])
            .style(ghost_button),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let toolbar = container(
        row![
            mode_chip(st.mode, ImageCompareMode::SideBySide, "Side-by-side"),
            mode_chip(st.mode, ImageCompareMode::Overlay, "Overlay Blend"),
            mode_chip(st.mode, ImageCompareMode::DiffHeatmap, "Difference Map"),
            Space::with_width(Length::Fixed(18.0)),
            text(format!("Zoom {:.0}%", st.zoom * 100.0))
                .size(12)
                .style(muted_text_style),
            slider(0.25..=3.0, st.zoom, Message::ImageZoomChanged)
                .width(Length::Fixed(130.0))
                .style(crimson_slider),
            button(text("Reset").size(11))
                .on_press(Message::ImageZoomChanged(1.0))
                .padding([4, 10])
                .style(ghost_button),
            Space::with_width(Length::Fill),
            if st.mode == ImageCompareMode::Overlay {
                row![
                    text(format!("Blend {:.0}%", st.opacity * 100.0))
                        .size(12)
                        .style(muted_text_style),
                    slider(0.0..=1.0, st.opacity, Message::ImageOpacityChanged)
                        .width(Length::Fixed(150.0))
                        .style(crimson_slider),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
            } else {
                row![]
            },
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding([10, 14])
    .width(Length::Fill)
    .style(card_style);

    let canvas_area: Element<'a, Message> = if let Some(err) = &st.error {
        container(
            column![
                text(format!("Could not load comparison images: {err}")).size(14),
                row![
                    button(text("Rescan Copy A").size(12))
                        .on_press(Message::RescanFile(st.file_a.id))
                        .padding([7, 14])
                        .style(secondary_button),
                    button(text("Rescan Copy B").size(12))
                        .on_press(Message::RescanFile(st.file_b.id))
                        .padding([7, 14])
                        .style(secondary_button),
                ]
                .spacing(8),
            ]
            .spacing(12),
        )
        .padding(24)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(banner_error_style)
        .into()
    } else if st.loading {
        container(
            text("Loading high-resolution previews…")
                .size(15)
                .style(muted_text_style),
        )
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .style(card_style)
        .into()
    } else {
        match st.mode {
            ImageCompareMode::SideBySide => row![
                img_panel(
                    "Copy A",
                    &st.file_a,
                    st.handle_a.as_ref(),
                    st.zoom,
                    st.group_id,
                    st.remaining_copies
                ),
                img_panel(
                    "Copy B",
                    &st.file_b,
                    st.handle_b.as_ref(),
                    st.zoom,
                    st.group_id,
                    st.remaining_copies
                ),
            ]
            .spacing(12)
            .height(Length::Fill)
            .into(),
            ImageCompareMode::Overlay => {
                let handle = st.handle_overlay.as_ref().or(st.handle_a.as_ref());
                container(
                    column![
                        text(format!(
                            "Blending {:.0}% {}  ↔  {:.0}% {}",
                            (1.0 - st.opacity) * 100.0,
                            file_name(&st.file_a.path),
                            st.opacity * 100.0,
                            file_name(&st.file_b.path)
                        ))
                        .size(12)
                        .style(muted_text_style),
                        match handle {
                            Some(h) => Element::from(
                                container(
                                    img_widget(h.clone())
                                        .width(Length::Fill)
                                        .height(Length::Fill),
                                )
                                .center_x(Length::Fill)
                                .center_y(Length::Fill)
                                .height(Length::Fill),
                            ),
                            None => text("Overlay unavailable").style(muted_text_style).into(),
                        },
                    ]
                    .spacing(8),
                )
                .padding(14)
                .width(Length::Fill)
                .height(Length::Fill)
                .style(card_style)
                .into()
            }
            ImageCompareMode::DiffHeatmap => container(
                column![
                    text("Difference heat-map — dark blue means identical, bright red means different")
                        .size(12)
                        .style(muted_text_style),
                    match st.handle_diff.as_ref() {
                        Some(h) => Element::from(
                            container(
                                img_widget(h.clone())
                                    .width(Length::Fill)
                                    .height(Length::Fill),
                            )
                            .center_x(Length::Fill)
                            .center_y(Length::Fill)
                            .height(Length::Fill),
                        ),
                        None => text("Difference map unavailable")
                            .style(muted_text_style)
                            .into(),
                    },
                ]
                .spacing(8),
            )
            .padding(14)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(card_style)
            .into(),
        }
    };

    let ssim_val = st.computed_ssim.or(st.score.ssim);
    let rmse_val = st.computed_rmse.or(st.score.rmse);
    let metrics = container(
        row![
            metric_pill(
                "SSIM",
                ssim_val
                    .map(|v| format!("{v:.4}"))
                    .unwrap_or_else(|| "—".to_string())
            ),
            metric_pill(
                "RMSE",
                rmse_val
                    .map(|v| format!("{v:.4}"))
                    .unwrap_or_else(|| "—".to_string())
            ),
            metric_pill(
                "pHash diff",
                st.score
                    .phash_distance
                    .map(|d| d.to_string())
                    .unwrap_or_else(|| "—".to_string())
            ),
            Space::with_width(Length::Fill),
            text("← / → Switch pair  ·  Esc Back to results")
                .size(11)
                .style(subtle_text_style),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .padding([10, 14])
    .width(Length::Fill)
    .style(card_style);

    column![header, toolbar, canvas_area, metrics]
        .spacing(12)
        .padding(18)
        .height(Length::Fill)
        .into()
}

fn img_panel<'a>(
    label: &'a str,
    file: &'a MediaFile,
    handle: Option<&'a img_widget::Handle>,
    zoom: f32,
    group_id: GroupId,
    remaining_copies: usize,
) -> Element<'a, Message> {
    let img_el: Element<'a, Message> = match handle {
        Some(h) => img_widget(h.clone())
            .width(Length::Fixed(420.0 * zoom))
            .height(Length::Fixed(340.0 * zoom))
            .into(),
        None => text("Preview unavailable").style(muted_text_style).into(),
    };
    let dims = format!(
        "{}×{}",
        file.meta.width.unwrap_or(0),
        file.meta.height.unwrap_or(0)
    );
    container(
        column![
            row![
                container(text(label).size(10))
                    .padding([2, 7])
                    .style(pill_muted_style),
                text(file_name(&file.path)).size(13).width(Length::Fill),
                container(text(format_bytes(file.size)).size(11))
                    .padding([2, 7])
                    .style(pill_muted_style),
                container(text(dims).size(11))
                    .padding([2, 7])
                    .style(pill_muted_style),
                button(text("Move to Trash").size(11))
                    .on_press_maybe((remaining_copies >= 1).then(|| Message::RequestDelete {
                        file_id: file.id,
                        group_id: Some(group_id),
                        path: file.path.clone(),
                        size: file.size,
                        remaining_copies,
                    }))
                    .padding([5, 10])
                    .style(danger_outline_button),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
            container(img_el)
                .center_x(Length::Fill)
                .center_y(Length::Fill)
                .height(Length::Fill),
            text(parent_dir_display(&file.path))
                .size(11)
                .style(subtle_text_style),
        ]
        .spacing(8),
    )
    .padding(12)
    .width(Length::Fill)
    .height(Length::Fill)
    .style(card_style)
    .into()
}

fn mode_chip<'a>(
    active: ImageCompareMode,
    val: ImageCompareMode,
    label: &'a str,
) -> Element<'a, Message> {
    button(text(label).size(12))
        .on_press(Message::SetImageCompareMode(val))
        .padding([6, 14])
        .style(chip_button(active == val))
        .into()
}

fn metric_pill<'a>(label: &'a str, val: String) -> Element<'a, Message> {
    container(text(format!("{label}: {val}")).size(12))
        .padding([4, 10])
        .style(pill_muted_style)
        .into()
}
