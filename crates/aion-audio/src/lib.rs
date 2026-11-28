//! Host-testable audio DSP and Intel HDA support.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod dsp;
pub mod hda;
