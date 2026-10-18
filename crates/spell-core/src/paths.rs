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
    /// The dictionary data the app reads: `$SPELL_DATA_DIR/lex.db` when that's set
    /// (the Nix package sets it), else [`Paths::built_lex_file`].
    pub lex_file: PathBuf,
    /// Where `spell data build` writes: `$XDG_DATA_HOME/spell-ledger/lex.db`.
    pub built_lex_file: PathBuf,
    /// Spoken words and sentences: `$XDG_CACHE_HOME/spell-ledger/tts/`.
    pub tts_cache: PathBuf,
}

/// The environment variable naming the directory that holds `lex.db`.
pub const DATA_DIR_VAR: &str = "SPELL_DATA_DIR";

impl Paths {
    /// Resolves the paths from the environment (`XDG_CONFIG_HOME`, `XDG_DATA_HOME`,
    /// `XDG_STATE_HOME`, `HOME`, `SPELL_DATA_DIR`). Returns `None` only when no home directory can be found.
    pub fn from_env() -> Option<Paths> {
        let base = directories::BaseDirs::new()?;
        // Platforms without a state directory keep the history with the data.
        let state = base.state_dir().unwrap_or(base.data_dir());
        let built_lex_file = base.data_dir().join(APP_DIR).join("lex.db");
        let lex_file = std::env::var_os(DATA_DIR_VAR)
            .filter(|dir| !dir.is_empty())
            .map_or_else(
                || built_lex_file.clone(),
                |dir| PathBuf::from(dir).join("lex.db"),
            );
        Some(Paths {
            config_file: base.config_dir().join(APP_DIR).join("init.lua"),
            db_file: base.data_dir().join(APP_DIR).join("ledger.db"),
            history_file: state.join(APP_DIR).join("history"),
            lex_file,
            built_lex_file,
            tts_cache: base.cache_dir().join(APP_DIR).join("tts"),
        })
    }
}
