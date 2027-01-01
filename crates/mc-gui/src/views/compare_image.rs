use iced::widget::{Space, button, column, container, image as img_widget, row, slider, text};
use iced::{Alignment, Element, Length};
use mc_core::{GroupId, MediaFile, PairScore};

use crate::app::Message;
use crate::fmt::{file_name, format_bytes};
use crate::theme::{banner_error_style, card_style};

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
        button(text("← Back")).on_press(Message::CloseCompare),
        text(format!(
            "Image Compare — Pair {}/{}  ({}%)",
            st.pair_index + 1,
            st.pair_count.max(1),
            st.score.confidence
        ))
        .size(18),
        Space::with_width(Length::Fill),
        button(text("Prev"))
            .on_press_maybe((st.pair_index > 0).then(|| Message::StepComparePair(-1))),
        button(text("Next")).on_press_maybe(
            (st.pair_index + 1 < st.pair_count).then(|| Message::StepComparePair(1))
        ),
        button(text("Not a duplicate")).on_press(Message::IgnorePair(
            st.group_id,
            st.file_a.id,
            st.file_b.id
        )),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let toolbar = row![
        mode_btn(st.mode, ImageCompareMode::SideBySide, "Side-by-side"),
        mode_btn(st.mode, ImageCompareMode::Overlay, "Overlay"),
        mode_btn(st.mode, ImageCompareMode::DiffHeatmap, "Diff heat-map"),
        Space::with_width(Length::Fixed(16.0)),
        text(format!("Zoom {:.0}%", st.zoom * 100.0)).size(12),
        slider(0.25..=3.0, st.zoom, Message::ImageZoomChanged).width(Length::Fixed(140.0)),
        button(text("Fit")).on_press(Message::ImageZoomChanged(1.0)),
        if st.mode == ImageCompareMode::Overlay {
            row![
                text(format!("Blend {:.0}%", st.opacity * 100.0)).size(12),
                slider(0.0..=1.0, st.opacity, Message::ImageOpacityChanged)
                    .width(Length::Fixed(140.0)),
            ]
            .spacing(6)
            .align_y(Alignment::Center)
        } else {
            row![]
        },
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let canvas_area: Element<'a, Message> = if let Some(err) = &st.error {
        container(
            column![
                text(format!("Could not load comparison images: {err}")).size(14),
                row![
                    button(text("Rescan A")).on_press(Message::RescanFile(st.file_a.id)),
                    button(text("Rescan B")).on_press(Message::RescanFile(st.file_b.id)),
                ]
                .spacing(8),
            ]
            .spacing(10),
        )
        .padding(24)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(banner_error_style)
        .into()
    } else if st.loading {
        container(text("Loading comparison images...").size(16))
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .style(card_style)
            .into()
    } else {
        match st.mode {
            ImageCompareMode::SideBySide => row![
                img_panel(
                    &st.file_a,
                    st.handle_a.as_ref(),
                    st.zoom,
                    st.group_id,
                    st.remaining_copies
                ),
                img_panel(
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
                            "Overlay blend: {:.0}% A / {:.0}% B ({} ↔ {})",
                            (1.0 - st.opacity) * 100.0,
                            st.opacity * 100.0,
                            file_name(&st.file_a.path),
                            file_name(&st.file_b.path)
                        ))
                        .size(13),
                        match handle {
                            Some(h) => Element::from(
                                img_widget(h.clone())
                                    .width(Length::Fill)
                                    .height(Length::Fill)
                            ),
                            None => text("Overlay unavailable").into(),
                        },
                    ]
                    .spacing(6),
                )
                .padding(12)
                .width(Length::Fill)
                .height(Length::Fill)
                .style(card_style)
                .into()
            }
            ImageCompareMode::DiffHeatmap => container(
                column![
                    text("Difference heat-map (blue = identical, yellow/red = different)").size(13),
                    match st.handle_diff.as_ref() {
                        Some(h) => Element::from(
                            img_widget(h.clone())
                                .width(Length::Fill)
                                .height(Length::Fill)
                        ),
                        None => text("Diff heat-map unavailable").into(),
                    },
                ]
                .spacing(6),
            )
            .padding(12)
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
            text(format!(
                "A: {}  {}×{}",
                format_bytes(st.file_a.size),
                st.file_a.meta.width.unwrap_or(0),
                st.file_a.meta.height.unwrap_or(0)
            ))
            .size(12),
            text(format!(
                "B: {}  {}×{}",
                format_bytes(st.file_b.size),
                st.file_b.meta.width.unwrap_or(0),
                st.file_b.meta.height.unwrap_or(0)
            ))
            .size(12),
            text(format!(
                "pHash dist: {}",
                st.score
                    .phash_distance
                    .map(|d| d.to_string())
                    .unwrap_or_else(|| "—".to_string())
            ))
            .size(12),
            text(format!(
                "SSIM: {}",
                ssim_val
                    .map(|v| format!("{v:.4}"))
                    .unwrap_or_else(|| "—".to_string())
            ))
            .size(12),
            text(format!(
                "RMSE: {}",
                rmse_val
                    .map(|v| format!("{v:.4}"))
                    .unwrap_or_else(|| "—".to_string())
            ))
            .size(12),
        ]
        .spacing(18),
    )
    .padding(10)
    .width(Length::Fill)
    .style(card_style);

    column![header, toolbar, canvas_area, metrics]
        .spacing(10)
        .padding(16)
        .height(Length::Fill)
        .into()
}

fn img_panel<'a>(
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
        None => text("Preview unavailable").into(),
    };
    container(
        column![
            row![
                text(file_name(&file.path)).size(13).width(Length::Fill),
                button(text("Delete")).on_press_maybe((remaining_copies >= 1).then(|| {
                    Message::RequestDelete {
                        file_id: file.id,
                        group_id: Some(group_id),
                        path: file.path.clone(),
                        size: file.size,
                        remaining_copies,
                    }
                })),
            ]
            .align_y(Alignment::Center),
            container(img_el)
                .center_x(Length::Fill)
                .center_y(Length::Fill)
                .height(Length::Fill),
            text(&file.path).size(10),
        ]
        .spacing(6),
    )
    .padding(10)
    .width(Length::Fill)
    .height(Length::Fill)
    .style(card_style)
    .into()
}

fn mode_btn<'a>(
    active: ImageCompareMode,
    val: ImageCompareMode,
    label: &'a str,
) -> Element<'a, Message> {
    button(text(if active == val {
        format!("[{label}]")
    } else {
        label.to_string()
    }))
    .on_press(Message::SetImageCompareMode(val))
    .into()
}
