//! How much of an account's rate-limit windows is used (specs/conversation.md §15),
//! as helm's mod forwards it from Claude Code, labelled here for the Mac and the phone.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Past this share, the window reads as nearly used up.
const HIGH_PERCENT: u64 = 80;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LimitWindow {
    FiveHour,
    SevenDay,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageLimit {
    pub window: LimitWindow,
    pub percent: u64,
    pub resets_at: Option<SystemTime>,
}

impl UsageLimit {
    /// `None` for a window that is neither the 5 h nor the weekly one: a gateway's
    /// spend limit.
    pub fn parse(limit: &Value) -> Option<Self> {
        Some(Self {
            window: LimitWindow::deserialize(limit.get("window")?).ok()?,
            percent: limit.get("used_percent")?.as_f64()? as u64,
            resets_at: limit
                .get("resets_at_ms")
                .and_then(Value::as_u64)
                .map(|at| UNIX_EPOCH + Duration::from_millis(at)),
        })
    }

    /// Its window started over since: the share is no longer known.
    pub fn is_over(&self, now: SystemTime) -> bool {
        self.resets_at.is_some_and(|at| at <= now)
    }

    pub fn is_high(&self) -> bool {
        self.percent >= HIGH_PERCENT
    }

    pub fn name(&self) -> &'static str {
        match self.window {
            LimitWindow::FiveHour => "5-hour limit",
            LimitWindow::SevenDay => "Weekly limit",
        }
    }

    /// `5h 23%`, `7d 41%`.
    pub fn label(&self) -> String {
        let window = match self.window {
            LimitWindow::FiveHour => "5h",
            LimitWindow::SevenDay => "7d",
        };
        format!("{window} {}%", self.percent)
    }

    /// `resets in 2h 10m`.
    pub fn reset_label(&self, now: SystemTime) -> Option<String> {
        Some(format!("resets in {}", self.time_to_reset(now)?))
    }

    /// `2h 10m`; nothing once it has reset.
    pub fn time_to_reset(&self, now: SystemTime) -> Option<String> {
        Some(time_left(self.resets_at?.duration_since(now).ok()?))
    }
}

/// `3d 4h`, `2h 10m`, `12m`: rounded up to the minute.
fn time_left(left: Duration) -> String {
    let minutes = left.as_secs().div_ceil(60);
    match (minutes / 1440, minutes / 60 % 24, minutes % 60) {
        (0, 0, minutes) => format!("{minutes}m"),
        (0, hours, minutes) => format!("{hours}h {minutes:02}m"),
        (days, hours, _) => format!("{days}d {hours}h"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_window_tells_its_share_and_when_it_resets() {
        let limit = |window: &str, used: f64, resets_at_ms: u64| {
            UsageLimit::parse(&json!({
                "window": window, "used_percent": used, "resets_at_ms": resets_at_ms
            }))
            .unwrap()
        };
        let read = |limit: UsageLimit| (limit.label(), limit.reset_label(UNIX_EPOCH).unwrap());

        assert_eq!(
            read(limit("five_hour", 23.5, 7_800_000)),
            ("5h 23%".to_owned(), "resets in 2h 10m".to_owned())
        );
        assert_eq!(
            read(limit("five_hour", 99.0, 30_000)),
            ("5h 99%".to_owned(), "resets in 1m".to_owned())
        );
        assert_eq!(
            read(limit("seven_day", 41.0, 273_600_000)),
            ("7d 41%".to_owned(), "resets in 3d 4h".to_owned())
        );
    }

    #[test]
    fn a_gateways_spend_limit_is_not_a_window() {
        let spend = json!({"window": "spend_limit", "used_percent": 12, "resets_at_ms": null});

        assert_eq!(UsageLimit::parse(&spend), None);
    }
}
