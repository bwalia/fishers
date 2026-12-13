//! Application services shared by HTTP routes, agent apply, and jobs.
//!
//! Keeps the LLM and UI on the same write paths — the model never owns data.

pub mod agent_apply;
pub mod autopick;
pub mod billing;
pub mod club_briefing;
pub mod motm;
pub mod platform_bus;
pub mod play_cricket;
pub mod ollama;
pub mod storage;
pub mod apple;
pub mod google;
pub mod sports;
pub mod payout_crypto;
pub mod pay_links;
pub mod vault;
