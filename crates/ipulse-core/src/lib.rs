//! Core DDNS engine, cross-platform IP discovery, network watcher, Cloudflare provider, and webhooks.

pub mod config;
pub mod error;
pub mod ip;
pub mod paths;
pub mod provider;
pub mod watcher;

pub const APP_NAME: &str = "IPulse";
