use std::time::{Duration, Instant};

const DOUBT_SILENCE: Duration = Duration::from_millis(150);
const SUSPECT_SILENCE: Duration = Duration::from_millis(200);
const DEAD_SILENCE: Duration = Duration::from_millis(350);
const REPLIES_TO_REVIVE: u32 = 3;

#[derive(Debug, Default, Clone, Copy)]
pub struct Health {
    alive: bool,
    last_sign: Option<Instant>,
    replies: u32,
}

impl Health {
    pub fn reply(&mut self, now: Instant) {
        if self
            .silence(now)
            .is_none_or(|silence| silence >= DEAD_SILENCE)
        {
            self.replies = 0;
        }
        self.last_sign = Some(now);
        self.replies += 1;
        self.alive |= self.replies >= REPLIES_TO_REVIVE;
    }

    pub fn check(&mut self, now: Instant, connected: bool, receiving: bool) {
        if !connected {
            *self = Self::default();
        } else if self.alive && receiving {
            self.last_sign = Some(now);
        } else if self
            .silence(now)
            .is_none_or(|silence| silence >= DEAD_SILENCE)
        {
            self.alive = false;
        }
    }

    pub fn alive(&self) -> bool {
        self.alive
    }

    pub fn doubtful(&self, now: Instant) -> bool {
        self.alive
            && self
                .silence(now)
                .is_some_and(|silence| silence >= DOUBT_SILENCE)
    }

    pub fn usable(&self, now: Instant) -> bool {
        self.alive
            && self
                .silence(now)
                .is_some_and(|silence| silence < SUSPECT_SILENCE)
    }

    fn silence(&self, now: Instant) -> Option<Duration> {
        self.last_sign.map(|last| now.duration_since(last))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn healthy(now: Instant) -> Health {
        let mut health = Health::default();
        (0..REPLIES_TO_REVIVE).for_each(|_| health.reply(now));
        health
    }

    #[test]
    fn silence_first_blocks_new_connections_then_kills() {
        let start = Instant::now();
        let mut health = healthy(start);
        assert!(!health.doubtful(start) && health.doubtful(start + DOUBT_SILENCE));
        assert!(health.usable(start + DOUBT_SILENCE));
        health.check(start + SUSPECT_SILENCE, true, false);
        assert!(health.alive() && !health.usable(start + SUSPECT_SILENCE));
        health.check(start + DEAD_SILENCE, true, false);
        assert!(!health.alive());
    }

    #[test]
    fn incoming_data_keeps_congested_link_alive() {
        let start = Instant::now();
        let mut health = healthy(start);
        health.check(start + DEAD_SILENCE, true, true);
        assert!(health.usable(start + DEAD_SILENCE));
    }

    #[test]
    fn disconnected_adapter_dies_at_once_and_needs_three_replies() {
        let now = Instant::now();
        let mut health = healthy(now);
        health.check(now, false, true);
        assert!(!health.alive());
        health.reply(now);
        health.reply(now);
        assert!(!health.usable(now));
        health.reply(now);
        assert!(health.usable(now));
    }

    #[test]
    fn one_lost_probe_does_not_delay_return() {
        let start = Instant::now();
        let mut health = Health::default();
        for tick in 0..REPLIES_TO_REVIVE {
            health.reply(start + SUSPECT_SILENCE * tick);
        }
        assert!(health.alive());
    }
}
