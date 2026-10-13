//! Terminal setup and teardown. The terminal (raw mode, alternate screen, bracketed
//! paste and the cursor shape) is restored on normal exit, on error and on panic.

use std::io::{self, Stdout};
use std::sync::atomic::{AtomicBool, Ordering};

use crossterm::cursor::{SetCursorStyle, Show};
use crossterm::event::{DisableBracketedPaste, EnableBracketedPaste};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;

use super::mode::CursorShape;

pub type Tui = Terminal<CrosstermBackend<Stdout>>;

/// True while the terminal is in our hands. `restore` runs from both the panic hook and
/// `Guard::drop`; a second LeaveAlternateScreen would move the cursor back over the
/// panic message, so only the first call does anything.
static ACTIVE: AtomicBool = AtomicBool::new(false);

/// Restores the terminal when dropped, so an early return can't leave it raw.
pub struct Guard;

impl Drop for Guard {
    fn drop(&mut self) {
        restore();
    }
}

pub fn enter() -> io::Result<(Tui, Guard)> {
    install_panic_hook();
    enable_raw_mode()?;
    ACTIVE.store(true, Ordering::SeqCst);
    let guard = Guard;
    // With bracketed paste a paste arrives as one event, which the app drops:
    // answers are typed, never pasted. Without it a paste would look like typing.
    execute!(io::stdout(), EnterAlternateScreen, EnableBracketedPaste)?;
    let terminal = Terminal::new(CrosstermBackend::new(io::stdout()))?;
    Ok((terminal, guard))
}

/// Puts the terminal back as we found it, including the user's own cursor shape.
/// Only the first call after `enter` does anything.
pub fn restore() {
    if !ACTIVE.swap(false, Ordering::SeqCst) {
        return;
    }
    // Nothing useful can be done with an error while exiting.
    let _ = execute!(
        io::stdout(),
        SetCursorStyle::DefaultUserShape,
        DisableBracketedPaste,
        LeaveAlternateScreen,
        Show
    );
    let _ = disable_raw_mode();
}

fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // Restore first, or the panic message lands on the alternate screen and vanishes.
        restore();
        previous(info);
    }));
}

pub fn set_cursor_shape(terminal: &mut Tui, shape: CursorShape) -> io::Result<()> {
    let style = match shape {
        CursorShape::Block => SetCursorStyle::SteadyBlock,
        CursorShape::Bar => SetCursorStyle::SteadyBar,
        CursorShape::Underline => SetCursorStyle::SteadyUnderScore,
    };
    execute!(terminal.backend_mut(), style)
}
