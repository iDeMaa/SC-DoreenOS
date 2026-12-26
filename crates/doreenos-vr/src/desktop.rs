//! The Windows side: the keys, a watch on which window is active, and what the panel uses.
//!
//! DoreenOS VR has no window on the screen. It asks Windows whether its own few keys are down, for
//! the title of the active window, and for the processor time and memory of the panel itself and
//! its own browser. It never opens the game or any other program.

use std::time::Duration;

/// What the player asked for with a key, held together with Ctrl and Alt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// Ctrl+Alt+F10: hide the panel, or show it again.
    ShowOrHide,
    /// Ctrl+Alt+F11: put the panel back in its place; again: in front of me.
    BringBack,
    /// Ctrl+Alt+F7: start or stop adjusting the fingertip dots.
    Adjust,
}

impl Key {
    const ALL: [Key; 3] = [Key::ShowOrHide, Key::BringBack, Key::Adjust];

    /// Windows' number for the key.
    fn code(self) -> u16 {
        match self {
            Key::ShowOrHide => 0x79, // F10
            Key::BringBack => 0x7A,  // F11
            Key::Adjust => 0x76,     // F7
        }
    }
}

/// Windows' numbers for Ctrl and Alt.
const CTRL: u16 = 0x11;
const ALT: u16 = 0x12;

/// Notices when one of our keys goes down, whichever window is active.
///
/// It looks at the keys instead of registering them with Windows (`RegisterHotKey`), because a
/// registered key never arrived while the game was active.
#[derive(Debug, Default)]
pub struct Keys {
    held: [bool; Key::ALL.len()],
}

impl Keys {
    /// The keys that went down since the last look. Holding one counts once.
    pub fn pressed(&mut self) -> Vec<Key> {
        self.look(is_down)
    }

    fn look(&mut self, is_down: impl Fn(u16) -> bool) -> Vec<Key> {
        let ours = is_down(CTRL) && is_down(ALT);
        let mut pressed = Vec::new();
        for (key, held) in Key::ALL.into_iter().zip(&mut self.held) {
            let now = ours && is_down(key.code());
            if now && !*held {
                pressed.push(key);
            }
            *held = now;
        }
        pressed
    }
}

#[cfg(windows)]
fn is_down(code: u16) -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    // SAFETY: a number in, a number out. The top bit (a negative number) means "down now".
    unsafe { GetAsyncKeyState(i32::from(code)) < 0 }
}

/// The title of the active window.
#[cfg(windows)]
pub fn active_window() -> String {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowTextW};
    let mut title = [0_u16; 128];
    // SAFETY: Windows writes at most the length we pass. A missing window gives no title.
    let length = unsafe {
        GetWindowTextW(
            GetForegroundWindow(),
            title.as_mut_ptr(),
            title.len() as i32,
        )
    };
    match length {
        ..=0 => "(no title)".to_owned(),
        _ => String::from_utf16_lossy(&title[..length as usize]),
    }
}

/// The processor time these processes used so far, and their memory in bytes. Only for the panel
/// and its own browser.
#[cfg(windows)]
pub fn usage(processes: &[u32]) -> (Duration, u64) {
    use windows::Win32::Foundation::{CloseHandle, FILETIME};
    use windows::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
    };
    use windows::Win32::System::Threading::{
        GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    let mut sum = (Duration::ZERO, 0);
    for process in processes {
        // SAFETY: Windows writes into values of the sizes we pass, and the handle is closed once.
        unsafe {
            let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, *process) else {
                continue; // it just ended
            };
            let [mut made, mut ended, mut inside, mut own] = [FILETIME::default(); 4];
            if GetProcessTimes(handle, &mut made, &mut ended, &mut inside, &mut own).is_ok() {
                for time in [inside, own] {
                    // In steps of 100 nanoseconds.
                    let steps =
                        u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime);
                    sum.0 += Duration::from_nanos(steps * 100);
                }
            }
            let mut memory = PROCESS_MEMORY_COUNTERS_EX::default();
            let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
            let place = (&raw mut memory).cast::<PROCESS_MEMORY_COUNTERS>();
            if GetProcessMemoryInfo(handle, place, size).is_ok() {
                sum.1 += memory.PrivateUsage as u64;
            }
            let _ = CloseHandle(handle);
        }
    }
    sum
}

/// See [`is_down`].
#[cfg(not(windows))]
pub fn usage(_processes: &[u32]) -> (Duration, u64) {
    (Duration::ZERO, 0)
}

/// DoreenOS runs on Windows only. Elsewhere this lets the tests build.
#[cfg(not(windows))]
fn is_down(_code: u16) -> bool {
    false
}

/// See [`is_down`].
#[cfg(not(windows))]
pub fn active_window() -> String {
    "(no title)".to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holding_a_key_counts_once() {
        let mut keys = Keys::default();
        let f7 = |code| [CTRL, ALT, 0x76].contains(&code);
        assert_eq!(keys.look(f7), [Key::Adjust]);
        assert_eq!(keys.look(f7), []);
        assert_eq!(keys.look(|code| code == CTRL || code == ALT), []);
        assert_eq!(keys.look(f7), [Key::Adjust]);
    }

    #[test]
    fn without_ctrl_and_alt_the_key_belongs_to_the_game() {
        let mut keys = Keys::default();
        assert_eq!(keys.look(|code| code == 0x7A), []);
        assert_eq!(keys.look(|code| code == 0x7A || code == CTRL), []);
    }
}
