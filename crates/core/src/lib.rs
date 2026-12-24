//! Platform-independent contracts for Qne. No I/O, no async runtime, no Tauri.

mod id;
pub mod manifest;
pub mod module_state;
mod unique_keys;

pub use id::{ContributionId, IdError, ModuleId};
