use sea_orm_migration::prelude::*;

pub(super) struct ServerModeration;

impl MigrationName for ServerModeration {
    fn name(&self) -> &str {
        "m20261228_000038_server_moderation"
    }
}

#[async_trait::async_trait]
impl MigrationTrait for ServerModeration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // Each server's word filter and its timeouts (see `moderation.rs`).
        // Only new tables: the version still running during the deploy never
        // reads them.
        manager
            .get_connection()
            .execute_unprepared(
                r#"
            CREATE TABLE server_filters (
                server_id uuid PRIMARY KEY REFERENCES servers(id) ON DELETE CASCADE,
                enabled boolean NOT NULL DEFAULT true,
                words text[] NOT NULL DEFAULT '{}',
                links text[] NOT NULL DEFAULT '{}',
                updated_at timestamptz NOT NULL DEFAULT now()
            );
            CREATE TABLE server_filter_roles (
                server_id uuid NOT NULL REFERENCES servers(id) ON DELETE CASCADE,
                role_id uuid NOT NULL REFERENCES roles(id) ON DELETE CASCADE,
                PRIMARY KEY (server_id, role_id)
            );
            CREATE INDEX server_filter_roles_role ON server_filter_roles(role_id);
            CREATE TABLE server_filter_channels (
                server_id uuid NOT NULL REFERENCES servers(id) ON DELETE CASCADE,
                channel_id uuid NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
                PRIMARY KEY (server_id, channel_id)
            );
            CREATE INDEX server_filter_channels_channel ON server_filter_channels(channel_id);

            CREATE TABLE server_timeouts (
                id uuid PRIMARY KEY,
                server_id uuid NOT NULL REFERENCES servers(id) ON DELETE CASCADE,
                user_id uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                created_by uuid REFERENCES users(id) ON DELETE SET NULL,
                reason text NOT NULL,
                duration_seconds integer NOT NULL CHECK (duration_seconds > 0),
                created_at timestamptz NOT NULL DEFAULT now(),
                expires_at timestamptz NOT NULL,
                -- Set when it ends early, or when a new one follows one that
                -- ran out: until then, `expires_at` alone says it is over.
                ended_at timestamptz,
                ended_by uuid REFERENCES users(id) ON DELETE SET NULL
            );
            CREATE UNIQUE INDEX server_timeouts_open
                ON server_timeouts(server_id, user_id) WHERE ended_at IS NULL;
            CREATE INDEX server_timeouts_history ON server_timeouts(server_id, created_at DESC);
            CREATE INDEX server_timeouts_user ON server_timeouts(user_id);
            CREATE INDEX server_timeouts_created_by ON server_timeouts(created_by);
            CREATE INDEX server_timeouts_ended_by ON server_timeouts(ended_by);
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
            DROP TABLE server_timeouts;
            DROP TABLE server_filter_channels;
            DROP TABLE server_filter_roles;
            DROP TABLE server_filters;
            "#,
            )
            .await?;
        Ok(())
    }
}
