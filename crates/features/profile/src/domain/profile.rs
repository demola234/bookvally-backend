use chrono::NaiveDate;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Profile {
    pub user_id: Uuid,
    pub handle: String,
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
    pub bio: Option<String>,
    pub pronouns: Option<String>,
    pub location: Option<String>,
    pub banner_url: Option<String>,
    pub visibility: ProfileVisibility,
    pub favorite_genres: Option<String>,
    pub reading_since: Option<NaiveDate>,
    pub followers_count: i32,
    pub friends_count: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProfileVisibility {
    Public,
    /// Accepted friends only; the database default for new users.
    Friends,
    Private,
}

impl ProfileVisibility {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Public => "public",
            Self::Friends => "friends",
            Self::Private => "private",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "public" => Some(Self::Public),
            "friends" => Some(Self::Friends),
            "private" => Some(Self::Private),
            _ => None,
        }
    }
}

impl Profile {
    pub fn is_private(&self) -> bool {
        matches!(self.visibility, ProfileVisibility::Private)
    }

    pub fn is_public(&self) -> bool {
        self.visibility == ProfileVisibility::Public
    }

    pub fn is_owner(&self, user_id: &Uuid) -> bool {
        self.user_id == *user_id
    }

    pub fn can_view(&self, viewer_id: &Uuid) -> bool {
        self.is_public() || self.is_owner(viewer_id)
    }

    pub fn update_bio(&mut self, bio: Option<String>) {
        self.bio = bio;
    }

    pub fn update_pronouns(&mut self, pronouns: Option<String>) {
        self.pronouns = pronouns;
    }

    pub fn update_location(&mut self, location: Option<String>) {
        self.location = location;
    }

    pub fn update_banner_url(&mut self, banner_url: Option<String>) {
        self.banner_url = banner_url;
    }

    pub fn update_visibility(&mut self, visibility: ProfileVisibility) {
        self.visibility = visibility;
    }

    pub fn update_favorite_genres(&mut self, favorite_genres: Option<String>) {
        self.favorite_genres = favorite_genres;
    }

    pub fn update_reading_since(&mut self, reading_since: Option<NaiveDate>) {
        self.reading_since = reading_since;
    }

    pub fn update_updated_at(&mut self) {
        self.updated_at = Utc::now();
    }

    pub fn update_followers_count(&mut self, followers_count: i32) {
        self.followers_count = followers_count;
    }

    pub fn update_friends_count(&mut self, friends_count: i32) {
        self.friends_count = friends_count;
    }

    pub fn increment_friends_count(&mut self) {
        self.friends_count += 1;
    }

    pub fn decrement_friends_count(&mut self) {
        self.friends_count -= 1;
    }
}

pub const DISPLAY_NAME_MAX_CHARS: usize = 50;

/// Trimmed display name: 1 to 50 characters, no control characters.
pub fn validate_display_name(raw: &str) -> Result<String, &'static str> {
    let name = raw.trim();
    if name.is_empty() {
        return Err("displayName can't be empty");
    }
    if name.chars().count() > DISPLAY_NAME_MAX_CHARS {
        return Err("displayName can be at most 50 characters");
    }
    if name.chars().any(char::is_control) {
        return Err("displayName can't contain control characters");
    }
    Ok(name.to_string())
}

/// An avatar must be an image uploaded through `/v1/upload`: `base` is the
/// public URL of the uploads folder, and the rest must be the generated
/// `<uuid>.<ext>` file name.
pub fn validate_avatar_url(url: &str, base: &str) -> Result<(), &'static str> {
    let invalid = "avatarUrl must be an image uploaded with POST /v1/upload";
    let file = url.strip_prefix(base).ok_or(invalid)?;
    let (stem, ext) = file.rsplit_once('.').ok_or(invalid)?;
    if Uuid::parse_str(stem).is_err() || stem.len() != 36 {
        return Err(invalid);
    }
    match ext {
        "jpg" | "png" | "webp" | "gif" => Ok(()),
        _ => Err(invalid),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "https://cdn.example.com/bucket/uploads/";

    #[test]
    fn display_names() {
        assert_eq!(
            validate_display_name("  Ada Lovelace ").unwrap(),
            "Ada Lovelace"
        );
        assert_eq!(validate_display_name("Zoë 📚").unwrap(), "Zoë 📚");
        assert!(validate_display_name("   ").is_err());
        assert!(validate_display_name(&"a".repeat(51)).is_err());
        assert!(
            validate_display_name(&"é".repeat(50)).is_ok(),
            "counts characters, not bytes"
        );
        assert!(validate_display_name("Ada\nLovelace").is_err());
    }

    #[test]
    fn avatar_urls() {
        let ok = format!("{BASE}{}.png", Uuid::new_v4());
        assert!(validate_avatar_url(&ok, BASE).is_ok());
        for bad in [
            format!("https://evil.example/{}.png", Uuid::new_v4()),
            format!("{BASE}{}.svg", Uuid::new_v4()),
            format!("{BASE}{}.bin", Uuid::new_v4()),
            format!("{BASE}../secret/{}.png", Uuid::new_v4()),
            format!("{BASE}{}.png?x=1", Uuid::new_v4()),
            format!("{BASE}not-a-uuid.png"),
        ] {
            assert!(validate_avatar_url(&bad, BASE).is_err(), "{bad}");
        }
    }

    #[test]
    fn visibility_round_trips() {
        for v in ["public", "friends", "private"] {
            assert_eq!(ProfileVisibility::parse(v).unwrap().as_str(), v);
        }
        assert!(ProfileVisibility::parse("everyone").is_none());
    }
}
