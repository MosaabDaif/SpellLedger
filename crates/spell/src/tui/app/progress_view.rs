//! `:today` and `:slips`: the progress view over practice. The data comes from
//! `spell_core::progress`, the drawing from `tui::progress`.

use jiff::Timestamp;
use spell_core::practice::Selection;
use spell_core::progress::{self, Span};
use spell_core::words;

use super::super::progress::{Panel, ProgressView};
use super::App;

impl App {
    /// `:today`.
    pub(super) fn open_progress(&mut self) {
        self.show_progress(ProgressView::new(Span::Day));
    }

    /// `:slips`: the view on its slips panel, over the last 30 days.
    pub(super) fn open_slips(&mut self) {
        self.show_progress(ProgressView::slips());
    }

    /// Tab: the next span.
    pub(super) fn switch_span(&mut self) {
        if let Some((mut view, _)) = self.progress.take() {
            view.switch();
            self.show_progress(view);
        }
    }

    /// `h`, `l`: another panel.
    pub(super) fn move_panel(&mut self, forward: bool) {
        if let Some((view, _)) = &mut self.progress {
            view.next_panel(forward);
        }
    }

    /// `j`, `k` in the view: down or up in the panel with the cursor.
    pub(super) fn scroll_progress(&mut self, n: isize) {
        if let Some((view, p)) = &mut self.progress {
            view.move_by(n, p);
        }
    }

    /// Enter: on a slip, drill it now (my words with that slip, then its pack); on a
    /// repeat offender, open the word (its history, `gm` for a mnemonic).
    pub(super) fn drill_here(&mut self) {
        let Some((view, p)) = &self.progress else {
            return;
        };
        match view.panel {
            Panel::Slips => {
                let Some((label, _)) = p.slips.get(view.slip) else {
                    return self.info("no slips to drill");
                };
                let info = label.info();
                self.start_practice(Selection::Label(info.key.to_string()));
                let words = self.practice.session.position().1;
                self.info(&format!("drilling {}: {words} words", info.name));
            }
            Panel::Offenders => {
                let Some(offender) = p.offenders.get(view.offender) else {
                    return;
                };
                match words::details(self.ledger.conn(), offender.word_id) {
                    Ok(Some(details)) => self.word = Some(details),
                    Ok(None) => self.error("that word is gone".into()),
                    Err(e) => self.error(format!("could not read the ledger: {e}")),
                }
            }
            Panel::Words => self.info("l moves to the slips: Enter drills one there"),
        }
    }

    pub(super) fn show_progress(&mut self, mut view: ProgressView) {
        let today = self.calendar().day_of(Timestamp::now());
        match progress::progress(
            self.ledger.conn(),
            today,
            view.span,
            self.options.new_per_day,
        ) {
            Ok(p) => {
                view.keep_inside(&p);
                self.progress = Some((view, p));
            }
            Err(e) => self.error(format!("could not read the ledger: {e}")),
        }
    }
}
