// Scheduled job entry point (called from cmd/worker or a cron task).
// Finds users whose last_extended_on < yesterday and breaks or freeze-covers their streak.
// Stub — full implementation requires a batch query + loop over affected users.
