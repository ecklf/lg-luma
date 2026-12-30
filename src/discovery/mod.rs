//! Unified content discovery: normalized providers, playback app declarations,
//! launch adapters and resolver.
pub mod adapters;
pub mod home;
pub mod model;
pub mod playback;
pub mod resolver;

pub const VISIBLE_CARDS: usize = 5;

#[cfg(test)]
mod tests;
