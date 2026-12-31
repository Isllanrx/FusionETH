use std::time::{Duration, Instant};

use crate::dns::SERVERS;

const MIN_CAPACITY: f64 = 12_500_000.0;
const RATE_WEIGHT: f64 = 0.3;
const RTT_WEIGHT: f64 = 0.2;
const BASE_DRIFT: f64 = 1.0005;

#[derive(Debug, Default)]
pub struct Load {
    last: Option<(u64, Instant)>,
    rate: f64,
    capacity: f64,
    latencies: [Option<Latency>; SERVERS.len()],
}

#[derive(Debug, Clone, Copy)]
struct Latency {
    current: f64,
    base: f64,
}

impl Load {
    pub fn traffic(&mut self, total: u64, now: Instant) {
        if let Some((previous, at)) = self.last {
            let elapsed = now.duration_since(at).as_secs_f64();
            if elapsed < 0.05 {
                return;
            }
            let current = total.saturating_sub(previous) as f64 / elapsed;
            self.rate += RATE_WEIGHT * (current - self.rate);
            self.capacity = self.capacity.max(self.rate);
        }
        self.last = Some((total, now));
    }

    pub fn latency(&mut self, server: usize, rtt: Duration) {
        let rtt = rtt.as_secs_f64() * 1000.0;
        let latency = self.latencies[server].get_or_insert(Latency {
            current: rtt,
            base: rtt,
        });
        latency.current += RTT_WEIGHT * (rtt - latency.current);
        latency.base = rtt.min(latency.base * BASE_DRIFT);
    }

    pub fn cost(&self) -> u32 {
        let usage = 100.0 * self.rate / self.capacity.max(MIN_CAPACITY);
        (usage + self.lowest(|latency| latency.current - latency.base)).max(0.0) as u32
    }

    pub fn rate(&self) -> f64 {
        self.rate
    }

    pub fn rtt(&self) -> f64 {
        self.lowest(|latency| latency.current)
    }

    fn lowest(&self, measure: impl Fn(&Latency) -> f64) -> f64 {
        self.latencies
            .iter()
            .flatten()
            .map(measure)
            .reduce(f64::min)
            .unwrap_or(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn traffic_raises_cost_and_idle_lowers_it() {
        let start = Instant::now();
        let mut load = Load::default();
        let mut total = 0;
        for tick in 0..20 {
            total += 1_250_000;
            load.traffic(total, start + Duration::from_millis(100 * tick));
        }
        assert!(load.cost() > 80);
        for tick in 20..40 {
            load.traffic(total, start + Duration::from_millis(100 * tick));
        }
        assert!(load.cost() < 5);
    }

    #[test]
    fn queueing_latency_raises_cost_without_local_traffic() {
        let mut load = Load::default();
        for _ in 0..20 {
            load.latency(0, Duration::from_millis(10));
            load.latency(1, Duration::from_millis(140));
        }
        assert_eq!(load.cost(), 0);
        for _ in 0..20 {
            load.latency(0, Duration::from_millis(90));
            load.latency(1, Duration::from_millis(220));
        }
        assert!(load.cost() > 60);
    }
}
