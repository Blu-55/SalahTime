//! Application controller: owns services, settings, windows, tray, scheduler and the event loop.
//!
//! The Win32 message loop lives here; background work (network refresh, scheduler timers) never
//! touches UI state directly. Workers send a [`ControlEvent`] over a channel and post a wake-up
//! message to the shell window, and the controller applies it between messages on the UI thread.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use app_core::audio::AudioPolicy;
use app_core::daily::DailyPrayerService;
use app_core::planner::{EventKind, ScheduledEvent};
use app_core::scheduler::{Clock, PrayerScheduler, SchedulerTimer, TimerCallback, TimerFactory};
use app_core::{CancelToken, PrayerTimeProvider};
use audio_windows::RodioBackend;
use chrono::{Local, NaiveDateTime, Utc};
use prayer_engine::{DailySchedule, Lang, LocationSelection, ScheduleResult};
use settings::{AppSettings, SettingsService};
use shell_windows::single_instance::SingleInstance;
use shell_windows::wake::WakeTarget;
use taskbar_host::TaskbarHost;
use ui_windows::color::Color;
use ui_windows::shared::{SharedUi, Snapshot, UiAction, WindowKind};
use ui_windows::window::{self, ActionQueue, Screen, WM_APP_CONTROL, Window, WindowSpec};

use crate::shell_screen::ShellScreen;

/// Messages produced by worker threads and applied on the UI thread.
pub enum ControlEvent {
    ScheduleLoaded {
        generation: u64,
        today: ScheduleResult,
        tomorrow: Option<DailySchedule>,
    },
    EventDue(ScheduledEvent),
    DayRollover,
    LocationFound(app_core::location::LocationSearchResult),
}

struct LocalClock;

impl Clock for LocalClock {
    fn local_now(&self) -> NaiveDateTime {
        Local::now().naive_local()
    }
}

fn timer_factory() -> TimerFactory {
    Box::new(|callback: TimerCallback| -> Box<dyn SchedulerTimer> {
        Box::new(shell_windows::timer::create_timer(callback))
    })
}

/// Main application object.
pub struct Controller {
    settings_service: SettingsService,
    settings: AppSettings,
    daily: Arc<DailyPrayerService>,
    audio_policy: AudioPolicy,
    audio: RodioBackend,
    scheduler: Option<PrayerScheduler>,
    shared: Rc<RefCell<SharedUi>>,
    actions: ActionQueue,
    windows: BTreeMap<WindowKind, Window>,
    tray: Option<shell_windows::tray::TrayIcon>,
    taskbar: TaskbarHost,
    today: Option<DailySchedule>,
    tomorrow: Option<DailySchedule>,
    result: Option<ScheduleResult>,
    loading: bool,
    refresh_generation: u64,
    sender: Sender<ControlEvent>,
    receiver: Receiver<ControlEvent>,
    cancel: CancelToken,
    popup_open: bool,
    quitting: bool,
    tick_counter: u64,
    widget_retry: u32,
    second_instance: SingleInstance,
    wake: WakeTarget,
}

impl Controller {
    pub fn new(second_instance: SingleInstance) -> Self {
        let mut settings_service = SettingsService::new(shell_windows::paths::settings_file());
        let language_arabic = shell_windows::system::ui_is_arabic();
        let settings = settings_service.load_with_warn(language_arabic, &mut |message| {
            shell_windows::log::warn(message);
        });
        let (sender, receiver) = mpsc::channel();

        let daily = Arc::new(
            DailyPrayerService::new(
                Arc::new(app_core::aladhan::AladhanProvider::new()) as Arc<dyn PrayerTimeProvider>,
                Arc::new(app_core::offline::OfflinePrayerTimeProvider::new())
                    as Arc<dyn PrayerTimeProvider>,
                shell_windows::paths::cache_file(),
            )
            .with_logger(Arc::new(|message: &str| shell_windows::log::info(message))),
        );

        let audio_policy = AudioPolicy::new(
            shell_windows::paths::audio_dir(),
            shell_windows::paths::built_in_chime_file(),
        );

        let snapshot = Snapshot {
            settings: settings.clone(),
            now: Local::now().naive_local(),
            configured: settings.IsConfigured,
            ..Snapshot::default()
        };
        Self {
            settings_service,
            settings,
            daily,
            audio_policy,
            audio: RodioBackend::new(),
            scheduler: None,
            shared: Rc::new(RefCell::new(SharedUi::new(snapshot))),
            actions: Rc::new(RefCell::new(Vec::new())),
            windows: BTreeMap::new(),
            tray: None,
            taskbar: TaskbarHost::new(),
            today: None,
            tomorrow: None,
            result: None,
            loading: false,
            refresh_generation: 0,
            sender,
            receiver,
            cancel: CancelToken::new(),
            popup_open: false,
            quitting: false,
            tick_counter: 0,
            widget_retry: 0,
            second_instance,
            wake: WakeTarget::new(Default::default()),
        }
    }

    /// Creates the hidden shell window, the tray icon and the initial windows, then runs the
    /// message loop until exit.
    pub fn run(&mut self, minimized: bool) -> i32 {
        shell_windows::log::info("Application starting.");
        ui_windows::log::set_sink(shell_windows::log::info);
        if let Err(error) = self.start_shell() {
            shell_windows::log::error(&format!("Could not create the shell window: {error}"));
            return 1;
        }

        // Native Windows notifications: set the process AppUserModelID and keep the Start Menu
        // shortcut that carries it up to date, so alerts show "SalahTime" and the app icon.
        shell_windows::notifications::register_identity(
            &shell_windows::paths::executable_path(),
            &|message| shell_windows::log::warn(message),
        );

        if self.settings.StartWithWindows
            && let Err(key) = shell_windows::startup::try_set_enabled(
                true,
                &shell_windows::paths::executable_path(),
            )
        {
            shell_windows::log::warn(&format!("Startup entry failed: {key}"));
        }

        self.start_scheduler();
        self.refresh(false);

        if !self.settings.IsConfigured {
            self.open_onboarding();
        } else {
            // `StartMinimized` (and the `--minimized` startup argument) keep the app in the tray.
            if !minimized && !self.settings.StartMinimized {
                self.open_schedule();
            }
            if self.settings.ShowTaskbarStrip {
                self.open_widget();
            }
        }

        window::run_message_loop(|| self.after_message());
        self.shutdown();
        0
    }

    fn start_shell(&mut self) -> Result<(), String> {
        let spec = WindowSpec::hidden_shell();
        let mut shell_window = Window::create(
            spec,
            Box::new(ShellScreen),
            self.shared.clone(),
            self.actions.clone(),
        )?;
        shell_window.arm_timer();
        self.wake = WakeTarget::new(shell_window.hwnd());
        self.tray = shell_windows::tray::TrayIcon::install(shell_window.hwnd(), "SalahTime");
        if self.tray.is_none() {
            shell_windows::log::warn("Tray icon could not be created.");
        }
        self.windows.insert(WindowKind::Shell, shell_window);
        Ok(())
    }

    fn start_scheduler(&mut self) {
        let scheduler = PrayerScheduler::new(Arc::new(LocalClock), timer_factory());
        let sender = self.sender.clone();
        let wake = self.wake;
        scheduler.on_event_due(Arc::new(move |event| {
            let _ = sender.send(ControlEvent::EventDue(event));
            wake.post(WM_APP_CONTROL);
        }));
        let sender = self.sender.clone();
        let wake = self.wake;
        scheduler.on_day_rollover(Arc::new(move || {
            let _ = sender.send(ControlEvent::DayRollover);
            wake.post(WM_APP_CONTROL);
        }));
        scheduler.start();
        self.scheduler = Some(scheduler);
    }

    /// Called after every dispatched message.
    fn after_message(&mut self) {
        let actions: Vec<UiAction> = {
            let mut queue = self.actions.borrow_mut();
            std::mem::take(&mut *queue)
        };
        for action in actions {
            self.handle_action(action);
        }
        while let Ok(event) = self.receiver.try_recv() {
            self.handle_control_event(event);
        }
        if self.second_instance.take_wake_signal() {
            self.open_schedule();
        }
    }

    // ------------------------------------------------------------------
    // State
    // ------------------------------------------------------------------

    fn update_snapshot(&mut self) {
        let now = Local::now().naive_local();
        let (r, g, b) = shell_windows::system::system_accent_rgb();
        let error_key = match &self.result {
            Some(Err(key)) => Some(key.clone()),
            _ => None,
        };
        let source = self.today.as_ref().map(|schedule| schedule.origin);
        let retrieved = self.today.as_ref().map(|schedule| schedule.retrieved_utc);
        let from_cache = self
            .today
            .as_ref()
            .is_some_and(|schedule| schedule.from_cache);
        let custom_sound_available = self
            .audio_policy
            .resolve_custom_path(&self.settings)
            .is_some();
        let pending_location = self.shared.borrow().snapshot.pending_location.clone();
        let location_results = self.shared.borrow().snapshot.location_results.clone();
        let location_searching = self.shared.borrow().snapshot.location_searching;
        let location_error = self.shared.borrow().snapshot.location_error.clone();
        let snapshot = Snapshot {
            settings: self.settings.clone(),
            today: self.today.clone(),
            tomorrow: self.tomorrow.clone(),
            loading: self.loading,
            error_key,
            source,
            from_cache,
            retrieved_utc: retrieved,
            now,
            taskbar_supported: TaskbarHost::is_supported(),
            win11_light: shell_windows::system::system_uses_light_theme(),
            system_accent: Color::new(r, g, b, 255),
            system_24h: shell_windows::system::short_time_is_24h(),
            pending_location,
            custom_sound_available,
            configured: self.settings.IsConfigured,
            popup_open: self.popup_open,
            location_results,
            location_searching,
            location_error,
        };
        self.shared.borrow_mut().update(snapshot);
    }

    fn invalidate_all(&self) {
        for window in self.windows.values() {
            window.invalidate();
        }
    }

    fn invalidate_except_shell(&self) {
        for (kind, window) in &self.windows {
            if *kind != WindowKind::Shell {
                window.invalidate();
            }
        }
    }

    // ------------------------------------------------------------------
    // Actions
    // ------------------------------------------------------------------

    fn handle_action(&mut self, action: UiAction) {
        match action {
            UiAction::Refresh => self.refresh(true),
            UiAction::OpenSchedule => self.open_schedule(),
            UiAction::OpenSettings => self.open_settings(),
            UiAction::OpenAbout => self.open_about(),
            UiAction::OpenLocation => self.open_location(),
            UiAction::Close(kind) => self.close_window(kind),
            UiAction::HideWidget => self.hide_widget_from_menu(),
            UiAction::Exit => self.exit(),
            UiAction::TestSound => self.test_sound(),
            UiAction::TestNotification => self.test_notification(),
            UiAction::StopSound => app_core::audio::PlaybackBackend::stop(&self.audio),
            UiAction::BrowseSound => self.browse_sound(),
            UiAction::RestoreBuiltIn => self.restore_built_in(),
            UiAction::SaveSettings(settings) => self.save_settings(*settings),
            UiAction::CancelSettings => self.close_window(WindowKind::Settings),
            UiAction::SetLanguage(lang) => self.set_language(lang),
            UiAction::LocationChosen(selection) => self.apply_location(selection),
            UiAction::TogglePopup => self.toggle_popup(),
            UiAction::ClosePopup => self.close_popup(),
            UiAction::WidgetMenu => self.show_widget_menu(),
            UiAction::TrayMenu => self.show_tray_menu(),
            UiAction::Tick => self.tick(),
            UiAction::Recalculate => self.recalculate(),
            UiAction::TaskbarChanged => self.taskbar_changed(),
            UiAction::FinishOnboarding(settings) => self.finish_onboarding(*settings),
            UiAction::CancelOnboarding => self.exit(),
            UiAction::OpenLink(url) => shell_windows::links::open_url(&url),
            UiAction::OpenCredits => self.open_about(),
            UiAction::SearchCity { country, city } => self.search_city(country, city),
            UiAction::Nothing => {}
        }
    }

    fn handle_control_event(&mut self, event: ControlEvent) {
        match event {
            ControlEvent::ScheduleLoaded {
                generation,
                today,
                tomorrow,
            } => {
                if generation != self.refresh_generation {
                    return;
                }
                self.loading = false;
                if today.is_ok() {
                    self.today = today.as_ref().ok().cloned();
                    self.tomorrow = tomorrow;
                }
                self.result = Some(today);
                self.arm_scheduler();
                self.update_snapshot();
                self.invalidate_all();
                self.update_tray_tooltip();
            }
            ControlEvent::EventDue(event) => self.on_event_due(event),
            ControlEvent::DayRollover => self.refresh(false),
            ControlEvent::LocationFound(result) => {
                let selections: Vec<LocationSelection> = result
                    .results
                    .iter()
                    .map(|item| LocationSelection {
                        country: item.country.clone(),
                        city: item.name.clone(),
                        latitude: item.latitude,
                        longitude: item.longitude,
                        timezone: item.timezone.clone(),
                    })
                    .collect();
                let error = result.error_key.or_else(|| {
                    selections
                        .is_empty()
                        .then(|| "LocationNotFound".to_string())
                });
                let mut shared = self.shared.borrow_mut();
                shared.snapshot.location_results = selections;
                shared.snapshot.location_error = error;
                shared.snapshot.location_searching = false;
                drop(shared);
                self.invalidate_all();
            }
        }
    }

    fn arm_scheduler(&self) {
        // Only alert stages the user switched on get a timer event. The pre- and after-prayer
        // reminders are Windows notifications only; the Adhan/chime plays at the prayer time.
        let notifications = self.settings.NotificationsEnabled;
        let plan = app_core::planner::AlertPlan {
            reminder_minutes: if notifications && self.settings.PreNotificationEnabled {
                self.settings.ReminderMinutes
            } else {
                0
            },
            after_minutes: if notifications && self.settings.AfterNotificationEnabled {
                self.settings.AfterNotificationMinutes
            } else {
                0
            },
        };
        if let Some(scheduler) = &self.scheduler {
            scheduler.set_schedules(self.today.clone(), self.tomorrow.clone(), plan);
        }
    }

    fn tick(&mut self) {
        self.tick_counter += 1;
        self.update_snapshot();
        self.invalidate_except_shell();
        // The widget is a child window of the taskbar: retry a failed attach (the taskbar or its
        // notification area may still be starting) and keep it glued to the notification area.
        if self.settings.ShowTaskbarStrip
            && let Some(widget_hwnd) = self.windows.get(&WindowKind::Widget).map(|w| w.hwnd())
        {
            if self.widget_retry > 0 {
                self.widget_retry -= 1;
                if self.taskbar.attach(widget_hwnd).is_ok() {
                    self.widget_retry = 0;
                    shell_windows::log::info("Taskbar widget attached after retry.");
                }
            } else if !self.popup_open && self.taskbar.slot().is_none() {
                // The widget is currently detached (no room measured yet, or hidden after a
                // failed layout). Placement now only reads the background measurement cache,
                // so retrying once a second is cheap and shows the widget as soon as the
                // taskbar measurement arrives or room frees up.
                if self.taskbar.attach(widget_hwnd).is_ok() {
                    shell_windows::log::info("Taskbar widget re-attached after it was hidden.");
                }
            } else if !self.popup_open && self.taskbar.reposition() {
                shell_windows::log::info(
                    "Taskbar widget re-laid-out beside the notification area.",
                );
            }
        }
        // The clock may have jumped (sleep/resume, DST, manual change).
        if self.tick_counter % 60 == 0 {
            self.recalculate();
            self.update_tray_tooltip();
            // Track taskbar layout changes (app buttons growing/shrinking) that do not
            // broadcast any message.
            if self.settings.ShowTaskbarStrip
                && !self.popup_open
                && self.widget_retry == 0
                && self.windows.contains_key(&WindowKind::Widget)
            {
                // Re-check against the real taskbar buttons (app buttons growing/shrinking).
                let before = self.taskbar.slot();
                match self.taskbar.update_layout() {
                    Ok(()) => {
                        if self.taskbar.slot() != before {
                            shell_windows::log::info("Taskbar widget moved to a new free slot.");
                        }
                    }
                    Err(error) => {
                        // No longer enough room: never cover taskbar buttons, wait for room.
                        shell_windows::log::warn(&format!("Taskbar widget hidden: {error}"));
                        if let Some(widget) = self.windows.get(&WindowKind::Widget) {
                            widget.hide();
                        }
                        self.widget_retry = 30;
                    }
                }
            }
        }
    }

    fn recalculate(&mut self) {
        if let Some(scheduler) = &self.scheduler {
            scheduler.recalculate();
        }
        let now = Local::now().naive_local();
        let today_is_stale = self
            .today
            .as_ref()
            .is_none_or(|schedule| schedule.date != now.date());
        if today_is_stale {
            self.refresh(false);
        }
        self.update_snapshot();
        self.invalidate_all();
    }

    // ------------------------------------------------------------------
    // Prayer times
    // ------------------------------------------------------------------

    fn refresh(&mut self, force: bool) {
        self.refresh_generation += 1;
        let generation = self.refresh_generation;
        self.loading = true;
        self.update_snapshot();
        self.invalidate_all();

        let daily = self.daily.clone();
        let settings = self.settings.clone();
        let sender = self.sender.clone();
        let wake = self.wake;
        let cancel = self.cancel.clone();
        thread::Builder::new()
            .name("salah-refresh".into())
            .spawn(move || {
                let utc_now = Utc::now();
                let today = daily.get_today(&settings, utc_now, force, &cancel);
                let tomorrow = if today.is_ok() {
                    daily.get_tomorrow(&settings, utc_now, &cancel).ok()
                } else {
                    None
                };
                let _ = sender.send(ControlEvent::ScheduleLoaded {
                    generation,
                    today,
                    tomorrow,
                });
                wake.post(WM_APP_CONTROL);
            })
            .ok();
    }

    fn on_event_due(&mut self, event: ScheduledEvent) {
        let prayer_name = self.shared.borrow().prayer_name(event.prayer);
        let mut warning: Option<String> = None;

        // The Adhan/chime (in-app audio) plays only at the prayer time itself; the pre- and
        // after-prayer alerts go through the Windows notification system alone.
        let (title, body, silent) = match event.kind {
            EventKind::Prayer => {
                if self.settings.SoundEnabled {
                    let result =
                        self.audio_policy
                            .play_for_prayer(&self.audio, &self.settings, false);
                    if let Some(key) = result.warning_key {
                        warning = Some(self.shared.borrow().text(key));
                    }
                }
                (
                    prayer_name.clone(),
                    self.shared
                        .borrow()
                        .format("NotificationBody", &[&prayer_name]),
                    // The toast is silent while the application plays its own alert sound, so
                    // the Windows notification sound and the Adhan/chime never play over each
                    // other.
                    self.settings.SoundEnabled && warning.is_none(),
                )
            }
            EventKind::Reminder => (
                self.shared.borrow().text("ReminderTitle"),
                self.shared.borrow().format(
                    "ReminderBody",
                    &[&prayer_name, &self.settings.ReminderMinutes.to_string()],
                ),
                false,
            ),
            EventKind::After => (
                self.shared.borrow().text("AfterTitle"),
                self.shared.borrow().format(
                    "AfterBody",
                    &[
                        &prayer_name,
                        &self.settings.AfterNotificationMinutes.to_string(),
                    ],
                ),
                false,
            ),
        };

        // Windows notification: the master switch plus the checkbox of this alert stage.
        let stage_enabled = match event.kind {
            EventKind::Prayer => self.settings.PrayerTimeNotificationEnabled,
            EventKind::Reminder => self.settings.PreNotificationEnabled,
            EventKind::After => self.settings.AfterNotificationEnabled,
        };
        if self.settings.NotificationsEnabled && stage_enabled {
            let body = match warning {
                Some(warning) => format!("{body}\n{warning}"),
                None => body,
            };
            if let Err(error) = shell_windows::notifications::show(&title, &body, silent) {
                shell_windows::log::warn(&format!("Windows notification failed: {error}"));
            }
        }
        self.update_snapshot();
        self.invalidate_all();
    }

    /// Sends the sample alert behind Settings → "Send test notification" so the native
    /// Windows notification can be checked without waiting for a prayer time.
    fn test_notification(&mut self) {
        let (title, body) = {
            let shared = self.shared.borrow();
            (
                shared.text("TestNotificationTitle"),
                shared.text("TestNotificationBody"),
            )
        };
        if let Err(error) = shell_windows::notifications::show(&title, &body, false) {
            shell_windows::log::warn(&format!("Test notification failed: {error}"));
        }
    }

    fn test_sound(&mut self) {
        let path = if self.settings.SoundChoice == prayer_engine::SoundChoice::Custom {
            self.audio_policy
                .resolve_custom_path(&self.settings)
                .or_else(|| Some(self.audio_policy.resolve_built_in_path().to_path_buf()))
        } else {
            Some(self.audio_policy.resolve_built_in_path().to_path_buf())
        };
        let played = self
            .audio_policy
            .play(&self.audio, path.as_deref(), self.settings.Volume);
        if !played {
            let text = self.shared.borrow().text("SoundPlaybackFailed");
            self.show_toast("SalahTime".into(), text, None);
        }
    }

    fn browse_sound(&mut self) {
        let Some(settings_window) = self.windows.get(&WindowKind::Settings) else {
            return;
        };
        let filter = self.shared.borrow().text("AudioFileFilter");
        let title = self.shared.borrow().text("Browse");
        let chosen =
            shell_windows::dialog::pick_audio_file(settings_window.hwnd(), &title, &filter);
        if let Some(path) = chosen {
            match self.audio_policy.import_custom_sound(&path) {
                Ok(file_name) => {
                    self.settings.CustomSoundFile = Some(file_name);
                    self.settings.SoundChoice = prayer_engine::SoundChoice::Custom;
                    self.update_snapshot();
                    self.invalidate_all();
                }
                Err(key) => {
                    let text = self.shared.borrow().text(key);
                    self.show_toast("SalahTime".into(), text, None);
                }
            }
        }
    }

    fn restore_built_in(&mut self) {
        self.settings.SoundChoice = prayer_engine::SoundChoice::BuiltInChime;
        self.settings.CustomSoundFile = None;
        self.update_snapshot();
        self.invalidate_all();
    }

    fn apply_location(&mut self, selection: LocationSelection) {
        self.shared.borrow_mut().snapshot.pending_location = Some(selection);
        // The modal dialog closes on OK; a plain close discards the pending choice.
        if let Some(mut window) = self.windows.remove(&WindowKind::Location) {
            window.destroy();
        }
        self.invalidate_all();
    }

    fn search_city(&mut self, country: String, city: String) {
        if city.trim().is_empty() {
            let mut shared = self.shared.borrow_mut();
            shared.snapshot.location_error = Some("LocationSearchEmpty".into());
            shared.snapshot.location_results.clear();
            drop(shared);
            self.invalidate_all();
            return;
        }
        {
            let mut shared = self.shared.borrow_mut();
            shared.snapshot.location_searching = true;
            shared.snapshot.location_error = None;
            shared.snapshot.location_results.clear();
        }
        self.invalidate_all();
        let sender = self.sender.clone();
        let wake = self.wake;
        let language = self.settings.Language.clone();
        thread::Builder::new()
            .name("salah-location".into())
            .spawn(move || {
                let cancel = CancelToken::new();
                let result = app_core::location::search(&city, &country, &language, &cancel);
                let _ = sender.send(ControlEvent::LocationFound(result));
                wake.post(WM_APP_CONTROL);
            })
            .ok();
    }

    fn save_settings(&mut self, settings: AppSettings) {
        match self.settings_service.save(&settings) {
            Ok(normalized) => {
                let previous = self.settings.clone();
                self.settings = normalized;
                self.shared.borrow_mut().snapshot.pending_location = None;
                self.startup_entry();
                if !SettingsService::schedule_identity_equals(&previous, &self.settings) {
                    self.refresh(false);
                } else {
                    self.arm_scheduler();
                }
                self.update_snapshot();
                self.retitle_windows();
                self.invalidate_all();
                self.update_widget_visibility();
                self.update_tray_tooltip();
            }
            Err(error) => {
                shell_windows::log::error(&format!("Settings could not be saved: {error}"))
            }
        }
    }

    fn startup_entry(&self) {
        if let Err(key) = shell_windows::startup::try_set_enabled(
            self.settings.StartWithWindows,
            &shell_windows::paths::executable_path(),
        ) {
            shell_windows::log::warn(&format!("Startup entry failed: {key}"));
        }
    }

    fn finish_onboarding(&mut self, settings: AppSettings) {
        let mut settings = settings;
        settings.IsConfigured = true;
        self.save_settings(settings);
        self.close_window(WindowKind::Onboarding);
        self.open_schedule();
    }

    fn set_language(&mut self, lang: Lang) {
        self.settings.Language = lang.code().to_string();
        self.update_snapshot();
        self.retitle_windows();
        self.invalidate_all();
    }

    /// Updates the native title bars of open windows after a language change.
    fn retitle_windows(&self) {
        let shared = self.shared.borrow();
        for (kind, key) in [
            (WindowKind::Schedule, "ScheduleTitle"),
            (WindowKind::Settings, "SettingsTitle"),
            (WindowKind::Onboarding, "OnboardingTitle"),
            (WindowKind::Location, "LocationWindowTitle"),
            (WindowKind::About, "TrayAbout"),
        ] {
            if let Some(window) = self.windows.get(&kind) {
                window.set_title(&shared.text(key));
            }
        }
    }

    // ------------------------------------------------------------------
    // Windows
    // ------------------------------------------------------------------

    fn open_schedule(&mut self) {
        if let Some(window) = self.windows.get(&WindowKind::Schedule) {
            window.show(true);
            window.bring_to_front();
            return;
        }
        let spec = WindowSpec::app(
            WindowKind::Schedule,
            &self.shared.borrow().text("ScheduleTitle"),
            780.0,
            500.0,
        )
        .show_in_taskbar(self.settings.ShowInTaskbar);
        let screen = Box::new(ui_windows::screens::schedule::ScheduleScreen::new());
        self.create_window(spec, screen);
    }

    fn open_onboarding(&mut self) {
        if let Some(window) = self.windows.get(&WindowKind::Onboarding) {
            window.show(true);
            window.bring_to_front();
            return;
        }
        let spec = WindowSpec::app(
            WindowKind::Onboarding,
            &self.shared.borrow().text("OnboardingTitle"),
            700.0,
            820.0,
        )
        .resizable(true)
        .min_size(620.0, 560.0);
        let screen = Box::new(ui_windows::screens::onboarding::OnboardingScreen::new(
            self.settings.clone(),
        ));
        self.create_window(spec, screen);
    }

    fn open_settings(&mut self) {
        if let Some(window) = self.windows.get(&WindowKind::Settings) {
            window.show(true);
            window.bring_to_front();
            return;
        }
        let spec = WindowSpec::app(
            WindowKind::Settings,
            &self.shared.borrow().text("SettingsTitle"),
            940.0,
            680.0,
        )
        .resizable(true)
        .min_size(780.0, 520.0)
        .show_in_taskbar(self.settings.ShowInTaskbar);
        let screen = Box::new(ui_windows::screens::settings::SettingsScreen::new(
            self.settings.clone(),
        ));
        self.create_window(spec, screen);
    }

    fn open_about(&mut self) {
        if let Some(window) = self.windows.get(&WindowKind::About) {
            window.show(true);
            window.bring_to_front();
            return;
        }
        let spec = WindowSpec::app(
            WindowKind::About,
            &self.shared.borrow().text("TrayAbout"),
            640.0,
            560.0,
        );
        let screen = Box::new(ui_windows::screens::about::AboutScreen::new());
        self.create_window(spec, screen);
    }

    fn open_location(&mut self) {
        if let Some(window) = self.windows.get(&WindowKind::Location) {
            window.show(true);
            window.bring_to_front();
            return;
        }
        let owner = self.windows.get(&WindowKind::Settings).map(|w| w.hwnd());
        let mut spec = WindowSpec::app(
            WindowKind::Location,
            &self.shared.borrow().text("LocationWindowTitle"),
            600.0,
            620.0,
        );
        spec.owner = owner;
        let screen = Box::new(ui_windows::screens::location::LocationScreen::new(
            self.settings.clone(),
        ));
        self.create_window(spec, screen);
    }

    fn open_widget(&mut self) {
        if self.windows.contains_key(&WindowKind::Widget) {
            return;
        }
        if !TaskbarHost::is_supported() {
            shell_windows::log::info("Taskbar widget not supported on this Windows build.");
            return;
        }
        let mut spec = WindowSpec::popup(
            WindowKind::Widget,
            ui_windows::screens::taskbar::WIDGET_WIDTH,
            ui_windows::screens::taskbar::WIDGET_HEIGHT,
        );
        // Not topmost: the widget becomes a child window of the taskbar (see `taskbar-host`).
        spec.topmost = false;
        self.taskbar.set_side(self.host_side());
        let screen = Box::new(ui_windows::screens::taskbar::WidgetScreen::new());
        self.create_window(spec, screen);
        let Some(widget) = self.windows.get(&WindowKind::Widget) else {
            return;
        };
        match self.taskbar.attach(widget.hwnd()) {
            Ok(slot) => {
                shell_windows::log::info(&format!(
                    "Taskbar widget attached at ({}, {}) size {}x{}.",
                    slot.x, slot.y, slot.width, slot.height
                ));
            }
            Err(error) => {
                shell_windows::log::warn(&format!("Taskbar widget could not attach: {error}"));
                // Keep the window and retry from the one-second tick: at login (or when
                // Explorer is restarting) the taskbar or its notification area may still be
                // zero-sized.
                if let Some(widget) = self.windows.get(&WindowKind::Widget) {
                    widget.hide();
                }
                self.widget_retry = 30;
            }
        }
    }

    fn hide_widget(&mut self) {
        self.close_popup();
        if let Some(mut window) = self.windows.remove(&WindowKind::Widget) {
            self.taskbar.detach();
            window.destroy();
        }
    }

    /// "Hide from the taskbar" in the widget menu: persists the setting like the original
    /// `HideTaskbarStrip`, so the widget stays hidden after a restart and no taskbar event
    /// re-creates it behind the user's back.
    fn hide_widget_from_menu(&mut self) {
        self.settings.ShowTaskbarStrip = false;
        self.save_settings(self.settings.clone());
    }

    /// The taskbar side chosen in Settings, in the host's own type.
    fn host_side(&self) -> taskbar_host::Side {
        match self.settings.TaskbarSide {
            prayer_engine::TaskbarSide::Left => taskbar_host::Side::Left,
            prayer_engine::TaskbarSide::Center => taskbar_host::Side::Center,
            prayer_engine::TaskbarSide::Right => taskbar_host::Side::Right,
        }
    }

    fn update_widget_visibility(&mut self) {
        if self.settings.ShowTaskbarStrip && TaskbarHost::is_supported() {
            let side = self.host_side();
            let side_changed = self.taskbar.side() != side;
            self.taskbar.set_side(side);
            self.open_widget(); // does nothing when the widget already exists
            if side_changed && self.windows.contains_key(&WindowKind::Widget) {
                // Move an existing widget to the other side right away (no restart needed).
                self.close_popup();
                if let Err(error) = self.taskbar.update_layout() {
                    shell_windows::log::warn(&format!("Taskbar widget could not move: {error}"));
                    if let Some(widget) = self.windows.get(&WindowKind::Widget) {
                        widget.hide();
                    }
                    self.widget_retry = 30;
                } else {
                    shell_windows::log::info("Taskbar widget moved to the other side.");
                }
            }
        } else {
            self.hide_widget();
        }
    }

    /// Explorer restarted or the taskbar layout changed: re-add the tray icon and re-attach the
    /// widget (the old taskbar handle is stale after an Explorer restart).
    fn taskbar_changed(&mut self) {
        if let Some(tray) = &self.tray {
            tray.reinstall(&self.tray_tooltip());
        }
        if !self.settings.ShowTaskbarStrip || !TaskbarHost::is_supported() {
            return;
        }
        if !self.windows.contains_key(&WindowKind::Widget) {
            self.open_widget();
            return;
        }
        // Explorer restarted: the widget was a child of the old taskbar and was destroyed with
        // it, so build a fresh widget window instead of re-attaching the dead handle.
        if self.taskbar.needs_rebuild() {
            shell_windows::log::info("Explorer restarted; recreating the taskbar widget.");
            self.hide_widget();
            self.open_widget();
            return;
        }
        // Same taskbar (display/DPI/settings change): just re-measure and re-place.
        if let Err(error) = self.taskbar.update_layout() {
            shell_windows::log::warn(&format!("Taskbar widget re-layout failed: {error}"));
            self.widget_retry = 30;
        }
    }

    fn toggle_popup(&mut self) {
        if self.popup_open {
            self.close_popup();
        } else {
            self.open_popup();
        }
    }

    fn open_popup(&mut self) {
        if self.popup_open {
            return;
        }
        let (width, height) = ui_windows::screens::taskbar::popup_size();
        if !self.windows.contains_key(&WindowKind::Widget) {
            return;
        }
        let Some(slot) = self.taskbar.slot() else {
            return;
        };
        let dpi = shell_windows::system::system_dpi() as f32 / 96.0;
        let physical_width = (width * dpi) as i32;
        let physical_height = (height * dpi) as i32;
        let x = (slot.x as i32 + (slot.width as i32 - physical_width) / 2).max(0);
        let y = (slot.y as i32 - physical_height - 8).max(0);
        // Keep the popup on screen whichever side of the taskbar the widget is on.
        let (area_x, _, area_w, _) = shell_windows::system::work_area();
        let x = x.min(area_x + area_w - physical_width).max(area_x);
        let mut spec = WindowSpec::popup(WindowKind::Popup, width, height);
        spec.no_activate = false;
        spec.position = Some((x, y));
        let screen = Box::new(ui_windows::screens::taskbar::PopupScreen::new());
        self.create_window(spec, screen);
        self.popup_open = true;
        if let Some(popup) = self.windows.get(&WindowKind::Popup) {
            popup.show(true);
            popup.bring_to_front();
        }
        self.update_snapshot();
        self.invalidate_all();
    }

    fn close_popup(&mut self) {
        if !self.popup_open {
            return;
        }
        self.popup_open = false;
        if let Some(mut popup) = self.windows.remove(&WindowKind::Popup) {
            popup.destroy();
        }
        self.update_snapshot();
        self.invalidate_all();
    }

    fn show_toast(&mut self, title: String, body: String, glyph: Option<ui_windows::icons::Glyph>) {
        if let Some(mut old) = self.windows.remove(&WindowKind::Toast) {
            old.destroy();
        }
        let (area_x, area_y, area_w, area_h) = shell_windows::system::work_area();
        let dpi = shell_windows::system::system_dpi() as f32 / 96.0;
        let width = (ui_windows::screens::toast::TOAST_WIDTH * dpi) as i32;
        let height = (ui_windows::screens::toast::TOAST_HEIGHT * dpi) as i32;
        // The original NotificationWindow always anchors to the bottom-right of the work area
        // (`Left = area.Right - ActualWidth - 12`), even in Arabic; only its content mirrors.
        let x = area_x + area_w - width - 12;
        let y = area_y + area_h - height - 12;
        let mut spec = WindowSpec::popup(
            WindowKind::Toast,
            ui_windows::screens::toast::TOAST_WIDTH,
            ui_windows::screens::toast::TOAST_HEIGHT,
        );
        spec.position = Some((x.max(0), y.max(0)));
        let screen = Box::new(ui_windows::screens::toast::ToastScreen::new(
            title, body, glyph,
        ));
        self.create_window(spec, screen);
        if let Some(toast) = self.windows.get(&WindowKind::Toast) {
            toast.show(false);
        }
    }

    fn create_window(&mut self, spec: WindowSpec, screen: Box<dyn Screen>) {
        let kind = spec.kind;
        match Window::create(spec, screen, self.shared.clone(), self.actions.clone()) {
            Ok(mut window) => {
                window.arm_timer();
                self.windows.insert(kind, window);
                self.invalidate_all();
            }
            Err(error) => {
                shell_windows::log::error(&format!("Window {kind:?} failed: {error}"));
            }
        }
    }

    fn close_window(&mut self, kind: WindowKind) {
        match kind {
            WindowKind::Popup => self.close_popup(),
            WindowKind::Widget => self.hide_widget(),
            WindowKind::Toast => {
                if let Some(mut window) = self.windows.remove(&WindowKind::Toast) {
                    window.destroy();
                }
            }
            WindowKind::Settings => {
                if let Some(mut window) = self.windows.remove(&WindowKind::Settings) {
                    window.destroy();
                }
                self.shared.borrow_mut().snapshot.pending_location = None;
            }
            WindowKind::Location => {
                if let Some(mut window) = self.windows.remove(&WindowKind::Location) {
                    window.destroy();
                }
                self.shared.borrow_mut().snapshot.pending_location = None;
            }
            WindowKind::About => {
                if let Some(mut window) = self.windows.remove(&WindowKind::About) {
                    window.destroy();
                }
            }
            WindowKind::Onboarding => {
                if let Some(mut window) = self.windows.remove(&WindowKind::Onboarding) {
                    window.destroy();
                }
            }
            WindowKind::Schedule => {
                if let Some(window) = self.windows.get(&WindowKind::Schedule) {
                    window.hide();
                }
            }
            WindowKind::Shell => {}
        }
    }

    // ------------------------------------------------------------------
    // Menus
    // ------------------------------------------------------------------

    fn tray_entries(&self) -> Vec<shell_windows::menu::MenuEntry> {
        use shell_windows::menu::{MenuEntry, item};
        let loc = &self.shared.borrow().loc;
        let entry = |id: usize, text: String| MenuEntry::Item(item(id, &text, true));
        vec![
            entry(1, loc.text("TrayShowSchedule")),
            entry(2, loc.text("TrayRefresh")),
            entry(3, loc.text("TrayTestSound")),
            MenuEntry::Separator,
            entry(4, loc.text("TraySettings")),
            entry(5, loc.text("TrayAbout")),
            entry(6, loc.text("TrayExit")),
        ]
    }

    fn show_tray_menu(&mut self) {
        let Some(shell) = self.windows.get(&WindowKind::Shell) else {
            return;
        };
        let entries = self.tray_entries();
        let position = shell_windows::menu::cursor_position();
        let choice = shell_windows::menu::show_popup_menu(shell.hwnd(), position, &entries);
        match choice {
            Some(1) => self.open_schedule(),
            Some(2) => self.refresh(true),
            Some(3) => self.test_sound(),
            Some(4) => self.open_settings(),
            Some(5) => self.open_about(),
            Some(6) => self.exit(),
            _ => {}
        }
    }

    fn show_widget_menu(&mut self) {
        use shell_windows::menu::{MenuEntry, item};
        let Some(widget_hwnd) = self.windows.get(&WindowKind::Widget).map(|w| w.hwnd()) else {
            return;
        };
        let entries = {
            let shared = self.shared.borrow();
            let loc = &shared.loc;
            vec![
                MenuEntry::Item(item(11, &loc.text("StripMenuToday"), true)),
                MenuEntry::Item(item(12, &loc.text("TrayRefresh"), true)),
                MenuEntry::Separator,
                MenuEntry::Item(item(13, &loc.text("TraySettings"), true)),
                MenuEntry::Item(item(14, &loc.text("StripMenuHide"), true)),
            ]
        };
        let position = shell_windows::menu::cursor_position();
        let choice = shell_windows::menu::show_popup_menu(widget_hwnd, position, &entries);
        match choice {
            Some(11) => self.open_schedule(),
            Some(12) => self.refresh(true),
            Some(13) => self.open_settings(),
            Some(14) => self.hide_widget_from_menu(),
            _ => {}
        }
    }

    // ------------------------------------------------------------------
    // Tray / lifecycle
    // ------------------------------------------------------------------

    fn tray_tooltip(&self) -> String {
        let shared = self.shared.borrow();
        let tip = match shared.snapshot.next_prayer() {
            Some((prayer, time)) => shared.format(
                "TrayTooltipNext",
                &[
                    &shared.prayer_name(prayer),
                    &shared.snapshot.prayer_time(time),
                ],
            ),
            None => shared.text("AppTitle"),
        };
        tip.chars().take(60).collect()
    }

    fn update_tray_tooltip(&self) {
        if let Some(tray) = &self.tray {
            tray.update_tip(&self.tray_tooltip());
        }
    }

    fn exit(&mut self) {
        if self.quitting {
            return;
        }
        self.quitting = true;
        self.cancel.cancel();
        window::quit();
    }

    fn shutdown(&mut self) {
        if let Some(scheduler) = &self.scheduler {
            scheduler.dispose();
        }
        self.audio.shutdown();
        self.tray = None;
        self.taskbar.shut_down();
        self.windows.clear();
        shell_windows::log::info("Application stopped.");
    }
}
