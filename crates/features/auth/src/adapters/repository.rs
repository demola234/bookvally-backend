use crate::application::ports::{AuthRepository, DeletedAccount};
use crate::domain::{Device, Session};
use async_trait::async_trait;
use kernel::UserId;
use persistence::{Db, PgPool};
use uuid::Uuid;

#[derive(Clone)]
pub struct PgAuthRepository {
    db: Db,
}

impl PgAuthRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { db: pool.into() }
    }

    /// Repository bound to a handle, e.g. a transaction.
    pub fn with_db(db: Db) -> Self {
        Self { db }
    }
}

#[async_trait]
impl AuthRepository for PgAuthRepository {
    async fn find_user_by_oauth(
        &self,
        provider: &str,
        provider_account_id: &str,
    ) -> anyhow::Result<Option<(UserId, String)>> {
        let row = sqlx::query_as::<_, (Uuid, String)>(
            r#"SELECT u.id, u.handle
               FROM oauth_accounts oa
               JOIN users u ON u.id = oa.user_id
               WHERE oa.provider = $1::oauth_provider AND oa.provider_account_id = $2"#,
        )
        .bind(provider)
        .bind(provider_account_id)
        .fetch_optional(&mut *self.db.conn().await?)
        .await?;

        Ok(row.map(|(id, handle)| (UserId::from(id), handle)))
    }

    async fn upsert_oauth_user(
        &self,
        provider: &str,
        provider_account_id: &str,
        email: Option<&str>,
        handle: &str,
    ) -> anyhow::Result<Option<UserId>> {
        let user_id = sqlx::query_scalar::<_, Uuid>(
            r#"WITH ins_user AS (
                   INSERT INTO users (handle)
                   VALUES ($1)
                   ON CONFLICT (handle) DO NOTHING
                   RETURNING id
               ), ins_oauth AS (
                   INSERT INTO oauth_accounts (user_id, provider, provider_account_id, email)
                   SELECT id, $2::oauth_provider, $3, $4 FROM ins_user
                   ON CONFLICT (provider, provider_account_id)
                   DO UPDATE SET email = EXCLUDED.email
                   RETURNING user_id
               )
               SELECT user_id FROM ins_oauth"#,
        )
        .bind(handle)
        .bind(provider)
        .bind(provider_account_id)
        .bind(email)
        .fetch_optional(&mut *self.db.conn().await?)
        .await?;

        Ok(user_id.map(UserId::from))
    }

    async fn create_session(&self, session: &Session) -> anyhow::Result<()> {
        sqlx::query(
            r#"INSERT INTO sessions (id, user_id, device_id, refresh_token_hash, ip_address, user_agent, expires_at, handle)
               VALUES ($1, $2, $3, $4, $5, $6, $7, $8)"#,
        )
            .bind(session.id)
            .bind(*session.user_id.as_uuid())
            .bind(session.device_id)
            .bind(&session.refresh_token_hash)
            .bind(&session.ip_address)
            .bind(&session.user_agent)
            .bind(session.expires_at)
            .bind(&session.handle)
            .execute(&mut *self.db.conn().await?)
            .await?;

        Ok(())
    }

    async fn find_session_by_token_hash(&self, hash: &str) -> anyhow::Result<Option<Session>> {
        let row = sqlx::query_as::<_, Session>(
            r#"SELECT * FROM sessions WHERE refresh_token_hash = $1 AND revoked_at IS NULL"#,
        )
        .bind(hash)
        .fetch_optional(&mut *self.db.conn().await?)
        .await?;

        Ok(row)
    }

    async fn revoke_session(&self, session_id: Uuid) -> anyhow::Result<bool> {
        let result = sqlx::query(
            r#"UPDATE sessions SET revoked_at = now() WHERE id = $1 AND revoked_at IS NULL"#,
        )
        .bind(session_id)
        .execute(&mut *self.db.conn().await?)
        .await?;

        Ok(result.rows_affected() == 1)
    }

    async fn find_any_session_by_token_hash(&self, hash: &str) -> anyhow::Result<Option<Session>> {
        Ok(
            sqlx::query_as::<_, Session>("SELECT * FROM sessions WHERE refresh_token_hash = $1")
                .bind(hash)
                .fetch_optional(&mut *self.db.conn().await?)
                .await?,
        )
    }

    async fn find_session(&self, id: Uuid) -> anyhow::Result<Option<Session>> {
        Ok(
            sqlx::query_as::<_, Session>("SELECT * FROM sessions WHERE id = $1")
                .bind(id)
                .fetch_optional(&mut *self.db.conn().await?)
                .await?,
        )
    }

    async fn rotate_session(&self, session_id: Uuid, new_id: Uuid) -> anyhow::Result<bool> {
        let result = sqlx::query(
            "UPDATE sessions SET revoked_at = now(), replaced_by = $2
             WHERE id = $1 AND revoked_at IS NULL",
        )
        .bind(session_id)
        .bind(new_id)
        .execute(&mut *self.db.conn().await?)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    async fn revoke_all_user_sessions(&self, user_id: UserId) -> anyhow::Result<()> {
        sqlx::query(r#"UPDATE sessions SET revoked_at = now() WHERE user_id = $1"#)
            .bind(*user_id.as_uuid())
            .execute(&mut *self.db.conn().await?)
            .await?;

        Ok(())
    }

    async fn upsert_device(&self, device: &Device) -> anyhow::Result<Uuid> {
        if let Some(token) = &device.push_token {
            sqlx::query("DELETE FROM devices WHERE push_token = $1 AND user_id <> $2")
                .bind(token)
                .bind(*device.user_id.as_uuid())
                .execute(&mut *self.db.conn().await?)
                .await?;
        }
        let id = sqlx::query_scalar::<_, Uuid>(
            r#"INSERT INTO devices (id, user_id, device_name, platform, push_token, app_version, last_seen_at)
               VALUES ($1, $2, $3, $4::device_platform, $5, $6, COALESCE($7, now()))
               ON CONFLICT (user_id, push_token) DO UPDATE
                   SET device_name = EXCLUDED.device_name,
                       platform    = EXCLUDED.platform,
                       app_version = EXCLUDED.app_version,
                       last_seen_at = now()
               RETURNING id"#,
        )
            .bind(device.id)
            .bind(*device.user_id.as_uuid())
            .bind(&device.device_name)
            .bind(&device.platform)
            .bind(&device.push_token)
            .bind(&device.app_version)
            .bind(device.last_seen_at)
            .fetch_one(&mut *self.db.conn().await?)
            .await?;

        Ok(id)
    }

    async fn delete_device_by_token(
        &self,
        user_id: UserId,
        push_token: &str,
    ) -> anyhow::Result<bool> {
        let result = sqlx::query("DELETE FROM devices WHERE user_id = $1 AND push_token = $2")
            .bind(*user_id.as_uuid())
            .bind(push_token)
            .execute(&mut *self.db.conn().await?)
            .await?;
        Ok(result.rows_affected() > 0)
    }

    async fn delete_account(&self, user_id: UserId) -> anyhow::Result<Option<DeletedAccount>> {
        let user = *user_id.as_uuid();
        let mut conn = self.db.conn().await?;

        let avatar_url: Option<Option<String>> =
            sqlx::query_scalar("SELECT avatar_url FROM users WHERE id = $1 FOR UPDATE")
                .bind(user)
                .fetch_optional(&mut *conn)
                .await?;
        let Some(avatar_url) = avatar_url else {
            return Ok(None);
        };
        let file_keys: Vec<String> = sqlx::query_scalar(
            "SELECT storage_key FROM book_files WHERE user_id = $1 AND storage_key IS NOT NULL",
        )
        .bind(user)
        .fetch_all(&mut *conn)
        .await?;
        // Every import creates its own book, so these are the user's uploads.
        let imported_books: Vec<Uuid> = sqlx::query_scalar(
            "SELECT DISTINCT book_id FROM book_files WHERE user_id = $1 AND book_id IS NOT NULL",
        )
        .bind(user)
        .fetch_all(&mut *conn)
        .await?;

        sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(user)
            .execute(&mut *conn)
            .await?;
        // Kept if another user somehow shelved or imported the same book.
        sqlx::query(
            "DELETE FROM books b
             WHERE b.id = ANY($1) AND NOT b.is_public_domain
               AND NOT EXISTS (SELECT 1 FROM library_items li WHERE li.book_id = b.id)
               AND NOT EXISTS (SELECT 1 FROM book_files bf WHERE bf.book_id = b.id)",
        )
        .bind(&imported_books)
        .execute(&mut *conn)
        .await?;

        Ok(Some(DeletedAccount {
            file_keys,
            avatar_url,
        }))
    }
}
