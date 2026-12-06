//! # easel-host
//!
//! Everything that depends on *which terminal application* easel runs in, as opposed to
//! which graphics protocol it speaks (that is `easel-term`, which only talks to the TTY).
//!
//! A [`Host`] is a terminal application. Each one is a module here that knows how to set
//! itself up for easel (profiles, config) and, later, how to open a pane next to the agent.
//! Adding a terminal (Ghostty: AppleScript splits on macOS, no setup needed because Kitty
//! graphics draws 1:1) means adding a variant and a module; nothing else in easel changes.
#![warn(missing_docs)]

pub mod windows_terminal;

/// A terminal application easel knows how to integrate with.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Host {
    /// Windows Terminal (Sixel; needs a profile with exact 10x20 cells to draw 1:1).
    WindowsTerminal,
}

impl Host {
    /// The terminal this process is running in, if it is one easel knows.
    pub fn detect() -> Option<Host> {
        if std::env::var_os("WT_SESSION").is_some() {
            return Some(Host::WindowsTerminal);
        }
        None
    }

    /// The terminal to set up when none is detected: the platform's usual one, if any.
    /// (An agent's shell often runs outside the terminal the user watches.)
    pub fn default_for_platform() -> Option<Host> {
        cfg!(windows).then_some(Host::WindowsTerminal)
    }

    /// The name used on the command line and in messages.
    pub fn name(self) -> &'static str {
        match self {
            Host::WindowsTerminal => "windows-terminal",
        }
    }

    /// Install what this terminal needs to show easel crisply. Returns what was done.
    pub fn setup(self) -> Result<String, String> {
        match self {
            Host::WindowsTerminal => windows_terminal::install(),
        }
    }

    /// Undo [`Host::setup`]. Returns what was done.
    pub fn remove(self) -> Result<String, String> {
        match self {
            Host::WindowsTerminal => windows_terminal::uninstall(),
        }
    }
}
