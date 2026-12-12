use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// What a notification is about; stored as the `notification_type` enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationKind {
    FriendRequest,
    FriendAccepted,
    FriendFinishedBook,
    FriendStartedBook,
    ReadingReminder,
    StreakReminder,
    StreakMilestone,
    LeaguePromoted,
    LeagueDemoted,
    PlanDayDue,
    AchievementUnlocked,
    ImportComplete,
}

impl NotificationKind {
    pub const ALL: [NotificationKind; 12] = [
        Self::FriendRequest,
        Self::FriendAccepted,
        Self::FriendFinishedBook,
        Self::FriendStartedBook,
        Self::ReadingReminder,
        Self::StreakReminder,
        Self::StreakMilestone,
        Self::LeaguePromoted,
        Self::LeagueDemoted,
        Self::PlanDayDue,
        Self::AchievementUnlocked,
        Self::ImportComplete,
    ];

    /// The `notification_type` value, also sent to apps as `kind`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::FriendRequest => "friend_request",
            Self::FriendAccepted => "friend_accepted",
            Self::FriendFinishedBook => "friend_finished_book",
            Self::FriendStartedBook => "friend_started_book",
            Self::ReadingReminder => "reading_reminder",
            Self::StreakReminder => "streak_reminder",
            Self::StreakMilestone => "streak_milestone",
            Self::LeaguePromoted => "league_promoted",
            Self::LeagueDemoted => "league_demoted",
            Self::PlanDayDue => "plan_day_due",
            Self::AchievementUnlocked => "achievement_unlocked",
            Self::ImportComplete => "import_complete",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == s)
    }

    pub fn category(self) -> Category {
        match self {
            Self::FriendRequest
            | Self::FriendAccepted
            | Self::FriendFinishedBook
            | Self::FriendStartedBook => Category::Social,
            Self::ReadingReminder | Self::StreakReminder | Self::PlanDayDue => Category::Reminders,
            Self::StreakMilestone
            | Self::LeaguePromoted
            | Self::LeagueDemoted
            | Self::AchievementUnlocked => Category::Achievements,
            Self::ImportComplete => Category::Library,
        }
    }
}

/// The unit users turn notifications on and off by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    /// Friend requests and friends' reading activity.
    Social,
    /// Reading reminders, streak reminders and reading-plan days.
    Reminders,
    /// Achievements, streak milestones and league results.
    Achievements,
    /// Your own library, e.g. a finished book import.
    Library,
}

impl Category {
    pub const ALL: [Category; 4] = [
        Self::Social,
        Self::Reminders,
        Self::Achievements,
        Self::Library,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Social => "social",
            Self::Reminders => "reminders",
            Self::Achievements => "achievements",
            Self::Library => "library",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.as_str() == s)
    }

    /// The `notification_type` values in this category.
    pub fn kinds(self) -> Vec<&'static str> {
        NotificationKind::ALL
            .into_iter()
            .filter(|k| k.category() == self)
            .map(NotificationKind::as_str)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_round_trip() {
        for k in NotificationKind::ALL {
            assert_eq!(NotificationKind::parse(k.as_str()), Some(k));
        }
        assert_eq!(NotificationKind::parse("nope"), None);
    }

    #[test]
    fn every_category_has_kinds() {
        for c in Category::ALL {
            assert!(!c.kinds().is_empty(), "{c:?}");
            assert_eq!(Category::parse(c.as_str()), Some(c));
        }
    }
}
