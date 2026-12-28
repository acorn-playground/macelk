//! Random numbers, for the odd one the core wants (a disc's ID), without a crate.

use std::hash::{BuildHasher, RandomState};

pub fn random_u16() -> u16 {
    RandomState::new().hash_one(0) as u16
}
