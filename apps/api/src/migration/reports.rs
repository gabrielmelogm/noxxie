use sea_orm_migration::prelude::*;

pub(super) struct Reports;

impl MigrationName for Reports {
    fn name(&self) -> &str {
        "m20261222_000030_reports"
    }
}

#[async_trait::async_trait]
impl MigrationTrait for Reports {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // Reports of messages and people (see `reports.rs`) and suspended
        // accounts. The message, channel and server have no foreign key: the
        // report outlives them, with a copy of what was reported. A person
        // reports each thing once while it waits for an answer. A new table
        // and a nullable column: the version still running during the deploy
        // never reads them.
        manager
            .get_connection()
            .execute_unprepared(
                r#"
            ALTER TABLE users ADD COLUMN suspended_at timestamptz;
            CREATE TABLE reports (
                id uuid PRIMARY KEY,
                reporter_id uuid REFERENCES users(id) ON DELETE SET NULL,
                reported_id uuid REFERENCES users(id) ON DELETE SET NULL,
                message_id bigint,
                channel_id uuid,
                server_id uuid,
                reason varchar(16) NOT NULL,
                details text NOT NULL DEFAULT '' CHECK (length(details) <= 1000),
                snapshot jsonb NOT NULL,
                created_at timestamptz NOT NULL DEFAULT now(),
                resolved_at timestamptz,
                resolved_by uuid REFERENCES users(id) ON DELETE SET NULL,
                removed boolean NOT NULL DEFAULT false,
                suspended boolean NOT NULL DEFAULT false
            );
            CREATE INDEX reports_created ON reports(created_at);
            CREATE INDEX reports_reported ON reports(reported_id);
            CREATE UNIQUE INDEX reports_open_message ON reports(reporter_id, message_id)
                WHERE resolved_at IS NULL AND message_id IS NOT NULL;
            CREATE UNIQUE INDEX reports_open_user ON reports(reporter_id, reported_id)
                WHERE resolved_at IS NULL AND message_id IS NULL;
            "#,
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("DROP TABLE reports; ALTER TABLE users DROP COLUMN suspended_at;")
            .await?;
        Ok(())
    }
}
