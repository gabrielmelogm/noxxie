use sea_orm_migration::prelude::*;

pub(super) struct AppleAccounts;

impl MigrationName for AppleAccounts {
    fn name(&self) -> &str {
        "m20261222_000033_apple_accounts"
    }
}

#[async_trait::async_trait]
impl MigrationTrait for AppleAccounts {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // Accounts that sign in with Apple (see `apple.rs`). The refresh
        // token is encrypted and only serves to revoke the access when the
        // account is deleted. A new table: the version still running during
        // the deploy never reads it.
        manager
            .get_connection()
            .execute_unprepared(
                r#"
            CREATE TABLE apple_accounts (
                user_id uuid PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
                sub varchar(255) NOT NULL UNIQUE,
                refresh_token text NOT NULL,
                linked_at timestamptz NOT NULL DEFAULT now()
            );
            "#,
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("DROP TABLE apple_accounts;")
            .await?;
        Ok(())
    }
}
