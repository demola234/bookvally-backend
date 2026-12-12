//! In-app notifications: the inbox, per-category preferences, quiet hours,
//! and push delivery.
//!
//! Every notification goes through [`application::notify::notify`], which
//! stores the inbox row and queues a push command (`notification.command`)
//! through the outbox in the caller's transaction. The push dispatcher
//! consumes those commands and talks to FCM.

pub mod adapters;
pub mod application;
pub mod commands;
pub mod consumers;
pub mod domain;
pub mod http;
pub mod jobs;
pub mod wiring;
