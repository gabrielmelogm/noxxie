use sea_orm_migration::prelude::*;

pub(super) struct TermsAcceptance;

impl MigrationName for TermsAcceptance {
    fn name(&self) -> &str {
        "m20261222_000032_terms_acceptance"
    }
}

#[async_trait::async_trait]
impl MigrationTrait for TermsAcceptance {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // The version of the terms each account accepted, and when (see
        // `terms.rs`). Nullable: the version still running during the deploy
        // never writes them.
        manager
            .get_connection()
            .execute_unprepared(
                r#"
            ALTER TABLE users
                ADD COLUMN terms_version varchar(10),
                ADD COLUMN terms_accepted_at timestamptz;
            "#,
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "ALTER TABLE users DROP COLUMN terms_version, DROP COLUMN terms_accepted_at;",
            )
            .await?;
        Ok(())
    }
}
