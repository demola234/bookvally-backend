//! Who may see a user's profile-level data, shared by every feature.

use uuid::Uuid;

use crate::Db;

/// Whether `viewer` may see `owner`: always themselves; `public` to anyone;
/// `friends` (the default) to accepted friends; `private` to nobody else;
/// never across a block or for an inactive account. A missing user is "not
/// visible", so callers can return the same 404 for hidden and missing.
pub async fn can_view_user(db: &Db, viewer: Uuid, owner: Uuid) -> anyhow::Result<bool> {
    Ok(sqlx::query_scalar(
        r#"
        SELECT EXISTS (
            SELECT 1
            FROM users u
            LEFT JOIN user_profiles p ON p.user_id = u.id
            WHERE u.id = $2
              AND u.status = 'active'
              AND NOT EXISTS (
                  SELECT 1 FROM friendships f
                  WHERE f.status = 'blocked'
                    AND ((f.requester_id = $1 AND f.addressee_id = $2)
                      OR (f.requester_id = $2 AND f.addressee_id = $1))
              )
              AND (
                  u.id = $1
                  OR COALESCE(p.visibility::text, 'friends') = 'public'
                  OR (COALESCE(p.visibility::text, 'friends') = 'friends' AND EXISTS (
                      SELECT 1 FROM friendships f
                      WHERE f.status = 'accepted'
                        AND ((f.requester_id = $1 AND f.addressee_id = $2)
                          OR (f.requester_id = $2 AND f.addressee_id = $1))
                  ))
              )
        )
        "#,
    )
    .bind(viewer)
    .bind(owner)
    .fetch_one(&mut *db.conn().await?)
    .await?)
}
