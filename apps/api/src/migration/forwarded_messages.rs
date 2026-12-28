use sea_orm_migration::prelude::*;

pub(super) struct ForwardedMessages;

impl MigrationName for ForwardedMessages {
    fn name(&self) -> &str {
        "m20261228_000039_forwarded_messages"
    }
}

#[async_trait::async_trait]
impl MigrationTrait for ForwardedMessages {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // What a forwarded message carries (see `forward`). The message itself
        // is an ordinary row of `messages`, whose text already says it was
        // forwarded: the version still running during the deploy, and older
        // apps, show it without knowing this table. A source that is gone
        // (null) means its files may no longer be shown.
        manager
            .get_connection()
            .execute_unprepared(
                r#"
            CREATE TABLE forwarded_messages (
                message_id bigint PRIMARY KEY REFERENCES messages(id) ON DELETE CASCADE,
                source_message_id bigint REFERENCES messages(id) ON DELETE SET NULL,
                source_channel_id uuid REFERENCES channels(id) ON DELETE SET NULL,
                direct boolean NOT NULL,
                author_id uuid REFERENCES users(id) ON DELETE SET NULL,
                discord_author jsonb,
                content text NOT NULL CHECK (length(content) <= 4000),
                attachments jsonb NOT NULL DEFAULT '[]',
                sent_at timestamptz NOT NULL,
                fallback text NOT NULL CHECK (length(fallback) <= 4000),
                moderated text
            );
            CREATE INDEX forwarded_messages_source ON forwarded_messages(source_message_id);
            CREATE INDEX forwarded_messages_channel ON forwarded_messages(source_channel_id);
            CREATE INDEX forwarded_messages_author ON forwarded_messages(author_id);
            "#,
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("DROP TABLE forwarded_messages;")
            .await?;
        Ok(())
    }
}
