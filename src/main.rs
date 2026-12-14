#![allow(dead_code)]

mod config;
mod format;
mod message;
mod metrics;

use libc as _;
use nvml_wrapper as _;
use tracing_subscriber as _;

fn main() -> cosmic::iced::Result {
    Ok(())
}
