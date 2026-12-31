const FAILS_TO_DIE: u32 = 2;
const SUCCESSES_TO_REVIVE: u32 = 3;

#[derive(Debug, Default, Clone, Copy)]
pub struct Health {
    alive: bool,
    fails: u32,
    successes: u32,
}

impl Health {
    pub fn observe(&mut self, success: bool) {
        if success {
            self.fails = 0;
            self.successes += 1;
            self.alive |= self.successes >= SUCCESSES_TO_REVIVE;
        } else {
            self.successes = 0;
            self.fails += 1;
            self.alive &= self.fails < FAILS_TO_DIE;
        }
    }

    pub fn alive(&self) -> bool {
        self.alive
    }

    pub fn usable(&self) -> bool {
        self.alive && self.fails == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn healthy() -> Health {
        let mut health = Health::default();
        (0..SUCCESSES_TO_REVIVE).for_each(|_| health.observe(true));
        health
    }

    #[test]
    fn first_failure_stops_new_connections_but_keeps_existing() {
        let mut health = healthy();
        health.observe(false);
        assert!(health.alive());
        assert!(!health.usable());
    }

    #[test]
    fn second_failure_kills_and_single_success_does_not_revive() {
        let mut health = healthy();
        health.observe(false);
        health.observe(false);
        assert!(!health.alive());
        health.observe(true);
        assert!(!health.alive());
        health.observe(true);
        health.observe(true);
        assert!(health.usable());
    }
}
