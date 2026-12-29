pub mod user {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(table_name = "users")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
        pub email: String,
        pub name: String,
        pub pronouns: String,
        pub bio: String,
        pub banner: String,
        pub password_hash: Option<String>,
        #[sea_orm(unique)]
        pub google_sub: Option<String>,
        pub avatar_url: Option<String>,
        pub created_at: DateTimeUtc,
        /// `google` or `discord`: the account the photo follows; `gif` for
        /// a GIF from Klipy; `upload` for a photo the person sent; `none`
        /// after they removed it (see `avatar.rs`).
        pub avatar_source: Option<String>,
        /// Still frame of a GIF avatar (reduced motion).
        pub avatar_still: Option<String>,
        /// A GIF from Klipy shown as the banner, and its still frame.
        pub banner_gif: Option<String>,
        pub banner_still: Option<String>,
        /// Interface language (`pt-BR`, `en` or `es`), or null to follow
        /// the operating system.
        pub language: Option<String>,
        /// Granted by an admin (see `plans.rs`); active while `pro_until`
        /// is null or in the future.
        pub pro: bool,
        pub pro_until: Option<DateTimeUtc>,
        /// Whether the profile shows the Pro badge while the plan is active.
        pub show_pro_badge: bool,
        /// When the Pro plan was granted; null without Pro.
        pub pro_since: Option<DateTimeUtc>,
        /// Where the badge shows (`profile`, `messages`, `members`).
        pub pro_badge_in: Vec<String>,
        /// `beta` or `admin`: how the Pro plan was granted; null without it.
        pub pro_source: Option<String>,
        /// The admin's note about the grant; only the admin tab shows it.
        pub pro_reason: Option<String>,
        /// The version of the terms the person accepted (see `terms.rs`).
        pub terms_version: Option<String>,
        pub terms_accepted_at: Option<DateTimeUtc>,
        /// Suspended by an admin (see `reports.rs`): no session is valid.
        pub suspended_at: Option<DateTimeUtc>,
        /// Closed the explanation of the table mode for good.
        pub table_tip_hidden: bool,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod session {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(table_name = "sessions")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub token_hash: String,
        pub user_id: Uuid,
        pub expires_at: DateTimeUtc,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod server {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(table_name = "servers")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
        pub name: String,
        pub owner_id: Uuid,
        pub created_at: DateTimeUtc,
        /// Imported from Discord; otherwise initials are shown.
        pub icon_url: Option<String>,
        pub description: String,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod member {
    use sea_orm::entity::prelude::*;

    /// The owner is `servers.owner_id`; roles are in `member_roles`.
    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(table_name = "members")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub server_id: Uuid,
        #[sea_orm(primary_key, auto_increment = false)]
        pub user_id: Uuid,
        pub joined_at: DateTimeUtc,
        /// Silenced in the server's voice rooms by the moderation.
        pub voice_muted: bool,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod role {
    use sea_orm::entity::prelude::*;

    /// A server role. The one whose id is the server's is @everyone.
    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(table_name = "roles")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
        pub server_id: Uuid,
        pub name: String,
        /// `0xRRGGBB`, or none for the default name color.
        pub color: Option<i32>,
        /// Higher is above in the hierarchy; @everyone is 0.
        pub position: i32,
        pub permissions: i64,
        pub created_at: DateTimeUtc,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod member_role {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(table_name = "member_roles")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub server_id: Uuid,
        #[sea_orm(primary_key, auto_increment = false)]
        pub user_id: Uuid,
        #[sea_orm(primary_key, auto_increment = false)]
        pub role_id: Uuid,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod ban {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(table_name = "bans")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub server_id: Uuid,
        #[sea_orm(primary_key, auto_increment = false)]
        pub user_id: Uuid,
        pub banned_by: Option<Uuid>,
        pub reason: String,
        pub created_at: DateTimeUtc,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod invite {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(table_name = "invites")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub code: Uuid,
        pub server_id: Uuid,
        pub created_by: Uuid,
        pub created_at: DateTimeUtc,
        /// Null when the invite never expires.
        pub expires_at: Option<DateTimeUtc>,
        /// Null when anyone may join with it.
        pub max_uses: Option<i32>,
        /// How many people joined with it.
        pub uses: i32,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod channel {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, Debug, PartialEq, DeriveEntityModel, serde::Serialize, serde::Deserialize)]
    #[sea_orm(table_name = "channels")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
        /// Absent on direct message conversations (`kind == "dm"`).
        pub server_id: Option<Uuid>,
        pub name: String,
        #[sea_orm(column_name = "type")]
        pub kind: String,
        /// Null once whoever made it deleted their account.
        pub created_by: Option<Uuid>,
        pub created_at: DateTimeUtc,
        /// `local`, or `discord` for a read-only mirror of a Discord channel.
        pub source: String,
        /// Seen only by the owner and the roles and members in
        /// `channel_roles` and `channel_members` (see `privacy.rs`).
        pub private: bool,
        /// Its category (see `categories.rs`). Neither this nor the position
        /// goes in the realtime state, whose format they would change.
        #[serde(skip)]
        pub category_id: Option<Uuid>,
        /// Its place in the category; null comes last, oldest first.
        #[serde(skip)]
        pub position: Option<i32>,
        /// Voice rooms: people sit at tables (see `realtime/tables.rs`). In the
        /// realtime state it goes apart, with who turned it on.
        #[serde(skip)]
        pub table_mode: bool,
        #[serde(skip)]
        pub table_mode_by: Option<Uuid>,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod channel_role {
    use sea_orm::entity::prelude::*;

    /// A role whose members see a private channel.
    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(table_name = "channel_roles")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub channel_id: Uuid,
        #[sea_orm(primary_key, auto_increment = false)]
        pub role_id: Uuid,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod channel_member {
    use sea_orm::entity::prelude::*;

    /// A member who sees a private channel whatever their roles.
    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(table_name = "channel_members")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub channel_id: Uuid,
        pub server_id: Uuid,
        #[sea_orm(primary_key, auto_increment = false)]
        pub user_id: Uuid,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod category {
    use sea_orm::entity::prelude::*;

    /// A group of a server's channels (see `categories.rs`).
    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(table_name = "channel_categories")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
        pub server_id: Uuid,
        pub name: String,
        /// Lower comes first.
        pub position: i32,
        /// Seen only by the owner and the roles and members in
        /// `category_roles` and `category_members`.
        pub private: bool,
        pub created_at: DateTimeUtc,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod category_role {
    use sea_orm::entity::prelude::*;

    /// A role whose members see a private category.
    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(table_name = "category_roles")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub category_id: Uuid,
        #[sea_orm(primary_key, auto_increment = false)]
        pub role_id: Uuid,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod category_member {
    use sea_orm::entity::prelude::*;

    /// A member who sees a private category whatever their roles.
    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(table_name = "category_members")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub category_id: Uuid,
        pub server_id: Uuid,
        #[sea_orm(primary_key, auto_increment = false)]
        pub user_id: Uuid,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod category_collapse {
    use sea_orm::entity::prelude::*;

    /// A category someone keeps closed in their channel list.
    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(table_name = "category_collapses")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub user_id: Uuid,
        #[sea_orm(primary_key, auto_increment = false)]
        pub category_id: Uuid,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod channel_mute {
    use sea_orm::entity::prelude::*;

    /// A channel someone silenced; `until` null lasts until they undo it.
    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(table_name = "channel_mutes")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub user_id: Uuid,
        #[sea_orm(primary_key, auto_increment = false)]
        pub channel_id: Uuid,
        pub until: Option<DateTimeUtc>,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod push_device {
    use sea_orm::entity::prelude::*;

    /// A phone that gets push notifications, tied to the session that
    /// registered it (see `push.rs`).
    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(table_name = "push_devices")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub token: String,
        pub user_id: Uuid,
        pub session_hash: String,
        pub environment: String,
        pub updated_at: DateTimeUtc,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod dm_channel {
    use sea_orm::entity::prelude::*;

    /// The two people of a direct message conversation, with `user_a < user_b`.
    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(table_name = "dm_channels")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub channel_id: Uuid,
        pub user_a: Uuid,
        pub user_b: Uuid,
    }
    impl Model {
        /// The person on the other side of the conversation.
        pub fn other(&self, user: Uuid) -> Uuid {
            if self.user_a == user {
                self.user_b
            } else {
                self.user_a
            }
        }
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod message {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(table_name = "messages")]
    pub struct Model {
        #[sea_orm(primary_key)]
        pub id: i64,
        pub channel_id: Uuid,
        /// Absent on messages imported from Discord.
        pub author_id: Option<Uuid>,
        pub client_id: Uuid,
        pub content: String,
        pub created_at: DateTimeUtc,
        pub discord_id: Option<String>,
        pub discord_author: Option<Json>,
        pub attachments: Json,
        /// When the author last changed the text.
        pub edited_at: Option<DateTimeUtc>,
        /// The message this one answers, in the same channel.
        pub reply_to: Option<i64>,
        /// When the message was pinned to its channel.
        pub pinned_at: Option<DateTimeUtc>,
        pub pinned_by: Option<Uuid>,
        /// `text` for what people write; `member_left` for the notice posted
        /// when the author leaves the server.
        pub kind: String,
        /// Removed by the moderation (see `messages::moderate`): `message` or
        /// `media`, what it was. The content is then only a notice.
        pub moderated: Option<String>,
        /// The link shown as a preview; null when there is none, or the
        /// author sent the message without it.
        pub link_url: Option<String>,
        /// Null while the preview is not ready.
        pub link_preview_id: Option<Uuid>,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

/// What a forwarded message carries (see `forward`).
pub mod forwarded_message {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(table_name = "forwarded_messages")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub message_id: i64,
        /// The first message of the chain; null once it is deleted.
        pub source_message_id: Option<i64>,
        pub source_channel_id: Option<Uuid>,
        /// It came from a direct conversation.
        pub direct: bool,
        /// Who wrote the original; both null once the account is deleted.
        pub author_id: Option<Uuid>,
        pub discord_author: Option<Json>,
        /// The original text when it was forwarded.
        pub content: String,
        pub attachments: Json,
        pub sent_at: DateTimeUtc,
        /// How the message's own text ends: what was forwarded, in plain text.
        pub fallback: String,
        /// What the moderation removed (`message` or `media`), if it did.
        pub moderated: Option<String>,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

/// What a site said about a link (see `link_preview`).
pub mod link_preview {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(table_name = "link_previews")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
        /// Without the `#part`.
        pub url: String,
        /// A `LinkPreview`, as the apps get it.
        pub data: Json,
        /// Files of the images in `data`, erased with the preview.
        pub image_id: Option<Uuid>,
        pub icon_id: Option<Uuid>,
        pub fetched_at: DateTimeUtc,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod reaction {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(table_name = "message_reactions")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub message_id: i64,
        #[sea_orm(primary_key, auto_increment = false)]
        pub emoji: String,
        #[sea_orm(primary_key, auto_increment = false)]
        pub user_id: Uuid,
        pub created_at: DateTimeUtc,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod file {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(table_name = "files")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
        pub name: String,
        pub content_type: String,
        pub size: i64,
        pub created_at: DateTimeUtc,
        /// Who sent it; null for media copied from Discord.
        pub owner_id: Option<Uuid>,
        /// `local` or `s3`.
        pub storage: String,
        pub width: Option<i32>,
        pub height: Option<i32>,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

/// An account that signs in with Apple (see `apple.rs`).
pub mod apple_account {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(table_name = "apple_accounts")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub user_id: Uuid,
        /// The person's id at Apple, for our developer team.
        #[sea_orm(unique)]
        pub sub: String,
        /// Encrypted; revokes the access when the account is deleted.
        pub refresh_token: String,
        pub linked_at: DateTimeUtc,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod discord_account {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(table_name = "discord_accounts")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub user_id: Uuid,
        #[sea_orm(unique)]
        pub discord_id: String,
        pub username: String,
        pub display_name: Option<String>,
        pub avatar_url: Option<String>,
        pub share_activity: bool,
        pub linked_at: DateTimeUtc,
        pub access_token: Option<String>,
        pub refresh_token: Option<String>,
        pub token_expires_at: Option<DateTimeUtc>,
        /// When the user answered what the integration may use; until then
        /// the app asks them.
        pub consent_at: Option<DateTimeUtc>,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod discord_guild {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(table_name = "discord_guilds")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub server_id: Uuid,
        #[sea_orm(primary_key, auto_increment = false)]
        pub guild_id: String,
        pub name: String,
        pub icon_url: Option<String>,
        /// Null once whoever linked it deleted their account.
        pub linked_by: Option<Uuid>,
        pub linked_at: DateTimeUtc,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod discord_import {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(table_name = "discord_imports")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub channel_id: Uuid,
        pub server_id: Uuid,
        pub guild_id: String,
        pub discord_channel_id: String,
        pub discord_channel_name: String,
        pub phase: String,
        pub status: String,
        pub cursor: Option<String>,
        pub imported: i64,
        pub error: Option<String>,
        pub retry_at: Option<DateTimeUtc>,
        pub created_by: Option<Uuid>,
        pub created_at: DateTimeUtc,
        pub synced_at: Option<DateTimeUtc>,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}
