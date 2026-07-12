use anyhow::Result;
use app::{
    config::AppConfig, consumers::spawn_consumers, container::Container, jobs::spawn_jobs,
    routes::all_routes, shutdown::shutdown_signal, telemetry::init_tracing,
};
use messaging::kafka::admin::create_topics_if_needed;
use messaging::kafka::topics::*;

#[tokio::main]
async fn main() -> Result<()> {
    dotenvy::from_filename(".dev.env").ok();
    init_tracing();

    let config = AppConfig::load()?;
    let timeout = config.server.shutdown_timeout_secs;
    let addr = config.server.bind_addr();

    let kafka_broker = &config.kafka.brokers.join(",");
    let topics = vec![
        AUTH_EVENTS,
        READING_EVENT,
        STREAK_EVENT,
        GAMIFICATION_EVENT,
        SOCIAL_EVENT,
        NOTIFICATION_COMMAND,
        CATALOG_EVENT,
    ];
    create_topics_if_needed(kafka_broker, &topics).await?;

    let container = Container::build(config).await?;

    spawn_consumers(container.clone());
    spawn_jobs(container.clone());

    let app = all_routes(container);
    let listener = tokio::net::TcpListener::bind(&addr).await?;

    tracing::info!("listening on {addr}");

    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal(timeout))
    .await?;

    Ok(())
}