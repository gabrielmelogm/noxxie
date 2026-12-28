use sea_orm_migration::prelude::*;

pub(super) struct LinkPreviews;

impl MigrationName for LinkPreviews {
    fn name(&self) -> &str {
        "m20261228_000036_link_previews"
    }
}

#[async_trait::async_trait]
impl MigrationTrait for LinkPreviews {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // Previews of the links sent in messages (see `link_preview`). A
        // message with `link_url` and no preview is still waiting for it. The
        // images are rows of `files` without an owner, erased by the worker
        // with the preview. A new table and nullable columns: the version
        // still running during the deploy never reads them.
        manager
            .get_connection()
            .execute_unprepared(
                r#"
            CREATE TABLE link_previews (
                id uuid PRIMARY KEY,
                url text NOT NULL CHECK (length(url) <= 2048),
                data jsonb NOT NULL,
                image_id uuid,
                icon_id uuid,
                fetched_at timestamptz NOT NULL DEFAULT now()
            );
            CREATE INDEX link_previews_url ON link_previews(url, fetched_at);
            CREATE INDEX link_previews_fetched ON link_previews(fetched_at);
            ALTER TABLE messages
                ADD COLUMN link_url text,
                ADD COLUMN link_preview_id uuid REFERENCES link_previews(id) ON DELETE SET NULL;
            CREATE INDEX messages_link_preview ON messages(link_preview_id)
                WHERE link_preview_id IS NOT NULL;
            "#,
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                r#"
            ALTER TABLE messages DROP COLUMN link_preview_id, DROP COLUMN link_url;
            DROP TABLE link_previews;
            "#,
            )
            .await?;
        Ok(())
    }
}
