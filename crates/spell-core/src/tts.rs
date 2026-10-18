//! Text-to-speech, as programs: what to run, and where the audio is cached. Running
//! them is the app's job (`crates/spell/src/speech.rs`): nothing here starts a process.
//!
//! - **Engines** (tried in the order of the `tts` option): Piper, when `piper` is on
//!   `PATH` and `piper_voice` names an `.onnx` voice that exists; espeak-ng
//!   `-v en-gb`, which the Nix package always brings.
//! - **Players:** `pw-play`, else `aplay`.
//! - **Cache:** `$XDG_CACHE_HOME/spell-ledger/tts/<hash>.wav`, the hash of the engine,
//!   voice, speed and text. Sentences from a file of mine (`:listen <file>`) aren't
//!   kept: they're written next to the cache and deleted after playing.
//!
//! Text goes to the engine on stdin, never as an argument.

use std::path::{Path, PathBuf};

use crate::writing::hash;

/// The normal speed, in percent; `-` and `+` in `:listen` step by [`SPEED_STEP`].
pub const SPEED: u32 = 100;
pub const SPEED_STEP: u32 = 10;
pub const SPEED_RANGE: (u32, u32) = (50, 200);
/// espeak-ng's words per minute at [`SPEED`].
const ESPEAK_WPM: u32 = 175;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Engine {
    Espeak,
    Piper { voice: PathBuf },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Player {
    PwPlay,
    Aplay,
}

/// The engine and the player this machine has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Voice {
    pub engine: Engine,
    pub player: Player,
}

/// Why there's no speech.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Missing {
    Engine,
    Player,
}

impl Missing {
    /// The one line the app says, once.
    pub fn message(self) -> &'static str {
        match self {
            Missing::Engine => {
                "no text-to-speech: install espeak-ng (the Nix package has it), \
                 or piper with s.opt.piper_voice set"
            }
            Missing::Player => "no audio player: install pw-play (PipeWire) or aplay (alsa-utils)",
        }
    }
}

/// Picks the first engine in `order` that's here, and a player. `has` says whether a
/// program is on `PATH`; `exists` whether a file is there.
pub fn select(
    order: &[String],
    piper_voice: &str,
    has: impl Fn(&str) -> bool,
    exists: impl Fn(&Path) -> bool,
) -> Result<Voice, Missing> {
    let engine = order
        .iter()
        .find_map(|name| match name.as_str() {
            "piper"
                if !piper_voice.is_empty() && has("piper") && exists(Path::new(piper_voice)) =>
            {
                Some(Engine::Piper {
                    voice: PathBuf::from(piper_voice),
                })
            }
            "espeak-ng" if has("espeak-ng") => Some(Engine::Espeak),
            _ => None,
        })
        .ok_or(Missing::Engine)?;
    let player = if has("pw-play") {
        Player::PwPlay
    } else if has("aplay") {
        Player::Aplay
    } else {
        return Err(Missing::Player);
    };
    Ok(Voice { engine, player })
}

/// Whether `name` is an executable file in one of `$PATH`'s directories.
pub fn on_path(name: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path).any(|dir| {
        std::fs::metadata(dir.join(name))
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    })
}

/// The cache file's name for `text` said by `engine` at `speed`.
pub fn cache_name(engine: &Engine, speed: u32, text: &str) -> String {
    let voice = match engine {
        Engine::Espeak => "espeak-ng|en-gb".to_string(),
        Engine::Piper { voice } => format!("piper|{}", voice.display()),
    };
    format!("{:016x}.wav", hash(&format!("{voice}|{speed}|{text}")))
}

/// The program and arguments that write `text` (on stdin) as a WAV file to `out`.
pub fn synth_command(engine: &Engine, speed: u32, out: &Path) -> (&'static str, Vec<String>) {
    let out = out.display().to_string();
    match engine {
        Engine::Espeak => (
            "espeak-ng",
            vec![
                "-v".into(),
                "en-gb".into(),
                "-s".into(),
                (ESPEAK_WPM * speed / SPEED).to_string(),
                "-w".into(),
                out,
                "--stdin".into(),
            ],
        ),
        // Piper's length scale is the time a word takes: slower is longer.
        Engine::Piper { voice } => (
            "piper",
            vec![
                "--model".into(),
                voice.display().to_string(),
                "--output_file".into(),
                out,
                "--length_scale".into(),
                format!("{:.2}", f64::from(SPEED) / f64::from(speed.max(1))),
            ],
        ),
    }
}

/// The program and arguments that play `file`.
pub fn play_command(player: Player, file: &Path) -> (&'static str, Vec<String>) {
    let file = file.display().to_string();
    match player {
        Player::PwPlay => ("pw-play", vec![file]),
        Player::Aplay => ("aplay", vec!["-q".into(), file]),
    }
}

/// One step faster (`+`) or slower (`-`), within the range.
pub fn step_speed(speed: u32, faster: bool) -> u32 {
    let (low, high) = SPEED_RANGE;
    if faster {
        (speed + SPEED_STEP).min(high)
    } else {
        speed.saturating_sub(SPEED_STEP).max(low)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(names: &[&str]) -> Vec<String> {
        names.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn piper_needs_its_program_and_a_voice_that_exists() {
        let all = |_: &str| true;
        let voice = "/voices/en_GB-alba.onnx";
        let both = order(&["piper", "espeak-ng"]);
        let piper = Engine::Piper {
            voice: PathBuf::from(voice),
        };
        assert_eq!(select(&both, voice, all, |_| true).unwrap().engine, piper);
        assert_eq!(
            select(&both, "", all, |_| true).unwrap().engine,
            Engine::Espeak,
            "no voice set"
        );
        assert_eq!(
            select(&both, voice, all, |_| false).unwrap().engine,
            Engine::Espeak,
            "the voice file is gone"
        );
        assert_eq!(
            select(&both, voice, |p| p != "piper", |_| true)
                .unwrap()
                .engine,
            Engine::Espeak,
            "piper isn't installed"
        );
        assert_eq!(
            select(&order(&["espeak-ng", "piper"]), voice, all, |_| true)
                .unwrap()
                .engine,
            Engine::Espeak,
            "the tts option's order wins"
        );
    }

    #[test]
    fn players_fall_back_and_missing_ones_say_why() {
        let both = order(&["piper", "espeak-ng"]);
        let player = |has: &[&str]| {
            let has: Vec<String> = has.iter().map(|s| s.to_string()).collect();
            select(&both, "", move |p| has.iter().any(|h| h == p), |_| true).map(|v| v.player)
        };
        assert_eq!(
            player(&["espeak-ng", "pw-play", "aplay"]),
            Ok(Player::PwPlay)
        );
        assert_eq!(player(&["espeak-ng", "aplay"]), Ok(Player::Aplay));
        assert_eq!(player(&["espeak-ng"]), Err(Missing::Player));
        assert_eq!(player(&["pw-play"]), Err(Missing::Engine));
    }

    #[test]
    fn the_cache_key_is_the_text_the_voice_and_the_speed() {
        let espeak = Engine::Espeak;
        let piper = Engine::Piper {
            voice: PathBuf::from("/v.onnx"),
        };
        let name = cache_name(&espeak, 100, "colour");
        assert!(name.ends_with(".wav") && name.len() == 20);
        assert_eq!(name, cache_name(&espeak, 100, "colour"), "stable");
        assert_ne!(name, cache_name(&espeak, 110, "colour"));
        assert_ne!(name, cache_name(&piper, 100, "colour"));
        assert_ne!(name, cache_name(&espeak, 100, "color"));
    }

    #[test]
    fn commands_take_the_speed_and_never_the_text() {
        let out = Path::new("/c/x.wav");
        let (program, args) = synth_command(&Engine::Espeak, 120, out);
        assert_eq!(program, "espeak-ng");
        assert_eq!(
            args,
            ["-v", "en-gb", "-s", "210", "-w", "/c/x.wav", "--stdin"]
        );
        let piper = Engine::Piper {
            voice: PathBuf::from("/v.onnx"),
        };
        let (_, args) = synth_command(&piper, 50, out);
        assert!(args.ends_with(&["--length_scale".into(), "2.00".into()]));
        assert_eq!(play_command(Player::Aplay, out).1, ["-q", "/c/x.wav"]);
        assert_eq!(step_speed(200, true), 200);
        assert_eq!(step_speed(50, false), 50);
        assert_eq!(step_speed(100, false), 90);
    }
}
