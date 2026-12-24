//! Core library: places several video recordings on one shared timeline.

pub mod case;
pub mod correlate;
pub mod drift;
pub mod envelope;
pub mod error;
pub mod export;
pub mod fingerprint;
pub mod media;
pub mod pdf;
pub mod pipeline;
pub mod playback;
pub mod review;
pub mod sync;
pub mod transcript;
pub mod versioned;
pub mod wav;

pub use error::{Error, Result};

/// Analysis sample rate in Hz.
pub const SR: u32 = 16_000;

/// Envelope hop in samples (10 ms at [`SR`]).
pub const HOP: usize = 160;
