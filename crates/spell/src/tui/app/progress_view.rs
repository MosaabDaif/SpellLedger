//! `:today`: the progress view over practice. The data comes from
//! `spell_core::progress`, the drawing from `tui::progress`.

use jiff::Timestamp;
use spell_core::progress::{self, Span};

use super::super::progress::ProgressView;
use super::App;

impl App {
    /// `:today`.
    pub(super) fn open_progress(&mut self) {
        self.show_progress(ProgressView::new(Span::Day));
    }

    /// Tab: today or this week.
    pub(super) fn switch_span(&mut self) {
        if let Some((mut view, _)) = self.progress.take() {
            view.switch();
            self.show_progress(view);
        }
    }

    /// j and k in the view: scroll the words.
    pub(super) fn scroll_progress(&mut self, n: isize) {
        if let Some((view, p)) = &mut self.progress {
            view.scroll_by(n, p.words.len());
        }
    }

    fn show_progress(&mut self, view: ProgressView) {
        let today = self.calendar().day_of(Timestamp::now());
        match progress::progress(
            self.ledger.conn(),
            today,
            view.span,
            self.options.new_per_day,
        ) {
            Ok(p) => self.progress = Some((view, p)),
            Err(e) => self.error(format!("could not read the ledger: {e}")),
        }
    }
}
