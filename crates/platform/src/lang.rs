//! The keyboard languages, and the one that is typed in.
use crate::util::{hwnd, id, reg_keys, reg_text, text};
use crate::Post;
use std::time::Duration;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Globalization::*;
use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;
use windows::Win32::UI::Input::Ime::ImmGetDefaultIMEWnd;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Layout {
    /// What Windows calls it by.
    pub id: isize,
    /// Two letters or three: EN, TH.
    pub short: String,
    /// In the language itself.
    pub name: String,
}
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Keyboard {
    pub all: Vec<Layout>,
    pub now: isize,
}
impl Keyboard {
    pub fn current(&self) -> Option<&Layout> {
        self.all.iter().find(|l| l.id == self.now)
    }
}

/// The low half says the language, the high half the arrangement of the keys.
fn language(layout: isize) -> u32 {
    layout as u32 & 0xFFFF
}
fn locale(language: u32, what: u32) -> String {
    unsafe {
        let (mut name, mut out) = ([0u16; 85], [0u16; 128]);
        if LCIDToLocaleName(language, Some(&mut name), 0) == 0 {
            return String::new();
        }
        GetLocaleInfoEx(windows::core::PCWSTR(name.as_ptr()), what, Some(&mut out));
        text(&out)
    }
}
/// What the arrangement of the keys is called: "US", "Dvorak".
fn keys(layout: isize) -> String {
    const ALL: &str = r"SYSTEM\CurrentControlSet\Control\Keyboard Layouts";
    let read = |key: &str, what: &str| reg_text(HKEY_LOCAL_MACHINE, &format!("{ALL}\\{key}"), what);
    let high = layout as u32 >> 16;
    let key = match high & 0xF000 {
        // Variants go by a number of their own.
        0xF000 => reg_keys(HKEY_LOCAL_MACHINE, ALL).into_iter().find(|k| read(k, "Layout Id").and_then(|v| u32::from_str_radix(&v, 16).ok()) == Some(high & 0xFFF)),
        _ => Some(format!("{high:08x}")),
    };
    key.and_then(|k| read(&k, "Layout Text")).unwrap_or_default()
}
fn describe(ids: &[isize]) -> Vec<Layout> {
    let mut all: Vec<Layout> = ids
        .iter()
        .map(|&id| {
            let short = locale(language(id), LOCALE_SISO639LANGNAME).to_uppercase();
            let name = locale(language(id), LOCALE_SNATIVELANGUAGENAME);
            Layout { id, name: if name.is_empty() { keys(id) } else { name }, short: if short.is_empty() { "?".into() } else { short } }
        })
        .collect();
    // Two of the same language are told apart by their keys.
    let names: Vec<String> = all.iter().map(|l| l.name.clone()).collect();
    for l in &mut all {
        if names.iter().filter(|n| **n == l.name).count() > 1 {
            l.name = format!("{} – {}", l.name, keys(l.id));
        }
    }
    all
}

/// Whoever gets what is typed. The window in front may belong to another thread than the text field in it.
fn typing() -> HWND {
    unsafe {
        let mut g = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        if GetGUIThreadInfo(0, &mut g).is_ok() && !g.hwndFocus.is_invalid() {
            g.hwndFocus
        } else {
            GetForegroundWindow()
        }
    }
}
fn current() -> isize {
    unsafe {
        let h = typing();
        if h.is_invalid() {
            return 0;
        }
        // A console claims to belong to the program that runs in it, which has no keyboard. Its input window tells the truth.
        let ime = ImmGetDefaultIMEWnd(h);
        let own = GetKeyboardLayout(GetWindowThreadProcessId(if ime.is_invalid() { h } else { ime }, None)).0 as isize;
        if own != 0 {
            own
        } else {
            GetKeyboardLayout(GetWindowThreadProcessId(h, None)).0 as isize
        }
    }
}
fn list() -> Vec<isize> {
    unsafe {
        let mut v = vec![HKL::default(); GetKeyboardLayoutList(None).max(0) as usize];
        let n = GetKeyboardLayoutList(Some(&mut v)).max(0) as usize;
        v.truncate(n);
        v.into_iter().map(|h| h.0 as isize).collect()
    }
}

/// Reports now and on every change. Windows tells only the program that is typed in, so this has to ask.
pub fn watch(post: Post<Keyboard>) {
    crate::util::thread("language", move || {
        let (mut ids, mut last) = (vec![], Keyboard::default());
        loop {
            let mut now = last.clone();
            let found = list();
            if found != ids {
                now.all = describe(&found);
                ids = found;
            }
            // Nobody in front for a moment changes nothing.
            match current() {
                0 => {}
                id => now.now = id,
            }
            if now != last {
                last = now.clone();
                post(now);
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    });
}

/// Type in this language in `window`, which is about to come to the front.
pub fn choose(window: isize, layout: isize) {
    crate::util::thread("choose language", move || unsafe {
        for _ in 0..20 {
            if id(GetForegroundWindow()) == window {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        let to = if id(GetForegroundWindow()) == window { typing() } else { hwnd(window) };
        let _ = PostMessageW(Some(to), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(layout));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn languages_have_names() {
        let v = describe(&[0x0409_0409, 0x041E_041E]);
        assert_eq!((v[0].short.as_str(), v[0].name.as_str()), ("EN", "English"));
        assert_eq!((v[1].short.as_str(), v[1].name.as_str()), ("TH", "ไทย"));
    }
    #[test]
    fn two_of_one_language_are_told_apart() {
        // US, and Dvorak, whose number says nothing about its language.
        let v = describe(&[0x0409_0409, 0xF002_0409_u32 as i32 as isize]);
        assert!(v[0].name != v[1].name && v[1].name.contains("Dvorak"), "{v:?}");
    }
}
