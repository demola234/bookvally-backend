use chrono::{DateTime, NaiveTime, Utc};
use serde::{Deserialize, Deserializer, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::domain::{
    Category, CategoryPreference, Notification, NotificationKind, NotificationSettings, QuietHours,
};

pub const DEFAULT_PAGE_SIZE: i64 = 20;
pub const MAX_PAGE_SIZE: i64 = 100;

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
pub struct ListNotificationsQuery {
    /// Page size, 1–100 (default 20).
    pub limit: Option<i64>,
    /// `nextCursor` from the previous page; omit for the newest page.
    pub cursor: Option<String>,
    /// Only notifications not yet read.
    pub unread_only: Option<bool>,
    /// Only this category.
    #[param(inline)]
    pub category: Option<Category>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
pub struct LegacyNotificationsQuery {
    pub unread_only: Option<bool>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
pub struct ReadAllQuery {
    /// Only notifications created at or before this time (default: now). Pass
    /// the newest `createdAt` the user saw, so ones arriving meanwhile stay unread.
    pub before: Option<DateTime<Utc>>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
pub struct SeenQuery {
    /// Only notifications created at or before this time (default: now).
    pub up_to: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct NotificationResponse {
    pub id: Uuid,
    /// e.g. `friend_request`, `achievement_unlocked`; decides `payload`'s shape.
    pub kind: String,
    #[schema(inline)]
    pub category: Option<Category>,
    /// The most recent actor.
    pub actor_id: Option<Uuid>,
    /// Everyone who triggered it, newest first. Several when grouped, e.g.
    /// "Ada and 2 others finished Dune".
    pub actor_ids: Vec<Uuid>,
    /// `actorIds.length`, for "and N others".
    pub actor_count: usize,
    pub book_id: Option<Uuid>,
    /// Polymorphic extra data — shape varies by notification kind.
    /// Intentionally untyped; use `kind` to determine the expected structure.
    #[schema(value_type = Object, additional_properties = true, nullable = true)]
    pub payload: Option<serde_json::Value>,
    pub read_at: Option<DateTime<Utc>>,
    /// Set once the inbox was opened with this notification in it (badge cleared).
    pub seen_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

impl From<Notification> for NotificationResponse {
    fn from(n: Notification) -> Self {
        Self {
            id: n.id,
            category: NotificationKind::parse(&n.kind).map(NotificationKind::category),
            kind: n.kind,
            actor_id: n.actor_id,
            actor_count: n.actor_ids.len(),
            actor_ids: n.actor_ids,
            book_id: n.book_id,
            payload: n.payload,
            read_at: n.read_at,
            seen_at: n.seen_at,
            created_at: n.created_at,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct NotificationPageResponse {
    pub items: Vec<NotificationResponse>,
    /// Pass as `cursor` for the next (older) page; null on the last page.
    pub next_cursor: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UnreadCountResponse {
    /// Not yet opened.
    pub unread: i64,
    /// Not yet seen in the inbox: use this for the app-icon/bell badge.
    pub unseen: i64,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct QuietHoursDto {
    /// Local time `HH:MM`; pushes stop at this time.
    #[schema(example = "22:00")]
    pub start: String,
    /// Local time `HH:MM`; pushes resume at this time. May be before `start`
    /// (the window wraps midnight).
    #[schema(example = "07:00")]
    pub end: String,
}

impl From<QuietHours> for QuietHoursDto {
    fn from(q: QuietHours) -> Self {
        Self {
            start: q.start.format("%H:%M").to_string(),
            end: q.end.format("%H:%M").to_string(),
        }
    }
}

impl QuietHoursDto {
    pub fn parse(&self) -> Result<QuietHours, String> {
        let time = |s: &str| {
            NaiveTime::parse_from_str(s, "%H:%M")
                .map_err(|_| format!("invalid time {s:?}, use HH:MM"))
        };
        QuietHours::new(time(&self.start)?, time(&self.end)?)
            .ok_or_else(|| "quiet hours start and end must differ".to_string())
    }
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CategoryPreferenceResponse {
    #[schema(inline)]
    pub category: Category,
    /// Shown in the inbox.
    pub in_app: bool,
    /// Sent as a push to the user's devices.
    pub push: bool,
}

impl From<CategoryPreference> for CategoryPreferenceResponse {
    fn from(p: CategoryPreference) -> Self {
        Self {
            category: p.category,
            in_app: p.in_app,
            push: p.push,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PreferencesResponse {
    /// Every category, defaults included.
    pub categories: Vec<CategoryPreferenceResponse>,
    /// No pushes in this daily window (the user's timezone). Null when unset.
    pub quiet_hours: Option<QuietHoursDto>,
}

impl From<NotificationSettings> for PreferencesResponse {
    fn from(s: NotificationSettings) -> Self {
        Self {
            categories: s.categories.into_iter().map(Into::into).collect(),
            quiet_hours: s.quiet_hours.map(Into::into),
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CategoryPreferenceUpdate {
    #[schema(inline)]
    pub category: Category,
    /// Omit to leave unchanged.
    pub in_app: Option<bool>,
    /// Omit to leave unchanged.
    pub push: Option<bool>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpdatePreferencesRequest {
    /// Only the categories to change.
    #[serde(default)]
    pub categories: Vec<CategoryPreferenceUpdate>,
    /// Omit to leave unchanged; `null` turns quiet hours off.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<QuietHoursDto>)]
    pub quiet_hours: Option<Option<QuietHoursDto>>,
}

/// Tells an absent field (`None`) from an explicit `null` (`Some(None)`).
fn present<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn req(v: serde_json::Value) -> UpdatePreferencesRequest {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn quiet_hours_absent_null_and_set_differ() {
        assert!(req(json!({})).quiet_hours.is_none());
        assert!(matches!(
            req(json!({ "quietHours": null })).quiet_hours,
            Some(None)
        ));
        assert!(matches!(
            req(json!({ "quietHours": { "start": "22:00", "end": "07:00" } })).quiet_hours,
            Some(Some(_))
        ));
    }

    #[test]
    fn categories_parse_snake_case() {
        let r = req(json!({ "categories": [{ "category": "social", "push": false }] }));
        assert_eq!(r.categories[0].category, Category::Social);
        assert_eq!(r.categories[0].push, Some(false));
        assert_eq!(r.categories[0].in_app, None);
    }

    #[test]
    fn quiet_hours_validation() {
        let dto = |s: &str, e: &str| QuietHoursDto {
            start: s.into(),
            end: e.into(),
        };
        assert!(dto("22:00", "07:00").parse().is_ok());
        assert!(dto("09:00", "09:00").parse().is_err());
        assert!(dto("25:00", "07:00").parse().is_err());
        assert!(dto("10pm", "07:00").parse().is_err());
    }
}
