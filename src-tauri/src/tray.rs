//! A transient native transport. No second WebView, hidden renderer, or timer.
use crate::{
    desktop::Transport,
    library::Database,
    player::{Action, Player},
    preferences::{Accent, Language, Preferences, Theme},
};
use std::{cell::RefCell, ptr::null_mut, sync::atomic::Ordering::Acquire};
use tauri::{AppHandle, Manager};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::{
            Dwm::{
                DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
                DwmSetWindowAttribute,
            },
            Gdi::*,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::GetDpiForWindow,
            Input::KeyboardAndMouse::{SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent},
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

const WIDTH: i32 = 216;
const HEIGHT: i32 = 64;
const CENTERS: [i32; 4] = [30, 80, 130, 186];

fn clip(hwnd: HWND, width: i32, height: i32, diameter: i32) {
    // SAFETY: both regions below belong to this thread. A successful SetWindowRgn
    // transfers ownership to Windows. The comparison also prevents resize loops.
    unsafe {
        let region = CreateRoundRectRgn(0, 0, width + 1, height + 1, diameter, diameter);
        if region.is_null() {
            return;
        }
        let old = CreateRectRgn(0, 0, 0, 0);
        let same = !old.is_null() && GetWindowRgn(hwnd, old) > 0 && EqualRgn(old, region) != 0;
        if !old.is_null() {
            DeleteObject(old);
        }
        if same || SetWindowRgn(hwnd, region, 1) == 0 {
            DeleteObject(region);
        }
    }
}

// WebView2's transparent surface supplies the anti-aliased alpha at the edge.
// Applying a separate HWND region or backdrop here turns those pixels black
// with some DWM/WebView2 combinations. Only the opaque tray popup uses a region.
pub fn frameless(window: &tauri::Window) {
    let Ok(hwnd) = window.hwnd() else { return };
    // SAFETY: the borrowed HWND and attribute values are live for both calls.
    unsafe {
        for (attr, value) in [
            (DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND),
            (DWMWA_BORDER_COLOR, -2), // DWMWA_COLOR_NONE
        ] {
            let _ = DwmSetWindowAttribute(hwnd.0, attr as u32, (&value as *const i32).cast(), 4);
        }
    }
}

#[derive(Clone)]
struct Popup {
    app: AppHandle,
    hwnd: HWND,
    scale: f32,
    dark: bool,
    accent: u32,
    hover: Option<usize>,
}
thread_local! {static OPEN: RefCell<Option<Popup>> = const {RefCell::new(None)};}
fn current() -> Option<Popup> {
    OPEN.with_borrow(Clone::clone)
}

pub fn refresh() {
    if let Some(p) = current() {
        // SAFETY: OPEN only contains a window created on this UI thread.
        unsafe {
            InvalidateRect(p.hwnd, null_mut(), 0);
        }
    }
}

fn hit(x: i32, y: i32) -> Option<usize> {
    if !(6..HEIGHT - 6).contains(&y) {
        return None;
    }
    CENTERS.iter().position(|center| (x - center).abs() <= 23)
}
fn rgb(value: u32) -> u32 {
    ((value & 255) << 16) | (value & 0xff00) | ((value >> 16) & 255)
}

pub fn popup(app: &AppHandle) {
    let Some(win) = app.get_window("main") else {
        return;
    };
    let prefs = Preferences::read(&app.state::<Database>());
    let dark = match prefs.theme {
        Theme::Light => false,
        Theme::Dark => true,
        _ => matches!(win.theme(), Ok(tauri::Theme::Dark)),
    };
    let accent = match prefs.accent {
        Accent::Space => 0x5264c1,
        Accent::Glow => 0x80528f,
        Accent::North => 0x397736,
        Accent::Cold => 0x146999,
    };
    // SAFETY: this runs on Tauri's UI thread. No pointers into the Rust state
    // are passed to Windows. WM_NCDESTROY releases the thread-local handle.
    unsafe {
        if let Some(p) = current() {
            DestroyWindow(p.hwnd);
        }
        let class = w!("Windnote.TransportMenu");
        let module = GetModuleHandleW(null_mut());
        let wc = WNDCLASSW {
            style: CS_DROPSHADOW,
            lpfnWndProc: Some(procedure),
            hInstance: module,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassW(&wc);
        let mut cursor = POINT::default();
        GetCursorPos(&mut cursor);
        let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut mi) == 0 {
            return;
        }
        let name = if prefs.language == Language::Zh {
            w!("Windnote · 上一首、播放或暂停、下一首、退出")
        } else {
            w!("Windnote · Previous, Play or pause, Next, Quit")
        };
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class,
            name,
            WS_POPUP,
            cursor.x,
            cursor.y,
            WIDTH,
            HEIGHT,
            null_mut(),
            null_mut(),
            module,
            null_mut(),
        );
        if hwnd.is_null() {
            super::desktop::show(app);
            return;
        }
        let scale = GetDpiForWindow(hwnd).max(96) as f32 / 96.;
        let px = |v: i32| (v as f32 * scale).round() as i32;
        let work = mi.rcWork;
        let x = (cursor.x - px(WIDTH / 2))
            .min(work.right - px(WIDTH + 6))
            .max(work.left + px(6));
        let y = (cursor.y - px(HEIGHT + 10))
            .min(work.bottom - px(HEIGHT + 6))
            .max(work.top + px(6));
        OPEN.with_borrow_mut(|p| {
            *p = Some(Popup {
                app: app.clone(),
                hwnd,
                scale,
                dark,
                accent,
                hover: None,
            })
        });
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            x,
            y,
            px(WIDTH),
            px(HEIGHT),
            SWP_NOACTIVATE,
        );
        clip(hwnd, px(WIDTH), px(HEIGHT), px(36));
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        SetFocus(hwnd);
    }
}

fn set_hover(item: Option<usize>) {
    OPEN.with_borrow_mut(|p| {
        if let Some(p) = p {
            p.hover = item;
        }
    });
    refresh();
}

fn activate(p: &Popup, item: usize) {
    let action = match item {
        0 => Action::Previous,
        1 => Action::Toggle,
        2 => Action::Next,
        3 => {
            p.app.exit(0);
            return;
        }
        _ => return,
    };
    if p.app.state::<Transport>().enabled.load(Acquire) {
        let _ = p.app.state::<Player>().dispatch(action);
    }
}
unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: all event parameters originate from the Win32 dispatch loop.
    // Clone state before invoking any Win32 call which can re-enter this proc.
    unsafe {
        let Some(p) = current().filter(|p| p.hwnd == hwnd) else {
            return DefWindowProcW(hwnd, msg, wp, lp);
        };
        let pointer = || {
            hit(
                (lp as i16 as f32 / p.scale).round() as i32,
                ((lp >> 16) as i16 as f32 / p.scale).round() as i32,
            )
        };
        match msg {
            WM_ERASEBKGND => return 1,
            WM_PAINT => {
                p.paint();
                return 0;
            }
            WM_MOUSEMOVE => {
                let at = pointer();
                if p.hover != at {
                    set_hover(at);
                }
                let mut event = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    ..Default::default()
                };
                TrackMouseEvent(&mut event);
                return 0;
            }
            0x02a3 => {
                set_hover(None);
                return 0;
            } // WM_MOUSELEAVE
            WM_LBUTTONUP => {
                if let Some(item) = pointer() {
                    activate(&p, item);
                }
                return 0;
            }
            WM_ACTIVATE if wp as u16 == 0 => {
                DestroyWindow(hwnd);
                return 0;
            }
            WM_KEYDOWN => {
                match wp {
                    27 => {
                        DestroyWindow(hwnd);
                    }
                    37 => set_hover(Some(p.hover.map_or(3, |i| (i + 3) % 4))),
                    9 | 39 => set_hover(Some(p.hover.map_or(0, |i| (i + 1) % 4))),
                    13 | 32 => activate(&p, p.hover.unwrap_or(1)),
                    _ => (),
                }
                return 0;
            }
            WM_NCDESTROY => OPEN.with_borrow_mut(|slot| *slot = None),
            _ => (),
        }
        DefWindowProcW(hwnd, msg, wp, lp)
    }
}

impl Popup {
    fn paint(&self) {
        let controls = self.app.state::<Transport>();
        let playing = controls.playing.load(Acquire);
        let enabled = controls.enabled.load(Acquire);
        let bg = if self.dark { 0x212431 } else { 0xfafafd };
        let fg = if self.dark { 0xf6f5ff } else { 0x212330 };
        let hover = if self.dark { 0x393e51 } else { 0xe8eaf4 };
        let px = |v: i32| (v as f32 * self.scale).round() as i32;
        // SAFETY: the paint DC belongs to this window. Each selected object
        // is restored before deletion and no GDI resource escapes this call.
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(self.hwnd, &mut ps);
            if dc.is_null() {
                return;
            }
            let area = |l, t, r, b| RECT {
                left: px(l),
                top: px(t),
                right: px(r),
                bottom: px(b),
            };
            let fill = |r: RECT, color| {
                let brush = CreateSolidBrush(rgb(color));
                FillRect(dc, &r, brush);
                DeleteObject(brush);
            };
            fill(area(0, 0, WIDTH, HEIGHT), bg);
            fill(
                area(157, 18, 158, 46),
                if self.dark { 0x484955 } else { 0xdadbe4 },
            );
            for (index, c) in CENTERS.iter().copied().enumerate() {
                let hot = self.hover == Some(index);
                let usable = enabled || index == 3;
                let primary = index == 1 && usable;
                if primary || hot && usable {
                    let color = if primary { self.accent } else { hover };
                    let brush = CreateSolidBrush(rgb(color));
                    let pen = CreatePen(PS_SOLID, 1, rgb(color));
                    let old = SelectObject(dc, brush);
                    let oldpen = SelectObject(dc, pen);
                    let r = if primary && hot { 23 } else { 21 };
                    Ellipse(dc, px(c - r), px(32 - r), px(c + r), px(32 + r));
                    SelectObject(dc, old);
                    SelectObject(dc, oldpen);
                    DeleteObject(brush);
                    DeleteObject(pen);
                }
                let color = if !usable {
                    0x9396a0
                } else if primary {
                    0xffffff
                } else if index == 3 && hot {
                    0xd14b62
                } else {
                    fg
                };
                match index {
                    1 if playing => {
                        fill(area(c - 7, 24, c - 2, 40), color);
                        fill(area(c + 2, 24, c + 7, 40), color);
                    }
                    3 => {
                        let pen = CreatePen(PS_SOLID, px(2), rgb(color));
                        let old = SelectObject(dc, pen);
                        Arc(
                            dc,
                            px(c - 8),
                            px(24),
                            px(c + 9),
                            px(41),
                            px(c - 4),
                            px(24),
                            px(c + 4),
                            px(24),
                        );
                        MoveToEx(dc, px(c), px(22), null_mut());
                        LineTo(dc, px(c), px(32));
                        SelectObject(dc, old);
                        DeleteObject(pen);
                    }
                    _ => {
                        let d = if index == 0 { -1 } else { 1 };
                        let x = if primary { c - 5 } else { c - d * 7 };
                        let tip = if primary { c + 9 } else { c + d * 5 };
                        let pts = [
                            POINT {
                                x: px(x),
                                y: px(24),
                            },
                            POINT {
                                x: px(x),
                                y: px(40),
                            },
                            POINT {
                                x: px(tip),
                                y: px(32),
                            },
                        ];
                        let brush = CreateSolidBrush(rgb(color));
                        let pen = CreatePen(PS_SOLID, 1, rgb(color));
                        let old = SelectObject(dc, brush);
                        let oldpen = SelectObject(dc, pen);
                        Polygon(dc, pts.as_ptr(), 3);
                        SelectObject(dc, old);
                        SelectObject(dc, oldpen);
                        DeleteObject(brush);
                        DeleteObject(pen);
                        if !primary {
                            let x = c + d * 8;
                            fill(area(x - 1, 24, x + 1, 40), color);
                        }
                    }
                }
            }
            EndPaint(self.hwnd, &ps);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn buttons_have_separate_hit_targets() {
        for (i, x) in CENTERS.iter().enumerate() {
            assert_eq!(hit(*x, 32), Some(i));
        }
        for (x, y) in [(0, 0), (60, 3), (157, 30), (206, 64)] {
            assert_eq!(hit(x, y), None);
        }
    }
}
