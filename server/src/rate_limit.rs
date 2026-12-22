//! Rate limiting en memoria por clave (IP + categoría) con ventana fija.
//!
//! Para despliegues con varias réplicas, el proxy inverso debe aplicar un
//! límite compartido; este limitador protege cada instancia y se apoya en
//! `login_attempts` (PostgreSQL) para el bloqueo por cuenta.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

#[derive(Debug)]
struct Bucket {
    window_start: Instant,
    count: u32,
}

#[derive(Debug)]
pub struct RateLimiter {
    buckets: Mutex<HashMap<String, Bucket>>,
}

impl Default for RateLimiter {
    fn default() -> Self {
        Self::new()
    }
}

impl RateLimiter {
    #[must_use]
    pub fn new() -> Self {
        Self {
            buckets: Mutex::new(HashMap::new()),
        }
    }

    /// Consume una unidad de la ventana; devuelve segundos de espera si se excede.
    ///
    /// # Errors
    /// Segundos (`Retry-After`) cuando la clave supera `limit` en la ventana.
    pub fn check(&self, key: &str, limit: u32, window: Duration) -> Result<(), u64> {
        if limit == 0 {
            return Err(1);
        }
        let now = Instant::now();
        let mut buckets = self.buckets.lock().unwrap_or_else(PoisonError::into_inner);

        if buckets.len() > 4096 {
            buckets.retain(|_, bucket| now.duration_since(bucket.window_start) < window);
        }

        let bucket = buckets.entry(key.to_string()).or_insert(Bucket {
            window_start: now,
            count: 0,
        });
        let elapsed = now.duration_since(bucket.window_start);
        if elapsed >= window {
            bucket.window_start = now;
            bucket.count = 1;
            return Ok(());
        }
        if bucket.count >= limit {
            let remaining = window.saturating_sub(elapsed);
            let retry = remaining.as_secs().max(1);
            return Err(retry);
        }
        bucket.count = bucket.count.saturating_add(1);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permite_hasta_el_limite_y_luego_rechaza() {
        let limiter = RateLimiter::new();
        let window = Duration::from_secs(60);
        assert!(limiter.check("ip:auth", 2, window).is_ok());
        assert!(limiter.check("ip:auth", 2, window).is_ok());
        let retry = limiter.check("ip:auth", 2, window);
        assert!(retry.is_err());
        assert!(limiter.check("ip:other", 2, window).is_ok());
    }

    #[test]
    fn renueva_la_ventana() {
        let limiter = RateLimiter::new();
        let window = Duration::from_millis(30);
        assert!(limiter.check("ip", 1, window).is_ok());
        assert!(limiter.check("ip", 1, window).is_err());
        std::thread::sleep(Duration::from_millis(40));
        assert!(limiter.check("ip", 1, window).is_ok());
    }
}
