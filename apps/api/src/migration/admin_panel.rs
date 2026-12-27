use sea_orm_migration::prelude::*;

pub(super) struct AdminPanel;

impl MigrationName for AdminPanel {
    fn name(&self) -> &str {
        "m20261227_000031_admin_panel"
    }
}

#[async_trait::async_trait]
impl MigrationTrait for AdminPanel {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // `messages.moderated`: a message the moderation removed stays as a
        // notice (`message` or `media`, what it was). `users.pro_reason`: the
        // admin's note about a Pro grant. `reports.banned_servers`: how many
        // servers the answer banned the person from. Nullable or with a
        // default: the version still running during the deploy ignores them.
        manager
            .get_connection()
            .execute_unprepared(
                r#"
            ALTER TABLE messages ADD COLUMN moderated varchar(8);
            ALTER TABLE users ADD COLUMN pro_reason varchar(200);
            ALTER TABLE reports ADD COLUMN banned_servers integer NOT NULL DEFAULT 0;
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
            ALTER TABLE reports DROP COLUMN banned_servers;
            ALTER TABLE users DROP COLUMN pro_reason;
            ALTER TABLE messages DROP COLUMN moderated;
            "#,
            )
            .await?;
        Ok(())
    }
}
