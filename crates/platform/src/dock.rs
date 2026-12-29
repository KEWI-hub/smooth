//! Taskbar Hero, a game that lives on the taskbar. Near a lower corner of a screen it settles there and
//! stays, and the bar keeps that corner free. Anywhere else it is left alone.
//!
//! Its window is much larger than what is seen of it: a strip near the lower edge, whose place in the
//! window the game changes. So the strip is looked for in the picture of the window.
use crate::util::{hwnd, id, process_path};
use crate::Post;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Whether anybody wants this.
pub static ON: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Side {
    Left,
    Right,
}
/// The corner that is taken.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dock {
    pub monitor: isize,
    pub side: Side,
    /// How much of the width of the screen, counted from that side.
    pub share: f32,
}

/// So near to a corner it settles there, in pixels.
const NEAR: i32 = 160;
/// Parts of the height of the window: where the ground of the strip is looked for, where the strip ends,
/// and what belongs at the edge of the screen.
const GROUND: (f32, f32) = (0.915, 0.94);
const FEET: f32 = 0.944;
const EDGE: f32 = 0.955;
/// The strip stays this far from the side of the screen, in parts of the width of the window.
const ASIDE: f32 = 0.029;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Area {
    l: i32,
    t: i32,
    r: i32,
    b: i32,
}
impl Area {
    fn w(self) -> i32 {
        self.r - self.l
    }
    fn h(self) -> i32 {
        self.b - self.t
    }
}
impl From<RECT> for Area {
    fn from(r: RECT) -> Self {
        Area { l: r.left, t: r.top, r: r.right, b: r.bottom }
    }
}
fn part(of: i32, share: f32) -> i32 {
    (of as f32 * share).round() as i32
}

/// The left and the right end of the strip, from the pixels of its ground, `w` in a row. While the game
/// loads, or a panel lies over it, there is none.
fn strip(ground: &[u32], w: usize) -> Option<(i32, i32)> {
    let mut lit = vec![false; w];
    for row in ground.chunks_exact(w) {
        for (l, p) in lit.iter_mut().zip(row) {
            *l |= p.to_le_bytes()[..3].iter().any(|c| *c > 8);
        }
    }
    let (l, r) = (lit.iter().position(|x| *x)?, lit.iter().rposition(|x| *x)? + 1);
    let full = lit.iter().filter(|x| **x).count();
    ((r - l) * 5 >= w && (r - l) * 5 <= w * 3 && full * 2 > r - l).then_some((l as i32, r as i32))
}
/// The corner of `screen` this window is near to. `s`: the ends of the strip in it.
fn near(win: Area, s: (i32, i32), screen: Area) -> Option<Side> {
    if (win.t + part(win.h(), FEET) - screen.b).abs() > NEAR {
        None
    } else if win.l + s.0 - screen.l <= NEAR {
        Some(Side::Left)
    } else {
        (screen.r - win.l - s.1 <= NEAR).then_some(Side::Right)
    }
}
/// Where the window belongs in that corner. All of it stays on the screen as long as the strip gets there.
fn home(win: Area, s: (i32, i32), screen: Area, side: Side) -> (i32, i32) {
    let (w, aside) = (win.w(), part(win.w(), ASIDE));
    let x = match side {
        Side::Left => screen.l + (aside - s.0).min(0),
        Side::Right => screen.r - w + (w - s.1 - aside).max(0),
    };
    (x, screen.b - part(win.h(), EDGE))
}
fn share(win: Area, s: (i32, i32), screen: Area, side: Side) -> f32 {
    let taken = match side {
        Side::Left => win.l + s.1 - screen.l,
        Side::Right => screen.r - win.l - s.0,
    };
    (taken as f32 / screen.w().max(1) as f32).clamp(0.0, 0.6)
}

fn find() -> Option<HWND> {
    let mut last = None;
    loop {
        let h = unsafe { FindWindowExW(None, last, w!("UnityWndClass"), w!("TaskBarHero")) }.ok()?;
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
        let ours = process_path(pid).is_some_and(|p| p.to_lowercase().ends_with("\\taskbarhero.exe"));
        if ours && unsafe { IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() } {
            return Some(h);
        }
        last = Some(h);
    }
}
fn place(h: HWND) -> Option<Area> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(h, &mut r).ok()? };
    Some(r.into()).filter(|a: &Area| a.w() > 0 && a.h() > 0)
}
fn area(m: isize) -> Option<Area> {
    let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { GetMonitorInfoW(HMONITOR(m as *mut c_void), &mut i).as_bool() }.then(|| i.rcMonitor.into())
}
fn screen_at(x: i32, y: i32) -> isize {
    unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST).0 as isize }
}
/// The strip as the window shows it now, whatever lies over it.
fn look(h: HWND, win: Area) -> Option<(i32, i32)> {
    let (w, t) = (win.w(), win.h());
    let info =
        BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -t, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
    unsafe {
        let dc = CreateCompatibleDC(None);
        let mut bits = std::ptr::null_mut();
        let found = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).ok().filter(|_| !bits.is_null()).and_then(|b| {
            let old = SelectObject(dc, b.into());
            // PW_RENDERFULLCONTENT: without it a window drawn by the graphics card stays black.
            let done = PrintWindow(h, dc, PRINT_WINDOW_FLAGS(2)).as_bool();
            let _ = GdiFlush();
            let all = std::slice::from_raw_parts(bits as *const u32, w as usize * t as usize);
            let row = |s: f32| part(t, s).clamp(0, t) as usize * w as usize;
            let s = done.then(|| strip(&all[row(GROUND.0)..row(GROUND.1)], w as usize)).flatten();
            SelectObject(dc, old);
            let _ = DeleteObject(b.into());
            s
        });
        let _ = DeleteDC(dc);
        found
    }
}
fn held() -> bool {
    unsafe { [VK_LBUTTON, VK_RBUTTON].iter().any(|k| GetAsyncKeyState(k.0 as i32) < 0) }
}

/// Reports the corner whenever it is taken or free again. A window that is dragged tells nobody where it
/// was let go, so while the game runs this looks.
pub fn watch(post: Post<Option<Dock>>) {
    crate::util::thread("dock", move || {
        let mut told = None;
        let mut tell = |d: Option<Dock>| {
            if told != d {
                told = d;
                post(d);
            }
        };
        let (mut game, mut last, mut settled, mut dragged) = (0, None, None, false);
        let mut corner: Option<(isize, Side)> = None;
        let nap = |ms| std::thread::sleep(Duration::from_millis(ms));
        loop {
            let Some((h, win)) = ON.load(Relaxed).then(find).flatten().and_then(|h| Some((h, place(h)?))) else {
                tell(None);
                (game, corner) = (0, None);
                nap(1500);
                continue;
            };
            if game != id(h) {
                (game, last, settled, dragged, corner) = (id(h), None, None, false, None);
            }
            let moves = last.is_some_and(|l| l != win);
            last = Some(win);
            let held = held();
            dragged |= moves && held;
            let here = (win, screen_at((win.l + win.r) / 2, (win.t + win.b) / 2));
            if moves || held || settled == Some(here) {
                nap(120);
                continue;
            }
            // It rests somewhere new.
            let Some(s) = look(h, win) else {
                nap(700);
                continue;
            };
            let at = screen_at(win.l + (s.0 + s.1) / 2, win.t + part(win.h(), GROUND.0));
            let found = area(at).and_then(|a| near(win, s, a)).map(|side| (at, side));
            // Only a hand takes it out of its corner.
            corner = found.or(corner.filter(|c| !dragged && area(c.0).is_some()));
            dragged = false;
            let mut now = win;
            if let Some((a, side)) = corner.and_then(|c| Some((area(c.0)?, c.1))) {
                let (x, y) = home(win, s, a, side);
                if (x, y) != (win.l, win.t) {
                    let _ = unsafe { SetWindowPos(hwnd(game), None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS) };
                    nap(120);
                    now = place(h).unwrap_or(win);
                }
                tell(corner.map(|(monitor, side)| Dock { monitor, side, share: share(now, s, a, side) }));
            } else {
                tell(None);
            }
            // Wherever it is now is fine: the game may have its reasons.
            last = Some(now);
            settled = Some((now, screen_at((now.l + now.r) / 2, (now.t + now.b) / 2)));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    const SCREEN: Area = Area { l: -1920, t: 7, r: 0, b: 1087 };
    const STRIP: (i32, i32) = (28, 394);
    fn win(l: i32, t: i32) -> Area {
        Area { l, t, r: l + 970, b: t + 892 }
    }

    #[test]
    fn the_strip_is_found_in_the_picture() {
        let row = |a: usize, b: usize| (0..970).map(|x| if (a..b).contains(&x) && x % 5 != 0 { 0xFF40_2030 } else { 0xFF00_0000 }).collect::<Vec<u32>>();
        assert_eq!(strip(&[row(100, 394), row(29, 200)].concat(), 970), Some((29, 394)));
        for nothing in [row(0, 0), row(0, 970), row(400, 420)] {
            assert_eq!(strip(&nothing, 970), None);
        }
        let mut dots = row(0, 0);
        (dots[100], dots[400]) = (0xFFFF_FFFF, 0xFFFF_FFFF);
        assert_eq!(strip(&dots, 970), None);
    }
    #[test]
    fn it_settles_only_near_a_corner() {
        assert_eq!(near(win(-1920, 235), STRIP, SCREEN), Some(Side::Left));
        assert_eq!(near(win(-1800, 130), STRIP, SCREEN), Some(Side::Left));
        assert_eq!(near(win(-1700, 235), STRIP, SCREEN), None);
        assert_eq!(near(win(-1920, 0), STRIP, SCREEN), None, "too high");
        assert_eq!(near(win(-1000, 235), (576, 942), SCREEN), Some(Side::Right));
    }
    #[test]
    fn at_home_it_stays() {
        assert_eq!(home(win(-1850, 180), STRIP, SCREEN, Side::Left), (-1920, 235));
        assert_eq!(home(win(-1000, 180), (576, 942), SCREEN, Side::Right), (-970, 235));
        // The strip reaches the corner wherever it is in the window.
        assert_eq!(home(win(-1850, 180), (302, 668), SCREEN, Side::Left).0 + 302, -1892);
        for (s, side) in [(STRIP, Side::Left), ((576, 942), Side::Right), ((302, 668), Side::Left), ((302, 668), Side::Right)] {
            let (x, y) = home(win(-1000, 180), s, SCREEN, side);
            assert_eq!(near(win(x, y), s, SCREEN), Some(side));
            assert_eq!(home(win(x, y), s, SCREEN, side), (x, y));
            let part = share(win(x, y), s, SCREEN, side) * 1920.0;
            assert!((part - 394.0).abs() <= 1.0, "{part}");
        }
    }
}
