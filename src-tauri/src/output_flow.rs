//! Keeps the output of a session from running far ahead of the terminal that shows it.
//!
//! A terminal takes text more slowly than a program can print it. What piles up in between costs
//! memory, puts off the effect of Ctrl+C, and in the end the terminal throws it away.

use std::sync::{Condvar, Mutex};
use std::time::Duration;

/// How many pieces of output, of 4 KiB at most, may wait to be shown.
const AHEAD: u64 = 512;
/// After this long without news the page is not taking part, as when its window is hidden.
const PATIENCE: Duration = Duration::from_secs(1);

#[derive(Debug, Default)]
pub(crate) struct OutputFlow {
    /// The number of the piece after the last one shown.
    shown: Mutex<u64>,
    news: Condvar,
}

impl OutputFlow {
    /// Everything before the piece `next` is on the terminal.
    pub(crate) fn shown(&self, next: u64) {
        if let Ok(mut shown) = self.shown.lock()
            && *shown < next
        {
            *shown = next;
            self.news.notify_all();
        }
    }

    /// Waits until the piece `seq`, just sent, is not too far ahead. Never for good.
    pub(crate) fn wait(&self, seq: u64) {
        self.wait_for(seq, PATIENCE);
    }

    fn wait_for(&self, seq: u64, patience: Duration) {
        let Ok(mut shown) = self.shown.lock() else {
            return;
        };
        while seq.saturating_sub(*shown) >= AHEAD {
            let before = *shown;
            let Ok((guard, waited)) = self.news.wait_timeout(shown, patience) else {
                return;
            };
            shown = guard;
            if waited.timed_out() && *shown == before {
                // Another stretch goes out before the next wait.
                *shown = seq;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{AHEAD, OutputFlow};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{Duration, Instant};

    #[test]
    fn output_waits_for_the_terminal() {
        let flow = Arc::new(OutputFlow::default());
        let sent = Arc::new(AtomicU64::new(0));
        let reader = {
            let (flow, sent) = (Arc::clone(&flow), Arc::clone(&sent));
            std::thread::spawn(move || {
                for seq in 0..AHEAD * 3 {
                    sent.store(seq + 1, Ordering::SeqCst);
                    flow.wait_for(seq, Duration::from_secs(60));
                }
            })
        };
        let mut shown = 0;
        while !reader.is_finished() {
            let now = sent.load(Ordering::SeqCst);
            assert!(now <= shown + AHEAD + 1, "{now} sent, {shown} shown");
            shown = now;
            flow.shown(shown);
            std::thread::yield_now();
        }
        reader.join().expect("reader");
    }

    #[test]
    fn a_page_that_says_nothing_does_not_stop_the_session() {
        let flow = OutputFlow::default();
        let started = Instant::now();
        for seq in 0..AHEAD * 4 {
            flow.wait_for(seq, Duration::from_millis(20));
        }
        let took = started.elapsed();
        assert!(took >= Duration::from_millis(40), "{took:?}");
        assert!(took < Duration::from_secs(5), "{took:?}");
    }
}
