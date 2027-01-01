//! The small window in the bottom right corner that shows the child a message.
//!
//! **Why not the system's own message box.** `WTSSendMessageW` works from the service with no
//! helper at all, and it is still the fallback. But Windows puts that box in the middle of the
//! screen and gives it the keyboard, so a warning that ten minutes were left covered the game it
//! was about, and the next key the child pressed closed it unread. It takes no position.
//!
//! So `nestwatch helper --notice` runs in the child's session and opens a window of its own: in the
//! corner, above other windows, never taking the keyboard, gone after [`LIFETIME`] or a click.
//!
//! **A warning must not be lost to this.** The helper answers [`SHOWN`] only once the window is on
//! the screen, and [`deliver`] waits for it. Anything else — the helper could not start, was
//! killed, said nothing in time, or declined because a game has the whole screen — and
//! `session::notify_active_session` shows the message box instead.
//!
//! The message goes over stdin, not the command line, which every program of the child's can read.
//!
//! Placement, the hand-over and the reading are plain code that runs and is tested on any platform;
//! only `window` is Windows.

use std::io::{Read, Write};
use std::sync::mpsc;
use std::time::Duration;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

/// How long a message stays before it closes by itself. Long enough to read a "locking soon"
/// warning, short enough not to linger. The message box uses the same.
pub(crate) const LIFETIME: Duration = Duration::from_secs(30);

/// What the helper writes to stdout once the window is on the screen.
const SHOWN: &[u8] = b"shown\n";

/// The most the helper reads. Far above the longest message a parent can send, with room for how
/// JSON writes it.
const MAX_INPUT: u64 = 16 * 1024;

/// A message for the child.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Notice {
    pub(crate) title: String,
    pub(crate) body: String,
}

/// A rectangle on the desktop, in pixels. The right and bottom edges are just outside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Area {
    pub(crate) left: i32,
    pub(crate) top: i32,
    pub(crate) right: i32,
    pub(crate) bottom: i32,
}

/// Read the message the service sends. The helper runs as the child, so what arrives here is no
/// more trusted than the child is; the bound is so that it cannot be endless.
pub(crate) fn read(from: impl Read) -> Result<Notice> {
    // One that is longer is cut off here, and what is left does not parse.
    serde_json::from_reader(from.take(MAX_INPUT)).context("not a message")
}

/// Hand `notice` to a helper through its stdin and stdout, and say whether it showed it within
/// `patience`.
///
/// On a thread, because neither pipe has a timeout of its own. On `false` the caller ends the
/// helper, which closes both pipes and so ends the thread.
pub(crate) fn deliver(
    notice: &Notice,
    mut stdin: impl Write + Send + 'static,
    mut stdout: impl Read + Send + 'static,
    patience: Duration,
) -> bool {
    let Ok(message) = serde_json::to_vec(notice) else {
        return false;
    };
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        // A failed write needs no word of its own: a helper that is gone answers nothing either.
        let _ = stdin.write_all(&message);
        // The helper reads to the end of its input, so the pipe has to close before it can answer.
        drop(stdin);
        let mut said = [0; SHOWN.len()];
        let _ = tx.send(stdout.read_exact(&mut said).is_ok() && said == SHOWN);
    });
    rx.recv_timeout(patience).unwrap_or(false)
}

/// Where a window of this size goes: the bottom right of `work`, `gap` from its edges, above any
/// of the messages `open` there already.
pub(crate) fn place(work: Area, width: i32, height: i32, gap: i32, open: &[Area]) -> (i32, i32) {
    let right = work.right - gap;
    let left = right - width;
    let corner = work.bottom - gap;

    // Lowest first, so one pass is enough: having moved above one, only those higher up are left.
    let mut open: Vec<Area> = open
        .iter()
        .copied()
        .filter(|a| a.left < right && a.right > left)
        .collect();
    open.sort_by_key(|a| std::cmp::Reverse(a.bottom));
    let mut bottom = corner;
    for a in open {
        if a.top < bottom && a.bottom + gap > bottom - height {
            bottom = a.top - gap;
        }
    }

    // No room left. Covering an older message is better than showing a new one off the screen.
    if bottom - height < work.top {
        bottom = corner;
    }
    (left, bottom - height)
}

/// `px` as designed for an ordinary screen, on one scaled to `dpi`.
pub(crate) fn scaled(px: i32, dpi: u32) -> i32 {
    px * dpi as i32 / 96
}

/// `helper --notice`: read one message from stdin, show it, say so, and stay until it closes.
pub fn run() -> Result<()> {
    #[cfg(windows)]
    {
        let notice = read(std::io::stdin().lock())?;
        window::open(&notice)?;
        // Said only now: this is what stops the service from showing the message box as well. If
        // the service is gone there is nobody to tell, and the child can still read the message.
        let mut out = std::io::stdout().lock();
        let _ = out.write_all(SHOWN).and_then(|()| out.flush());
        window::wait();
        Ok(())
    }
    #[cfg(not(windows))]
    {
        anyhow::bail!("the corner message is Windows-only")
    }
}

#[cfg(windows)]
mod window;

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn notice(title: &str, body: &str) -> Notice {
        Notice {
            title: title.into(),
            body: body.into(),
        }
    }

    /// A helper: what it was sent, and what it answers. Holding `answer` open keeps it running.
    struct Stdin(mpsc::Sender<Vec<u8>>);

    impl Write for Stdin {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            let _ = self.0.send(buf.to_vec());
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// Stdout of a helper that is running but silent, until the sender is dropped.
    struct Silent(mpsc::Receiver<()>);

    impl Read for Silent {
        fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
            let _ = self.0.recv();
            Ok(0)
        }
    }

    /// What [`deliver`] says when the helper answers `answer` and then ends.
    fn delivered(answer: &'static [u8]) -> bool {
        let (tx, _rx) = mpsc::channel();
        deliver(
            &notice("Screen time", "15 minutes left."),
            Stdin(tx),
            answer,
            Duration::from_secs(5),
        )
    }

    #[test]
    fn the_helper_reads_the_message_the_service_sent() {
        let (tx, rx) = mpsc::channel();
        let sent = notice(
            "Ekran süresi",
            "“Minecraft” 5 dk sonra kapanacak.\nTamam mı?",
        );
        assert!(deliver(&sent, Stdin(tx), SHOWN, Duration::from_secs(5)));
        // The writer is dropped with the hand-over, so this ends — as the helper's own read does.
        let bytes: Vec<u8> = rx.iter().flatten().collect();
        assert_eq!(read(&bytes[..]).expect("what was sent reads back"), sent);
    }

    #[test]
    fn a_message_counts_as_shown_only_when_the_helper_says_so() {
        assert!(delivered(b"shown\n"));
        // It started and gave up: a full-screen game, or no window. The message box takes over.
        assert!(!delivered(b""));
        assert!(!delivered(b"show"), "cut off before the end");
        assert!(!delivered(b"error\n"));
    }

    /// A helper that hangs must not hold the enforcer, which closes apps after it warns.
    #[test]
    fn a_silent_helper_is_given_up_on() {
        let (tx, _rx) = mpsc::channel();
        let (_running, silent) = mpsc::channel();
        let started = Instant::now();
        assert!(!deliver(
            &notice("a", "b"),
            Stdin(tx),
            Silent(silent),
            Duration::from_millis(50),
        ));
        assert!(started.elapsed() >= Duration::from_millis(50));
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn input_that_is_not_a_message_is_refused() {
        assert!(read(&b""[..]).is_err());
        assert!(read(&b"{\"title\":\"a\"}"[..]).is_err());
        let long = |body: usize| {
            serde_json::to_vec(&notice("", &"x".repeat(body))).expect("a message serialises")
        };
        let spare = MAX_INPUT as usize - long(0).len();
        assert!(read(&long(spare)[..]).is_ok(), "exactly as long as allowed");
        assert!(read(&long(spare + 1)[..]).is_err(), "one byte longer");
    }

    /// The longest message a parent can send, in characters that take the most room as JSON.
    #[test]
    fn the_longest_message_a_parent_can_send_fits() {
        let body = "\u{1}".repeat(crate::api::MAX_MESSAGE_CHARS);
        let sent = serde_json::to_vec(&notice("Een bericht", &body)).expect("serialises");
        assert!(read(&sent[..]).is_ok(), "{} bytes", sent.len());
    }

    const WORK: Area = Area {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1040,
    };

    /// The rectangle [`place`] puts a window of this size in.
    fn put(work: Area, width: i32, height: i32, open: &[Area]) -> Area {
        let (left, top) = place(work, width, height, 16, open);
        Area {
            left,
            top,
            right: left + width,
            bottom: top + height,
        }
    }

    #[test]
    fn a_message_goes_in_the_bottom_right_corner() {
        let at = put(WORK, 380, 100, &[]);
        assert_eq!((at.right, at.bottom), (1920 - 16, 1040 - 16));

        // The same corner of a second screen, to the left of and above the main one.
        let other = Area {
            left: -1280,
            top: -200,
            right: 0,
            bottom: 824,
        };
        let at = put(other, 380, 100, &[]);
        assert_eq!((at.right, at.bottom), (-16, 808));
    }

    #[test]
    fn a_second_message_goes_above_the_first() {
        let first = put(WORK, 380, 100, &[]);
        let second = put(WORK, 380, 140, &[first]);
        assert_eq!(second.right, first.right);
        assert_eq!(second.bottom, first.top - 16);
        // In whichever order Windows lists them.
        for open in [[first, second], [second, first]] {
            let third = put(WORK, 380, 60, &open);
            assert_eq!(third.bottom, second.top - 16);
        }
    }

    #[test]
    fn a_message_takes_the_room_an_older_one_left() {
        let first = put(WORK, 380, 100, &[]);
        let second = put(WORK, 380, 100, &[first]);
        // The first has closed. One as tall fits below the second; a taller one would crowd it.
        assert_eq!(put(WORK, 380, 100, &[second]), first);
        assert_eq!(put(WORK, 380, 101, &[second]).bottom, second.top - 16);
    }

    #[test]
    fn a_message_on_another_screen_is_not_in_the_way() {
        let at = put(WORK, 380, 100, &[]);
        let right_of = Area {
            left: at.right,
            right: 3840,
            ..at
        };
        let left_of = Area {
            left: -400,
            right: at.left,
            ..at
        };
        assert_eq!(put(WORK, 380, 100, &[right_of, left_of]), at);

        // On a screen below the main one a message starts under this corner, or level with it.
        for top in [at.bottom, 1900] {
            let below = Area {
                top,
                bottom: top + 100,
                ..at
            };
            assert_eq!(put(WORK, 380, 100, &[below]), at, "{top}");
        }
    }

    /// Covering an older message is better than putting a new one off the screen.
    #[test]
    fn with_no_room_left_a_message_takes_the_corner() {
        let corner = put(WORK, 380, 100, &[]);
        let tall = Area {
            top: 100 + 16,
            ..corner
        };
        assert_eq!(
            put(WORK, 380, 100, &[tall]).top,
            0,
            "exactly room for one more"
        );
        let taller = Area { top: 115, ..tall };
        assert_eq!(put(WORK, 380, 100, &[taller]), corner);
    }

    #[test]
    fn sizes_follow_the_screens_scale() {
        assert_eq!(scaled(380, 96), 380);
        assert_eq!(scaled(380, 144), 570);
        assert_eq!(scaled(16, 192), 32);
    }
}
