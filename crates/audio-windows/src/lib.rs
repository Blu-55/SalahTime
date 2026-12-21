//! Windows audio playback for SalahTime.
//!
//! `app-core` owns the audio *policy* (which file to play, fallback to the built-in chime, warning
//! keys, custom-sound import). This crate provides only the playback device: a dedicated worker
//! thread owns a single rodio `Player`, so sounds never overlap and every `play`/`stop` request is
//! serialised. The worker creates the output stream lazily so a machine without an audio device
//! can still start the application; `play` then simply reports failure.

use std::fs::File;
use std::path::Path;
use std::sync::mpsc::{self, Sender, SyncSender};
use std::sync::{Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use app_core::audio::PlaybackBackend;
use rodio::{DeviceSinkBuilder, MixerDeviceSink, Player};

/// How long a `play` call waits for the worker thread to open and start the file.
const START_REPLY_TIMEOUT: Duration = Duration::from_secs(5);

enum Command {
    Play {
        path: std::path::PathBuf,
        volume: f64,
        reply: SyncSender<bool>,
    },
    Stop,
    Shutdown,
}

/// rodio-backed [`PlaybackBackend`] with one playback owner on a dedicated thread.
pub struct RodioBackend {
    sender: Mutex<Option<Sender<Command>>>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl RodioBackend {
    pub fn new() -> Self {
        let (sender, receiver) = mpsc::channel::<Command>();
        let worker = thread::Builder::new()
            .name("salah-audio".into())
            .spawn(move || worker_loop(receiver))
            .ok();
        let sender = if worker.is_some() { Some(sender) } else { None };
        Self {
            sender: Mutex::new(sender),
            worker: Mutex::new(worker),
        }
    }

    fn lock_sender(&self) -> MutexGuard<'_, Option<Sender<Command>>> {
        self.sender
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Stops the worker thread. Called on application exit; idempotent.
    pub fn shutdown(&self) {
        if let Some(sender) = self.lock_sender().take() {
            let _ = sender.send(Command::Shutdown);
        }
        let handle = self.worker.lock().unwrap_or_else(|p| p.into_inner()).take();
        if let Some(handle) = handle {
            let _ = handle.join();
        }
    }
}

impl Default for RodioBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for RodioBackend {
    fn drop(&mut self) {
        self.shutdown();
    }
}

impl PlaybackBackend for RodioBackend {
    fn play(&self, path: &Path, volume: f64) -> bool {
        let (reply, receiver) = mpsc::sync_channel::<bool>(1);
        let command = Command::Play {
            path: path.to_path_buf(),
            volume: volume.clamp(0.0, 1.0),
            reply,
        };
        let sent = match self.lock_sender().as_ref() {
            Some(sender) => sender.send(command).is_ok(),
            None => false,
        };
        if !sent {
            return false;
        }
        receiver.recv_timeout(START_REPLY_TIMEOUT).unwrap_or(false)
    }

    fn stop(&self) {
        if let Some(sender) = self.lock_sender().as_ref() {
            let _ = sender.send(Command::Stop);
        }
    }
}

fn worker_loop(receiver: mpsc::Receiver<Command>) {
    let mut stream: Option<MixerDeviceSink> = None;
    let mut player: Option<Player> = None;

    while let Ok(command) = receiver.recv() {
        match command {
            Command::Play {
                path,
                volume,
                reply,
            } => {
                stop_player(&mut player);
                if stream.is_none() {
                    stream = open_stream();
                }
                let started = match (stream.as_ref(), decode(&path)) {
                    (Some(device), Some(source)) => {
                        let new_player = Player::connect_new(device.mixer());
                        new_player.set_volume(volume as f32);
                        new_player.append(source);
                        player = Some(new_player);
                        true
                    }
                    _ => false,
                };
                let _ = reply.send(started);
            }
            Command::Stop => stop_player(&mut player),
            Command::Shutdown => {
                stop_player(&mut player);
                // Dropping the device sink closes the output stream.
                drop(stream.take());
                break;
            }
        }
    }
    stop_player(&mut player);
}

fn open_stream() -> Option<MixerDeviceSink> {
    match DeviceSinkBuilder::open_default_sink() {
        Ok(mut sink) => {
            sink.log_on_drop(false);
            Some(sink)
        }
        Err(_) => None,
    }
}

fn decode(path: &Path) -> Option<rodio::Decoder<std::io::BufReader<File>>> {
    let file = File::open(path).ok()?;
    rodio::Decoder::try_from(file).ok()
}

fn stop_player(player: &mut Option<Player>) {
    if let Some(current) = player.take() {
        current.stop();
    }
}
