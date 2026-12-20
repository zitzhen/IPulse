//! Core DDNS engine, cross-platform IP discovery, network watcher, Cloudflare provider, and webhooks.

pub mod config;
pub mod engine;
pub mod error;
pub mod history;
pub mod ip;
pub mod paths;
pub mod provider;
pub mod watcher;
pub mod webhook;

pub const APP_NAME: &str = "IPulse";
