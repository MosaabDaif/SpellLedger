//! Where Spell Ledger keeps its files. On Linux these follow the XDG base directories.

use std::path::PathBuf;

/// The directory name used under each XDG base directory.
pub const APP_DIR: &str = "spell-ledger";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paths {
    /// `$XDG_CONFIG_HOME/spell-ledger/init.lua` (optional).
    pub config_file: PathBuf,
    /// `$XDG_DATA_HOME/spell-ledger/ledger.db`.
    pub db_file: PathBuf,
    /// `$XDG_STATE_HOME/spell-ledger/history`: `:` commands, as vim keeps them.
    pub history_file: PathBuf,
}

impl Paths {
    /// Resolves the paths from the environment (`XDG_CONFIG_HOME`, `XDG_DATA_HOME`,
    /// `XDG_STATE_HOME`, `HOME`). Returns `None` only when no home directory can be found.
    pub fn from_env() -> Option<Paths> {
        let base = directories::BaseDirs::new()?;
        // Platforms without a state directory keep the history with the data.
        let state = base.state_dir().unwrap_or(base.data_dir());
        Some(Paths {
            config_file: base.config_dir().join(APP_DIR).join("init.lua"),
            db_file: base.data_dir().join(APP_DIR).join("ledger.db"),
            history_file: state.join(APP_DIR).join("history"),
        })
    }
}
