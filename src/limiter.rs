//! Requests to the API at most so many a second (a token bucket; Discord
//! allows about 50 a second globally).

use std::time::Duration;
use tokio::sync::Mutex;
use tokio::time::Instant;

pub struct RateLimiter {
    state: Mutex<(f64, Instant)>,
    per_second: f64,
}

impl RateLimiter {
    pub fn new(per_second: f64) -> Self {
        Self { state: Mutex::new((per_second, Instant::now())), per_second }
    }

    /// Waits till a request may be made.
    pub async fn acquire(&self) {
        loop {
            {
                let mut s = self.state.lock().await;
                let now = Instant::now();
                s.0 = (s.0 + now.duration_since(s.1).as_secs_f64() * self.per_second).min(self.per_second);
                s.1 = now;
                if s.0 >= 1.0 {
                    s.0 -= 1.0;
                    return;
                }
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
}
