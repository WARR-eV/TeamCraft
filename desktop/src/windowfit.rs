//! Keeps the main window inside the work area of its screen – the part the
//! taskbar, dock or panel does not cover. The configured size (1440×900) is
//! larger than a 1366×768 laptop screen, or a 1920×1080 one at 150 %: the
//! buttons at the window's lower edge were behind the taskbar.

use tauri::{Manager, PhysicalPosition, PhysicalSize, WebviewWindow};

/// Outer position and size on the desktop, in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Rect {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

/// Where a window that reaches out of the work area goes: no larger than the
/// area and moved into it, as little as needed. `None` when it fits, up to
/// `slack` pixels on a side: Windows counts an invisible resize border to the
/// window, which reaches that far out of a snapped one.
fn fitted(window: Rect, area: Rect, slack: u32) -> Option<Rect> {
    let ends = |start: i32, length: u32| i64::from(start) + i64::from(length);
    let slack_px = i64::from(slack);
    let fits = i64::from(window.x) >= i64::from(area.x) - slack_px
        && i64::from(window.y) >= i64::from(area.y) - slack_px
        && ends(window.x, window.width) <= ends(area.x, area.width) + slack_px
        && ends(window.y, window.height) <= ends(area.y, area.height) + slack_px;
    if fits {
        return None;
    }
    let width = window.width.min(area.width);
    let height = window.height.min(area.height);
    let place = |at: i32, length: u32, start: i32, room: u32| {
        let last = i64::from(start) + i64::from(room - length);
        i64::from(at).clamp(i64::from(start), last) as i32
    };
    Some(Rect {
        x: place(window.x, width, area.x, area.width),
        y: place(window.y, height, area.y, area.height),
        width,
        height,
    })
}

/// Shrinks and moves `window` so that it lies in the work area of the screen
/// it is on. A maximized, full-screen or minimized window is left alone, and
/// so is one that fits. Called at the start and when the window is brought up.
pub(crate) fn fit_to_work_area(window: &WebviewWindow) {
    if window.is_maximized().unwrap_or(true)
        || window.is_fullscreen().unwrap_or(true)
        || window.is_minimized().unwrap_or(true)
    {
        return;
    }
    // a window off every screen (one was unplugged) comes to the primary one
    let monitor = match window.current_monitor() {
        Ok(Some(monitor)) => monitor,
        _ => match window.primary_monitor() {
            Ok(Some(monitor)) => monitor,
            _ => return,
        },
    };
    let (Ok(position), Ok(outer), Ok(inner)) = (
        window.outer_position(),
        window.outer_size(),
        window.inner_size(),
    ) else {
        return;
    };
    let scale = monitor.scale_factor();
    let area = monitor.work_area();
    let current = Rect {
        x: position.x,
        y: position.y,
        width: outer.width,
        height: outer.height,
    };
    let area = Rect {
        x: area.position.x,
        y: area.position.y,
        width: area.size.width,
        height: area.size.height,
    };
    let Some(new) = fitted(current, area, (10.0 * scale).round() as u32) else {
        return;
    };
    // sizes are set without the frame (title bar, menu, borders)
    let width = new
        .width
        .saturating_sub(outer.width.saturating_sub(inner.width));
    let height = new
        .height
        .saturating_sub(outer.height.saturating_sub(inner.height));
    if (new.width, new.height) != (current.width, current.height) {
        lower_min_size(window, width, height, scale);
        let _ = window.set_size(PhysicalSize::new(width, height));
    }
    let _ = window.set_position(PhysicalPosition::new(new.x, new.y));
}

/// The configured minimum size (980×620) may not fit either, at 150 % on a
/// small screen: it would undo the new size.
fn lower_min_size(window: &WebviewWindow, width: u32, height: u32, scale: f64) {
    let Some(config) = window
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == window.label())
    else {
        return;
    };
    let (Some(min_width), Some(min_height)) = (config.min_width, config.min_height) else {
        return;
    };
    let min_width = (min_width * scale).round() as u32;
    let min_height = (min_height * scale).round() as u32;
    if min_width > width || min_height > height {
        let _ = window.set_min_size(Some(PhysicalSize::new(
            min_width.min(width),
            min_height.min(height),
        )));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: i32, y: i32, width: u32, height: u32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    // a 1366×768 screen with a 40 px taskbar
    const LAPTOP: (u32, u32) = (1366, 728);

    #[test]
    fn a_window_larger_than_the_screen_fills_the_work_area() {
        let area = rect(0, 0, LAPTOP.0, LAPTOP.1);
        assert_eq!(fitted(rect(-45, -90, 1456, 959), area, 10), Some(area));
    }

    #[test]
    fn a_window_below_the_taskbar_moves_up_and_keeps_its_size() {
        let area = rect(0, 0, LAPTOP.0, LAPTOP.1);
        assert_eq!(
            fitted(rect(100, 200, 1000, 650), area, 10),
            Some(rect(100, 78, 1000, 650))
        );
    }

    #[test]
    fn a_window_that_fits_or_is_snapped_stays() {
        let area = rect(0, 0, LAPTOP.0, LAPTOP.1);
        assert_eq!(fitted(rect(100, 50, 1000, 650), area, 10), None);
        // left half, with the invisible border of Windows
        assert_eq!(fitted(rect(-7, 0, 697, 735), area, 10), None);
    }

    #[test]
    fn the_screen_left_of_the_primary_one_and_a_taskbar_at_the_top() {
        let area = rect(-1920, 40, 1920, 1040);
        assert_eq!(
            fitted(rect(-2000, 0, 1440, 900), area, 10),
            Some(rect(-1920, 40, 1440, 900))
        );
    }
}
