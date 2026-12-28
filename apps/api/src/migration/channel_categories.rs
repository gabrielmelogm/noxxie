use sea_orm_migration::prelude::*;

pub(super) struct ChannelCategories;

impl MigrationName for ChannelCategories {
    fn name(&self) -> &str {
        "m20261228_000037_channel_categories"
    }
}

#[async_trait::async_trait]
impl MigrationTrait for ChannelCategories {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // Categories of a server's channels (see `categories.rs`). The two new
        // columns of `channels` are nullable: the version still running during
        // the deploy ignores them and keeps creating channels without them. A
        // channel without a position comes after the ones that have it, in
        // order of creation, so existing channels stay as they are.
        //
        // `category_roles` and `category_members` are who sees a private
        // category; its channels keep their own copy (`channel_roles`,
        // `channel_members`), the only one that decides who sees a channel.
        // `category_collapses` are the categories each person keeps closed.
        manager
            .get_connection()
            .execute_unprepared(
                r#"
            CREATE TABLE channel_categories (
                id uuid PRIMARY KEY,
                server_id uuid NOT NULL REFERENCES servers(id) ON DELETE CASCADE,
                name text NOT NULL,
                position integer NOT NULL,
                private boolean NOT NULL DEFAULT false,
                created_at timestamptz NOT NULL DEFAULT now()
            );
            CREATE INDEX channel_categories_server ON channel_categories(server_id);
            CREATE TABLE category_roles (
                category_id uuid NOT NULL REFERENCES channel_categories(id) ON DELETE CASCADE,
                role_id uuid NOT NULL REFERENCES roles(id) ON DELETE CASCADE,
                PRIMARY KEY (category_id, role_id)
            );
            CREATE INDEX category_roles_role ON category_roles(role_id);
            CREATE TABLE category_members (
                category_id uuid NOT NULL REFERENCES channel_categories(id) ON DELETE CASCADE,
                server_id uuid NOT NULL,
                user_id uuid NOT NULL,
                PRIMARY KEY (category_id, user_id),
                FOREIGN KEY (server_id, user_id)
                    REFERENCES members(server_id, user_id) ON DELETE CASCADE
            );
            CREATE INDEX category_members_member ON category_members(server_id, user_id);
            CREATE TABLE category_collapses (
                user_id uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                category_id uuid NOT NULL REFERENCES channel_categories(id) ON DELETE CASCADE,
                PRIMARY KEY (user_id, category_id)
            );
            CREATE INDEX category_collapses_category ON category_collapses(category_id);
            ALTER TABLE channels
                ADD COLUMN category_id uuid REFERENCES channel_categories(id) ON DELETE SET NULL,
                ADD COLUMN position integer;
            CREATE INDEX channels_category ON channels(category_id) WHERE category_id IS NOT NULL;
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
            ALTER TABLE channels DROP COLUMN category_id, DROP COLUMN position;
            DROP TABLE category_collapses, category_members, category_roles, channel_categories;
            "#,
            )
            .await?;
        Ok(())
    }
}
