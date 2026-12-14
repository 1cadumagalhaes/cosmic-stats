//! Shared modules for the COSMIC applet and the Omarchy sampler helper.
//!
//! The frozen contracts live in `config`, `format`, `message` and `metrics`;
//! [`sampler_json`] maps a [`metrics::types::MetricsSnapshot`] to the JSON
//! contract consumed by the Omarchy/Quickshell plugin.

pub mod config;
pub mod format;
pub mod message;
pub mod metrics;
pub mod sampler_json;
