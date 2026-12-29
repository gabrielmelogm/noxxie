use sea_orm_migration::prelude::*;

pub(super) struct TableMode;

impl MigrationName for TableMode {
    fn name(&self) -> &str {
        "m20261229_000040_table_mode"
    }
}

#[async_trait::async_trait]
impl MigrationTrait for TableMode {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // Table mode of a voice room (see `realtime/tables.rs`) and who turned
        // it on. `table_tip_hidden`: the person closed the explanation shown
        // over the tables, on every device. The version still running during
        // the deploy ignores the three columns.
        manager
            .get_connection()
            .execute_unprepared(
                r#"
            ALTER TABLE channels
                ADD COLUMN table_mode boolean NOT NULL DEFAULT false,
                ADD COLUMN table_mode_by uuid REFERENCES users(id) ON DELETE SET NULL;
            CREATE INDEX channels_table_mode_by ON channels(table_mode_by)
                WHERE table_mode_by IS NOT NULL;
            ALTER TABLE users ADD COLUMN table_tip_hidden boolean NOT NULL DEFAULT false;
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
            ALTER TABLE channels DROP COLUMN table_mode, DROP COLUMN table_mode_by;
            ALTER TABLE users DROP COLUMN table_tip_hidden;
            "#,
            )
            .await?;
        Ok(())
    }
}
