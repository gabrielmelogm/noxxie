use sea_orm_migration::prelude::*;

pub(super) struct AvatarUpload;

impl MigrationName for AvatarUpload {
    fn name(&self) -> &str {
        "m20261227_000035_avatar_upload"
    }
}

#[async_trait::async_trait]
impl MigrationTrait for AvatarUpload {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // `upload`: a photo the person sent, one of their files. `none`: they
        // removed their photo, and signing in must not bring one back (see
        // `avatar.rs`). Only accepts more values, so the version still running
        // during the deploy is not affected.
        manager
            .get_connection()
            .execute_unprepared(
                r#"
            ALTER TABLE users
                DROP CONSTRAINT IF EXISTS users_avatar_source_check,
                ADD CONSTRAINT users_avatar_source_check
                    CHECK (avatar_source IN ('google', 'discord', 'gif', 'upload', 'none'));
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
            UPDATE users SET avatar_url = NULL, avatar_source = NULL
                WHERE avatar_source IN ('upload', 'none');
            ALTER TABLE users
                DROP CONSTRAINT IF EXISTS users_avatar_source_check,
                ADD CONSTRAINT users_avatar_source_check
                    CHECK (avatar_source IN ('google', 'discord', 'gif'));
            "#,
            )
            .await?;
        Ok(())
    }
}
