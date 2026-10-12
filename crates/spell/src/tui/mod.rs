//! The terminal UI: one pane, a statusline and a command line.

mod app;
mod commands;
mod help;
mod keys;
mod line;
mod mode;
mod statusline;
mod terminal;
mod theme;

pub use app::App;
pub use theme::no_color_from_env;

/// Runs the app until it quits. The terminal is restored however this returns.
pub fn run(mut app: App) -> anyhow::Result<()> {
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
        app.handle_event(crossterm::event::read()?);
        if app.should_quit() {
            return Ok(());
        }
    }
}
