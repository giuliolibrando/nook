//! Keeps the output of a session from running far ahead of the terminal that shows it.
//!
//! A terminal takes text more slowly than a program can print it. What piles up in between costs
//! memory, puts off the effect of Ctrl+C, and in the end the terminal throws it away.

use std::io::Read;
use std::sync::mpsc::{Receiver, sync_channel};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

/// How many pieces of output may wait to be shown.
const AHEAD: u64 = 128;
/// From this size on, a piece takes no more output in.
const LARGE: usize = 16 * 1024;
/// How long output is put together after a piece has gone out.
const GAP: Duration = Duration::from_millis(4);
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

/// The output of a program in pieces. Each one costs the page some work, and a program can write
/// thousands of times a second: what comes shortly after a piece goes out together.
pub(crate) struct Pieces {
    read: Receiver<Vec<u8>>,
    last: Option<Instant>,
}

impl Pieces {
    /// Starts to read, in a thread of its own.
    pub(crate) fn of(
        name: String,
        mut reader: impl Read + Send + 'static,
    ) -> std::io::Result<Self> {
        let (found, read) = sync_channel(64);
        std::thread::Builder::new().name(name).spawn(move || {
            let mut buf = [0u8; 4096];
            while let Ok(n @ 1..) = reader.read(&mut buf) {
                if found.send(buf[..n].to_vec()).is_err() {
                    break;
                }
            }
        })?;
        Ok(Self { read, last: None })
    }
}

impl Iterator for Pieces {
    type Item = Vec<u8>;

    fn next(&mut self) -> Option<Vec<u8>> {
        let mut piece = self.read.recv().ok()?;
        while piece.len() < LARGE {
            let left = self
                .last
                .map_or(Duration::ZERO, |last| GAP.saturating_sub(last.elapsed()));
            // Even with no time left, `recv_timeout` gives what is already there.
            let Ok(more) = self.read.recv_timeout(left) else {
                break;
            };
            piece.extend_from_slice(&more);
        }
        self.last = Some(Instant::now());
        Some(piece)
    }
}

#[cfg(test)]
mod tests {
    use super::{AHEAD, LARGE, OutputFlow, Pieces};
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
    fn many_small_writes_become_few_pieces_and_nothing_is_lost() {
        struct Lines(u32);
        impl std::io::Read for Lines {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                if self.0 == 20_000 {
                    return Ok(0);
                }
                let line = format!("{:05}\r\n", self.0);
                self.0 += 1;
                buf[..7].copy_from_slice(line.as_bytes());
                Ok(7)
            }
        }
        let pieces: Vec<_> = Pieces::of("lines".into(), Lines(0)).unwrap().collect();
        assert!(pieces.len() < 2_000, "{}", pieces.len());
        assert!(pieces.iter().all(|piece| piece.len() < LARGE + 4096));
        let expected = (0..20_000).flat_map(|n| format!("{n:05}\r\n").into_bytes());
        assert!(pieces.concat().into_iter().eq(expected));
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
