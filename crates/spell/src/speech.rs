//! Saying things, in the background: each utterance is synthesised into the cache (if
//! it isn't there) and played, on a thread of its own, so typing never waits. A new
//! utterance cancels the one playing. See `spell_core::tts` for what's run.
//!
//! Tests never make a sound: they use [`Speaker::recording`], which keeps what it was
//! asked to say.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use spell_core::options::Options;
use spell_core::tts::{self, Missing, Voice};

pub struct Speaker {
    backend: Backend,
    /// Bumped by every utterance: a thread whose number is old stops.
    generation: Arc<AtomicU64>,
    /// The program running for the utterance now, so a new one can stop it.
    current: Arc<Mutex<Option<Child>>>,
    /// What went wrong in the background, for the app to say.
    failure: Arc<Mutex<Option<String>>>,
}

enum Backend {
    Real {
        voice: Voice,
        cache: PathBuf,
    },
    None(Missing),
    /// Tests: what each utterance would have said.
    #[cfg(test)]
    Recording(Arc<Mutex<Vec<Vec<String>>>>),
}

/// One thing to say. `private` text (a sentence from a file of mine) isn't cached.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Utterance {
    pub texts: Vec<String>,
    pub speed: u32,
    pub private: bool,
}

impl Speaker {
    /// The engine and player this machine has, as the options choose.
    pub fn new(options: &Options, cache: PathBuf) -> Speaker {
        // `~/voices/...` in init.lua means my home directory, as in a shell.
        let voice = match (
            options.piper_voice.strip_prefix("~/"),
            std::env::var_os("HOME"),
        ) {
            (Some(rest), Some(home)) => Path::new(&home).join(rest).display().to_string(),
            _ => options.piper_voice.clone(),
        };
        let backend = match tts::select(&options.tts, &voice, tts::on_path, Path::exists) {
            Ok(voice) => Backend::Real { voice, cache },
            Err(missing) => Backend::None(missing),
        };
        Speaker::with(backend)
    }

    /// No speech at all (tests that don't care).
    #[cfg(test)]
    pub fn silent() -> Speaker {
        Speaker::with(Backend::None(Missing::Engine))
    }

    /// Speech that's never heard: each utterance's texts are kept in `said`.
    #[cfg(test)]
    pub fn recording(said: Arc<Mutex<Vec<Vec<String>>>>) -> Speaker {
        Speaker::with(Backend::Recording(said))
    }

    fn with(backend: Backend) -> Speaker {
        Speaker {
            backend,
            generation: Arc::new(AtomicU64::new(0)),
            current: Arc::new(Mutex::new(None)),
            failure: Arc::new(Mutex::new(None)),
        }
    }

    /// Why there's no speech, if there isn't.
    pub fn missing(&self) -> Option<Missing> {
        match &self.backend {
            Backend::None(missing) => Some(*missing),
            _ => None,
        }
    }

    /// Says it, stopping whatever was being said.
    pub fn say(&self, utterance: Utterance) {
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        self.kill_current();
        match &self.backend {
            Backend::None(_) => {}
            #[cfg(test)]
            Backend::Recording(said) => said.lock().unwrap().push(utterance.texts),
            Backend::Real { voice, cache } => {
                let job = Job {
                    voice: voice.clone(),
                    cache: cache.clone(),
                    utterance,
                    generation,
                    now: Arc::clone(&self.generation),
                    current: Arc::clone(&self.current),
                    failure: Arc::clone(&self.failure),
                };
                std::thread::spawn(move || job.run());
            }
        }
    }

    /// Stops speaking.
    pub fn stop(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        self.kill_current();
    }

    /// Something that failed in the background since the last call.
    pub fn take_failure(&self) -> Option<String> {
        self.failure.lock().ok()?.take()
    }

    fn kill_current(&self) {
        if let Ok(mut current) = self.current.lock()
            && let Some(mut child) = current.take()
        {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for Speaker {
    fn drop(&mut self) {
        self.stop();
    }
}

/// An utterance being said, on its own thread.
struct Job {
    voice: Voice,
    cache: PathBuf,
    utterance: Utterance,
    generation: u64,
    now: Arc<AtomicU64>,
    current: Arc<Mutex<Option<Child>>>,
    failure: Arc<Mutex<Option<String>>>,
}

impl Job {
    fn run(self) {
        if let Err(e) = self.say_all()
            && self.live()
            && let Ok(mut failure) = self.failure.lock()
        {
            *failure = Some(e);
        }
    }

    fn live(&self) -> bool {
        self.now.load(Ordering::SeqCst) == self.generation
    }

    fn say_all(&self) -> Result<(), String> {
        std::fs::create_dir_all(&self.cache)
            .map_err(|e| format!("can't make the speech cache {}: {e}", self.cache.display()))?;
        for text in &self.utterance.texts {
            if !self.live() {
                return Ok(());
            }
            let name = tts::cache_name(&self.voice.engine, self.utterance.speed, text);
            // A private sentence is said from a file that's deleted at once.
            let file = if self.utterance.private {
                self.cache.join(format!("private-{name}"))
            } else {
                self.cache.join(&name)
            };
            if !file.exists() {
                let partial = file.with_extension("partial");
                let (program, args) =
                    tts::synth_command(&self.voice.engine, self.utterance.speed, &partial);
                let done = self.run_program(program, &args, Some(text));
                if done? {
                    std::fs::rename(&partial, &file).map_err(|e| e.to_string())?;
                } else {
                    let _ = std::fs::remove_file(&partial);
                    return Ok(());
                }
            }
            let (program, args) = tts::play_command(self.voice.player, &file);
            let played = self.run_program(program, &args, None);
            if self.utterance.private {
                let _ = std::fs::remove_file(&file);
            }
            if !played? {
                return Ok(());
            }
        }
        Ok(())
    }

    /// Runs a program to the end, unless a newer utterance stops it. True if it
    /// finished; an error if it failed.
    fn run_program(
        &self,
        program: &str,
        args: &[String],
        stdin: Option<&str>,
    ) -> Result<bool, String> {
        let mut command = Command::new(program);
        command
            .args(args)
            .stdin(if stdin.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let mut child = command
            .spawn()
            .map_err(|e| format!("can't run {program}: {e}"))?;
        if let (Some(text), Some(mut pipe)) = (stdin, child.stdin.take()) {
            let _ = pipe.write_all(text.as_bytes());
        }
        {
            let mut current = self.current.lock().map_err(|e| e.to_string())?;
            if !self.live() {
                let _ = child.kill();
                let _ = child.wait();
                return Ok(false);
            }
            *current = Some(child);
        }
        loop {
            std::thread::sleep(Duration::from_millis(20));
            // A newer utterance has taken over (and stopped this program).
            if !self.live() {
                return Ok(false);
            }
            let mut current = self.current.lock().map_err(|e| e.to_string())?;
            let Some(child) = current.as_mut() else {
                // Killed by a newer utterance.
                return Ok(false);
            };
            match child.try_wait() {
                Ok(Some(status)) => {
                    current.take();
                    return if status.success() {
                        Ok(true)
                    } else {
                        Err(format!("{program} failed ({status})"))
                    };
                }
                Ok(None) => {}
                Err(e) => return Err(e.to_string()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recording_speaker_keeps_what_it_says() {
        let said = Arc::new(Mutex::new(Vec::new()));
        let speaker = Speaker::recording(Arc::clone(&said));
        assert_eq!(speaker.missing(), None);
        speaker.say(Utterance {
            texts: vec!["colour".into()],
            speed: 100,
            private: false,
        });
        assert_eq!(*said.lock().unwrap(), vec![vec!["colour".to_string()]]);
        assert_eq!(Speaker::silent().missing(), Some(Missing::Engine));
    }
}
