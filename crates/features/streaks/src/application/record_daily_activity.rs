use std::sync::Arc;

use chrono::NaiveDate;
use rust_decimal::Decimal;
use uuid::Uuid;

use crate::application::ports::StreakRepository;
use crate::application::settle::settle_streak;

pub struct RecordDailyActivity<R> {
    repo: Arc<R>,
    /// Used when the user has no (valid) goal of their own.
    default_goal_minutes: Decimal,
}

impl<R: StreakRepository> RecordDailyActivity<R> {
    pub fn new(repo: Arc<R>, default_goal_minutes: Decimal) -> Self {
        Self {
            repo,
            default_goal_minutes,
        }
    }

    /// The user's own goal from their settings, else the configured default.
    async fn goal_for(&self, user_id: Uuid) -> anyhow::Result<Decimal> {
        Ok(match self.repo.daily_goal_minutes(user_id).await? {
            Some(m) if m > 0 => Decimal::from(m),
            _ => self.default_goal_minutes,
        })
    }

    /// Adds a session to the day's activity and settles the streak when the
    /// daily goal is newly met.
    pub async fn execute(
        &self,
        user_id: Uuid,
        date: NaiveDate,
        minutes: Decimal,
        pages: i32,
        xp: i32,
    ) -> anyhow::Result<()> {
        let goal = self.goal_for(user_id).await?;
        let mut activity = self.repo.get_or_create_activity(user_id, date).await?;
        let newly_met = activity.accumulate(minutes, pages, xp, goal);
        self.repo.save_activity(&activity).await?;

        if newly_met {
            // get_or_create locks the streak row for the rest of the
            // transaction, so this can't interleave with the rollover sweep.
            let mut streak = self.repo.get_or_create(user_id).await?;
            let today = self.repo.local_today(user_id).await?;
            settle_streak(&*self.repo, &mut streak, Some(date), today).await?;
            self.repo.save_streak(&streak).await?;
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use chrono::NaiveDate;
    use rust_decimal_macros::dec;
    use std::sync::Mutex;

    use crate::domain::{DailyActivity, Streak};

    #[derive(Default)]
    struct MockRepo {
        streak: Mutex<Option<Streak>>,
        activities: Mutex<std::collections::HashMap<NaiveDate, DailyActivity>>,
        freeze_count: Mutex<i64>,
        freeze_used: Mutex<Option<NaiveDate>>,
        saves_streak: Mutex<u32>,
        saves_activity: Mutex<u32>,
        user_goal: Mutex<Option<i16>>,
        today: Mutex<Option<NaiveDate>>,
    }

    #[async_trait]
    impl StreakRepository for MockRepo {
        async fn get_or_create(&self, user_id: Uuid) -> anyhow::Result<Streak> {
            Ok(self
                .streak
                .lock()
                .unwrap()
                .clone()
                .unwrap_or_else(|| Streak::new(user_id)))
        }

        async fn find(&self, _: Uuid) -> anyhow::Result<Option<Streak>> {
            Ok(self.streak.lock().unwrap().clone())
        }

        async fn save_streak(&self, s: &Streak) -> anyhow::Result<()> {
            *self.streak.lock().unwrap() = Some(s.clone());
            *self.saves_streak.lock().unwrap() += 1;
            Ok(())
        }

        async fn get_or_create_activity(
            &self,
            user_id: Uuid,
            date: NaiveDate,
        ) -> anyhow::Result<DailyActivity> {
            Ok(self
                .activities
                .lock()
                .unwrap()
                .get(&date)
                .cloned()
                .unwrap_or_else(|| DailyActivity::new(user_id, date)))
        }

        async fn save_activity(&self, a: &DailyActivity) -> anyhow::Result<()> {
            self.activities
                .lock()
                .unwrap()
                .insert(a.activity_date, a.clone());
            *self.saves_activity.lock().unwrap() += 1;
            Ok(())
        }

        async fn count_available_freezes(&self, _: Uuid) -> anyhow::Result<i64> {
            Ok(*self.freeze_count.lock().unwrap())
        }

        async fn consume_one_freeze(&self, _: Uuid, date: NaiveDate) -> anyhow::Result<()> {
            *self.freeze_used.lock().unwrap() = Some(date);
            *self.freeze_count.lock().unwrap() -= 1;
            Ok(())
        }

        async fn find_streaks_needing_rollover(&self) -> anyhow::Result<Vec<Uuid>> {
            Ok(vec![])
        }

        async fn met_days(&self, _: Uuid, since: NaiveDate) -> anyhow::Result<Vec<NaiveDate>> {
            Ok(self
                .activities
                .lock()
                .unwrap()
                .values()
                .filter(|a| a.met_daily_goal && a.activity_date >= since)
                .map(|a| a.activity_date)
                .collect())
        }

        async fn frozen_days(&self, _: Uuid, _: NaiveDate) -> anyhow::Result<Vec<NaiveDate>> {
            Ok(self.freeze_used.lock().unwrap().iter().copied().collect())
        }

        /// Defaults to the latest activity day, i.e. sessions are "today".
        async fn local_today(&self, _: Uuid) -> anyhow::Result<NaiveDate> {
            Ok(self.today.lock().unwrap().unwrap_or_else(|| {
                self.activities
                    .lock()
                    .unwrap()
                    .keys()
                    .max()
                    .copied()
                    .unwrap_or(date(1))
            }))
        }

        async fn daily_goal_minutes(&self, _: Uuid) -> anyhow::Result<Option<i16>> {
            Ok(*self.user_goal.lock().unwrap())
        }
    }

    fn date(d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 6, d).unwrap()
    }
    fn uid() -> Uuid {
        Uuid::new_v4()
    }
    fn goal() -> Decimal {
        dec!(15)
    }

    fn use_case(repo: Arc<MockRepo>) -> RecordDailyActivity<MockRepo> {
        RecordDailyActivity::new(repo, goal())
    }

    #[tokio::test]
    async fn below_goal_saves_activity_but_not_streak() {
        let repo = Arc::new(MockRepo::default());
        let uc = use_case(repo.clone());

        uc.execute(uid(), date(1), dec!(10), 5, 20).await.unwrap();

        assert_eq!(*repo.saves_activity.lock().unwrap(), 1);
        assert_eq!(
            *repo.saves_streak.lock().unwrap(),
            0,
            "streak must not be touched below goal"
        );
    }

    #[tokio::test]
    async fn meeting_goal_advances_streak() {
        let repo = Arc::new(MockRepo::default());
        let uc = use_case(repo.clone());

        uc.execute(uid(), date(1), dec!(15), 10, 30).await.unwrap();

        assert_eq!(*repo.saves_streak.lock().unwrap(), 1);
        let streak = repo.streak.lock().unwrap().clone().unwrap();
        assert_eq!(streak.current_length, 1);
    }

    #[tokio::test]
    async fn meeting_goal_across_two_sessions_advances_streak_once() {
        let uid = uid();
        let repo = Arc::new(MockRepo::default());
        let uc = use_case(repo.clone());

        // First session: 10 min (not enough)
        uc.execute(uid, date(1), dec!(10), 5, 10).await.unwrap();
        assert_eq!(*repo.saves_streak.lock().unwrap(), 0);

        // Second session: 6 more min — crosses goal
        uc.execute(uid, date(1), dec!(6), 3, 12).await.unwrap();
        assert_eq!(*repo.saves_streak.lock().unwrap(), 1);

        // Third session same day: already met, no extra advance
        uc.execute(uid, date(1), dec!(5), 2, 10).await.unwrap();
        assert_eq!(
            *repo.saves_streak.lock().unwrap(),
            1,
            "streak advanced only once per day"
        );
    }

    #[tokio::test]
    async fn late_session_that_fills_a_gap_repairs_the_streak() {
        let uid = uid();
        let repo = Arc::new(MockRepo::default());
        let uc = use_case(repo.clone());

        uc.execute(uid, date(1), dec!(20), 0, 0).await.unwrap();
        uc.execute(uid, date(3), dec!(20), 0, 0).await.unwrap(); // gap: new run
        assert_eq!(
            repo.streak.lock().unwrap().clone().unwrap().current_length,
            1
        );

        uc.execute(uid, date(2), dec!(20), 0, 0).await.unwrap(); // synced late
        let streak = repo.streak.lock().unwrap().clone().unwrap();
        assert_eq!(
            streak.current_length, 3,
            "late day 2 reconnects days 1 and 3"
        );
        assert_eq!(streak.started_on, Some(date(1)));
        assert_eq!(streak.last_extended_on, Some(date(3)));
    }

    #[tokio::test]
    async fn equipped_freeze_bridges_a_missed_day_when_reading_resumes() {
        let uid = uid();
        let repo = Arc::new(MockRepo::default());
        let uc = use_case(repo.clone());

        uc.execute(uid, date(1), dec!(20), 0, 0).await.unwrap();
        {
            let mut s = repo.streak.lock().unwrap();
            s.as_mut().unwrap().freezes_equipped = 1;
        }
        *repo.freeze_count.lock().unwrap() = 1;

        // Skipped the 2nd, read again on the 3rd (rollover hadn't run yet).
        uc.execute(uid, date(3), dec!(20), 0, 0).await.unwrap();

        let streak = repo.streak.lock().unwrap().clone().unwrap();
        assert_eq!(*repo.freeze_used.lock().unwrap(), Some(date(2)));
        assert_eq!(
            streak.current_length, 2,
            "frozen day bridges but doesn't count"
        );
        assert_eq!(streak.started_on, Some(date(1)));
        assert_eq!(streak.freezes_equipped, 0);
    }

    #[tokio::test]
    async fn not_enough_freezes_wastes_none() {
        let uid = uid();
        let repo = Arc::new(MockRepo::default());
        let uc = use_case(repo.clone());

        uc.execute(uid, date(1), dec!(20), 0, 0).await.unwrap();
        {
            let mut s = repo.streak.lock().unwrap();
            s.as_mut().unwrap().freezes_equipped = 1;
        }
        *repo.freeze_count.lock().unwrap() = 1;

        // Missed the 2nd and 3rd: one freeze can't save it.
        uc.execute(uid, date(4), dec!(20), 0, 0).await.unwrap();

        let streak = repo.streak.lock().unwrap().clone().unwrap();
        assert_eq!(*repo.freeze_used.lock().unwrap(), None, "freeze kept");
        assert_eq!(streak.freezes_equipped, 1);
        assert_eq!(streak.current_length, 1);
    }

    #[tokio::test]
    async fn backdated_session_for_a_broken_streak_does_not_revive_it_today() {
        let uid = uid();
        let repo = Arc::new(MockRepo::default());
        *repo.today.lock().unwrap() = Some(date(10));
        let uc = use_case(repo.clone());

        // Days 1-2 then nothing until a late session for day 5; it's now the 10th.
        uc.execute(uid, date(1), dec!(20), 0, 0).await.unwrap();
        uc.execute(uid, date(2), dec!(20), 0, 0).await.unwrap();
        uc.execute(uid, date(5), dec!(20), 0, 0).await.unwrap();

        let streak = repo.streak.lock().unwrap().clone().unwrap();
        assert_eq!(streak.current_length, 0, "days 6-9 were missed");
        assert_eq!(streak.longest_length, 2);
    }

    #[tokio::test]
    async fn users_own_goal_overrides_default() {
        let uid = uid();
        let repo = Arc::new(MockRepo::default());
        *repo.user_goal.lock().unwrap() = Some(30);
        let uc = use_case(repo.clone()); // default 15

        uc.execute(uid, date(1), dec!(20), 0, 0).await.unwrap();
        assert!(
            repo.streak.lock().unwrap().is_none(),
            "20 min doesn't meet a 30 min goal"
        );

        uc.execute(uid, date(1), dec!(10), 0, 0).await.unwrap();
        assert_eq!(
            repo.streak.lock().unwrap().clone().unwrap().current_length,
            1
        );
    }

    #[tokio::test]
    async fn invalid_stored_goal_falls_back_to_default() {
        let uid = uid();
        let repo = Arc::new(MockRepo::default());
        *repo.user_goal.lock().unwrap() = Some(0);
        let uc = use_case(repo.clone());

        uc.execute(uid, date(1), dec!(1), 0, 0).await.unwrap();
        assert!(
            repo.streak.lock().unwrap().is_none(),
            "a 0 goal must not make any session count"
        );
    }

    #[tokio::test]
    async fn streak_advances_on_consecutive_days() {
        let uid = uid();
        let repo = Arc::new(MockRepo::default());
        let uc = use_case(repo.clone());

        uc.execute(uid, date(1), dec!(20), 0, 0).await.unwrap();
        uc.execute(uid, date(2), dec!(20), 0, 0).await.unwrap();
        uc.execute(uid, date(3), dec!(20), 0, 0).await.unwrap();

        let streak = repo.streak.lock().unwrap().clone().unwrap();
        assert_eq!(streak.current_length, 3);
        assert_eq!(streak.longest_length, 3);
    }

    #[tokio::test]
    async fn activity_accumulates_across_sessions() {
        let uid = uid();
        let repo = Arc::new(MockRepo::default());
        let uc = use_case(repo.clone());

        uc.execute(uid, date(1), dec!(8), 10, 15).await.unwrap();
        uc.execute(uid, date(1), dec!(9), 12, 18).await.unwrap();

        let a = repo
            .activities
            .lock()
            .unwrap()
            .get(&date(1))
            .cloned()
            .unwrap();
        assert_eq!(a.minutes, dec!(17));
        assert_eq!(a.pages, 22);
        assert_eq!(a.xp_earned, 33);
        assert!(a.met_daily_goal);
    }
}
