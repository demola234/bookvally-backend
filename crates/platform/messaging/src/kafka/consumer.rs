use kernel::EventEnvelope;
use rdkafka::consumer::{Consumer, StreamConsumer};
use rdkafka::message::OwnedMessage;
use rdkafka::ClientConfig;
use rdkafka::Message;
use serde::{de::DeserializeOwned, Serialize};

use super::codec;

pub struct KafkaConsumer {
    inner: StreamConsumer,
}

impl KafkaConsumer {
    pub fn new(broker: &str, group_id: &str, topics: &[&str]) -> anyhow::Result<Self> {
        let consumer = ClientConfig::new()
            .set("bootstrap.servers", broker)
            .set("group.id", group_id)
            .set("enable.auto.commit", "true")
            // Offsets are stored via `mark_done` after handling, so a message
            // that fails mid-processing isn't skipped.
            .set("enable.auto.offset.store", "false")
            .set("auto.offset.reset", "earliest")
            .set("allow.auto.create.topics", "true")
            .create::<StreamConsumer>()?;
        consumer.subscribe(topics)?;
        Ok(Self { inner: consumer })
    }

    pub async fn next_message(&self) -> anyhow::Result<OwnedMessage> {
        let msg = self.inner.recv().await?;
        Ok(msg.detach())
    }

    /// Marks `msg` as fully handled so its offset is committed. Call only
    /// after processing succeeded or the message was dead-lettered.
    pub fn mark_done(&self, msg: &OwnedMessage) -> anyhow::Result<()> {
        // librdkafka stores `offset + 1`, i.e. the next message to read.
        self.inner
            .store_offset(msg.topic(), msg.partition(), msg.offset())?;
        Ok(())
    }

    pub fn decode<T: Serialize + DeserializeOwned>(
        msg: &OwnedMessage,
    ) -> anyhow::Result<EventEnvelope<T>> {
        let bytes = msg
            .payload()
            .ok_or_else(|| anyhow::anyhow!("empty payload"))?;
        codec::decode(bytes)
    }
}
