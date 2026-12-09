//! Reactions in a call: an emoji over one's own tile for a few seconds,
//! some of them with an animation (hearts, confetti, fire, applause).
//!
//! Only the fixed set of [`Reaction`]s travels, never free text, and only to
//! the people in the same room. Nothing is stored: whoever joins later
//! doesn't see the reactions before them.

use super::*;

/// The same account reacts again only after this; the apps wait as long.
pub(crate) const REACTION_INTERVAL: std::time::Duration = std::time::Duration::from_secs(1);

/// What someone may react with in a call.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Reaction {
    ThumbsUp,
    Heart,
    Laugh,
    Party,
    Clap,
    Fire,
    Wow,
    Sad,
}

impl Hub {
    /// Shows this connection's reaction to everyone in its room (itself
    /// included, so every device of the call agrees). Returns false when the
    /// account reacted just now: the reaction is dropped.
    pub(super) fn react(&self, id: Uuid, reaction: Reaction) -> ApiResult<bool> {
        let clients = self.clients.lock().unwrap();
        let client = clients.get(&id);
        let Some((user, voice)) = client.and_then(|c| Some((c.user.id, c.voice.as_ref()?))) else {
            return Err(ApiError::bad("Entre numa sala de voz para reagir."));
        };
        let now = Instant::now();
        {
            let mut reacted = self.reacted.lock().unwrap();
            if reacted
                .get(&user)
                .is_some_and(|last| now.duration_since(*last) < REACTION_INTERVAL)
            {
                return Ok(false);
            }
            if reacted.len() > 1024 {
                reacted.retain(|_, last| now.duration_since(*last) < REACTION_INTERVAL);
            }
            reacted.insert(user, now);
        }
        let recipients = clients
            .iter()
            .filter(|(_, c)| c.voice.as_ref().is_some_and(|v| v.channel == voice.channel))
            .map(|(id, _)| *id)
            .collect();
        self.emit(
            recipients,
            json!({
                "type": "voice.reaction", "channelId": voice.channel, "peerId": id,
                "userId": user, "reaction": reaction
            }),
            false,
        );
        Ok(true)
    }
}
