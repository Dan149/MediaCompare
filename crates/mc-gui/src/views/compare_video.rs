use iced::widget::canvas::{self, Canvas, Frame, Geometry, Path};
use iced::widget::{Space, button, column, container, image as img_widget, row, slider, text};
use iced::{Alignment, Color, Element, Length, Point, Rectangle, Renderer, Size, Theme};
use mc_core::{GroupId, MediaFile, PairScore, VideoSample};

use crate::app::Message;
use crate::fmt::{file_name, format_bytes, format_duration_ms, parent_dir_display};
use crate::theme::{
    AMBER, CRIMSON_HOVER, EMERALD, ROSE_ACCENT, badge_style, banner_error_style, card_style,
    colors, crimson_slider, danger_outline_button, ghost_button, muted_text_style,
    pill_muted_style, secondary_button, subtle_text_style,
};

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
        theme: &Theme,
        bounds: Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<Geometry<Renderer>> {
        let c = colors(theme);
        let mut frame = Frame::new(renderer, bounds.size());
        frame.fill_rectangle(Point::ORIGIN, bounds.size(), c.chart_bg);

        // Subtle horizontal guide lines.
        for frac in [0.25f32, 0.5, 0.75] {
            let y = bounds.height * frac;
            let guide = Path::line(Point::new(0.0, y), Point::new(bounds.width, y));
            frame.stroke(
                &guide,
                canvas::Stroke::default()
                    .with_width(1.0)
                    .with_color(Color::from_rgba(c.border.r, c.border.g, c.border.b, 0.6)),
            );
        }

        if self.distances.is_empty() {
            return vec![frame.into_geometry()];
        }
        let n = self.distances.len();
        let bar_w = (bounds.width / n as f32).max(3.0);
        for (i, &d) in self.distances.iter().enumerate() {
            let sim = (1.0 - (d as f32 / 32.0)).clamp(0.08, 1.0);
            let h = sim * (bounds.height - 10.0);
            let color = if d <= 8 {
                EMERALD
            } else if d <= 14 {
                AMBER
            } else {
                CRIMSON_HOVER
            };
            frame.fill_rectangle(
                Point::new(i as f32 * bar_w + 1.5, bounds.height - h - 3.0),
                Size::new((bar_w - 3.0).max(1.5), h),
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
            canvas::Stroke::default().with_width(2.0).with_color(c.text),
        );
        vec![frame.into_geometry()]
    }
}

pub fn view<'a>(st: &'a VideoCompareState) -> Element<'a, Message> {
    let header = row![
        button(text("← Back to Results").size(13))
            .on_press(Message::CloseCompare)
            .padding([7, 14])
            .style(secondary_button),
        text(format!(
            "Video Comparison  ·  Pair {} of {}",
            st.pair_index + 1,
            st.pair_count.max(1)
        ))
        .size(18),
        container(text(format!("{}% match", st.score.confidence)).size(11))
            .padding([2, 8])
            .style(|_| badge_style(ROSE_ACCENT)),
        container(text("Video frames only · Audio ignored").size(10))
            .padding([2, 8])
            .style(pill_muted_style),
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

    let frames_area: Element<'a, Message> = if let Some(err) = &st.error {
        container(
            column![
                text(format!("Could not extract video frames: {err}")).size(14),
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
                "Copy A",
                &st.file_a,
                st.frame_a.as_ref(),
                st.loading,
                st.group_id,
                st.remaining_copies
            ),
            frame_panel(
                "Copy B",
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

    let timeline_card = container(
        column![
            row![
                text(format!(
                    "Position: {} / {}",
                    format_duration_ms(t_a),
                    format_duration_ms(t_b)
                ))
                .size(12)
                .style(muted_text_style),
                slider(0.0..=1.0, st.timeline_pos, Message::VideoTimelineChanged)
                    .step(0.01_f32)
                    .on_release(Message::VideoTimelineRelease)
                    .width(Length::Fill)
                    .style(crimson_slider),
                button(text("Most Similar").size(12))
                    .on_press_maybe(st.most_similar_pos().map(Message::VideoTimelineCommit))
                    .padding([5, 12])
                    .style(secondary_button),
                button(text("Least Similar").size(12))
                    .on_press_maybe(st.least_similar_pos().map(Message::VideoTimelineCommit))
                    .padding([5, 12])
                    .style(secondary_button),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            text("Frame similarity across timeline (green = strong match, amber = moderate, red = different)")
                .size(11)
                .style(subtle_text_style),
            Canvas::new(SimilarityChart {
                distances: &st.sample_distances,
                active_pos: st.timeline_pos,
            })
            .width(Length::Fill)
            .height(Length::Fixed(74.0)),
        ]
        .spacing(8),
    )
    .padding(12)
    .width(Length::Fill)
    .style(card_style);

    let meta_diff = container(
        row![
            meta_row("Copy A", &st.file_a, dur_a),
            Space::with_width(Length::Fill),
            meta_row("Copy B", &st.file_b, dur_b),
        ]
        .spacing(16)
        .align_y(Alignment::Center),
    )
    .padding([10, 14])
    .width(Length::Fill)
    .style(card_style);

    column![header, frames_area, timeline_card, meta_diff]
        .spacing(12)
        .padding(18)
        .height(Length::Fill)
        .into()
}

fn meta_row<'a>(label: &'a str, file: &'a MediaFile, dur_ms: u64) -> Element<'a, Message> {
    row![
        container(text(label).size(10))
            .padding([2, 7])
            .style(pill_muted_style),
        text(format!(
            "{}  ·  {}×{}  ·  {}  ·  {:.1} fps  ·  {}",
            format_bytes(file.size),
            file.meta.width.unwrap_or(0),
            file.meta.height.unwrap_or(0),
            format_duration_ms(dur_ms),
            file.meta.fps.unwrap_or(0.0),
            file.meta.codec.as_deref().unwrap_or("—"),
        ))
        .size(12)
        .style(muted_text_style),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}

fn frame_panel<'a>(
    label: &'a str,
    file: &'a MediaFile,
    handle: Option<&'a img_widget::Handle>,
    loading: bool,
    group_id: GroupId,
    remaining_copies: usize,
) -> Element<'a, Message> {
    let body: Element<'a, Message> = if loading {
        text("Extracting frame…")
            .size(13)
            .style(muted_text_style)
            .into()
    } else if let Some(h) = handle {
        img_widget(h.clone())
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    } else {
        text("Frame unavailable")
            .size(13)
            .style(muted_text_style)
            .into()
    };

    container(
        column![
            row![
                container(text(label).size(10))
                    .padding([2, 7])
                    .style(pill_muted_style),
                text(file_name(&file.path)).size(13).width(Length::Fill),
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
            container(body)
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
