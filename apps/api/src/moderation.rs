//! What a server's own moderation refuses: the words and links it doesn't
//! want ([`filter`]) and people in a timeout ([`timeouts`]).
//!
//! It adds to the general filter (`content_filter.rs`), which holds for
//! everyone and can't be turned off. Direct conversations are not affected.

use super::*;
use sea_orm::ConnectionTrait;

pub(crate) mod filter;
mod matcher;
pub(crate) mod timeouts;

/// Refuses writing or reacting in a server channel: during a timeout, or when
/// `text` (empty for a reaction or a message with only files) has something
/// the server's filter blocks. The one check every way of writing goes through.
pub(crate) async fn refuse_in(
    db: &impl ConnectionTrait,
    channel: &channel::Model,
    user: Uuid,
    text: &str,
) -> ApiResult<()> {
    let Some(server) = channel.server_id else {
        return Ok(());
    };
    timeouts::refuse(db, server, user).await?;
    filter::refuse(db, server, channel.id, user, text).await
}
