pub mod classifier;
pub mod exports;
pub mod fetcher;
pub mod models;
pub mod parser;

pub const PARSER_VERSION: &str = "linktree-parser/1.0.0";
pub const RESEARCH_SCHEMA_VERSION: u32 = 1;

pub use fetcher::{LinktreeFetcher, LinktreeMetricsSnapshot};
pub use models::{
    compute_snapshot_diff, LinktreeExtractionStatus, LinktreeLinkRecord, LinktreeProfileSnapshot,
    PlatformConfidence,
};
