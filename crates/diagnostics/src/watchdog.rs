use crate::HANG_THRESHOLD_MILLISECONDS;
use std::time::{Duration, Instant};

const THRESHOLD: Duration = Duration::from_millis(HANG_THRESHOLD_MILLISECONDS as u64);
const LONGEST_HANG_MILLISECONDS: i32 = 600_000;

pub(crate) struct Watchdog {
    answered: Instant,
    hang: Option<Instant>,
    asked: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Tick {
    pub(crate) ask: bool,
    pub(crate) hang_started: bool,
}

impl Watchdog {
    pub(crate) fn new(now: Instant) -> Self {
        Self {
            answered: now,
            hang: None,
            asked: false,
        }
    }

    pub(crate) fn tick(&mut self, now: Instant) -> Tick {
        let ask = !std::mem::replace(&mut self.asked, true);
        let hang_started =
            self.hang.is_none() && now.saturating_duration_since(self.answered) >= THRESHOLD;
        if hang_started {
            self.hang = Some(self.answered);
        }
        Tick { ask, hang_started }
    }

    pub(crate) fn answer(&mut self, now: Instant) -> Option<i32> {
        self.asked = false;
        self.answered = now;
        let hang = self.hang.take()?;
        let duration = now.saturating_duration_since(hang).as_millis();
        Some(
            i32::try_from(duration).map_or(LONGEST_HANG_MILLISECONDS, |duration| {
                duration.min(LONGEST_HANG_MILLISECONDS)
            }),
        )
    }

    pub(crate) fn not_asked(&mut self) {
        self.asked = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_stall_is_one_hang_with_its_whole_duration() {
        let start = Instant::now();
        let at = |milliseconds| start + Duration::from_millis(milliseconds);
        let tick = |ask, hang_started| Tick { ask, hang_started };
        let mut watchdog = Watchdog::new(start);
        assert_eq!(watchdog.tick(at(250)), tick(true, false));
        assert_eq!(watchdog.answer(at(260)), None);
        assert_eq!(watchdog.tick(at(500)), tick(true, false));
        assert_eq!(watchdog.tick(at(2_259)), tick(false, false));
        assert_eq!(watchdog.tick(at(2_260)), tick(false, true));
        assert_eq!(watchdog.tick(at(9_000)), tick(false, false));
        assert_eq!(watchdog.answer(at(9_260)), Some(9_000));
        assert_eq!(watchdog.answer(at(9_270)), None);
        assert_eq!(watchdog.tick(at(9_300)), tick(true, false));
    }

    #[test]
    fn a_question_that_was_not_sent_is_asked_again() {
        let start = Instant::now();
        let mut watchdog = Watchdog::new(start);
        assert!(watchdog.tick(start).ask);
        watchdog.not_asked();
        assert!(watchdog.tick(start).ask);
    }

    #[test]
    fn a_reported_hang_has_an_upper_limit() {
        let start = Instant::now();
        let mut watchdog = Watchdog::new(start);
        let end = start + Duration::from_secs(3_600);
        assert!(watchdog.tick(end).hang_started);
        assert_eq!(watchdog.answer(end), Some(LONGEST_HANG_MILLISECONDS));
    }
}
