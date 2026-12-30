//! Git: ported from src/main/git, one module at a time.

pub mod branch_flows;
pub mod branches;
pub mod code;
pub mod commit;
pub mod conflicts;
pub mod errors;
pub mod first_publish;
pub mod history;
pub mod history_actions;
pub mod parsers;
pub mod partial_patch;
pub mod pull;
pub mod push;
pub mod push_rules;
pub mod remote_ops;
pub mod remote_url;
pub mod runner;
pub mod service;
pub mod staging;
pub mod transplant;
pub mod worktrees;
