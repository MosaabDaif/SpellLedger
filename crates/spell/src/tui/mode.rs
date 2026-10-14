//! Editing modes, shown in the statusline and by the cursor shape.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Normal,
    Insert,
    Replace,
    /// `v`: selecting letters.
    Visual,
    /// `V`: selecting lines.
    VisualLine,
    /// Typing a `:` command.
    Command,
    /// Typing a `/` search.
    Search,
}

/// The terminal cursor shapes we use. Steady (not blinking): no animation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorShape {
    Block,
    Bar,
    Underline,
}

impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Mode::Normal => "NORMAL",
            Mode::Insert => "INSERT",
            Mode::Replace => "REPLACE",
            Mode::Visual => "VISUAL",
            Mode::VisualLine => "V-LINE",
            Mode::Command => "COMMAND",
            Mode::Search => "SEARCH",
        }
    }

    /// Block in NORMAL, bar wherever I'm typing text, underline in REPLACE.
    pub fn cursor_shape(self) -> CursorShape {
        match self {
            Mode::Normal | Mode::Visual | Mode::VisualLine => CursorShape::Block,
            Mode::Insert | Mode::Command | Mode::Search => CursorShape::Bar,
            Mode::Replace => CursorShape::Underline,
        }
    }
}
