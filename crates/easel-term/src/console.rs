//! Console modes: VT output and raw VT input (Windows needs both set explicitly).
#![allow(missing_docs)]

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::System::Console::*;

    fn set(handle: STD_HANDLE, f: impl Fn(u32) -> u32) -> Option<(STD_HANDLE, u32)> {
        unsafe {
            let h = GetStdHandle(handle);
            let mut mode = 0u32;
            if GetConsoleMode(h, &mut mode) == 0 {
                return None;
            }
            SetConsoleMode(h, f(mode));
            Some((handle, mode))
        }
    }

    fn restore(saved: Option<(STD_HANDLE, u32)>) {
        if let Some((handle, mode)) = saved {
            unsafe {
                SetConsoleMode(GetStdHandle(handle), mode);
            }
        }
    }

    /// Turns on VT processing for stdout; restores the old mode on drop.
    pub struct VtGuard(Option<(STD_HANDLE, u32)>);
    impl VtGuard {
        pub fn enable() -> Self {
            VtGuard(set(STD_OUTPUT_HANDLE, |m| {
                m | ENABLE_VIRTUAL_TERMINAL_PROCESSING | ENABLE_PROCESSED_OUTPUT
            }))
        }
    }
    impl Drop for VtGuard {
        fn drop(&mut self) {
            restore(self.0.take());
        }
    }

    /// Raw VT input: no line buffering or echo, escape sequences delivered as bytes.
    pub struct RawInput(Option<(STD_HANDLE, u32)>);
    impl RawInput {
        pub fn enable() -> Self {
            RawInput(set(STD_INPUT_HANDLE, |_| ENABLE_VIRTUAL_TERMINAL_INPUT))
        }
    }
    impl Drop for RawInput {
        fn drop(&mut self) {
            restore(self.0.take());
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub struct VtGuard;
    impl VtGuard {
        pub fn enable() -> Self {
            VtGuard
        }
    }
    pub struct RawInput(bool);
    impl RawInput {
        pub fn enable() -> Self {
            RawInput(crossterm::terminal::enable_raw_mode().is_ok())
        }
    }
    impl Drop for RawInput {
        fn drop(&mut self) {
            if self.0 {
                let _ = crossterm::terminal::disable_raw_mode();
            }
        }
    }
}


pub use imp::{RawInput, VtGuard};
