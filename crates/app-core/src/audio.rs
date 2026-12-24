//! Audio policy: which file plays for a prayer, fallback to the built-in chime, warning keys and
//! custom-sound import. Playback itself is delegated to a [`PlaybackBackend`] implemented by
//! `audio-windows` (rodio); tests use a fake backend.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use prayer_engine::SoundChoice;
use settings::AppSettings;

/// The result of a play request, ready for the UI to localize.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AudioPlayResult {
    pub played: bool,
    pub warning_key: Option<&'static str>,
}

/// Plays one file at a time. Starting a sound stops any sound that is still playing.
pub trait PlaybackBackend: Send + Sync {
    /// Plays `path` once at `volume` (clamped 0..1). Returns true when playback started.
    fn play(&self, path: &Path, volume: f64) -> bool;
    fn stop(&self);
}

pub const SUPPORTED_EXTENSIONS: [&str; 2] = [".wav", ".mp3"];

/// True when the path ends in `.wav` or `.mp3` (case-insensitive).
pub fn is_supported_audio_file(path: &Path) -> bool {
    extension_lower(path).is_some_and(|ext| SUPPORTED_EXTENSIONS.contains(&ext.as_str()))
}

fn extension_lower(path: &Path) -> Option<String> {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| format!(".{}", e.to_ascii_lowercase()))
}

/// Audio policy bound to the app's audio folder and built-in chime path.
#[derive(Clone, Debug)]
pub struct AudioPolicy {
    custom_audio_dir: PathBuf,
    built_in_chime_path: PathBuf,
}

impl AudioPolicy {
    pub fn new(
        custom_audio_dir: impl Into<PathBuf>,
        built_in_chime_path: impl Into<PathBuf>,
    ) -> Self {
        Self {
            custom_audio_dir: custom_audio_dir.into(),
            built_in_chime_path: built_in_chime_path.into(),
        }
    }

    pub fn custom_audio_dir(&self) -> &Path {
        &self.custom_audio_dir
    }

    pub fn built_in_chime_path(&self) -> &Path {
        &self.built_in_chime_path
    }

    pub fn get_custom_path(&self, file_name: &str) -> PathBuf {
        self.custom_audio_dir.join(file_name)
    }

    /// Path of the configured custom sound, or `None` when it is missing or unsupported.
    pub fn resolve_custom_path(&self, settings: &AppSettings) -> Option<PathBuf> {
        let raw = settings.CustomSoundFile.as_deref()?.trim();
        if raw.is_empty() {
            return None;
        }
        // Only a plain file name inside the app audio folder is ever resolved.
        let file_name = Path::new(raw)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(raw);
        let path = self.get_custom_path(file_name);
        (path.is_file() && is_supported_audio_file(&path)).then_some(path)
    }

    /// The one built-in sound: the short notification chime.
    pub fn resolve_built_in_path(&self) -> &Path {
        &self.built_in_chime_path
    }

    /// Plays a file once. Returns true when playback started. Stops any sound still playing.
    pub fn play<B: PlaybackBackend + ?Sized>(
        &self,
        backend: &B,
        path: Option<&Path>,
        volume: f64,
    ) -> bool {
        let Some(path) = path else {
            return false;
        };
        if path.as_os_str().is_empty() || !path.is_file() {
            return false;
        }
        backend.play(path, volume.clamp(0.0, 1.0))
    }

    pub fn stop<B: PlaybackBackend + ?Sized>(&self, backend: &B) {
        backend.stop();
    }

    /// Plays the sound for a prayer notification. Falls back to the built-in chime when a custom
    /// sound is missing or cannot be played. The warning key is a localization resource key.
    pub fn play_for_prayer<B: PlaybackBackend + ?Sized>(
        &self,
        backend: &B,
        settings: &AppSettings,
        reminder_chime: bool,
    ) -> AudioPlayResult {
        let chime = self.built_in_chime_path.clone();
        if reminder_chime {
            let played = self.play(backend, Some(&chime), settings.Volume);
            return AudioPlayResult {
                played,
                warning_key: (!played).then_some("SoundPlaybackFailed"),
            };
        }

        if settings.SoundChoice == SoundChoice::Custom {
            let Some(custom_path) = self.resolve_custom_path(settings) else {
                let fallback = self.play(backend, Some(&chime), settings.Volume);
                return AudioPlayResult {
                    played: fallback,
                    warning_key: Some("CustomSoundNotFound"),
                };
            };
            if self.play(backend, Some(&custom_path), settings.Volume) {
                return AudioPlayResult {
                    played: true,
                    warning_key: None,
                };
            }
            let fallback_played = self.play(backend, Some(&chime), settings.Volume);
            return AudioPlayResult {
                played: fallback_played,
                warning_key: Some("CustomSoundNotFound"),
            };
        }

        let played = self.play(backend, Some(&chime), settings.Volume);
        AudioPlayResult {
            played,
            warning_key: (!played).then_some("SoundPlaybackFailed"),
        }
    }

    /// Copies a validated user sound into the app audio folder so moving the original file does
    /// not break notifications. Returns the saved file name, or `Err("InvalidAudioFile")`.
    pub fn import_custom_sound(&self, source_path: &Path) -> Result<String, &'static str> {
        if !source_path.is_file() || !is_supported_audio_file(source_path) {
            return Err("InvalidAudioFile");
        }

        fs::create_dir_all(&self.custom_audio_dir).map_err(|_| "InvalidAudioFile")?;
        let extension = extension_lower(source_path).unwrap_or_default();
        let stem = source_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("");
        let mut safe_stem: String = stem
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        if safe_stem.is_empty() {
            safe_stem = "sound".to_string();
        }
        if safe_stem.chars().count() > 40 {
            safe_stem = safe_stem.chars().take(40).collect();
        }

        let mut file_name = String::new();
        for _ in 0..16 {
            let id = next_short_id();
            let candidate = format!("{safe_stem}-{id}{extension}");
            if !self.custom_audio_dir.join(&candidate).exists() {
                file_name = candidate;
                break;
            }
        }
        if file_name.is_empty() {
            return Err("InvalidAudioFile");
        }

        let destination = self.custom_audio_dir.join(&file_name);
        fs::copy(source_path, &destination).map_err(|_| "InvalidAudioFile")?;

        // Older imports are kept: the Settings sound card lists them and the user decides
        // what to remove (Delete moves the file to the Recycle Bin).

        Ok(file_name)
    }

    /// File names of the imported custom sounds in the app audio folder, newest first.
    pub fn custom_sound_files(&self) -> Vec<String> {
        let Ok(entries) = fs::read_dir(&self.custom_audio_dir) else {
            return Vec::new();
        };
        let mut files: Vec<(SystemTime, String)> = entries
            .flatten()
            .filter(|entry| entry.path().is_file() && is_supported_audio_file(&entry.path()))
            .map(|entry| {
                let modified = entry
                    .metadata()
                    .and_then(|meta| meta.modified())
                    .unwrap_or(UNIX_EPOCH);
                (modified, entry.file_name().to_string_lossy().into_owned())
            })
            .collect();
        files.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
        files.into_iter().map(|(_, name)| name).collect()
    }

    /// Path of an imported sound addressed by a plain file name, when it exists in the app
    /// audio folder (directory separators and unknown files are rejected).
    pub fn imported_sound_path(&self, file_name: &str) -> Option<PathBuf> {
        let name = Path::new(file_name).file_name()?.to_str()?;
        if name != file_name {
            return None;
        }
        let path = self.custom_audio_dir.join(name);
        (path.is_file() && is_supported_audio_file(&path)).then_some(path)
    }
}

static ID_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Generates 8 lowercase hex characters, unique per call within the process and mixed with the
/// current time so successive runs do not collide either.
fn next_short_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let counter = ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = u64::from(std::process::id());
    let mut x = nanos ^ counter.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (pid << 32);
    // splitmix64 finaliser
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    format!("{:08x}", (x & 0xFFFF_FFFF) as u32)
}
