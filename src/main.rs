#![allow(dead_code)]

mod config;
mod format;
mod message;
mod metrics;
mod ui;

use tracing_subscriber as _;

fn main() -> cosmic::iced::Result {
    Ok(())
}
