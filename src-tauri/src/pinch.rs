//! Two fingers that spread or close on a touchpad. WebKitGTK enlarges the whole page with them
//! and tells the page nothing. Here the page hears of them instead, as it does in Chromium.

use std::cell::Cell;

use gtk::gdk::{self, ffi::GDK_TOUCHPAD_GESTURE_PHASE_UPDATE};
use gtk::glib::Propagation;
use gtk::prelude::*;
use tauri::{Manager, WebviewWindow};

use crate::closing::{Watchers, WindowMessage};

pub fn tell_page(window: &WebviewWindow) -> tauri::Result<()> {
    let (app, label) = (window.app_handle().clone(), window.label().to_owned());
    window.with_webview(move |webview| {
        let before = Cell::new(1.0);
        webview.inner().connect_event(move |_, event| {
            let Some(pinch) = event.downcast_ref::<gdk::EventTouchpadPinch>() else {
                return Propagation::Proceed;
            };
            // The first and the last event of a pinch have no scale of their own.
            if i32::from(pinch.as_ref().phase) == GDK_TOUCHPAD_GESTURE_PHASE_UPDATE {
                let (x, y) = pinch.position();
                let delta = wheel_delta(before.replace(pinch.scale()), pinch.scale());
                let message = WindowMessage::Pinched { x, y, delta };
                app.state::<Watchers>().tell(&label, message);
            } else {
                before.set(1.0);
            }
            Propagation::Stop
        });
    })
}

/// What Chromium writes into `deltaY` of its wheel event. Scales count from the start of a pinch.
fn wheel_delta(before: f64, now: f64) -> f64 {
    let delta = -100.0 * (now / before).ln();
    if delta.is_finite() { delta } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spreading_and_closing_the_fingers_ends_where_it_began() {
        assert!(wheel_delta(1.0, 1.1) < 0.0, "spreading brings closer");
        let there_and_back = wheel_delta(1.0, 1.5) + wheel_delta(1.5, 2.0) + wheel_delta(2.0, 1.0);
        assert!(there_and_back.abs() < 1e-9);
    }

    #[test]
    fn a_scale_that_makes_no_sense_moves_nothing() {
        for (before, now) in [(1.0, 0.0), (0.0, 1.0), (0.0, 0.0), (1.0, f64::NAN)] {
            assert_eq!(wheel_delta(before, now), 0.0);
        }
    }
}
