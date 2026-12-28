//! A machine that starts over and over. Its vmm starts it again each time that
//! it restarts itself, and also when its kernel gives up as it starts, so it
//! runs by the record, though nothing in it ever gets to. One restart is a
//! machine's own affair, as are some while it is being set up. Many within
//! moments are said on it.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// So many restarts within this time are too many.
const MANY: usize = 5;
const WITHIN: Duration = Duration::from_secs(120);

/// What a machine says that starts over and over: no figures, as each change of
/// the words is a change that the whole cluster agrees on.
const WHY: &str = "it starts over and over: its kernel or its init ends soon after each start, and its console says why";

/// When a machine restarted itself, the last [`MANY`] times.
#[derive(Debug, Default)]
pub(super) struct Restarts(VecDeque<Instant>);

impl Restarts {
    /// It restarted itself `times` more since it was last looked at.
    pub fn more(&mut self, times: u64, now: Instant) {
        let times = usize::try_from(times).unwrap_or(MANY).min(MANY);
        self.0.extend(std::iter::repeat_n(now, times));
        while self.0.len() > MANY {
            self.0.pop_front();
        }
    }

    /// What is said on the machine, for as long as there were too many of late.
    pub fn why(&self, now: Instant) -> Option<&'static str> {
        let since = self.0.front().filter(|_| self.0.len() == MANY)?;
        (now.duration_since(*since) <= WITHIN).then_some(WHY)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn some_restarts_are_the_machine_s_own_affair_and_many_within_moments_are_said() {
        let began = Instant::now();
        let after = |seconds: u64| began + Duration::from_secs(seconds);
        let mut restarts = Restarts::default();
        // Now and then, for as long as it likes.
        for at in 0..20 {
            restarts.more(1, after(at * 60));
            assert_eq!(restarts.why(after(at * 60)), None, "at minute {at}");
        }
        // Every four seconds, as they are seen every five.
        let mut restarts = Restarts::default();
        for at in 1..=4 {
            restarts.more(1, after(at * 5));
        }
        assert_eq!(restarts.why(after(20)), None);
        restarts.more(1, after(25));
        assert_eq!(restarts.why(after(25)), Some(WHY));
        // It is over once it has run for a while.
        assert_eq!(restarts.why(after(125)), Some(WHY));
        assert_eq!(restarts.why(after(126)), None);
        restarts.more(1, after(300));
        assert_eq!(restarts.why(after(300)), None);
        // Many between two looks count as many.
        restarts.more(74, after(301));
        assert_eq!(restarts.why(after(301)), Some(WHY));
    }
}
