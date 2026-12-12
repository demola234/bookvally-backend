use async_trait::async_trait;
use chrono::{DateTime, Utc};
use persistence::{Db, PgPool};
use serde_json::Value;
use uuid::Uuid;

use crate::application::ports::SocialRepository;
use crate::domain::{
    FriendProfile, Friendship, FriendshipStatus, Invite, InviteChannel, Notification, Relationship,
    UserCard,
};

#[derive(Clone)]
pub struct PgSocialRepository {
    db: Db,
}

impl PgSocialRepository {
    pub fn new(db: PgPool) -> Self {
        Self { db: db.into() }
    }

    /// Repository bound to a handle, e.g. a transaction.
    pub fn with_db(db: Db) -> Self {
        Self { db }
    }
}

#[derive(sqlx::FromRow)]
struct FriendshipRow {
    id: Uuid,
    requester_id: Uuid,
    addressee_id: Uuid,
    status: String,
    context: Option<String>,
    created_at: DateTime<Utc>,
    responded_at: Option<DateTime<Utc>>,
}

impl TryFrom<FriendshipRow> for Friendship {
    type Error = anyhow::Error;
    fn try_from(r: FriendshipRow) -> Result<Self, Self::Error> {
        Ok(Self {
            id: r.id,
            requester_id: r.requester_id,
            addressee_id: r.addressee_id,
            status: FriendshipStatus::try_from(r.status).map_err(|e| anyhow::anyhow!(e))?,
            context: r.context,
            created_at: r.created_at,
            responded_at: r.responded_at,
        })
    }
}

#[derive(sqlx::FromRow)]
struct FriendProfileRow {
    user_id: Uuid,
    display_name: Option<String>,
    avatar_url: Option<String>,
    friendship_id: Uuid,
    status: String,
    created_at: DateTime<Utc>,
}

impl TryFrom<FriendProfileRow> for FriendProfile {
    type Error = anyhow::Error;
    fn try_from(r: FriendProfileRow) -> Result<Self, Self::Error> {
        Ok(Self {
            user_id: r.user_id,
            display_name: r.display_name,
            avatar_url: r.avatar_url,
            friendship_id: r.friendship_id,
            status: FriendshipStatus::try_from(r.status).map_err(|e| anyhow::anyhow!(e))?,
            created_at: r.created_at,
        })
    }
}

#[derive(sqlx::FromRow)]
struct InviteRow {
    id: Uuid,
    inviter_id: Uuid,
    code: String,
    channel: String,
    invited_email: Option<String>,
    accepted_by: Option<Uuid>,
    status: String,
    created_at: DateTime<Utc>,
    accepted_at: Option<DateTime<Utc>>,
}

impl TryFrom<InviteRow> for Invite {
    type Error = anyhow::Error;
    fn try_from(r: InviteRow) -> Result<Self, Self::Error> {
        Ok(Self {
            id: r.id,
            inviter_id: r.inviter_id,
            code: r.code,
            channel: InviteChannel::try_from(r.channel).map_err(|e| anyhow::anyhow!(e))?,
            invited_email: r.invited_email,
            accepted_by: r.accepted_by,
            status: r.status,
            created_at: r.created_at,
            accepted_at: r.accepted_at,
        })
    }
}

#[derive(sqlx::FromRow)]
struct NotificationRow {
    id: Uuid,
    user_id: Uuid,
    kind: String,
    actor_id: Option<Uuid>,
    book_id: Option<Uuid>,
    payload: Option<Value>,
    read_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
}

impl From<NotificationRow> for Notification {
    fn from(r: NotificationRow) -> Self {
        Self {
            id: r.id,
            user_id: r.user_id,
            kind: r.kind,
            actor_id: r.actor_id,
            book_id: r.book_id,
            payload: r.payload,
            read_at: r.read_at,
            created_at: r.created_at,
        }
    }
}

#[async_trait]
impl SocialRepository for PgSocialRepository {
    async fn send_friend_request(
        &self,
        requester_id: Uuid,
        addressee_id: Uuid,
        context: Option<String>,
    ) -> anyhow::Result<Friendship> {
        let row = sqlx::query_as!(
            FriendshipRow,
            r#"
            INSERT INTO friendships (requester_id, addressee_id, context)
            VALUES ($1, $2, $3)
            RETURNING id, requester_id, addressee_id,
                      status::text AS "status!", context,
                      created_at, responded_at
            "#,
            requester_id,
            addressee_id,
            context,
        )
        .fetch_one(&mut *self.db.conn().await?)
        .await?;
        Friendship::try_from(row)
    }

    async fn get_friendship_between(
        &self,
        user_a: Uuid,
        user_b: Uuid,
    ) -> anyhow::Result<Option<Friendship>> {
        let row = sqlx::query_as!(
            FriendshipRow,
            r#"
            SELECT id, requester_id, addressee_id,
                   status::text AS "status!", context,
                   created_at, responded_at
            FROM friendships
            WHERE (requester_id = $1 AND addressee_id = $2)
               OR (requester_id = $2 AND addressee_id = $1)
            LIMIT 1
            "#,
            user_a,
            user_b,
        )
        .fetch_optional(&mut *self.db.conn().await?)
        .await?;
        row.map(Friendship::try_from).transpose()
    }

    async fn find_user_card(&self, viewer: Uuid, handle: &str) -> anyhow::Result<Option<UserCard>> {
        #[derive(sqlx::FromRow)]
        struct Row {
            id: Uuid,
            handle: String,
            display_name: Option<String>,
            avatar_url: Option<String>,
            friendship_id: Option<Uuid>,
            friendship_status: Option<String>,
            requester_id: Option<Uuid>,
        }
        let row: Option<Row> = sqlx::query_as(
            r#"
            SELECT u.id, u.handle, u.display_name, u.avatar_url,
                   f.id AS friendship_id, f.status::text AS friendship_status, f.requester_id
            FROM users u
            LEFT JOIN LATERAL (
                SELECT id, status, requester_id FROM friendships
                WHERE (requester_id = $1 AND addressee_id = u.id)
                   OR (requester_id = u.id AND addressee_id = $1)
                ORDER BY (status = 'accepted') DESC, created_at DESC
                LIMIT 1
            ) f ON true
            WHERE lower(u.handle) = lower($2)
              AND u.status = 'active'
              AND NOT EXISTS (
                  SELECT 1 FROM friendships b
                  WHERE b.status = 'blocked'
                    AND ((b.requester_id = $1 AND b.addressee_id = u.id)
                      OR (b.requester_id = u.id AND b.addressee_id = $1))
              )
            "#,
        )
        .bind(viewer)
        .bind(handle)
        .fetch_optional(&mut *self.db.conn().await?)
        .await?;

        Ok(row.map(|r| {
            let (relationship, friendship_id) =
                match (r.friendship_status.as_deref(), r.requester_id) {
                    _ if r.id == viewer => (Relationship::SelfUser, None),
                    (Some("accepted"), _) => (Relationship::Friends, r.friendship_id),
                    (Some("pending"), Some(req)) if req == viewer => {
                        (Relationship::Outgoing, r.friendship_id)
                    }
                    (Some("pending"), Some(_)) => (Relationship::Incoming, r.friendship_id),
                    _ => (Relationship::None, None),
                };
            UserCard {
                user_id: r.id,
                handle: r.handle,
                display_name: r.display_name,
                avatar_url: r.avatar_url,
                relationship,
                friendship_id,
            }
        }))
    }

    async fn get_friendship(&self, friendship_id: Uuid) -> anyhow::Result<Option<Friendship>> {
        let row: Option<FriendshipRow> = sqlx::query_as(
            "SELECT id, requester_id, addressee_id, status::text AS status, context,
                    created_at, responded_at
             FROM friendships WHERE id = $1",
        )
        .bind(friendship_id)
        .fetch_optional(&mut *self.db.conn().await?)
        .await?;
        row.map(Friendship::try_from).transpose()
    }

    async fn respond_to_friend_request(
        &self,
        friendship_id: Uuid,
        addressee_id: Uuid,
        status: FriendshipStatus,
    ) -> anyhow::Result<Option<Friendship>> {
        let row: Option<FriendshipRow> = sqlx::query_as(
            "UPDATE friendships
             SET status = $3::friendship_status, responded_at = now()
             WHERE id = $1 AND addressee_id = $2 AND status = 'pending'
             RETURNING id, requester_id, addressee_id, status::text AS status, context,
                       created_at, responded_at",
        )
        .bind(friendship_id)
        .bind(addressee_id)
        .bind(status.as_str())
        .fetch_optional(&mut *self.db.conn().await?)
        .await?;
        row.map(Friendship::try_from).transpose()
    }

    async fn list_friends(&self, user_id: Uuid) -> anyhow::Result<Vec<FriendProfile>> {
        let rows = sqlx::query_as!(
            FriendProfileRow,
            r#"
            SELECT
                u.id           AS user_id,
                u.display_name AS display_name,
                u.avatar_url   AS avatar_url,
                f.id           AS friendship_id,
                f.status::text AS "status!",
                f.created_at   AS created_at
            FROM friendships f
            JOIN users u ON u.id = CASE
                WHEN f.requester_id = $1 THEN f.addressee_id
                ELSE f.requester_id
            END
            WHERE (f.requester_id = $1 OR f.addressee_id = $1)
              AND f.status = 'accepted'
            ORDER BY u.display_name
            "#,
            user_id,
        )
        .fetch_all(&mut *self.db.conn().await?)
        .await?;
        rows.into_iter()
            .map(FriendProfile::try_from)
            .collect::<Result<Vec<_>, _>>()
    }

    async fn list_pending_requests(&self, user_id: Uuid) -> anyhow::Result<Vec<FriendProfile>> {
        let rows = sqlx::query_as!(
            FriendProfileRow,
            r#"
            SELECT
                u.id           AS user_id,
                u.display_name AS display_name,
                u.avatar_url   AS avatar_url,
                f.id           AS friendship_id,
                f.status::text AS "status!",
                f.created_at   AS created_at
            FROM friendships f
            JOIN users u ON u.id = f.requester_id
            WHERE f.addressee_id = $1 AND f.status = 'pending'
            ORDER BY f.created_at DESC
            "#,
            user_id,
        )
        .fetch_all(&mut *self.db.conn().await?)
        .await?;
        rows.into_iter()
            .map(FriendProfile::try_from)
            .collect::<Result<Vec<_>, _>>()
    }

    async fn remove_friend(&self, friendship_id: Uuid, user_id: Uuid) -> anyhow::Result<bool> {
        let deleted = sqlx::query(
            "DELETE FROM friendships
             WHERE id = $1 AND (requester_id = $2 OR addressee_id = $2)",
        )
        .bind(friendship_id)
        .bind(user_id)
        .execute(&mut *self.db.conn().await?)
        .await?
        .rows_affected();
        Ok(deleted > 0)
    }

    async fn create_invite(
        &self,
        inviter_id: Uuid,
        channel: InviteChannel,
        invited_email: Option<String>,
    ) -> anyhow::Result<Invite> {
        let code = uuid::Uuid::new_v4().to_string().replace('-', "")[..12].to_string();
        let row = sqlx::query_as!(
            InviteRow,
            r#"
            INSERT INTO invites (inviter_id, code, channel, invited_email)
            VALUES ($1, $2, $3::text::invite_channel, $4)
            RETURNING id, inviter_id, code, channel::text AS "channel!",
                      invited_email, accepted_by, status, created_at, accepted_at
            "#,
            inviter_id,
            code,
            channel.as_str(),
            invited_email,
        )
        .fetch_one(&mut *self.db.conn().await?)
        .await?;
        Invite::try_from(row)
    }

    async fn get_invite_by_code(&self, code: &str) -> anyhow::Result<Option<Invite>> {
        let row = sqlx::query_as!(
            InviteRow,
            r#"
            SELECT id, inviter_id, code, channel::text AS "channel!",
                   invited_email, accepted_by, status, created_at, accepted_at
            FROM invites WHERE code = $1
            "#,
            code,
        )
        .fetch_optional(&mut *self.db.conn().await?)
        .await?;
        row.map(Invite::try_from).transpose()
    }

    async fn accept_invite(&self, code: &str, accepted_by: Uuid) -> anyhow::Result<Option<Invite>> {
        let row: Option<InviteRow> = sqlx::query_as(
            "UPDATE invites
             SET accepted_by = $2, status = 'accepted', accepted_at = now()
             WHERE code = $1 AND status = 'pending'
             RETURNING id, inviter_id, code, channel::text AS channel,
                       invited_email, accepted_by, status, created_at, accepted_at",
        )
        .bind(code)
        .bind(accepted_by)
        .fetch_optional(&mut *self.db.conn().await?)
        .await?;
        row.map(Invite::try_from).transpose()
    }

    async fn reopen_friend_request(
        &self,
        friendship_id: Uuid,
        requester_id: Uuid,
        addressee_id: Uuid,
        context: Option<String>,
    ) -> anyhow::Result<Friendship> {
        let row: FriendshipRow = sqlx::query_as(
            "UPDATE friendships SET
                requester_id = $2, addressee_id = $3, context = $4,
                status = 'pending', responded_at = NULL, created_at = now()
             WHERE id = $1
             RETURNING id, requester_id, addressee_id, status::text AS status, context,
                       created_at, responded_at",
        )
        .bind(friendship_id)
        .bind(requester_id)
        .bind(addressee_id)
        .bind(context)
        .fetch_one(&mut *self.db.conn().await?)
        .await?;
        Friendship::try_from(row)
    }

    async fn is_active_user(&self, user_id: Uuid) -> anyhow::Result<bool> {
        Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM users WHERE id = $1 AND status = 'active')",
        )
        .bind(user_id)
        .fetch_one(&mut *self.db.conn().await?)
        .await?)
    }

    async fn create_accepted_friendship(
        &self,
        requester_id: Uuid,
        addressee_id: Uuid,
        context: Option<String>,
    ) -> anyhow::Result<Friendship> {
        let row: FriendshipRow = sqlx::query_as(
            "INSERT INTO friendships (requester_id, addressee_id, context, status, responded_at)
             VALUES ($1, $2, $3, 'accepted', now())
             RETURNING id, requester_id, addressee_id, status::text AS status, context,
                       created_at, responded_at",
        )
        .bind(requester_id)
        .bind(addressee_id)
        .bind(context)
        .fetch_one(&mut *self.db.conn().await?)
        .await?;
        Friendship::try_from(row)
    }

    async fn set_friendship_status(
        &self,
        friendship_id: Uuid,
        status: FriendshipStatus,
    ) -> anyhow::Result<Friendship> {
        let row: FriendshipRow = sqlx::query_as(
            "UPDATE friendships SET status = $2::friendship_status, responded_at = now()
             WHERE id = $1
             RETURNING id, requester_id, addressee_id, status::text AS status, context,
                       created_at, responded_at",
        )
        .bind(friendship_id)
        .bind(status.as_str())
        .fetch_one(&mut *self.db.conn().await?)
        .await?;
        Friendship::try_from(row)
    }

    async fn list_invites(&self, inviter_id: Uuid) -> anyhow::Result<Vec<Invite>> {
        let rows = sqlx::query_as!(
            InviteRow,
            r#"
            SELECT id, inviter_id, code, channel::text AS "channel!",
                   invited_email, accepted_by, status, created_at, accepted_at
            FROM invites WHERE inviter_id = $1
            ORDER BY created_at DESC
            "#,
            inviter_id,
        )
        .fetch_all(&mut *self.db.conn().await?)
        .await?;
        rows.into_iter()
            .map(Invite::try_from)
            .collect::<Result<Vec<_>, _>>()
    }

    async fn list_notifications(
        &self,
        user_id: Uuid,
        unread_only: bool,
    ) -> anyhow::Result<Vec<Notification>> {
        let rows = sqlx::query_as!(
            NotificationRow,
            r#"
            SELECT id, user_id, type::text AS "kind!", actor_id, book_id, payload, read_at, created_at
            FROM notifications
            WHERE user_id = $1 AND ($2 = false OR read_at IS NULL)
            ORDER BY created_at DESC
            LIMIT 50
            "#,
            user_id,
            unread_only,
        )
        .fetch_all(&mut *self.db.conn().await?)
        .await?;
        Ok(rows.into_iter().map(Notification::from).collect())
    }

    async fn mark_notification_read(
        &self,
        notification_id: Uuid,
        user_id: Uuid,
    ) -> anyhow::Result<()> {
        sqlx::query!(
            "UPDATE notifications SET read_at = now() WHERE id = $1 AND user_id = $2 AND read_at IS NULL",
            notification_id,
            user_id,
        )
        .execute(&mut *self.db.conn().await?)
        .await?;
        Ok(())
    }

    async fn mark_all_notifications_read(&self, user_id: Uuid) -> anyhow::Result<()> {
        sqlx::query!(
            "UPDATE notifications SET read_at = now() WHERE user_id = $1 AND read_at IS NULL",
            user_id,
        )
        .execute(&mut *self.db.conn().await?)
        .await?;
        Ok(())
    }

    async fn create_notification(
        &self,
        user_id: Uuid,
        kind: &str,
        actor_id: Option<Uuid>,
        book_id: Option<Uuid>,
        payload: Option<Value>,
    ) -> anyhow::Result<Notification> {
        let row = sqlx::query_as!(
            NotificationRow,
            r#"
            INSERT INTO notifications (user_id, type, actor_id, book_id, payload)
            VALUES ($1, $2::text::notification_type, $3, $4, $5)
            RETURNING id, user_id, type::text AS "kind!", actor_id, book_id, payload, read_at, created_at
            "#,
            user_id,
            kind,
            actor_id,
            book_id,
            payload,
        )
        .fetch_one(&mut *self.db.conn().await?)
        .await?;
        Ok(Notification::from(row))
    }
}
