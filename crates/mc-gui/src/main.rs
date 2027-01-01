#![forbid(unsafe_code)]
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod fmt;
mod theme;
mod views;

use app::MediaCompareApp;
use iced::{Size, window};

fn main() -> iced::Result {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    iced::application(
        MediaCompareApp::title,
        MediaCompareApp::update,
        MediaCompareApp::view,
    )
    .subscription(MediaCompareApp::subscription)
    .theme(MediaCompareApp::theme)
    .window(window::Settings {
        size: Size::new(1280.0, 820.0),
        min_size: Some(Size::new(900.0, 600.0)),
        ..Default::default()
    })
    .run_with(MediaCompareApp::new)
}
