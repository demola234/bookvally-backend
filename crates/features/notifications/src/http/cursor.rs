//! Opaque inbox cursors: the `(created_at, id)` of the last item returned.
//! Clients must not parse them; the format may change.

use chrono::{DateTime, Utc};
use uuid::Uuid;

pub fn encode(created_at: DateTime<Utc>, id: Uuid) -> String {
    format!("{}_{}", created_at.timestamp_micros(), id.simple())
}

pub fn decode(cursor: &str) -> Option<(DateTime<Utc>, Uuid)> {
    let (micros, id) = cursor.split_once('_')?;
    let at = DateTime::from_timestamp_micros(micros.parse().ok()?)?;
    Some((at, Uuid::parse_str(id).ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_at_microsecond_precision() {
        let at = DateTime::from_timestamp_micros(1_765_533_600_123_456).unwrap();
        let id = Uuid::new_v4();
        assert_eq!(decode(&encode(at, id)), Some((at, id)));
    }

    #[test]
    fn rejects_garbage() {
        for bad in ["", "abc", "123", "x_y", "123_not-a-uuid", "_"] {
            assert_eq!(decode(bad), None, "{bad}");
        }
    }
}
