//! Cosmic Stats — a system monitor applet for the COSMIC panel.
//!
//! The frozen contracts live in `config`, `format`, `message` and `metrics`;
//! the collectors fill [`metrics::MetricsSnapshot`], the widgets in `ui` render
//! it, and [`app::CosmicStatsApp`] owns the tick loop that connects the two.

mod app;
mod ui;

pub use cosmic_stats::{config, format, message, metrics};

fn main() -> cosmic::iced::Result {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("COSMIC_STATS_LOG")
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .with_writer(std::io::stderr)
        .init();

    cosmic::applet::run::<app::CosmicStatsApp>(())
}
