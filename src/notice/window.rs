//! The window itself. See the parent module for why it exists and what happens when it cannot open.
//!
//! One window, drawn by hand: a dark card with a bar of colour, a heading and the message. There is
//! nothing to press but the card, so there are no controls in it.
//!
//! **It must never take the keyboard.** The child is usually in a game, and a window that takes the
//! focus pauses it or swallows the next key. Three things together see to that: `WS_EX_NOACTIVATE`,
//! being shown with `SWP_NOACTIVATE`, and answering a click with `MA_NOACTIVATE`.

use std::sync::Once;

use anyhow::{Context, Result};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateFontW, CreateSolidBrush,
    DEFAULT_CHARSET, DRAW_TEXT_FORMAT, DT_CALCRECT, DT_EDITCONTROL, DT_NOPREFIX, DT_RIGHT,
    DT_WORDBREAK, DeleteObject, DrawTextW, EndPaint, FW_NORMAL, FW_SEMIBOLD, FillRect, GetDC,
    GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint,
    MonitorFromWindow, OUT_DEFAULT_PRECIS, PAINTSTRUCT, ReleaseDC, SelectObject, SetBkMode,
    SetTextColor, TRANSPARENT,
};
use windows::Win32::System::Diagnostics::Debug::MessageBeep;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState};
use windows::Win32::UI::WindowsAndMessaging::{
    CS_DROPSHADOW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, FindWindowExW,
    GWLP_USERDATA, GetClientRect, GetForegroundWindow, GetMessageW, GetWindowLongPtrW,
    GetWindowRect, HWND_TOPMOST, IDC_ARROW, IsWindowVisible, LoadCursorW, MA_NOACTIVATE,
    MB_ICONWARNING, MSG, PostQuitMessage, RegisterClassW, SWP_NOACTIVATE, SWP_SHOWWINDOW, SetTimer,
    SetWindowLongPtrW, SetWindowPos, WM_DESTROY, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_PAINT,
    WM_TIMER, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{PCWSTR, w};

use super::{Area, LIFETIME, Notice, place, scaled};

/// Every message window has this class, which is how a new one finds those already open.
const CLASS: PCWSTR = w!("NestwatchNotice");

// Sizes as designed for an ordinary screen; see `scaled`.
const WIDTH: i32 = 380;
const PADDING: i32 = 16;
const GAP: i32 = 16;
const BAR: i32 = 5;
const TITLE_PX: i32 = 17;
const BODY_PX: i32 = 16;
const TITLE_SPACE: i32 = 6;

// Written as 0x00BBGGRR, which is how Windows reads a colour. Fixed rather than following the
// child's theme: this has to stand out from whatever is behind it.
const CARD: COLORREF = COLORREF(0x0037_291f);
const ACCENT: COLORREF = COLORREF(0x000b_9ef5);
const TITLE: COLORREF = COLORREF(0x00ff_ffff);
const BODY: COLORREF = COLORREF(0x00eb_e7e5);

/// Most message windows looked for. A list that changes while it is walked could go round.
const MAX_OPEN: usize = 32;

/// What a window needs to paint itself.
struct Card {
    title: Vec<u16>,
    body: Vec<u16>,
    dpi: u32,
}

/// Open the window and return once it is on the screen.
///
/// An error means nothing was shown, and the service falls back to the message box. One of them is
/// not a failure: while a game has the whole screen to itself, no other window appears over it. The
/// message box does, by taking the game out of the way.
pub(super) fn open(notice: &Notice) -> Result<HWND> {
    crate::control::windows::ensure_dpi_aware();
    // SAFETY: takes nothing and returns its answer by value.
    if unsafe { SHQueryUserNotificationState() } == Ok(QUNS_RUNNING_D3D_FULL_SCREEN) {
        anyhow::bail!("a full-screen game has the screen");
    }
    register();

    let (monitor, work) = work_area()?;
    // Leaked on purpose: the window keeps a pointer to it, and this process shows one message and
    // ends.
    let card: &'static Card = Box::leak(Box::new(Card {
        title: notice.title.encode_utf16().collect(),
        body: notice.body.encode_utf16().collect(),
        dpi: dpi_of(monitor),
    }));

    let gap = scaled(GAP, card.dpi);
    let width = scaled(WIDTH, card.dpi);
    // A message of nothing but new lines is taller than any screen. What does not fit is cut off.
    let height = measure(card, width).min(work.bottom - work.top - 2 * gap);
    let (x, y) = place(work, width, height, gap, &already_open());

    // A screen reader reads a window's name, and there is nothing else in this one to read.
    let name: Vec<u16> = format!("{}: {}\0", notice.title, notice.body)
        .encode_utf16()
        .collect();
    // SAFETY: Win32 window FFI. `name` outlives the call that borrows it, `CLASS` was registered
    // above, and `card` lives until the process ends, so the pointer stored in the window is valid
    // for every message it will ever receive.
    unsafe {
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            CLASS,
            PCWSTR(name.as_ptr()),
            WS_POPUP,
            x,
            y,
            width,
            height,
            None,
            None,
            None,
            None,
        )
        .context("CreateWindowExW")?;
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, std::ptr::from_ref(card) as isize);
        if SetTimer(Some(hwnd), 1, LIFETIME.as_millis() as u32, None) == 0 {
            // Without it the message would stay until it is clicked.
            let _ = DestroyWindow(hwnd);
            anyhow::bail!("SetTimer failed");
        }
        SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            x,
            y,
            width,
            height,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        )
        .context("SetWindowPos")?;
        // The sound the message box makes. With nothing taking the keyboard any more, it is what
        // tells a child who is looking elsewhere that there is something to read.
        let _ = MessageBeep(MB_ICONWARNING);
        Ok(hwnd)
    }
}

/// Handle the window's messages until it closes.
pub(super) fn wait() {
    let mut msg = MSG::default();
    // SAFETY: `msg` is owned by this frame. `> 0` because an error is -1, which would spin.
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            DispatchMessageW(&msg);
        }
    }
}

/// Tell Windows about the kind of window this is. If it refuses, `CreateWindowExW` fails and says
/// so, which is why the answer is not looked at here.
fn register() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        // SAFETY: Win32 class FFI. `CLASS` is a static string and `on_message` a plain function.
        // The brush belongs to Windows once the class has it.
        unsafe {
            let class = WNDCLASSW {
                style: CS_DROPSHADOW,
                lpfnWndProc: Some(on_message),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                hbrBackground: CreateSolidBrush(CARD),
                lpszClassName: CLASS,
                ..Default::default()
            };
            RegisterClassW(&class);
        }
    });
}

/// The screen the child is looking at, and the part of it the taskbar leaves free.
fn work_area() -> Result<(HMONITOR, Area)> {
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: Win32 monitor FFI. `info` is sized as the call requires and owned by this frame; the
    // window handle is an opaque value that may be null, which the default covers.
    let (monitor, ok) = unsafe {
        let front = GetForegroundWindow();
        let monitor = if front.is_invalid() {
            MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY)
        } else {
            MonitorFromWindow(front, MONITOR_DEFAULTTOPRIMARY)
        };
        (monitor, GetMonitorInfoW(monitor, &mut info))
    };
    anyhow::ensure!(ok.as_bool(), "GetMonitorInfoW failed");
    Ok((monitor, area(info.rcWork)))
}

fn area(r: RECT) -> Area {
    Area {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}

fn dpi_of(monitor: HMONITOR) -> u32 {
    let (mut x, mut y) = (0, 0);
    // SAFETY: both out-parameters are owned by this frame.
    match unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y) } {
        Ok(()) if x > 0 => x,
        _ => 96,
    }
}

/// Where the messages still on the screen are. Each has a process of its own.
fn already_open() -> Vec<Area> {
    let mut open = Vec::new();
    let mut last = None;
    for _ in 0..MAX_OPEN {
        // SAFETY: Win32 window FFI. The handles are opaque values; one that closed in the meantime
        // makes the call fail, which ends the walk.
        unsafe {
            let Ok(hwnd) = FindWindowExW(None, last, CLASS, None) else {
                break;
            };
            let mut rect = RECT::default();
            if IsWindowVisible(hwnd).as_bool() && GetWindowRect(hwnd, &mut rect).is_ok() {
                open.push(area(rect));
            }
            last = Some(hwnd);
        }
    }
    open
}

/// How tall the card has to be for its text.
fn measure(card: &Card, width: i32) -> i32 {
    // SAFETY: the screen's device context is released in the same block and used only in between.
    unsafe {
        let hdc = GetDC(None);
        let height = draw(hdc, card, width, DT_CALCRECT);
        ReleaseDC(None, hdc);
        height
    }
}

/// Draw the card's text and return the height the card needs. With `DT_CALCRECT` it only measures,
/// so the size and the drawing cannot come to differ.
///
/// # Safety
///
/// `hdc` must be a device context that stays valid for the call.
unsafe fn draw(hdc: HDC, card: &Card, width: i32, only: DRAW_TEXT_FORMAT) -> i32 {
    let px = |n| scaled(n, card.dpi);
    let (left, right) = (px(BAR + PADDING), width - px(PADDING));
    let mut y = px(PADDING);

    let lines = [
        (&card.title, TITLE_PX, FW_SEMIBOLD.0, TITLE, TITLE_SPACE),
        (&card.body, BODY_PX, FW_NORMAL.0, BODY, PADDING),
    ];
    for (n, (text, size, weight, colour, below)) in lines.into_iter().enumerate() {
        // SAFETY: Win32 drawing FFI on the caller's device context. The font is put back out of it
        // before it is deleted, and every buffer is owned by this frame.
        unsafe {
            let font = CreateFontW(
                -px(size),
                0,
                0,
                0,
                weight as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                0,
                w!("Segoe UI"),
            );
            let before = SelectObject(hdc, font.into());
            SetBkMode(hdc, TRANSPARENT);
            SetTextColor(hdc, colour);

            let mut at = RECT {
                left,
                top: y,
                right,
                bottom: i32::MAX / 2,
            };
            if n == 0 {
                // A cross in the corner says the card can be closed. All of it answers a click.
                let mut cross = [0x00d7];
                DrawTextW(
                    hdc,
                    &mut cross,
                    &mut at.clone(),
                    DT_RIGHT | DT_NOPREFIX | only,
                );
                at.right -= px(size + PADDING);
            }
            // `DT_NOPREFIX`: an `&` a parent types is an `&`. `DT_EDITCONTROL`: a word longer than
            // the card, such as a web address, is broken instead of running out of it.
            let mut text = text.clone();
            let height = DrawTextW(
                hdc,
                &mut text,
                &mut at,
                DT_WORDBREAK | DT_NOPREFIX | DT_EDITCONTROL | only,
            );
            y += height + px(below);

            SelectObject(hdc, before);
            let _ = DeleteObject(font.into());
        }
    }
    y
}

/// The window's messages.
///
/// A panic here ends the process, because it cannot cross into Windows; see `watcher`, which has
/// the same rule for the same reason. Nothing below can.
unsafe extern "system" fn on_message(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: Win32 window FFI on the window this message is for. The stored pointer is null until
    // `open` sets it to a `Card` that is never freed.
    unsafe {
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let card = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Card;
                let mut all = RECT::default();
                if let Some(card) = card.as_ref()
                    && GetClientRect(hwnd, &mut all).is_ok()
                {
                    let bar = RECT {
                        right: scaled(BAR, card.dpi),
                        ..all
                    };
                    let accent = CreateSolidBrush(ACCENT);
                    FillRect(hdc, &bar, accent);
                    let _ = DeleteObject(accent.into());
                    draw(hdc, card, all.right, DRAW_TEXT_FORMAT(0));
                }
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            WM_LBUTTONUP | WM_TIMER => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, w, l),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, IsWindow, SendMessageW, WINDOW_EX_STYLE,
    };

    fn rect_of(hwnd: HWND) -> Area {
        let mut rect = RECT::default();
        // SAFETY: a window this test opened, and an out-parameter it owns.
        unsafe { GetWindowRect(hwnd, &mut rect) }.expect("the window has a place");
        area(rect)
    }

    fn message(body: &str) -> Notice {
        Notice {
            title: "Screen time".into(),
            body: body.into(),
        }
    }

    /// The whole life of two messages, on a real desktop: in the corner, on top, without the
    /// keyboard, one above the other, and gone on a click.
    ///
    /// One test, because the windows find each other: two running at once would move each other.
    #[test]
    fn messages_open_in_the_corner_without_the_keyboard_and_close_on_a_click() {
        let (monitor, work) = work_area().expect("a screen");
        let gap = scaled(GAP, dpi_of(monitor));

        let first = open(&message("15 minutes left.")).expect("the first opens");
        let long = "Dinner in ten minutes. ".repeat(12);
        let second = open(&message(&long)).expect("the second opens");

        // SAFETY: Win32 window FFI on windows this test opened and has not closed.
        unsafe {
            assert!(IsWindowVisible(first).as_bool());
            assert!(IsWindowVisible(second).as_bool());
            let style = WINDOW_EX_STYLE(GetWindowLongPtrW(first, GWL_EXSTYLE) as u32);
            assert!(
                style.contains(WS_EX_TOPMOST | WS_EX_NOACTIVATE),
                "{style:?}"
            );
            // Not "the same window as before": another program may come to the front meanwhile.
            let front = GetForegroundWindow();
            assert!(front != first && front != second, "it took the keyboard");
            assert_eq!(
                SendMessageW(first, WM_MOUSEACTIVATE, None, None),
                LRESULT(MA_NOACTIVATE as isize)
            );
        }

        let (low, high) = (rect_of(first), rect_of(second));
        assert_eq!(
            (low.right, low.bottom),
            (work.right - gap, work.bottom - gap)
        );
        assert_eq!((high.right, high.bottom), (low.right, low.top - gap));
        assert!(
            high.bottom - high.top > low.bottom - low.top,
            "a longer message gets a taller card: {low:?} {high:?}"
        );

        // SAFETY: as above; the click is what closes the first, and it is not used after.
        unsafe {
            SendMessageW(first, WM_LBUTTONUP, None, None);
            assert!(!IsWindow(Some(first)).as_bool(), "a click closes it");
            assert!(IsWindow(Some(second)).as_bool(), "and only it");
            SendMessageW(second, WM_TIMER, None, None);
            assert!(!IsWindow(Some(second)).as_bool(), "and time does too");
        }
    }
}
