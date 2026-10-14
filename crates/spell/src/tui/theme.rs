//! Colours and text styles.
//!
//! The default theme uses only the terminal's 16 ANSI colours (plus bold, dim, reverse
//! and underline), so it follows whatever palette the terminal has. Colour never carries
//! meaning alone: errors start with `E:`, modes are spelt out, and so on.

use ratatui::style::{Color, Modifier, Style};
use spell_core::options;

use super::mode::Mode;

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    /// Main pane text, and the background for the whole screen.
    pub text: Style,
    pub dim: Style,
    pub heading: Style,
    /// Key names in `:help`.
    pub key: Style,
    /// The statusline bar.
    pub status: Style,
    pub mode_normal: Style,
    pub mode_insert: Style,
    pub mode_replace: Style,
    pub mode_command: Style,
    pub info: Style,
    pub error: Style,
    /// What I type in the answer box.
    pub input: Style,
    /// The line that matched a `/` search.
    pub search_match: Style,
    /// A right answer's ✓.
    pub good: Style,
    /// Wrong or extra letters in the proof view (struck through as
    /// well, and marked in the row below, so colour is never the only sign).
    pub bad: Style,
    /// The filled part of a meter towards a target (reviews done, new words started).
    /// Never red: doing nothing yet isn't a mistake.
    pub meter: Style,
    /// Misspellings in the progress view: misses, ✗, the slips bars. The only red there.
    pub miss: Style,
    pub mode_visual: Style,
    /// The VISUAL selection.
    pub selection: Style,
    /// `:check` flags, underlined so colour isn't the only sign: not a word (red),
    /// an Americanism, a homophone or one-word/two-word trap.
    pub flag_error: Style,
    pub flag_american: Style,
    pub flag_trap: Style,
}

/// True when `NO_COLOR` is set to anything but the empty string (see no-color.org).
pub fn no_color_from_env() -> bool {
    std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty())
}

impl Theme {
    /// The theme to use. `NO_COLOR` wins over the `theme` option.
    pub fn new(choice: options::Theme, no_color: bool) -> Theme {
        if no_color {
            return Theme::monochrome();
        }
        match choice {
            options::Theme::Terminal => Theme::terminal(),
            options::Theme::Catppuccin => Theme::catppuccin(),
        }
    }

    pub fn mode(&self, mode: Mode) -> Style {
        match mode {
            Mode::Normal => self.mode_normal,
            Mode::Insert => self.mode_insert,
            Mode::Replace => self.mode_replace,
            Mode::Visual | Mode::VisualLine => self.mode_visual,
            Mode::Command | Mode::Search => self.mode_command,
        }
    }

    fn terminal() -> Theme {
        // The bar is REVERSED; the badge must cancel that or its colours swap round.
        let badge = |bg| {
            Style::new()
                .fg(Color::Black)
                .bg(bg)
                .add_modifier(Modifier::BOLD)
                .remove_modifier(Modifier::REVERSED)
        };
        Theme {
            text: Style::new(),
            // DIM rather than ANSI "bright black", which some palettes make invisible.
            dim: Style::new().add_modifier(Modifier::DIM),
            heading: Style::new().add_modifier(Modifier::BOLD),
            key: Style::new().fg(Color::Cyan),
            status: Style::new().add_modifier(Modifier::REVERSED),
            mode_normal: badge(Color::Blue),
            mode_insert: badge(Color::Green),
            mode_replace: badge(Color::Red),
            mode_command: badge(Color::Yellow),
            info: Style::new(),
            error: Style::new().fg(Color::Red).add_modifier(Modifier::BOLD),
            input: Style::new().add_modifier(Modifier::BOLD),
            search_match: Style::new()
                .fg(Color::Yellow)
                .add_modifier(Modifier::UNDERLINED),
            good: Style::new().fg(Color::Green).add_modifier(Modifier::BOLD),
            bad: Style::new()
                .fg(Color::Red)
                .add_modifier(Modifier::CROSSED_OUT),
            meter: Style::new().fg(Color::Green),
            miss: Style::new().fg(Color::Red),
            mode_visual: badge(Color::Magenta),
            selection: Style::new().add_modifier(Modifier::REVERSED),
            flag_error: Style::new()
                .fg(Color::Red)
                .add_modifier(Modifier::UNDERLINED),
            flag_american: Style::new()
                .fg(Color::Yellow)
                .add_modifier(Modifier::UNDERLINED),
            flag_trap: Style::new()
                .fg(Color::Cyan)
                .add_modifier(Modifier::UNDERLINED),
        }
    }

    /// Catppuccin Mocha (https://catppuccin.com/palette).
    fn catppuccin() -> Theme {
        const BASE: Color = Color::Rgb(0x1e, 0x1e, 0x2e);
        const CRUST: Color = Color::Rgb(0x11, 0x11, 0x1b);
        const SURFACE0: Color = Color::Rgb(0x31, 0x32, 0x44);
        const OVERLAY1: Color = Color::Rgb(0x7f, 0x84, 0x9c);
        const SUBTEXT1: Color = Color::Rgb(0xba, 0xc2, 0xde);
        const TEXT: Color = Color::Rgb(0xcd, 0xd6, 0xf4);
        const MAUVE: Color = Color::Rgb(0xcb, 0xa6, 0xf7);
        const BLUE: Color = Color::Rgb(0x89, 0xb4, 0xfa);
        const GREEN: Color = Color::Rgb(0xa6, 0xe3, 0xa1);
        const RED: Color = Color::Rgb(0xf3, 0x8b, 0xa8);
        const PEACH: Color = Color::Rgb(0xfa, 0xb3, 0x87);
        const YELLOW: Color = Color::Rgb(0xf9, 0xe2, 0xaf);
        let badge = |bg| Style::new().fg(CRUST).bg(bg).add_modifier(Modifier::BOLD);
        Theme {
            text: Style::new().fg(TEXT).bg(BASE),
            dim: Style::new().fg(OVERLAY1),
            heading: Style::new().fg(MAUVE).add_modifier(Modifier::BOLD),
            key: Style::new().fg(BLUE),
            status: Style::new().fg(SUBTEXT1).bg(SURFACE0),
            mode_normal: badge(BLUE),
            mode_insert: badge(GREEN),
            mode_replace: badge(RED),
            mode_command: badge(PEACH),
            info: Style::new().fg(TEXT),
            error: Style::new().fg(RED).add_modifier(Modifier::BOLD),
            input: Style::new().fg(TEXT).add_modifier(Modifier::BOLD),
            search_match: Style::new().fg(YELLOW).add_modifier(Modifier::UNDERLINED),
            good: Style::new().fg(GREEN).add_modifier(Modifier::BOLD),
            bad: Style::new().fg(RED).add_modifier(Modifier::CROSSED_OUT),
            meter: Style::new().fg(GREEN),
            miss: Style::new().fg(RED),
            mode_visual: badge(MAUVE),
            selection: Style::new().fg(TEXT).bg(SURFACE0),
            flag_error: Style::new().fg(RED).add_modifier(Modifier::UNDERLINED),
            flag_american: Style::new().fg(YELLOW).add_modifier(Modifier::UNDERLINED),
            flag_trap: Style::new().fg(BLUE).add_modifier(Modifier::UNDERLINED),
        }
    }

    /// For `NO_COLOR`: text attributes only.
    fn monochrome() -> Theme {
        let reversed = Style::new().add_modifier(Modifier::REVERSED);
        let badge = reversed.add_modifier(Modifier::BOLD);
        Theme {
            text: Style::new(),
            dim: Style::new().add_modifier(Modifier::DIM),
            heading: Style::new().add_modifier(Modifier::BOLD),
            key: Style::new().add_modifier(Modifier::BOLD),
            status: reversed,
            mode_normal: badge,
            mode_insert: badge,
            mode_replace: badge,
            mode_command: badge,
            info: Style::new(),
            error: Style::new().add_modifier(Modifier::BOLD),
            input: Style::new().add_modifier(Modifier::BOLD),
            search_match: Style::new().add_modifier(Modifier::UNDERLINED),
            good: Style::new().add_modifier(Modifier::BOLD),
            bad: Style::new().add_modifier(Modifier::CROSSED_OUT),
            meter: Style::new().add_modifier(Modifier::BOLD),
            miss: Style::new().add_modifier(Modifier::BOLD),
            mode_visual: badge,
            selection: reversed,
            flag_error: Style::new()
                .add_modifier(Modifier::UNDERLINED)
                .add_modifier(Modifier::BOLD),
            flag_american: Style::new().add_modifier(Modifier::UNDERLINED),
            flag_trap: Style::new()
                .add_modifier(Modifier::UNDERLINED)
                .add_modifier(Modifier::DIM),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(t: &Theme) -> [Style; 22] {
        [
            t.text,
            t.dim,
            t.heading,
            t.key,
            t.status,
            t.mode_normal,
            t.mode_insert,
            t.mode_replace,
            t.mode_command,
            t.info,
            t.error,
            t.input,
            t.search_match,
            t.good,
            t.bad,
            t.meter,
            t.miss,
            t.mode_visual,
            t.selection,
            t.flag_error,
            t.flag_american,
            t.flag_trap,
        ]
    }

    fn colours(style: Style) -> impl Iterator<Item = Color> {
        [style.fg, style.bg, style.underline_color]
            .into_iter()
            .flatten()
    }

    #[test]
    fn no_color_strips_every_colour() {
        for choice in [options::Theme::Terminal, options::Theme::Catppuccin] {
            for style in all(&Theme::new(choice, true)) {
                assert_eq!(colours(style).count(), 0, "{style:?}");
            }
        }
    }

    #[test]
    fn terminal_theme_uses_only_the_16_ansi_colours() {
        for style in all(&Theme::new(options::Theme::Terminal, false)) {
            for colour in colours(style) {
                assert!(
                    !matches!(colour, Color::Rgb(..) | Color::Indexed(_)),
                    "{colour:?}"
                );
            }
        }
    }
}
