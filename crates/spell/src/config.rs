//! Loads `init.lua`: a sandboxed Lua 5.4 that can set options and key mappings, nothing else.
//!
//! ```lua
//! local s = require("spell")
//! s.opt.session_size = 20
//! s.keymap.set("i", "jk", "<Esc>")
//! ```
//!
//! Loading never fails. A missing file means defaults; a bad value keeps that option's
//! default; a Lua error keeps whatever was set before it. Every problem is reported.

use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;

use mlua::{
    Function, HookTriggers, Lua, LuaOptions, MultiValue, StdLib, Table, Value, Variadic, VmState,
};
use spell_core::options::{OptValue, Options};

/// A mapping from `s.keymap.set(mode, lhs, rhs)`, kept as written. M1 parses these.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mapping {
    pub mode: String,
    pub lhs: String,
    pub rhs: String,
}

#[derive(Debug, Default)]
pub struct Config {
    pub options: Options,
    pub mappings: Vec<Mapping>,
    /// What went wrong, in order: shown as errors.
    pub problems: Vec<String>,
    /// What init.lua printed: shown as plain messages.
    pub printed: Vec<String>,
}

/// Lua checks the instruction hook every this many instructions...
const HOOK_EVERY: u32 = 10_000;
/// ...and gives up after this many checks (10 million instructions). A real config
/// needs a few thousand; this only stops an endless loop from hanging start-up.
const MAX_HOOK_CALLS: u32 = 1_000;
const MEMORY_LIMIT: usize = 16 * 1024 * 1024;
/// `print` output is for a line or two of debugging; anything past this is dropped,
/// so a printing loop can't use memory outside the Lua limit.
const MAX_PRINTED_LINES: usize = 20;
const MAX_PRINTED_CHARS: usize = 200;

/// Loads the config file at `path`.
pub fn load(path: &Path) -> Config {
    match std::fs::read_to_string(path) {
        Ok(source) => {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "init.lua".into());
            load_str(&source, &name)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Config::default(),
        Err(e) => Config {
            problems: vec![format!("could not read {}: {e}", path.display())],
            ..Config::default()
        },
    }
}

/// Runs config source text. `name` appears in error messages (`init.lua:3: ...`).
pub fn load_str(source: &str, name: &str) -> Config {
    let mut config = Config::default();
    if let Err(e) = run(source, name, &mut config) {
        // mlua appends a stack traceback; the first line is the useful part.
        let text = e.to_string();
        let first = text.lines().next().unwrap_or("error").trim();
        config.problems.push(first.to_string());
    }
    config
}

/// `print` output, stored in the Lua state's app data.
struct Printed(Vec<String>);

fn run(source: &str, name: &str, config: &mut Config) -> mlua::Result<()> {
    let lua = sandbox()?;
    lua.set_app_data(Vec::<Mapping>::new());
    lua.set_app_data(Printed(Vec::new()));

    let spell = lua.create_table()?;
    spell.set("opt", lua.create_table()?)?;
    let keymap = lua.create_table()?;
    keymap.set(
        "set",
        lua.create_function(|lua, (mode, lhs, rhs): (String, String, String)| {
            if let Some(mut mappings) = lua.app_data_mut::<Vec<Mapping>>() {
                mappings.push(Mapping { mode, lhs, rhs });
            }
            Ok(())
        })?,
    )?;
    spell.set("keymap", keymap)?;

    let globals = lua.globals();
    // `spell` is the only module there is.
    let module = spell.clone();
    globals.set(
        "require",
        lua.create_function(move |_, name: String| {
            if name == "spell" {
                Ok(module.clone())
            } else {
                Err(mlua::Error::runtime(format!(
                    "module '{name}' not found: init.lua can only require \"spell\""
                )))
            }
        })?,
    )?;
    // Lua's print writes to stdout, which would scribble over the TUI.
    globals.set(
        "print",
        lua.create_function(|lua, args: Variadic<Value>| {
            let line: String = args
                .iter()
                .map(|v| v.to_string().unwrap_or_else(|_| "?".into()))
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(MAX_PRINTED_CHARS)
                .collect();
            if let Some(mut printed) = lua.app_data_mut::<Printed>()
                && printed.0.len() < MAX_PRINTED_LINES
            {
                printed.0.push(line);
            }
            Ok(())
        })?,
    )?;

    // `@` marks the name as a file, so errors read `init.lua:3: ...`.
    let result = lua.load(source).set_name(format!("@{name}")).exec();

    // Apply whatever was set, even if the chunk failed halfway (as vim does).
    if let Some(printed) = lua.remove_app_data::<Printed>() {
        config.printed = printed.0;
    }
    // Read `s.opt` back from the module: `s.opt = { ... }` replaces the table.
    match spell.get::<Value>("opt")? {
        Value::Table(opt) => apply_options(&opt, name, config)?,
        other => config.problems.push(format!(
            "{name}: s.opt must be a table, not a {}",
            other.type_name()
        )),
    }
    if let Some(mappings) = lua.remove_app_data::<Vec<Mapping>>() {
        config.mappings = mappings;
    }
    result
}

/// A Lua state with no way to reach files, programs, modules or the network.
fn sandbox() -> mlua::Result<Lua> {
    // No io, os, package or debug libraries.
    let lua = Lua::new_with(
        StdLib::STRING | StdLib::TABLE | StdLib::MATH | StdLib::UTF8,
        LuaOptions::default(),
    )?;
    // The base library is always loaded and can still read files and load bytecode.
    let globals = lua.globals();
    for name in ["dofile", "loadfile", "load"] {
        globals.raw_remove(name)?;
    }
    // Belt and braces: without `load` bytecode can't run, but nothing should make it either.
    let string: Table = globals.get("string")?;
    string.raw_remove("dump")?;
    lua.set_memory_limit(MEMORY_LIMIT)?;

    let timed_out = Rc::new(Cell::new(false));
    let calls = Cell::new(0u32);
    let flag = timed_out.clone();
    lua.set_hook(
        HookTriggers::new().every_nth_instruction(HOOK_EVERY),
        move |_, _| {
            calls.set(calls.get() + 1);
            if calls.get() > MAX_HOOK_CALLS {
                flag.set(true);
                Err(too_long())
            } else {
                Ok(VmState::Continue)
            }
        },
    )?;
    // The hook's error is an ordinary Lua error, so `pcall` could catch it and loop
    // for ever. Once time is up, these wrappers pass the error on instead.
    for name in ["pcall", "xpcall"] {
        let original: Function = globals.get(name)?;
        let flag = timed_out.clone();
        globals.set(
            name,
            lua.create_function(move |_, args: MultiValue| {
                let result = original.call::<MultiValue>(args)?;
                if flag.get() {
                    return Err(too_long());
                }
                Ok(result)
            })?,
        )?;
    }
    Ok(lua)
}

fn too_long() -> mlua::Error {
    mlua::Error::runtime("init.lua ran too long (an endless loop?)")
}

/// Copies `s.opt.*` into `config.options`, in name order so messages are stable.
fn apply_options(opt: &Table, file: &str, config: &mut Config) -> mlua::Result<()> {
    let mut entries = Vec::new();
    for pair in opt.pairs::<Value, Value>() {
        let (key, value) = pair?;
        match key {
            Value::String(key) => entries.push((key.to_string_lossy(), value)),
            other => config
                .problems
                .push(format!("{file}: ignored s.opt[{}]", describe(&other))),
        }
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    for (name, value) in entries {
        let Some(value) = opt_value(&value) else {
            config.problems.push(format!(
                "{file}: s.opt.{name} can't be a {}",
                value.type_name()
            ));
            continue;
        };
        if let Err(e) = config.options.set(&name, value) {
            config.problems.push(format!("{file}: {e}"));
        }
    }
    Ok(())
}

fn opt_value(value: &Value) -> Option<OptValue> {
    match value {
        Value::Boolean(b) => Some(OptValue::Bool(*b)),
        Value::Integer(n) => Some(OptValue::Int(*n)),
        Value::Number(x) => Some(OptValue::Float(*x)),
        Value::String(s) => Some(OptValue::Str(s.to_string_lossy())),
        Value::Table(t) => t
            .sequence_values::<String>()
            .collect::<mlua::Result<Vec<_>>>()
            .ok()
            .map(OptValue::List),
        _ => None,
    }
}

fn describe(value: &Value) -> String {
    value
        .to_string()
        .unwrap_or_else(|_| value.type_name().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use spell_core::options::{Spelling, Theme};

    #[test]
    fn empty_config_gives_defaults() {
        let config = load_str("", "init.lua");
        assert_eq!(config.options, Options::default());
        assert!(config.mappings.is_empty());
        assert!(config.problems.is_empty());
    }

    #[test]
    fn missing_file_gives_defaults_silently() {
        let config = load(Path::new("/nonexistent/spell-ledger/init.lua"));
        assert_eq!(config.options, Options::default());
        assert!(config.problems.is_empty());
    }

    #[test]
    fn the_spec_example_loads() {
        let config = load_str(
            r#"
            local s = require("spell")
            s.opt.theme = "catppuccin"
            s.opt.leader = " "
            s.opt.session_size = 20
            s.opt.new_per_day = 10
            s.opt.retention = 0.90
            s.opt.spelling = "oxford"
            s.opt.listen_after_days = 21
            s.opt.tts = { "piper", "espeak-ng" }
            s.keymap.set("i", "jk", "<Esc>")
            s.keymap.set("n", "<leader>h", "hint")
            "#,
            "init.lua",
        );
        assert!(config.problems.is_empty(), "{:?}", config.problems);
        assert_eq!(config.options.theme, Theme::Catppuccin);
        assert_eq!(config.options.spelling, Spelling::Oxford);
        assert_eq!(
            config.mappings,
            [
                Mapping {
                    mode: "i".into(),
                    lhs: "jk".into(),
                    rhs: "<Esc>".into()
                },
                Mapping {
                    mode: "n".into(),
                    lhs: "<leader>h".into(),
                    rhs: "hint".into()
                },
            ]
        );
    }

    #[test]
    fn bad_values_fall_back_with_a_message() {
        let config = load_str(
            r#"
            local s = require("spell")
            s.opt.retention = 2
            s.opt.sesion_size = 5
            s.opt.session_size = 30
            s.opt.theme = print
            "#,
            "init.lua",
        );
        assert_eq!(config.options.retention, 0.90);
        assert_eq!(config.options.session_size, 30);
        assert_eq!(
            config.problems,
            [
                "init.lua: invalid value for retention: 2 (expected a number from 0.70 to 0.99)",
                "init.lua: unknown option: sesion_size",
                "init.lua: s.opt.theme can't be a function",
            ]
        );
    }

    #[test]
    fn a_lua_error_keeps_earlier_settings() {
        let config = load_str(
            "local s = require('spell')\ns.opt.session_size = 7\nnil_call()\ns.opt.new_per_day = 3\n",
            "init.lua",
        );
        assert_eq!(config.options.session_size, 7);
        assert_eq!(
            config.options.new_per_day, 20,
            "the default: line 4 never ran"
        );
        assert_eq!(config.problems.len(), 1);
        assert!(
            config.problems[0].contains("init.lua:3:"),
            "{:?}",
            config.problems
        );
    }

    #[test]
    fn syntax_errors_are_reported() {
        let config = load_str("s.opt.theme = = 'x'", "init.lua");
        assert_eq!(config.problems.len(), 1);
        assert!(
            config.problems[0].contains("init.lua:1:"),
            "{:?}",
            config.problems
        );
    }

    #[test]
    fn the_sandbox_has_no_io_os_or_modules() {
        let config = load_str(
            r#"
            assert(io == nil, "io")
            assert(os == nil, "os")
            assert(package == nil, "package")
            assert(debug == nil, "debug")
            assert(dofile == nil and loadfile == nil and load == nil, "loaders")
            assert(string.dump == nil, "string.dump")
            assert(not pcall(require, "os"), "require os")
            "#,
            "init.lua",
        );
        assert!(config.problems.is_empty(), "{:?}", config.problems);
    }

    #[test]
    fn an_endless_loop_is_stopped() {
        let config = load_str(
            "require('spell').opt.session_size = 9\nwhile true do end",
            "init.lua",
        );
        assert_eq!(config.options.session_size, 9);
        assert!(
            config.problems[0].contains("ran too long"),
            "{:?}",
            config.problems
        );
    }

    #[test]
    fn print_output_is_kept_apart_from_problems() {
        let config = load_str("print('hello', 42)", "init.lua");
        assert_eq!(config.printed, ["hello 42"]);
        assert!(config.problems.is_empty());
    }

    #[test]
    fn print_output_is_capped() {
        let config = load_str(
            "local s = string.rep('x', 100000) for i = 1, 1000 do print(s) end",
            "init.lua",
        );
        assert_eq!(config.printed.len(), MAX_PRINTED_LINES);
        assert!(config.printed.iter().all(|l| l.len() == MAX_PRINTED_CHARS));
    }

    #[test]
    fn pcall_cannot_swallow_the_loop_guard() {
        let config = load_str(
            "while true do pcall(function() while true do end end) end",
            "init.lua",
        );
        assert!(
            config.problems[0].contains("ran too long"),
            "{:?}",
            config.problems
        );
    }

    #[test]
    fn replacing_s_opt_with_a_table_still_applies_it() {
        let config = load_str(
            "local s = require('spell')\ns.opt = { session_size = 30 }",
            "init.lua",
        );
        assert_eq!(config.options.session_size, 30);
        let broken = load_str("require('spell').opt = 3", "init.lua");
        assert_eq!(
            broken.problems,
            ["init.lua: s.opt must be a table, not a integer"]
        );
    }
}
