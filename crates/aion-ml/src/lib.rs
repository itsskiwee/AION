//! no_std-friendly tensor and offline command recognition primitives.
#![cfg_attr(not(test), no_std)]
extern crate alloc;

pub mod keywords;
pub mod templates;
pub mod tensor;
