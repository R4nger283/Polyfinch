//! Asks the page before the window closes, without ever trapping the user in it.
//!
//! The page answers twice: "asking" at once, which only shows that it is alive, and then "close"
//! or "stay" whenever the user has decided. The window closes without an answer when
//! - no page is listening (it did not load, or its web process has crashed),
//! - the page stays silent for [`SILENCE_LIMIT`]: nothing in the app may block it for that long,
//! - the page is alive but its question seems not to be on the screen, so the user keeps
//!   pressing the close button ([`PRESSES_TO_FORCE`]).
//!
//! In all these cases the recovery data stays and is offered at the next start.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;

use crate::files::FileRef;

pub const SILENCE_LIMIT: Duration = Duration::from_secs(5);
const PRESSES_TO_FORCE: u32 = 3;
/// A nervous triple click is not a decision.
const TIME_TO_FORCE: Duration = Duration::from_secs(2);

/// What the shell tells the page without being asked.
#[derive(Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum WindowMessage {
    CloseRequested,
    DragEntered,
    DragLeft,
    FilesDropped {
        files: Vec<FileRef>,
        /// From the left and from above, in the pixels of the page.
        place: [f64; 2],
    },
    /// From outside, see `launch.rs`.
    FileOpened {
        file: FileRef,
    },
    /// See `pinch.rs`.
    #[cfg(target_os = "linux")]
    Pinched {
        x: f64,
        y: f64,
        delta: f64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CloseAnswer {
    Asking,
    Close,
    Stay,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Decision {
    Close,
    /// The page was asked; look again after [`SILENCE_LIMIT`] with this number.
    Ask(u64),
    Wait,
}

/// The page of every window that listens, by window label.
#[derive(Default)]
pub struct Watchers(Mutex<HashMap<String, Watcher>>);

struct Watcher {
    channel: Channel<WindowMessage>,
    questions: Questions,
}

impl Watchers {
    pub fn listen(&self, window: &str, channel: Channel<WindowMessage>) {
        let watcher = Watcher {
            channel,
            questions: Questions::default(),
        };
        // Kept until the lock is free: dropping a channel calls into the web view.
        let _before = self.lock().insert(window.to_owned(), watcher);
    }

    pub fn has(&self, window: &str) -> bool {
        self.lock().contains_key(window)
    }

    /// The page was closed or is loading again.
    pub fn forget(&self, window: &str) {
        let watcher = self.lock().remove(window);
        // A channel that is dropped tells its page so. That page is gone, and the new one would
        // only log a warning about a message it does not understand.
        std::mem::forget(watcher);
    }

    pub fn tell(&self, window: &str, message: WindowMessage) {
        let channel = self.lock().get(window).map(|it| it.channel.clone());
        if let Some(channel) = channel
            && let Err(error) = channel.send(message)
        {
            log::warn!("The page could not be told: {error}");
        }
    }

    pub fn close_pressed(&self, window: &str) -> Decision {
        let decision = match self.lock().get_mut(window) {
            Some(watcher) => watcher.questions.press(Instant::now()),
            None => Decision::Close,
        };
        if matches!(decision, Decision::Ask(_)) {
            self.tell(window, WindowMessage::CloseRequested);
        }
        decision
    }

    pub fn is_silent(&self, window: &str, number: u64) -> bool {
        let watchers = self.lock();
        watchers
            .get(window)
            .is_some_and(|watcher| watcher.questions.is_silent(number))
    }

    /// Whether the window should close now.
    pub fn answered(&self, window: &str, answer: CloseAnswer) -> bool {
        if let Some(watcher) = self.lock().get_mut(window) {
            watcher.questions.answer(answer);
        }
        answer == CloseAnswer::Close
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, Watcher>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[derive(Default)]
struct Questions {
    asked: u64,
    open: Option<Question>,
}

struct Question {
    since: Instant,
    heard: bool,
    presses: u32,
}

impl Questions {
    fn press(&mut self, now: Instant) -> Decision {
        let Some(question) = &mut self.open else {
            self.asked += 1;
            self.open = Some(Question {
                since: now,
                heard: false,
                presses: 1,
            });
            return Decision::Ask(self.asked);
        };
        question.presses += 1;
        let is_forced = question.presses >= PRESSES_TO_FORCE
            && now.duration_since(question.since) >= TIME_TO_FORCE;
        if is_forced {
            Decision::Close
        } else {
            Decision::Wait
        }
    }

    fn answer(&mut self, answer: CloseAnswer) {
        match (answer, &mut self.open) {
            (CloseAnswer::Asking, Some(question)) => question.heard = true,
            (CloseAnswer::Asking, None) => {}
            (CloseAnswer::Close | CloseAnswer::Stay, open) => *open = None,
        }
    }

    fn is_silent(&self, number: u64) -> bool {
        self.asked == number && self.open.as_ref().is_some_and(|question| !question.heard)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    #[test]
    fn a_window_whose_page_is_not_listening_closes_at_once() {
        assert_eq!(Watchers::default().close_pressed("main"), Decision::Close);
    }

    #[test]
    fn only_a_page_that_gives_no_sign_of_life_is_silent() {
        let mut questions = Questions::default();
        assert_eq!(questions.press(Instant::now()), Decision::Ask(1));
        assert!(questions.is_silent(1));
        questions.answer(CloseAnswer::Asking);
        assert!(!questions.is_silent(1));
    }

    #[test]
    fn staying_ends_the_question_and_the_next_press_asks_again() {
        let mut questions = Questions::default();
        questions.press(Instant::now());
        questions.answer(CloseAnswer::Stay);
        assert!(!questions.is_silent(1));
        assert_eq!(questions.press(Instant::now()), Decision::Ask(2));
        // The timer of the first question must not close the window during the second.
        assert!(!questions.is_silent(1));
        assert!(questions.is_silent(2));
    }

    #[test]
    fn insisting_closes_a_window_whose_question_nobody_sees() {
        let mut questions = Questions::default();
        let start = Instant::now();
        questions.press(start);
        questions.answer(CloseAnswer::Asking);
        assert_eq!(questions.press(start + SECOND), Decision::Wait);
        // The third press comes too fast to be meant.
        assert_eq!(questions.press(start + SECOND), Decision::Wait);
        assert_eq!(questions.press(start + 3 * SECOND), Decision::Close);
    }

    #[test]
    fn two_presses_are_not_enough_however_long_the_user_thinks() {
        let mut questions = Questions::default();
        let start = Instant::now();
        questions.press(start);
        questions.answer(CloseAnswer::Asking);
        assert_eq!(questions.press(start + 100 * SECOND), Decision::Wait);
    }

    #[test]
    fn messages_and_answers_have_the_names_of_the_interface_contract() {
        let json = |message| serde_json::to_string(&message).unwrap();
        assert_eq!(
            json(WindowMessage::CloseRequested),
            r#"{"kind":"closeRequested"}"#
        );
        assert_eq!(
            json(WindowMessage::FilesDropped {
                files: vec![],
                place: [30.5, 4.0],
            }),
            r#"{"kind":"filesDropped","files":[],"place":[30.5,4.0]}"#
        );
        for (name, expected) in [
            ("asking", CloseAnswer::Asking),
            ("close", CloseAnswer::Close),
            ("stay", CloseAnswer::Stay),
        ] {
            let answer: CloseAnswer = serde_json::from_value(name.into()).unwrap();
            assert_eq!(answer, expected);
        }
    }
}
