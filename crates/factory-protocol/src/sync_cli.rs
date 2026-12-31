//! A project-scoped live tail. Cursors refer to delivery order, not device clocks.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CliPage {
    pub cursor: u64,
    pub truncated: bool,
    pub lines: Vec<CliLine>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CliLine {
    pub source: String,
    pub text: String,
    pub at_ms: u64,
}

#[derive(Serialize, Deserialize)]
pub struct Batch {
    pub name: String,
    pub lines: Vec<String>,
}

pub const BATCH_SIZE: usize = 64;

pub use CliLine as Line;
pub use CliPage as Page;
