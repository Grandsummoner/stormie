//! The Digitakt-style sequencer (docs/shokado/digi.md). No hardware access, so all of it
//! is tested on the PC. Nothing in the firmware uses it yet.

pub mod grid;
pub mod locks;
pub mod midi_out;
pub mod runs;
