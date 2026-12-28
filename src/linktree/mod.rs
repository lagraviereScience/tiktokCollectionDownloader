pub mod classifier;
pub mod exports;
pub mod fetcher;
pub mod models;
pub mod parser;

pub const PARSER_VERSION: &str = "linktree-parser/1.1.0";
pub const CLASSIFIER_VERSION: &str = "linktree-classifier/2.0.0";
pub const RESEARCH_SCHEMA_VERSION: u32 = 2;

pub use fetcher::LinktreeFetcher;
pub use models::{
    canonicalize_linktree_key, compute_snapshot_diff, pseudonymize_snapshot,
    LinktreeExtractionStatus, LinktreeLinkRecord, LinktreeProfileSnapshot, PlatformConfidence,
};
