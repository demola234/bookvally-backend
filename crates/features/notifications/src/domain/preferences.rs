use super::{Category, QuietHours};

/// Whether a category shows in the inbox and/or sends pushes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CategoryPreference {
    pub category: Category,
    pub in_app: bool,
    pub push: bool,
}

impl CategoryPreference {
    /// Everything is on until the user turns it off.
    pub fn default_for(category: Category) -> Self {
        Self {
            category,
            in_app: true,
            push: true,
        }
    }
}

/// A user's full notification settings, defaults filled in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationSettings {
    pub categories: Vec<CategoryPreference>,
    pub quiet_hours: Option<QuietHours>,
}
