use sea_orm_migration::prelude::*;

pub(super) struct Blocks;

impl MigrationName for Blocks {
    fn name(&self) -> &str {
        "m20261222_000031_blocks"
    }
}

#[async_trait::async_trait]
impl MigrationTrait for Blocks {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // Who blocked whom (see `blocks.rs`). A new table: the version still
        // running during the deploy never reads it.
        manager
            .get_connection()
            .execute_unprepared(
                r#"
            CREATE TABLE blocks (
                blocker_id uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                blocked_id uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                created_at timestamptz NOT NULL DEFAULT now(),
                PRIMARY KEY (blocker_id, blocked_id),
                CHECK (blocker_id <> blocked_id)
            );
            CREATE INDEX blocks_blocked ON blocks(blocked_id);
            "#,
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("DROP TABLE blocks;")
            .await?;
        Ok(())
    }
}
