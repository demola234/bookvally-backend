use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt, EnvFilter};

/// Initialise tracing. Call once at startup before anything else.
/// Respects RUST_LOG env var; defaults to "info". Postgres notices (e.g.
/// "relation already exists, skipping") are hidden unless RUST_LOG names
/// `sqlx::postgres::notice` itself.
pub fn init_tracing() {
    tracing_subscriber::registry()
        .with(EnvFilter::new(with_quiet_defaults(
            &std::env::var("RUST_LOG").unwrap_or_else(|_| "info".into()),
        )))
        .with(tracing_subscriber::fmt::layer())
        .init();
}

/// Log targets that are noise at `info`, silenced unless RUST_LOG mentions them.
const QUIET_TARGETS: &[&str] = &["sqlx::postgres::notice=warn"];

fn with_quiet_defaults(filter: &str) -> String {
    QUIET_TARGETS
        .iter()
        .fold(filter.to_string(), |acc, directive| {
            let target = directive.split('=').next().unwrap_or_default();
            if acc.contains(target) {
                acc
            } else {
                format!("{acc},{directive}")
            }
        })
}

#[cfg(test)]
mod tests {
    use super::with_quiet_defaults;

    #[test]
    fn quiet_targets_are_added_unless_overridden() {
        assert_eq!(
            with_quiet_defaults("info,api=debug"),
            "info,api=debug,sqlx::postgres::notice=warn"
        );
        assert_eq!(
            with_quiet_defaults("info,sqlx::postgres::notice=debug"),
            "info,sqlx::postgres::notice=debug"
        );
    }
}
