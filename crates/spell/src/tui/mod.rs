//! The terminal UI: one pane, a statusline and a command line.

mod app;
mod commands;
mod help;
mod keys;
mod learning;
mod line;
mod listen;
mod mode;
mod plan;
mod practice;
mod progress;
mod prompt;
mod statusline;
mod terminal;
mod test;
mod theme;
pub mod today;
mod words;
mod writing;

use std::time::Instant;

use crossterm::event;

pub use app::{App, Setup, Start};
pub use theme::no_color_from_env;

/// Runs the app until it quits. The terminal is restored however this returns.
pub fn run(app: &mut App) -> anyhow::Result<()> {
    let (mut term, _guard) = terminal::enter()?;
    let mut shape = None;
    loop {
        term.draw(|frame| app.draw(frame))?;
        // Only send the escape sequence when the shape changes.
        let wanted = app.cursor_shape();
        if let Some(new) = wanted
            && wanted != shape
        {
            terminal::set_cursor_shape(&mut term, new)?;
            shape = wanted;
        }
        // While keys of a mapping are pending, wait only until `timeoutlen` runs out; with
        // a change not yet saved, only until it's due.
        match app.deadline().into_iter().chain(app.place_deadline()).min() {
            Some(deadline) => {
                let wait = deadline.saturating_duration_since(Instant::now());
                if event::poll(wait)? {
                    app.handle_event(event::read()?);
                } else {
                    app.tick(Instant::now());
                }
            }
            // A draft's timer redraws every second; otherwise wait for a key.
            None => match app.redraw_every() {
                Some(every) if !event::poll(every)? => {}
                _ => app.handle_event(event::read()?),
            },
        }
        if app.should_quit() {
            return Ok(());
        }
    }
}
