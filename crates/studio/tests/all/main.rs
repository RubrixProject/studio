//! Studio as a whole, without a window: the same events as from a person, the same picture, and what gets to the disk.
//!
//! WARP draws, so every computer can run these. Those in modules `gpu` need a graphics card, and those in `slow` start
//! games.
#![allow(clippy::unwrap_used)]

mod bay;
mod hands;
mod pictures;
mod playing;
mod pointing;
mod program;
mod stage;
