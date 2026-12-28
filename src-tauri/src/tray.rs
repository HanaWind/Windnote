//! A transient native transport. No second WebView or background polling.
use crate::{
    desktop::Transport,
    library::Database,
    player::{Action, Player},
    preferences::{Accent, Language, Motion, Preferences, Theme},
};
use std::{
    cell::RefCell,
    ptr::null_mut,
    sync::atomic::Ordering::{Acquire, Release},
    time::Instant,
};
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
            Input::KeyboardAndMouse::{
                GetCapture, ReleaseCapture, SetCapture, SetFocus, TME_LEAVE, TRACKMOUSEEVENT,
                TrackMouseEvent,
            },
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

const WIDTH: i32 = 252;
const HEIGHT: i32 = 208;
const TRACK_LEFT: i32 = 51;
const TRACK_RIGHT: i32 = 196;
const TIMER: usize = 1;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Control {
    Open,
    Previous,
    Play,
    Next,
    Mute,
    Volume,
    Quit,
}

const BUTTONS: [(Control, i32); 3] = [
    (Control::Previous, 65),
    (Control::Play, 126),
    (Control::Next, 187),
];
const ORDER: [Control; 7] = [
    Control::Open,
    Control::Previous,
    Control::Play,
    Control::Next,
    Control::Mute,
    Control::Volume,
    Control::Quit,
];

fn hit(x: i32, y: i32) -> Option<Control> {
    match (x, y) {
        (10..=242, 8..=57) => Some(Control::Open),
        (_, 64..=110) => BUTTONS
            .iter()
            .find_map(|(control, center)| ((x - center).abs() <= 22).then_some(*control)),
        (10..=40, 119..=155) => Some(Control::Mute),
        (42..=242, 119..=155) => Some(Control::Volume),
        (10..=242, 166..=200) => Some(Control::Quit),
        _ => None,
    }
}

fn percent_at(x: i32) -> u8 {
    let range = TRACK_RIGHT - TRACK_LEFT;
    (((x - TRACK_LEFT).clamp(0, range) * 100 + range / 2) / range) as u8
}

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
    zh: bool,
    accent: u32,
    hover: Option<Control>,
    y: i32,
    motion: Motion,
    started: Instant,
    opacity_at_close: f32,
    wheel: i32,
    closing: bool,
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
fn rgb(value: u32) -> u32 {
    ((value & 255) << 16) | (value & 0xff00) | ((value >> 16) & 255)
}

fn motion_mode(requested: Motion) -> Motion {
    let mut enabled = 0i32;
    // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL.
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&mut enabled as *mut i32).cast(),
            0,
        )
    };
    if enabled == 0 { Motion::Off } else { requested }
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
    let (day, night) = match prefs.accent {
        Accent::Space => (0x5263b6, 0xc3d4fa),
        Accent::Glow => (0x7c437b, 0xf8cbd0),
        Accent::North => (0x346d30, 0xa9e47d),
        Accent::Cold => (0x106699, 0x87d3f5),
    };
    let accent = if dark { night } else { day };
    let motion = motion_mode(prefs.motion);
    let zh = prefs.language == Language::Zh;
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
        let name = if zh {
            w!("Windnote · 上一首、播放或暂停、下一首、音量、退出")
        } else {
            w!("Windnote · Previous, Play or pause, Next, Volume, Quit")
        };
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST
                | WS_EX_TOOLWINDOW
                | if motion != Motion::Off {
                    WS_EX_LAYERED
                } else {
                    0
                },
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

        let p = Popup {
            app: app.clone(),
            hwnd,
            scale,
            dark,
            zh,
            accent,
            hover: None,
            y,
            motion,
            started: Instant::now(),
            opacity_at_close: 1.,
            wheel: 0,
            closing: false,
        };
        OPEN.with_borrow_mut(|slot| *slot = Some(p.clone()));
        app.state::<Transport>().open.store(true, Release);
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            x,
            y,
            px(WIDTH),
            px(HEIGHT),
            SWP_NOACTIVATE,
        );
        clip(hwnd, px(WIDTH), px(HEIGHT), px(38));
        p.transition(false);
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        SetFocus(hwnd);
    }
}

fn set_hover(item: Option<Control>) {
    OPEN.with_borrow_mut(|p| {
        if let Some(p) = p {
            p.hover = item;
        }
    });
    refresh();
}

impl Popup {
    fn volume(&self) -> u8 {
        self.app.state::<Transport>().volume.load(Acquire)
    }

    fn set_volume(&self, value: u8) {
        if value == self.volume() {
            return;
        }
        let _ = self.app.state::<Player>().dispatch(Action::Volume {
            value: value as f32 / 100.,
        });
    }

    fn step_volume(&self, delta: i32) {
        self.set_volume((self.volume() as i32 + delta).clamp(0, 100) as u8);
    }

    fn activate(&self, item: Control) {
        let controls = self.app.state::<Transport>();
        let action = match item {
            Control::Previous => Action::Previous,
            Control::Play => Action::Toggle,
            Control::Next => Action::Next,
            Control::Quit => {
                self.app.exit(0);
                return;
            }
            Control::Open => {
                self.transition(true);
                super::desktop::show(&self.app);
                return;
            }
            Control::Mute => {
                let previous = controls.audible.load(Acquire);
                self.set_volume(if self.volume() > 0 {
                    0
                } else if previous > 0 {
                    previous
                } else {
                    65
                });
                return;
            }
            Control::Volume => return,
        };
        if controls.enabled.load(Acquire) {
            let _ = self.app.state::<Player>().dispatch(action);
        }
    }

    fn transition(&self, closing: bool) {
        if self.closing {
            return;
        }
        let mut next = self.clone();
        if closing {
            // Escape can interrupt the opening fade. Preserve the current
            // opacity instead of flashing a fully opaque frame.
            next.opacity_at_close = self.progress().1;
        }
        next.started = Instant::now();
        next.closing = closing;
        OPEN.with_borrow_mut(|slot| *slot = Some(next.clone()));
        // SAFETY: transition is only invoked by this HWND's own UI thread.
        unsafe {
            if self.motion == Motion::Off || SetTimer(self.hwnd, TIMER, 15, None) == 0 {
                if closing {
                    DestroyWindow(self.hwnd);
                } else if self.motion != Motion::Off {
                    SetLayeredWindowAttributes(self.hwnd, 0, 255, LWA_ALPHA);
                }
                return;
            }
        }
        next.frame();
    }

    fn progress(&self) -> (f32, f32) {
        let duration = if self.closing {
            0.105
        } else if self.motion == Motion::Calm {
            0.12
        } else {
            0.18
        };
        let t = (self.started.elapsed().as_secs_f32() / duration).min(1.);
        let visibility = if self.closing {
            self.opacity_at_close * (1. - t * t)
        } else {
            1. - (1. - t).powi(3)
        };
        (t, visibility)
    }

    fn frame(&self) {
        let (t, visibility) = self.progress();
        let offset = if self.motion == Motion::Calm {
            0
        } else {
            ((1. - visibility) * self.scale * 10.).round() as i32
        };
        // SAFETY: stop the animation timer at rest; the native window has no
        // idle timer or backing renderer. No RefCell borrow spans dispatch.
        unsafe {
            if t >= 1. {
                KillTimer(self.hwnd, TIMER);
                if self.closing {
                    DestroyWindow(self.hwnd);
                    return;
                }
            }
            SetLayeredWindowAttributes(self.hwnd, 0, (visibility * 255.).round() as u8, LWA_ALPHA);
            let mut rect = RECT::default();
            if GetWindowRect(self.hwnd, &mut rect) != 0 && rect.top != self.y + offset {
                SetWindowPos(
                    self.hwnd,
                    null_mut(),
                    rect.left,
                    self.y + offset,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }
        }
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: all event parameters originate from the Win32 dispatch loop.
    // Clone state before invoking any Win32 call which can re-enter this proc.
    unsafe {
        let Some(p) = current().filter(|p| p.hwnd == hwnd) else {
            return DefWindowProcW(hwnd, msg, wp, lp);
        };
        let x = (lp as i16 as f32 / p.scale).round() as i32;
        let y = ((lp >> 16) as i16 as f32 / p.scale).round() as i32;
        match msg {
            WM_ERASEBKGND => return 1,
            WM_PAINT => {
                p.paint();
                return 0;
            }
            WM_TIMER if wp == TIMER => {
                p.frame();
                return 0;
            }
            WM_ACTIVATE if wp as u16 == 0 => {
                p.transition(true);
                return 0;
            }
            WM_NCDESTROY => {
                p.app.state::<Transport>().open.store(false, Release);
                OPEN.with_borrow_mut(|slot| *slot = None);
            }
            WM_MOUSEMOVE if !p.closing => {
                let at = if GetCapture() == hwnd {
                    p.set_volume(percent_at(x));
                    Some(Control::Volume)
                } else {
                    hit(x, y)
                };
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
            WM_MOUSEWHEEL if !p.closing => {
                let delta = p.wheel + (wp >> 16) as i16 as i32;
                OPEN.with_borrow_mut(|slot| {
                    if let Some(p) = slot {
                        p.wheel = delta % WHEEL_DELTA as i32;
                    }
                });
                p.step_volume(delta / WHEEL_DELTA as i32 * 5);
                return 0;
            }
            WM_LBUTTONDOWN if !p.closing => {
                if hit(x, y) == Some(Control::Volume) {
                    SetCapture(hwnd);
                    p.set_volume(percent_at(x));
                }
                return 0;
            }
            WM_LBUTTONUP if !p.closing => {
                if GetCapture() == hwnd {
                    ReleaseCapture();
                    p.set_volume(percent_at(x));
                } else if let Some(item) = hit(x, y) {
                    p.activate(item);
                }
                return 0;
            }
            WM_KEYDOWN if !p.closing => {
                let index = p
                    .hover
                    .and_then(|h| ORDER.iter().position(|item| *item == h));
                match wp {
                    27 => p.transition(true),
                    37 | 39 if p.hover == Some(Control::Volume) => {
                        p.step_volume(if wp == 37 { -5 } else { 5 })
                    }
                    37 | 38 => set_hover(Some(
                        ORDER[(index.unwrap_or(0) + ORDER.len() - 1) % ORDER.len()],
                    )),
                    9 | 39 | 40 => {
                        set_hover(Some(ORDER[index.map_or(0, |i| (i + 1) % ORDER.len())]))
                    }
                    13 | 32 => p.activate(p.hover.unwrap_or(Control::Play)),
                    _ => (),
                }
                return 0;
            }
            _ => (),
        }
        DefWindowProcW(hwnd, msg, wp, lp)
    }
}

impl Popup {
    fn paint(&self) {
        let controls = self.app.state::<Transport>();
        let track = controls.track.lock().ok().and_then(|track| track.clone());
        let panel = Panel {
            dark: self.dark,
            zh: self.zh,
            accent: self.accent,
            hover: self.hover,
            track: track.as_ref(),
            enabled: controls.enabled.load(Acquire),
            playing: controls.playing.load(Acquire),
            volume: self.volume(),
        };
        let w = (WIDTH as f32 * self.scale).round() as i32;
        let h = (HEIGHT as f32 * self.scale).round() as i32;
        // SAFETY: the paint DC only exists between BeginPaint and EndPaint.
        // The memory DC is always deselected before its bitmap is freed.
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let dst = BeginPaint(self.hwnd, &mut ps);
            if dst.is_null() {
                return;
            }
            panel.render(dst, w, h, self.scale);
            EndPaint(self.hwnd, &ps);
        }
    }
}

struct Panel<'a> {
    dark: bool,
    zh: bool,
    accent: u32,
    hover: Option<Control>,
    track: Option<&'a (String, String)>,
    enabled: bool,
    playing: bool,
    volume: u8,
}

// Average in place in top-down BGRA order. Each output pixel is written only
// after its source samples have been consumed. GDI ignores the fourth byte.
fn resolve(pixels: &mut [u8], w: usize, h: usize, n: usize) {
    let stride = w * n * 4;
    for y in 0..h {
        for x in 0..w {
            let src = y * n * stride + x * n * 4;
            let dst = (y * w + x) * 4;
            let mut sums = [n * n / 2; 3];
            for row in 0..n {
                let start = src + row * stride;
                for pixel in pixels[start..start + 4 * n].as_chunks::<4>().0 {
                    for c in 0..3 {
                        sums[c] += pixel[c] as usize;
                    }
                }
            }
            for c in 0..3 {
                pixels[dst + c] = (sums[c] / (n * n)) as u8;
            }
            pixels[dst + 3] = 255;
        }
    }
}

impl Panel<'_> {
    // Some display drivers ignore HALFTONE for a layered destination. Render
    // into an explicit pixel buffer and present at exactly the monitor DPI.
    fn render(&self, dst: HDC, w: i32, h: i32, scale: f32) {
        let n = if scale <= 1.5 { 3 } else { 2 };
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w * n,
                biHeight: -h * n,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: this 32-bit DIB has no row padding. Flush queued GDI work
        // and deselect the bitmap before borrowing its pixels on the UI thread.
        unsafe {
            let dc = CreateCompatibleDC(dst);
            let mut raw = null_mut();
            let image = CreateDIBSection(dst, &info, DIB_RGB_COLORS, &mut raw, null_mut(), 0);
            if !dc.is_null() && !image.is_null() && !raw.is_null() {
                let old = SelectObject(dc, image);
                self.draw(dc, scale * n as f32);
                GdiFlush();
                SelectObject(dc, old);
                let len = (w * h * n * n * 4) as usize;
                resolve(
                    std::slice::from_raw_parts_mut(raw.cast(), len),
                    w as usize,
                    h as usize,
                    n as usize,
                );
                info.bmiHeader.biWidth = w;
                info.bmiHeader.biHeight = -h;
                SetDIBitsToDevice(
                    dst,
                    0,
                    0,
                    w as u32,
                    h as u32,
                    0,
                    0,
                    0,
                    h as u32,
                    raw,
                    &info,
                    DIB_RGB_COLORS,
                );
            } else {
                self.draw(dst, scale);
            }
            if !image.is_null() {
                DeleteObject(image);
            }
            if !dc.is_null() {
                DeleteDC(dc);
            }
        }
    }

    fn draw(&self, dc: HDC, scale: f32) {
        let Self {
            playing,
            enabled,
            volume,
            ..
        } = *self;
        let track = self
            .track
            .map(|(title, artist)| (title.as_str(), artist.as_str()))
            .unwrap_or_else(|| {
                if self.zh {
                    ("暂未播放", "Windnote")
                } else {
                    ("Not playing", "Windnote")
                }
            });
        let (bg, fg, muted, hover, rail, on, warning) = if self.dark {
            (
                0x202331, 0xf6f5ff, 0xb8bdcd, 0x333848, 0x444856, 0x191c26, 0xff95a5,
            )
        } else {
            (
                0xfafafd, 0x202330, 0x626779, 0xebedf6, 0xdddfeb, 0xffffff, 0xb32543,
            )
        };
        let accent = self.accent;
        let px = |v: i32| (v as f32 * scale).round() as i32;
        // SAFETY: the window thread owns this DC. Each created font/brush/
        // pen is deselected before it is deleted. Strings live through DrawTextW.
        unsafe {
            let area = |l, t, r, b| RECT {
                left: px(l),
                top: px(t),
                right: px(r),
                bottom: px(b),
            };
            let origin = SaveDC(dc);
            SetBkMode(dc, TRANSPARENT as i32);
            SelectObject(dc, GetStockObject(DC_BRUSH));
            SelectObject(dc, GetStockObject(NULL_PEN));
            let rect = |r: RECT, radius, color| {
                SetDCBrushColor(dc, rgb(color));
                RoundRect(
                    dc,
                    r.left,
                    r.top,
                    r.right,
                    r.bottom,
                    px(radius * 2),
                    px(radius * 2),
                );
            };
            let circle = |cx, cy, r, color| {
                SetDCBrushColor(dc, rgb(color));
                Ellipse(dc, px(cx - r), px(cy - r), px(cx + r), px(cy + r));
            };
            let poly = |points: &[(i32, i32)], color| {
                let coords: Vec<_> = points
                    .iter()
                    .map(|&(x, y)| POINT { x: px(x), y: px(y) })
                    .collect();
                SetDCBrushColor(dc, rgb(color));
                Polygon(dc, coords.as_ptr(), coords.len() as i32);
            };
            let stroke = |color, draw: &dyn Fn()| {
                let pen = CreatePen(PS_SOLID, px(2), rgb(color));
                let old = SelectObject(dc, pen);
                draw();
                SelectObject(dc, old);
                DeleteObject(pen);
            };
            let line = |x, y, u, v| {
                MoveToEx(dc, px(x), px(y), null_mut());
                LineTo(dc, px(u), px(v));
            };
            let label = |text: &str, mut bounds: RECT, size, weight, color, align| {
                let font = CreateFontW(
                    -px(size),
                    0,
                    0,
                    0,
                    weight as i32,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET as u32,
                    0,
                    0,
                    ANTIALIASED_QUALITY as u32,
                    0,
                    if text.chars().any(|c| c >= '\u{3000}') {
                        w!("Microsoft YaHei UI")
                    } else {
                        w!("Segoe UI")
                    },
                );
                let old = SelectObject(dc, font);
                SetTextColor(dc, rgb(color));
                let value: Vec<_> = text.encode_utf16().take(512).collect();
                DrawTextW(
                    dc,
                    value.as_ptr(),
                    value.len() as i32,
                    &mut bounds,
                    align | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
                );
                SelectObject(dc, old);
                DeleteObject(font);
            };

            rect(area(0, 0, WIDTH + 1, HEIGHT + 1), 0, bg);
            if self.hover == Some(Control::Open) {
                rect(area(9, 7, 243, 58), 12, hover);
            }
            label(track.0, area(20, 11, 232, 34), 15, FW_SEMIBOLD, fg, DT_LEFT);
            label(
                track.1,
                area(20, 34, 232, 53),
                12,
                FW_NORMAL,
                muted,
                DT_LEFT,
            );

            for (item, c) in BUTTONS {
                let hot = self.hover == Some(item);
                let primary = item == Control::Play;
                let color = if !enabled {
                    0x989ca8
                } else if primary {
                    on
                } else {
                    fg
                };
                if primary {
                    circle(
                        c,
                        87,
                        if enabled && hot { 24 } else { 22 },
                        if enabled { accent } else { hover },
                    );
                } else if hot && enabled {
                    circle(c, 87, 19, hover);
                }
                match item {
                    Control::Play if playing => {
                        rect(area(c - 7, 79, c - 2, 95), 1, color);
                        rect(area(c + 2, 79, c + 7, 95), 1, color);
                    }
                    Control::Play => poly(&[(c - 5, 78), (c - 5, 96), (c + 10, 87)], color),
                    _ => {
                        let d = if item == Control::Previous { -1 } else { 1 };
                        let x = c - d * 6;
                        poly(&[(x, 80), (x, 94), (c + d * 5, 87)], color);
                        let end = c + d * 7;
                        rect(area(end - 1, 80, end + 1, 94), 1, color);
                    }
                }
            }
            let sound = if self.hover == Some(Control::Mute) {
                accent
            } else {
                fg
            };
            poly(
                &[
                    (17, 134),
                    (21, 134),
                    (26, 129),
                    (26, 145),
                    (21, 140),
                    (17, 140),
                ],
                sound,
            );
            stroke(sound, &|| {
                if volume == 0 {
                    line(30, 134, 36, 140);
                    line(36, 134, 30, 140);
                } else {
                    Arc(
                        dc,
                        px(24),
                        px(132),
                        px(32),
                        px(142),
                        px(31),
                        px(141),
                        px(31),
                        px(133),
                    );
                    if volume >= 50 {
                        Arc(
                            dc,
                            px(20),
                            px(128),
                            px(36),
                            px(146),
                            px(34),
                            px(144),
                            px(34),
                            px(130),
                        );
                    }
                }
            });
            let knob = TRACK_LEFT + ((TRACK_RIGHT - TRACK_LEFT) * volume as i32 + 50) / 100;
            rect(area(TRACK_LEFT, 135, TRACK_RIGHT, 139), 2, rail);
            if volume != 0 {
                rect(area(TRACK_LEFT, 135, knob, 139), 2, accent);
            }
            if volume > 0 || self.hover == Some(Control::Volume) {
                circle(
                    knob,
                    137,
                    if self.hover == Some(Control::Volume) {
                        7
                    } else {
                        5
                    },
                    if volume == 0 { muted } else { accent },
                );
            }
            label(
                &format!("{volume}%"),
                area(201, 125, 235, 149),
                11,
                FW_MEDIUM,
                muted,
                DT_RIGHT,
            );

            rect(area(17, 158, 235, 159), 0, rail);
            let hot = self.hover == Some(Control::Quit);
            if hot {
                rect(area(9, 165, 243, 200), 10, hover);
            }
            let color = if hot { warning } else { muted };
            stroke(color, &|| {
                Arc(
                    dc,
                    px(19),
                    px(176),
                    px(34),
                    px(191),
                    px(23),
                    px(176),
                    px(30),
                    px(176),
                );
                line(26, 174, 26, 183);
            });
            label(
                if self.zh {
                    "退出 Windnote"
                } else {
                    "Quit Windnote"
                },
                area(47, 166, 232, 199),
                13,
                FW_MEDIUM,
                if hot { warning } else { fg },
                DT_LEFT,
            );
            RestoreDC(dc, origin);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_resolve_preserves_solid_colors_and_smooths_edges() {
        let mut pixels = [0u8; 32];
        for p in [0, 1, 2, 4, 5, 7] {
            pixels[p * 4..p * 4 + 3].copy_from_slice(&[255, 146, 82]);
        }
        resolve(&mut pixels, 2, 1, 2);
        assert_eq!(&pixels[..8], &[255, 146, 82, 255, 128, 73, 41, 255]);
    }

    #[test]
    fn buttons_have_separate_hit_targets() {
        for (button, x) in BUTTONS {
            assert_eq!(hit(x, 87), Some(button));
        }
        assert_eq!(hit(22, 137), Some(Control::Mute));
        assert_eq!(hit(135, 137), Some(Control::Volume));
        assert_eq!(hit(120, 180), Some(Control::Quit));
        assert_eq!(hit(120, 30), Some(Control::Open));
        for (x, y) in [(0, 0), (164, 3), (91, 87), (120, 158), (243, 202)] {
            assert_eq!(hit(x, y), None);
        }
    }

    #[test]
    fn captured_volume_drag_clamps_outside_control() {
        assert_eq!(percent_at(-100), 0);
        assert_eq!(percent_at(TRACK_LEFT), 0);
        assert_eq!(percent_at(124), 50);
        assert_eq!(percent_at(TRACK_RIGHT), 100);
        assert_eq!(percent_at(500), 100);
    }
}
