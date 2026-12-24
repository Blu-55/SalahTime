//! Mirrors the original `AudioServiceTests` against the headless audio policy with a fake backend.

mod support;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use app_core::audio::{AudioPolicy, PlaybackBackend, is_supported_audio_file};
use prayer_engine::SoundChoice;
use support::*;

struct FakeBackend {
    calls: Mutex<Vec<(PathBuf, f64)>>,
    stopped: Mutex<u32>,
    result: bool,
}

impl FakeBackend {
    fn new(result: bool) -> Self {
        Self {
            calls: Mutex::new(Vec::new()),
            stopped: Mutex::new(0),
            result,
        }
    }

    fn calls(&self) -> Vec<(PathBuf, f64)> {
        self.calls.lock().unwrap().clone()
    }
}

impl PlaybackBackend for FakeBackend {
    fn play(&self, path: &Path, volume: f64) -> bool {
        self.calls
            .lock()
            .unwrap()
            .push((path.to_path_buf(), volume));
        self.result
    }

    fn stop(&self) {
        *self.stopped.lock().unwrap() += 1;
    }
}

struct Fixture {
    dir: TempDir,
    audio_dir: PathBuf,
    chime: PathBuf,
    policy: AudioPolicy,
}

impl Fixture {
    fn new() -> Self {
        let dir = TempDir::new();
        let audio_dir = dir.join("audio");
        let chime = dir.join("chime.wav");
        let policy = AudioPolicy::new(&audio_dir, &chime);
        Self {
            dir,
            audio_dir,
            chime,
            policy,
        }
    }
}

#[test]
fn is_supported_audio_file_accepts_wav_and_mp3() {
    for (path, expected) in [
        ("sound.wav", true),
        ("sound.WAV", true),
        ("sound.mp3", true),
        ("sound.MP3", true),
        ("sound.ogg", false),
        ("sound.txt", false),
        ("sound", false),
    ] {
        assert_eq!(is_supported_audio_file(Path::new(path)), expected, "{path}");
    }
}

#[test]
fn import_custom_sound_copies_file_into_app_audio_folder() {
    let f = Fixture::new();
    let source_directory = f.dir.join("source");
    fs::create_dir_all(&source_directory).unwrap();
    let source = source_directory.join("My Adhan (1).mp3");
    fs::write(&source, [1u8, 2, 3, 4, 5]).unwrap();

    let file_name = f.policy.import_custom_sound(&source).expect("imported");

    assert!(file_name.ends_with(".mp3"));
    assert!(!file_name.contains('('));
    assert!(!file_name.contains(' '));
    // `{safeStem}-{8 hex}{ext}`
    let stem_and_id = file_name.strip_suffix(".mp3").unwrap();
    let (stem, id) = stem_and_id.rsplit_once('-').unwrap();
    assert_eq!(stem, "My_Adhan__1_");
    assert_eq!(id.len(), 8);
    assert!(id.chars().all(|c| c.is_ascii_hexdigit()));
    let copied = f.audio_dir.join(&file_name);
    assert!(copied.exists());

    // The sound still exists after the original file is moved or deleted.
    fs::remove_file(&source).unwrap();
    fs::remove_dir(&source_directory).unwrap();
    let mut settings = london_settings();
    settings.SoundChoice = SoundChoice::Custom;
    settings.CustomSoundFile = Some(file_name);
    assert_eq!(
        f.policy.resolve_custom_path(&settings),
        Some(copied.clone())
    );
    assert!(f.policy.resolve_custom_path(&settings).unwrap().exists());
}

#[test]
fn import_custom_sound_rejects_missing_and_unsupported_files() {
    let f = Fixture::new();
    let missing = f.dir.join("missing.wav");
    assert_eq!(
        f.policy.import_custom_sound(&missing).unwrap_err(),
        "InvalidAudioFile"
    );

    let unsupported = f.dir.join("sound.ogg");
    fs::write(&unsupported, [1u8, 2, 3]).unwrap();
    assert_eq!(
        f.policy.import_custom_sound(&unsupported).unwrap_err(),
        "InvalidAudioFile"
    );
}

#[test]
fn imported_sounds_accumulate_and_are_listed_newest_first() {
    let f = Fixture::new();
    let first = f.dir.join("first.wav");
    let second = f.dir.join("second.mp3");
    fs::write(&first, [1u8]).unwrap();
    fs::write(&second, [2u8]).unwrap();

    let first_name = f.policy.import_custom_sound(&first).expect("first");
    std::thread::sleep(std::time::Duration::from_millis(20));
    let second_name = f.policy.import_custom_sound(&second).expect("second");

    // Older imports stay until the user deletes them from the list.
    assert!(f.audio_dir.join(&first_name).exists());
    assert!(f.audio_dir.join(&second_name).exists());
    assert_eq!(
        f.policy.custom_sound_files(),
        vec![second_name.clone(), first_name.clone()]
    );

    // Only plain names inside the folder resolve; nothing escapes it.
    assert_eq!(
        f.policy.imported_sound_path(&second_name),
        Some(f.audio_dir.join(&second_name))
    );
    assert_eq!(
        f.policy.imported_sound_path(&format!("..\\{second_name}")),
        None
    );
    assert_eq!(f.policy.imported_sound_path("missing.wav"), None);

    // Unsupported files are ignored by the list.
    fs::write(f.audio_dir.join("notes.txt"), b"x").unwrap();
    assert_eq!(f.policy.custom_sound_files().len(), 2);
}

#[test]
fn import_custom_sound_truncates_long_names_and_keeps_extension_case_insensitive() {
    let f = Fixture::new();
    let source = f.dir.join(&format!("{}.MP3", "a".repeat(80)));
    fs::write(&source, [1u8]).unwrap();
    let name = f.policy.import_custom_sound(&source).expect("imported");
    assert!(name.ends_with(".mp3"), "extension normalized: {name}");
    let stem_and_id = name.strip_suffix(".mp3").unwrap();
    let (stem, id) = stem_and_id.rsplit_once('-').unwrap();
    assert_eq!(stem.len(), 40);
    assert_eq!(id.len(), 8);
}

#[test]
fn resolve_custom_path_missing_file_returns_none() {
    let f = Fixture::new();
    let mut settings = london_settings();
    settings.SoundChoice = SoundChoice::Custom;
    settings.CustomSoundFile = Some("deleted-file.wav".into());
    assert_eq!(f.policy.resolve_custom_path(&settings), None);
}

#[test]
fn resolve_custom_path_unsupported_extension_returns_none() {
    let f = Fixture::new();
    fs::create_dir_all(&f.audio_dir).unwrap();
    fs::write(f.audio_dir.join("odd.ogg"), [1u8]).unwrap();
    let mut settings = london_settings();
    settings.SoundChoice = SoundChoice::Custom;
    settings.CustomSoundFile = Some("odd.ogg".into());
    assert_eq!(f.policy.resolve_custom_path(&settings), None);
}

#[test]
fn resolve_custom_path_never_escapes_the_audio_folder() {
    let f = Fixture::new();
    fs::create_dir_all(&f.audio_dir).unwrap();
    let outside = f.dir.join("outside.wav");
    fs::write(&outside, [1u8]).unwrap();
    let mut settings = london_settings();
    settings.CustomSoundFile = Some(r"..\outside.wav".into());
    assert_eq!(f.policy.resolve_custom_path(&settings), None);
}

#[test]
fn resolve_built_in_path_chooses_configured_sound() {
    let f = Fixture::new();
    assert!(f.policy.resolve_built_in_path().ends_with("chime.wav"));
    assert_eq!(f.policy.resolve_built_in_path(), f.chime.as_path());
}

#[test]
fn play_missing_file_or_none_returns_false_without_calling_backend() {
    let f = Fixture::new();
    let backend = FakeBackend::new(true);
    assert!(!f.policy.play(&backend, Some(&f.dir.join("nope.wav")), 0.5));
    assert!(!f.policy.play(&backend, None, 0.5));
    assert!(backend.calls().is_empty());
}

#[test]
fn play_clamps_volume_and_forwards_to_backend() {
    let f = Fixture::new();
    fs::write(&f.chime, [0u8; 4]).unwrap();
    let backend = FakeBackend::new(true);
    assert!(f.policy.play(&backend, Some(&f.chime), 2.0));
    assert_eq!(backend.calls()[0].1, 1.0);
    f.policy.stop(&backend);
    assert_eq!(*backend.stopped.lock().unwrap(), 1);
}

#[test]
fn play_for_prayer_missing_custom_sound_falls_back_to_built_in_and_reports_warning() {
    // No media files exist in the temp folder, so playback returns false; the important result is the warning key.
    let f = Fixture::new();
    let backend = FakeBackend::new(true);
    let mut settings = london_settings();
    settings.SoundChoice = SoundChoice::Custom;
    settings.CustomSoundFile = Some("missing.wav".into());

    let result = f.policy.play_for_prayer(&backend, &settings, false);

    assert_eq!(result.warning_key, Some("CustomSoundNotFound"));
    assert!(!result.played);
}

#[test]
fn play_for_prayer_custom_sound_plays_the_custom_file_when_it_exists() {
    let f = Fixture::new();
    fs::create_dir_all(&f.audio_dir).unwrap();
    let custom = f.audio_dir.join("mine.wav");
    fs::write(&custom, [1u8]).unwrap();
    fs::write(&f.chime, [0u8]).unwrap();
    let backend = FakeBackend::new(true);
    let mut settings = london_settings();
    settings.SoundChoice = SoundChoice::Custom;
    settings.CustomSoundFile = Some("mine.wav".into());
    settings.Volume = 0.4;

    let result = f.policy.play_for_prayer(&backend, &settings, false);

    assert!(result.played);
    assert_eq!(result.warning_key, None);
    let calls = backend.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, custom);
    assert_eq!(calls[0].1, 0.4);
}

#[test]
fn play_for_prayer_custom_sound_that_fails_playback_falls_back_to_chime() {
    let f = Fixture::new();
    fs::create_dir_all(&f.audio_dir).unwrap();
    let custom = f.audio_dir.join("mine.wav");
    fs::write(&custom, [1u8]).unwrap();
    fs::write(&f.chime, [0u8]).unwrap();
    let backend = FakeBackend::new(false);
    let mut settings = london_settings();
    settings.SoundChoice = SoundChoice::Custom;
    settings.CustomSoundFile = Some("mine.wav".into());

    let result = f.policy.play_for_prayer(&backend, &settings, false);

    assert!(!result.played);
    assert_eq!(result.warning_key, Some("CustomSoundNotFound"));
    let calls = backend.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, custom);
    assert_eq!(calls[1].0, f.chime);
}

#[test]
fn play_for_prayer_missing_custom_file_still_plays_existing_chime_and_keeps_warning() {
    let f = Fixture::new();
    fs::write(&f.chime, [0u8]).unwrap();
    let backend = FakeBackend::new(true);
    let mut settings = london_settings();
    settings.SoundChoice = SoundChoice::Custom;
    settings.CustomSoundFile = Some("missing.wav".into());

    let result = f.policy.play_for_prayer(&backend, &settings, false);

    assert!(result.played);
    assert_eq!(result.warning_key, Some("CustomSoundNotFound"));
    let calls = backend.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, f.chime);
}

#[test]
fn play_for_prayer_reminder_reports_playback_failure_when_files_are_missing() {
    let f = Fixture::new();
    let backend = FakeBackend::new(true);
    let result = f.policy.play_for_prayer(&backend, &london_settings(), true);
    assert_eq!(result.warning_key, Some("SoundPlaybackFailed"));
    assert!(!result.played);
}

#[test]
fn play_for_prayer_built_in_chime_plays_the_chime() {
    let f = Fixture::new();
    fs::write(&f.chime, [0u8]).unwrap();
    let backend = FakeBackend::new(true);
    let result = f
        .policy
        .play_for_prayer(&backend, &london_settings(), false);
    assert!(result.played);
    assert_eq!(result.warning_key, None);
    assert_eq!(backend.calls()[0].0, f.chime);
}
