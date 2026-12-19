use crate::io_mapping::Channel;

pub struct Batch {
    pub endpoint: String,
    pub unit: u8,
    pub slot: u16,
    channels: Vec<Channel>,
    next: usize,
    pub completed: usize,
    pub active: bool,
    pub in_flight: bool,
    pub message: String,
}
impl Batch {
    pub fn new(endpoint: &str, unit: u8, slot: u16, channels: &[Channel]) -> Result<Self, String> {
        let endpoint: std::net::SocketAddr =
            endpoint.parse().map_err(|_| "Expected numeric IP:PORT")?;
        if channels.is_empty() || channels.len() > 128 {
            return Err("Select a module with 1..=128 valid channels".into());
        }
        let mut ids = std::collections::BTreeSet::new();
        let mut definitions = Vec::new();
        for channel in channels {
            let mut definition = channel.clone();
            definition.target = None;
            definition
                .validate()
                .map_err(|error| format!("{}: {}", definition.name, error))?;
            if !ids.insert(definition.id) {
                return Err("Duplicate channel ID".into());
            }
            definitions.push(definition);
        }
        Ok(Self {
            endpoint: endpoint.to_string(),
            unit,
            slot,
            channels: definitions,
            next: 0,
            completed: 0,
            active: true,
            in_flight: false,
            message: String::new(),
        })
    }
    pub fn total(&self) -> usize {
        self.channels.len()
    }
    pub fn next_channel(&mut self) -> Option<Channel> {
        if !self.active || self.in_flight {
            return None;
        }
        let channel = self.channels.get(self.next)?.clone();
        self.next += 1;
        self.in_flight = true;
        Some(channel)
    }
    pub fn finish(&mut self, error: &str) {
        if !self.in_flight {
            return;
        }
        self.in_flight = false;
        if error.is_empty() {
            self.completed += 1;
        } else if self.active {
            self.active = false;
            self.message = format!("Stopped: {error}");
        }
        if self.active && self.next == self.channels.len() {
            self.active = false;
            self.message = "Completed".into();
        }
    }
    pub fn cancel(&mut self, reason: &str) {
        self.active = false;
        self.message = reason.into();
    }
    pub fn matches(&self, endpoint: &str, unit: u8, slot: u16, channels: &[Channel]) -> bool {
        if endpoint.parse::<std::net::SocketAddr>().ok() != self.endpoint.parse().ok()
            || unit != self.unit
            || slot != self.slot
            || channels.len() != self.channels.len()
        {
            return false;
        }
        channels
            .iter()
            .zip(&self.channels)
            .all(|(current, planned)| {
                let mut definition = current.clone();
                definition.target = None;
                definition == *planned
            })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plan_validates_all_channels_before_any_read() {
        assert!(Batch::new("bad", 1, 1, &[Channel::new(1)]).is_err());
        assert!(Batch::new("127.0.0.1:502", 1, 1, &[]).is_err());
        let too_many: Vec<_> = (1..=129).map(Channel::new).collect();
        assert!(Batch::new("127.0.0.1:502", 1, 1, &too_many).is_err());
        let mut invalid = Channel::new(2);
        invalid.function = 6;
        assert!(Batch::new("127.0.0.1:502", 1, 1, &[Channel::new(1), invalid]).is_err());
        assert!(Batch::new("127.0.0.1:502", 1, 1, &[Channel::new(1), Channel::new(1)]).is_err());
    }
    #[test]
    fn sequence_has_one_in_flight_and_stops_on_error_or_cancel() {
        let channels = [Channel::new(1), Channel::new(2), Channel::new(3)];
        let mut batch = Batch::new("127.0.0.1:502", 1, 1, &channels).unwrap();
        assert_eq!(batch.next_channel().unwrap().id, 1);
        assert!(batch.next_channel().is_none());
        batch.finish("");
        assert_eq!(batch.completed, 1);
        assert_eq!(batch.next_channel().unwrap().id, 2);
        batch.finish("timeout");
        assert!(!batch.active);
        assert!(batch.next_channel().is_none());
        let mut batch = Batch::new("127.0.0.1:502", 1, 1, &channels).unwrap();
        batch.next_channel();
        batch.cancel("Cancelled");
        batch.finish("");
        assert_eq!(batch.completed, 1);
        assert!(batch.next_channel().is_none());
        assert_eq!(batch.message, "Cancelled");
    }
    #[test]
    fn completed_round_has_exact_count_and_context_changes_do_not_match() {
        let channels = [Channel::new(1), Channel::new(2)];
        let mut batch = Batch::new("127.0.0.1:502", 1, 3, &channels).unwrap();
        assert!(batch.matches("127.0.0.1:502", 1, 3, &channels));
        assert!(!batch.matches("127.0.0.2:502", 1, 3, &channels));
        let mut changed = channels.clone();
        changed[1].address = 9;
        assert!(!batch.matches("127.0.0.1:502", 1, 3, &changed));
        for _ in 0..2 {
            assert!(batch.next_channel().is_some());
            batch.finish("");
        }
        assert_eq!(batch.completed, 2);
        assert!(!batch.active);
        assert_eq!(batch.message, "Completed");
    }
}
