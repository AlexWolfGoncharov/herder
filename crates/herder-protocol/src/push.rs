//! Push notifications: a hub tells a person's devices, through the Apple Push Notification
//! service (APNs), when a session needs them or answered them.
//!
//! An app registers its device with each hub it is signed in to, with
//! [`CommandBody::RegisterPush`](crate::CommandBody::RegisterPush), and stops with
//! [`CommandBody::UnregisterPush`](crate::CommandBody::UnregisterPush). The registration goes
//! with the paired device: revoking the device drops it, and so does APNs saying the token is
//! no longer valid. Only a hub pushes; it holds the APNs key, and no client or host ever does.
//!
//! The hub pushes for a top-level session, not a bot's or a child's, once each time it turns
//! to needing its user, or ends a turn a user's prompt started. A notification carries:
//! - `aps.alert.title`, the session's title; `aps.alert.body`, the question or approval, or
//!   the start of the reply, as plain text;
//! - `aps.category` [`PUSH_CATEGORY`], whose actions the app registers: a text reply, sent to
//!   the session as a prompt, and opening the session;
//! - `aps.thread-id` and the `apns-collapse-id`, the session id, so a session's notifications
//!   group together and a newer one replaces an older one;
//! - [`PUSH_HOST_KEY`] and [`PUSH_SESSION_KEY`] at the top level: the host the session runs
//!   on and the session, so the app can route a reply.
//!
//! It never carries a secret, or any provider's login.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The notification category of a hub's pushes, `aps.category`.
pub const PUSH_CATEGORY: &str = "SESSION_REPLY";

/// The key of a push's custom data holding the id of the host the session runs on.
pub const PUSH_HOST_KEY: &str = "host_id";

/// The key of a push's custom data holding the session id.
pub const PUSH_SESSION_KEY: &str = "session_id";

/// Where a hub sends a device's push notifications, given with `register_push`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PushRegistration {
    /// The device token APNs gave the app, as hex.
    pub token: String,
    /// The APNs environment the token belongs to.
    pub environment: PushEnvironment,
    /// The app's bundle id, which its notifications are addressed to (`apns-topic`).
    pub topic: String,
}

/// An APNs environment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PushEnvironment {
    /// `api.push.apple.com`: App Store and TestFlight builds.
    Production,
    /// `api.sandbox.push.apple.com`: builds signed for development.
    Sandbox,
}
