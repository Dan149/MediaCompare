use iced::widget::canvas::{self, Canvas, Frame, Geometry, Path};
use iced::widget::{Space, button, column, container, image as img_widget, row, slider, text};
use iced::{Alignment, Color, Element, Length, Point, Rectangle, Renderer, Size, Theme};
use mc_core::{GroupId, MediaFile, PairScore, VideoSample};

use crate::app::Message;
use crate::fmt::{file_name, format_bytes, format_duration_ms};
use crate::theme::{banner_error_style, card_style};

#[derive(Debug, Clone)]
pub struct VideoCompareState {
    pub group_id: GroupId,
    pub pair_index: usize,
    pub pair_count: usize,
    pub file_a: MediaFile,
    pub file_b: MediaFile,
    pub score: PairScore,
    #[allow(dead_code)]
    pub samples_a: Vec<VideoSample>,
    #[allow(dead_code)]
    pub samples_b: Vec<VideoSample>,
    pub sample_distances: Vec<u32>,
    pub timeline_pos: f32,
    pub loading: bool,
    pub error: Option<String>,
    pub frame_a: Option<img_widget::Handle>,
    pub frame_b: Option<img_widget::Handle>,
    pub remaining_copies: usize,
}

impl VideoCompareState {
    pub fn most_similar_pos(&self) -> Option<f32> {
        let (idx, _) = self
            .sample_distances
            .iter()
            .enumerate()
            .min_by_key(|(_, d)| **d)?;
        let denom = self.sample_distances.len().saturating_sub(1).max(1);
        Some(idx as f32 / denom as f32)
    }

    pub fn least_similar_pos(&self) -> Option<f32> {
        let (idx, _) = self
            .sample_distances
            .iter()
            .enumerate()
            .max_by_key(|(_, d)| **d)?;
        let denom = self.sample_distances.len().saturating_sub(1).max(1);
        Some(idx as f32 / denom as f32)
    }
}

struct SimilarityChart<'a> {
    distances: &'a [u32],
    active_pos: f32,
}

impl canvas::Program<Message> for SimilarityChart<'_> {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<Geometry<Renderer>> {
        let mut frame = Frame::new(renderer, bounds.size());
        frame.fill_rectangle(
            Point::ORIGIN,
            bounds.size(),
            Color::from_rgba(0.1, 0.12, 0.16, 0.6),
        );
        if self.distances.is_empty() {
            return vec![frame.into_geometry()];
        }
        let n = self.distances.len();
        let bar_w = (bounds.width / n as f32).max(2.0);
        for (i, &d) in self.distances.iter().enumerate() {
            let sim = (1.0 - (d as f32 / 32.0)).clamp(0.05, 1.0);
            let h = sim * (bounds.height - 6.0);
            let color = if d <= 8 {
                Color::from_rgb(0.18, 0.72, 0.44)
            } else if d <= 14 {
                Color::from_rgb(0.90, 0.66, 0.16)
            } else {
                Color::from_rgb(0.88, 0.28, 0.28)
            };
            frame.fill_rectangle(
                Point::new(i as f32 * bar_w + 1.0, bounds.height - h - 2.0),
                Size::new((bar_w - 2.0).max(1.0), h),
                color,
            );
        }
        let marker_x = self.active_pos.clamp(0.0, 1.0) * bounds.width;
        let line = Path::line(
            Point::new(marker_x, 0.0),
            Point::new(marker_x, bounds.height),
        );
        frame.stroke(
            &line,
            canvas::Stroke::default()
                .with_width(2.0)
                .with_color(Color::WHITE),
        );
        vec![frame.into_geometry()]
    }
}

pub fn view<'a>(st: &'a VideoCompareState) -> Element<'a, Message> {
    let header = row![
        button(text("← Back")).on_press(Message::CloseCompare),
        text(format!(
            "Video Compare (video-only, audio ignored) — Pair {}/{}  ({}%)",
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

    let frames_area: Element<'a, Message> = if let Some(err) = &st.error {
        container(
            column![
                text(format!("Frame extraction error: {err}")).size(14),
                row![
                    button(text("Rescan A")).on_press(Message::RescanFile(st.file_a.id)),
                    button(text("Rescan B")).on_press(Message::RescanFile(st.file_b.id)),
                ]
                .spacing(8),
            ]
            .spacing(10),
        )
        .padding(20)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(banner_error_style)
        .into()
    } else {
        row![
            frame_panel(
                &st.file_a,
                st.frame_a.as_ref(),
                st.loading,
                st.group_id,
                st.remaining_copies
            ),
            frame_panel(
                &st.file_b,
                st.frame_b.as_ref(),
                st.loading,
                st.group_id,
                st.remaining_copies
            ),
        ]
        .spacing(12)
        .height(Length::Fill)
        .into()
    };

    let dur_a = st.file_a.meta.duration_ms.unwrap_or(0);
    let dur_b = st.file_b.meta.duration_ms.unwrap_or(0);
    let t_a = (dur_a as f32 * st.timeline_pos) as u64;
    let t_b = (dur_b as f32 * st.timeline_pos) as u64;

    let timeline_row = row![
        text(format!(
            "Timeline: {} / {}",
            format_duration_ms(t_a),
            format_duration_ms(t_b)
        ))
        .size(12),
        slider(0.0..=1.0, st.timeline_pos, Message::VideoTimelineChanged)
            .step(0.01_f32)
            .width(Length::Fill),
        button(text("Most similar"))
            .on_press_maybe(st.most_similar_pos().map(Message::VideoTimelineCommit)),
        button(text("Least similar"))
            .on_press_maybe(st.least_similar_pos().map(Message::VideoTimelineCommit)),
        button(text("Load frames")).on_press(Message::VideoTimelineCommit(st.timeline_pos)),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let chart = Canvas::new(SimilarityChart {
        distances: &st.sample_distances,
        active_pos: st.timeline_pos,
    })
    .width(Length::Fill)
    .height(Length::Fixed(72.0));

    let meta_diff = container(
        row![
            text(format!(
                "A: {}  {}×{}  {}  {:.1} fps  {}",
                format_bytes(st.file_a.size),
                st.file_a.meta.width.unwrap_or(0),
                st.file_a.meta.height.unwrap_or(0),
                format_duration_ms(dur_a),
                st.file_a.meta.fps.unwrap_or(0.0),
                st.file_a.meta.codec.as_deref().unwrap_or("—"),
            ))
            .size(12),
            Space::with_width(Length::Fill),
            text(format!(
                "B: {}  {}×{}  {}  {:.1} fps  {}",
                format_bytes(st.file_b.size),
                st.file_b.meta.width.unwrap_or(0),
                st.file_b.meta.height.unwrap_or(0),
                format_duration_ms(dur_b),
                st.file_b.meta.fps.unwrap_or(0.0),
                st.file_b.meta.codec.as_deref().unwrap_or("—"),
            ))
            .size(12),
        ]
        .spacing(12),
    )
    .padding(10)
    .width(Length::Fill)
    .style(card_style);

    column![header, frames_area, timeline_row, chart, meta_diff]
        .spacing(10)
        .padding(16)
        .height(Length::Fill)
        .into()
}

fn frame_panel<'a>(
    file: &'a MediaFile,
    handle: Option<&'a img_widget::Handle>,
    loading: bool,
    group_id: GroupId,
    remaining_copies: usize,
) -> Element<'a, Message> {
    let body: Element<'a, Message> = if loading {
        text("Extracting frame...").size(13).into()
    } else if let Some(h) = handle {
        img_widget(h.clone())
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    } else {
        text("Frame unavailable").size(13).into()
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
            container(body)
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
