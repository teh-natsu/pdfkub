//! Keeps the custom (integrated) title bar's undecorated window truly borderless on Windows
//! (#8845, #8793, #9040).
//!
//! winit 0.30 gives an undecorated window the `WS_CAPTION | WS_BORDER` styles and hides the
//! non-client area by spreading the client rect over it (`WM_NCCALCSIZE`). On some systems the
//! desktop compositor still reserves that frame for the window surface: the content is drawn
//! offset by the caption and border, leaving a black bar at the top, while the pointer keeps the
//! un-offset client coordinates, so a click lands above the control that is drawn under it.
//!
//! PhotoCraft (storytold/photocraft#2401, #2246), VectorCraft, FigCraft and DesignCraft fixed the
//! same symptom the same way: strip `WS_CAPTION`/`WS_BORDER` and have Windows recalculate the
//! frame. winit puts the styles back whenever it changes the window flags (maximize, restore,
//! ...), so the guard runs every frame; once they are gone it only reads the style.
//!
//! Without `WS_CAPTION` Windows maximizes a window over the whole monitor, taskbar included, as
//! it does a fullscreen one; winit still draws only the work area. So while the window is
//! maximized the guard also keeps it to the work area plus the sizing border Windows hangs
//! outside it, as a captioned window gets.
//!
//! The Windows calls go through safe `winsafe` wrappers; the workspace forbids `unsafe`, and
//! winsafe cannot wrap a raw handle without it, so the window is found among the UI thread's
//! windows by its handle, as `window_placement` does.

use std::sync::Weak;

use winit::raw_window_handle::{HasWindowHandle as _, RawWindowHandle};
use winsafe::{HWND, HwndPlace, POINT, RECT, SIZE, co};

/// A guard that keeps `window` borderless; call it once per frame on the UI thread. `None` when
/// the window's handle is not a Win32 one.
pub(super) fn guard(window: &std::sync::Arc<winit::window::Window>) -> Option<Box<dyn FnMut()>> {
    let RawWindowHandle::Win32(raw) = window.window_handle().ok()?.as_raw() else { return None };
    let target = raw.hwnd.get();
    let root: Weak<winit::window::Window> = std::sync::Arc::downgrade(window);
    let guard = move || {
        // The window is gone once the app is closing.
        if root.upgrade().is_none() {
            return;
        }
        let _ = winsafe::EnumThreadWindows(winsafe::GetCurrentThreadId(), |hwnd| {
            if hwnd.ptr() as isize == target {
                strip(&hwnd);
                keep_off_the_taskbar(&hwnd);
            }
            true
        });
    };
    guard();
    Some(Box::new(guard))
}

/// Removes `WS_CAPTION`/`WS_BORDER` and has Windows recalculate the frame. A no-op once they are
/// gone, so it is cheap to call every frame.
fn strip(hwnd: &HWND) {
    let style = hwnd.style();
    let without = borderless(style);
    if without.raw() == style.raw() {
        return;
    }
    hwnd.set_style(without);
    let _ = hwnd.SetWindowPos(
        HwndPlace::None,
        POINT::new(),
        SIZE::new(),
        co::SWP::FRAMECHANGED | co::SWP::NOMOVE | co::SWP::NOSIZE | co::SWP::NOZORDER | co::SWP::NOACTIVATE,
    );
}

/// While `hwnd` is maximized, keeps it to its monitor's work area, so the taskbar stays visible
/// and usable. A no-op when it already fits, so it is cheap to call every frame.
fn keep_off_the_taskbar(hwnd: &HWND) {
    if !hwnd.IsZoomed() {
        return;
    }
    let Ok(monitor) = hwnd.MonitorFromWindow(co::MONITOR::DEFAULTTONEAREST).GetMonitorInfo() else { return };
    let dpi = hwnd.GetDpiForWindow();
    if dpi == 0 {
        return;
    }
    // The border of the normal (not maximized) window: a maximized one hangs it outside the work area.
    let Ok(frame) = winsafe::AdjustWindowRectExForDpi(RECT::default(), hwnd.style() & !co::WS::MAXIMIZE, false, hwnd.style_ex(), dpi) else {
        return;
    };
    let target = maximized_rect(monitor.rcWork, frame);
    let Ok(now) = hwnd.GetWindowRect() else { return };
    if (now.left, now.top, now.right, now.bottom) == (target.left, target.top, target.right, target.bottom) {
        return;
    }
    let _ = hwnd.SetWindowPos(
        HwndPlace::None,
        POINT { x: target.left, y: target.top },
        SIZE { cx: target.right - target.left, cy: target.bottom - target.top },
        co::SWP::NOZORDER | co::SWP::NOACTIVATE | co::SWP::NOOWNERZORDER,
    );
}

/// The maximized window's rectangle: the work area grown by the sizing border `frame` (the rectangle
/// `AdjustWindowRectEx` gives for an empty client, so its left and top are negative).
fn maximized_rect(work: RECT, frame: RECT) -> RECT {
    RECT { left: work.left + frame.left, top: work.top + frame.top, right: work.right + frame.right, bottom: work.bottom + frame.bottom }
}

/// `style` without the OS title bar and frame (`WS_CAPTION`, which already includes `WS_BORDER`).
/// The sizing border (`WS_THICKFRAME`) stays, so edge resizing and Aero snap keep working.
fn borderless(style: co::WS) -> co::WS {
    style & !(co::WS::CAPTION | co::WS::BORDER)
}

#[cfg(test)]
mod tests {
    use super::{borderless, maximized_rect};
    use winsafe::{RECT, co};

    #[test]
    fn a_maximized_window_stops_at_the_taskbar() {
        // 1536×864 at 125%, a 48-pixel taskbar at the bottom, a 6-pixel sizing border.
        let work = RECT { left: 0, top: 0, right: 1536, bottom: 816 };
        let frame = RECT { left: -6, top: -6, right: 6, bottom: 6 };
        let r = maximized_rect(work, frame);
        assert_eq!((r.left, r.top, r.right, r.bottom), (-6, -6, 1542, 822));
        // Not down to the monitor's bottom (864), where the taskbar is.
        assert!(r.bottom < 864);
    }

    #[test]
    fn the_borderless_style_drops_the_caption_and_border_only() {
        // `WS_CAPTION` is 0x00c0_0000 and already contains `WS_BORDER` (0x0080_0000).
        let decorated = co::WS::CAPTION | co::WS::BORDER | co::WS::SYSMENU | co::WS::THICKFRAME | co::WS::MAXIMIZEBOX | co::WS::MINIMIZEBOX;
        let bare = borderless(decorated);
        assert!(!bare.has(co::WS::CAPTION), "caption gone");
        assert!(!bare.has(co::WS::BORDER), "border gone");
        assert!(bare.has(co::WS::THICKFRAME), "edge resizing kept");
        assert!(bare.has(co::WS::MAXIMIZEBOX) && bare.has(co::WS::SYSMENU), "window buttons kept");
        // Already borderless: unchanged, so the per-frame call does nothing.
        assert_eq!(bare.raw(), borderless(bare).raw());
    }
}
