use rdkafka::admin::{AdminClient, AdminOptions, NewTopic, TopicReplication};
use rdkafka::client::DefaultClientContext;
use rdkafka::error::RDKafkaErrorCode;
use rdkafka::ClientConfig;
use tracing::{debug, info};

pub async fn create_topics_if_needed(broker: &str, topics: &[&str]) -> anyhow::Result<()> {
    let admin_client: AdminClient<DefaultClientContext> = ClientConfig::new()
        .set("bootstrap.servers", broker)
        .create()?;

    let new_topics: Vec<NewTopic> = topics
        .iter()
        .map(|topic| NewTopic::new(topic, 1, TopicReplication::Fixed(1)))
        .collect();

    let results = admin_client
        .create_topics(&new_topics, &AdminOptions::new())
        .await?;

    for result in results {
        match result {
            Ok(topic) => info!("Kafka topic '{}' created", topic),
            Err((topic, error)) => match error {
                RDKafkaErrorCode::TopicAlreadyExists => {
                    // The normal case on every start after the first.
                    debug!("Kafka topic '{}' already exists", topic);
                }
                _ => {
                    anyhow::bail!("Failed to create Kafka topic '{}': {}", topic, error);
                }
            },
        }
    }

    Ok(())
}
