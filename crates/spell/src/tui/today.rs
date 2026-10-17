//! `spell today`: the progress view on its own, for a pane beside practice.
//!
//! It opens the ledger read-only and redraws when the ledger changes: practice in
//! the other pane writes to the WAL file, so the ledger's and its `-wal`'s
//! modification times are checked every half second (cheap: two `stat` calls). The day
//! is checked too, so the view turns over at `day_starts` on its own.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use spell_core::day::Calendar;
use spell_core::db::Ledger;
use spell_core::progress::{self, Progress, Span};

use super::progress::{ProgressView, render};
use super::terminal;
use super::theme::Theme;
use crate::config::Config;

/// What, when it changes, means the numbers need reading again.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Stamp {
    ledger: Option<SystemTime>,
    wal: Option<(SystemTime, u64)>,
    day: Date,
    span: Span,
}

pub fn run(db_file: &Path, config: &Config, week: bool, no_color: bool) -> anyhow::Result<()> {
    if !db_file.exists() {
        anyhow::bail!(
            "no ledger yet at {}: run spell once first",
            db_file.display()
        );
    }
    let ledger = Ledger::open_read_only(db_file)?;
    let calendar = Calendar::new(TimeZone::system(), config.options.day_starts);
    let theme = Theme::new(config.options.theme, no_color);
    let mut view = ProgressView::new(if week { Span::Week } else { Span::Day });
    // Read-only: drilling a slip is the app's job.
    view.drills = false;
    let wal = PathBuf::from(format!("{}-wal", db_file.display()));

    let (mut term, _guard) = terminal::enter()?;
    let mut seen: Option<Stamp> = None;
    let mut data: Option<Progress> = None;
    // A read that failed (the ledger busy for long, or changed by another build):
    // shown at the top, and tried again on the next tick.
    let mut problem: Option<String> = None;
    loop {
        let stamp = Stamp {
            ledger: modified(db_file).map(|(t, _)| t),
            wal: modified(&wal),
            day: calendar.day_of(Timestamp::now()),
            span: view.span,
        };
        if seen.as_ref() != Some(&stamp) || data.is_none() {
            match progress::progress(
                ledger.conn(),
                stamp.day,
                view.span,
                config.options.new_per_day,
            ) {
                Ok(p) => {
                    // The lists may be shorter now (a new day): stay inside them.
                    view.keep_inside(&p);
                    data = Some(p);
                    problem = None;
                    seen = Some(stamp);
                }
                Err(e) => problem = Some(format!("E: could not read the ledger: {e}")),
            }
        }
        let keys = problem
            .as_deref()
            .unwrap_or("Tab span · h l panel · q quit");
        let Some(p) = data.as_ref() else {
            // Nothing read yet: say why, and wait for q or the next try.
            term.draw(|frame| {
                let text = ratatui::widgets::Paragraph::new(keys).style(theme.error);
                frame.render_widget(text, frame.area());
            })?;
            if event::poll(Duration::from_millis(500))?
                && let Event::Key(key) = event::read()?
                && (matches!(key.code, KeyCode::Char('q') | KeyCode::Esc)
                    || (key.code == KeyCode::Char('c')
                        && key.modifiers.contains(KeyModifiers::CONTROL)))
            {
                return Ok(());
            }
            continue;
        };
        term.draw(|frame| {
            let area = frame.area();
            frame.render_widget(ratatui::widgets::Block::new().style(theme.text), area);
            render(&view, p, keys, area, frame.buffer_mut(), &theme);
        })?;
        if !event::poll(Duration::from_millis(500))? {
            continue;
        }
        let Event::Key(key) = event::read()? else {
            continue;
        };
        if key.kind != KeyEventKind::Press {
            continue;
        }
        let ctrl_c =
            key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            _ if ctrl_c => return Ok(()),
            KeyCode::Char('q') | KeyCode::Esc => return Ok(()),
            KeyCode::Tab => view.switch(),
            KeyCode::Char('j') | KeyCode::Down => view.move_by(1, p),
            KeyCode::Char('k') | KeyCode::Up => view.move_by(-1, p),
            KeyCode::Char('l') | KeyCode::Right => view.next_panel(true),
            KeyCode::Char('h') | KeyCode::Left => view.next_panel(false),
            _ => {}
        }
    }
}

/// A file's modification time and length, if it exists.
fn modified(path: &Path) -> Option<(SystemTime, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}
