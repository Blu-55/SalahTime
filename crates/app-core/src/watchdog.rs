//! Notification, audio and scheduler watchdog.
//!
//! Turns platform health facts (Windows notification permission, Focus Assist state, startup
//! registration, sound file availability, scheduler heartbeat, repeated notifier errors and the
//! application identity) into typed, severity-ranked findings with concrete repair actions.
//!
//! This module is pure policy: it never touches Windows, the file system or the clock itself.
//! The caller samples the platform once and passes a [`WatchdogInputs`] snapshot; the UI maps
//! each [`WatchdogCheckId`] to localized text and each [`RepairAction`] to a button.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::doctor::CheckSeverity;

/// A scheduler heartbeat older than this is considered stalled.
pub const DEFAULT_HEARTBEAT_STALE_SECONDS: i64 = 180;
/// Consecutive notifier failures that raise a warning.
pub const NOTIFIER_ERROR_STREAK_WARNING: u32 = 2;
/// Consecutive notifier failures that are critical.
pub const NOTIFIER_ERROR_STREAK_CRITICAL: u32 = 4;

/// Windows permission to show toast notifications for this application.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationPermission {
    Enabled,
    /// Notifications are switched off for SalahTime only.
    DisabledForApplication,
    /// Notifications are switched off for every application of the user.
    DisabledForUser,
    /// Switched off by group policy or the notification manifest.
    DisabledByGroupPolicy,
    /// The platform query failed; nothing can be concluded.
    Unknown,
}

/// User notification state reported by the Windows shell (Focus Assist / quiet hours).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FocusState {
    AcceptsNotifications,
    /// Focus Assist / quiet hours is active.
    QuietTime,
    PresentationMode,
    Busy,
    /// A full-screen application owns the screen.
    FullScreen,
    NotPresent,
    Unknown,
}

/// Stable identity of one watchdog finding. The UI owns the localized text for each id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WatchdogCheckId {
    NotificationPermission,
    FocusAssist,
    StartupRegistration,
    SoundFile,
    SchedulerHeartbeat,
    NotifierErrors,
    NotificationIdentity,
}

impl WatchdogCheckId {
    pub const ALL: [Self; 7] = [
        Self::NotificationPermission,
        Self::FocusAssist,
        Self::StartupRegistration,
        Self::SoundFile,
        Self::SchedulerHeartbeat,
        Self::NotifierErrors,
        Self::NotificationIdentity,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NotificationPermission => "notification_permission",
            Self::FocusAssist => "focus_assist",
            Self::StartupRegistration => "startup_registration",
            Self::SoundFile => "sound_file",
            Self::SchedulerHeartbeat => "scheduler_heartbeat",
            Self::NotifierErrors => "notifier_errors",
            Self::NotificationIdentity => "notification_identity",
        }
    }
}

/// A concrete repair the user can trigger from the watchdog UI.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RepairAction {
    /// Open the Windows notification settings page.
    OpenNotificationSettings,
    /// Show one native test notification.
    SendTestNotification,
    /// Rewrite (or remove) the startup entry so it matches the saved setting.
    ReRegisterStartup,
    /// Open the settings where the alert sound can be chosen or reimported.
    ChooseSoundFile,
    /// Dispose and restart the timer scheduler, then re-arm the next event.
    RestartScheduler,
    /// Open the privacy/diagnostics tools.
    OpenDiagnostics,
    /// Re-register the process AppUserModelID and the Start Menu identity shortcut.
    ReRegisterNotificationIdentity,
}

impl RepairAction {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::OpenNotificationSettings => "open_notification_settings",
            Self::SendTestNotification => "send_test_notification",
            Self::ReRegisterStartup => "re_register_startup",
            Self::ChooseSoundFile => "choose_sound_file",
            Self::RestartScheduler => "restart_scheduler",
            Self::OpenDiagnostics => "open_diagnostics",
            Self::ReRegisterNotificationIdentity => "re_register_notification_identity",
        }
    }
}

/// One platform sample consumed by [`evaluate`]. Defaults describe a healthy installation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatchdogInputs {
    pub notifications: NotificationPermission,
    pub focus: FocusState,
    /// The process AppUserModelID was set successfully.
    pub identity_ready: bool,
    /// The user asked the app to start with Windows.
    pub startup_configured: bool,
    /// The HKCU Run entry currently exists.
    pub startup_registered: bool,
    /// The user wants alert sounds.
    pub sound_enabled: bool,
    /// A custom sound was chosen (otherwise the built-in chime is used).
    pub sound_configured: bool,
    /// The chosen/built-in sound file exists and is readable.
    pub sound_file_available: bool,
    /// Seconds since the scheduler last responded, `None` before the first heartbeat.
    pub heartbeat_age_seconds: Option<i64>,
    /// Consecutive failed native notifications since the last success.
    pub notifier_error_streak: u32,
}

impl Default for WatchdogInputs {
    fn default() -> Self {
        Self {
            notifications: NotificationPermission::Enabled,
            focus: FocusState::AcceptsNotifications,
            identity_ready: true,
            startup_configured: false,
            startup_registered: false,
            sound_enabled: true,
            sound_configured: false,
            sound_file_available: true,
            heartbeat_age_seconds: Some(1),
            notifier_error_streak: 0,
        }
    }
}

/// One ranked finding. `repair` is `None` when the finding is informational only.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchdogFinding {
    pub id: WatchdogCheckId,
    pub severity: CheckSeverity,
    pub repair: Option<RepairAction>,
}

/// Complete watchdog result for one sample.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchdogReport {
    pub generated_at_utc: DateTime<Utc>,
    pub findings: Vec<WatchdogFinding>,
}

impl WatchdogReport {
    pub fn check(&self, id: WatchdogCheckId) -> Option<&WatchdogFinding> {
        self.findings.iter().find(|finding| finding.id == id)
    }

    pub fn severity(&self, id: WatchdogCheckId) -> Option<CheckSeverity> {
        self.check(id).map(|finding| finding.severity)
    }

    /// Worst severity, ignoring informational findings (same rule as the clock doctor).
    pub fn overall(&self) -> CheckSeverity {
        self.findings
            .iter()
            .map(|finding| finding.severity)
            .filter(|severity| *severity != CheckSeverity::Info)
            .max()
            .unwrap_or(CheckSeverity::Pass)
    }

    pub fn is_healthy(&self) -> bool {
        self.overall() <= CheckSeverity::Info
    }

    /// Findings the user can act on (warning or critical), in evaluation order.
    pub fn actionable(&self) -> impl Iterator<Item = &WatchdogFinding> {
        self.findings.iter().filter(|finding| {
            matches!(
                finding.severity,
                CheckSeverity::Warning | CheckSeverity::Critical
            )
        })
    }

    /// Unique repair actions, in finding order.
    pub fn repairs(&self) -> Vec<RepairAction> {
        let mut repairs = Vec::new();
        for finding in &self.findings {
            if let Some(repair) = finding.repair
                && !repairs.contains(&repair)
            {
                repairs.push(repair);
            }
        }
        repairs
    }
}

fn push(
    findings: &mut Vec<WatchdogFinding>,
    id: WatchdogCheckId,
    severity: CheckSeverity,
    repair: Option<RepairAction>,
) {
    findings.push(WatchdogFinding {
        id,
        severity,
        repair,
    });
}

/// Evaluates every watchdog rule. Deterministic for the same inputs and timestamp.
pub fn evaluate(inputs: &WatchdogInputs, now: DateTime<Utc>) -> WatchdogReport {
    let mut findings = Vec::with_capacity(WatchdogCheckId::ALL.len());

    // 1. Windows notification permission.
    match inputs.notifications {
        NotificationPermission::Enabled => {
            push(
                &mut findings,
                WatchdogCheckId::NotificationPermission,
                CheckSeverity::Pass,
                None,
            );
        }
        NotificationPermission::DisabledForApplication => push(
            &mut findings,
            WatchdogCheckId::NotificationPermission,
            CheckSeverity::Warning,
            Some(RepairAction::OpenNotificationSettings),
        ),
        NotificationPermission::DisabledForUser => push(
            &mut findings,
            WatchdogCheckId::NotificationPermission,
            CheckSeverity::Warning,
            Some(RepairAction::OpenNotificationSettings),
        ),
        NotificationPermission::DisabledByGroupPolicy => push(
            &mut findings,
            WatchdogCheckId::NotificationPermission,
            CheckSeverity::Critical,
            Some(RepairAction::OpenNotificationSettings),
        ),
        NotificationPermission::Unknown => push(
            &mut findings,
            WatchdogCheckId::NotificationPermission,
            CheckSeverity::Info,
            Some(RepairAction::SendTestNotification),
        ),
    }

    // 2. Focus Assist / presentation modes: informational, the user may still want alerts.
    let focus_severity = match inputs.focus {
        FocusState::AcceptsNotifications | FocusState::Unknown => CheckSeverity::Pass,
        FocusState::QuietTime
        | FocusState::PresentationMode
        | FocusState::Busy
        | FocusState::FullScreen
        | FocusState::NotPresent => CheckSeverity::Info,
    };
    push(
        &mut findings,
        WatchdogCheckId::FocusAssist,
        focus_severity,
        None,
    );

    // 3. Startup entry agreement.
    match (inputs.startup_configured, inputs.startup_registered) {
        (true, false) => push(
            &mut findings,
            WatchdogCheckId::StartupRegistration,
            CheckSeverity::Warning,
            Some(RepairAction::ReRegisterStartup),
        ),
        (false, true) => push(
            &mut findings,
            WatchdogCheckId::StartupRegistration,
            CheckSeverity::Info,
            Some(RepairAction::ReRegisterStartup),
        ),
        _ => push(
            &mut findings,
            WatchdogCheckId::StartupRegistration,
            CheckSeverity::Pass,
            None,
        ),
    }

    // 4. Sound file: only relevant while sounds are enabled.
    if inputs.sound_enabled && !inputs.sound_file_available {
        push(
            &mut findings,
            WatchdogCheckId::SoundFile,
            CheckSeverity::Warning,
            Some(RepairAction::ChooseSoundFile),
        );
    } else {
        push(
            &mut findings,
            WatchdogCheckId::SoundFile,
            CheckSeverity::Pass,
            None,
        );
    }

    // 5. Scheduler heartbeat.
    match inputs.heartbeat_age_seconds {
        Some(age) if !(0..=DEFAULT_HEARTBEAT_STALE_SECONDS).contains(&age) => push(
            &mut findings,
            WatchdogCheckId::SchedulerHeartbeat,
            CheckSeverity::Critical,
            Some(RepairAction::RestartScheduler),
        ),
        Some(_) => push(
            &mut findings,
            WatchdogCheckId::SchedulerHeartbeat,
            CheckSeverity::Pass,
            None,
        ),
        None => push(
            &mut findings,
            WatchdogCheckId::SchedulerHeartbeat,
            CheckSeverity::Info,
            None,
        ),
    }

    // 6. Repeated notifier errors.
    if inputs.notifier_error_streak >= NOTIFIER_ERROR_STREAK_CRITICAL {
        push(
            &mut findings,
            WatchdogCheckId::NotifierErrors,
            CheckSeverity::Critical,
            Some(RepairAction::SendTestNotification),
        );
    } else if inputs.notifier_error_streak >= NOTIFIER_ERROR_STREAK_WARNING {
        push(
            &mut findings,
            WatchdogCheckId::NotifierErrors,
            CheckSeverity::Warning,
            Some(RepairAction::SendTestNotification),
        );
    } else {
        push(
            &mut findings,
            WatchdogCheckId::NotifierErrors,
            CheckSeverity::Pass,
            None,
        );
    }

    // 7. Notification identity (AppUserModelID / Start Menu shortcut).
    if inputs.identity_ready {
        push(
            &mut findings,
            WatchdogCheckId::NotificationIdentity,
            CheckSeverity::Pass,
            None,
        );
    } else {
        push(
            &mut findings,
            WatchdogCheckId::NotificationIdentity,
            CheckSeverity::Warning,
            Some(RepairAction::ReRegisterNotificationIdentity),
        );
    }

    WatchdogReport {
        generated_at_utc: now,
        findings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 22, 12, 0, 0).unwrap()
    }

    #[test]
    fn healthy_inputs_have_no_actionable_findings() {
        let report = evaluate(&WatchdogInputs::default(), now());
        assert!(report.is_healthy());
        assert_eq!(report.overall(), CheckSeverity::Pass);
        assert!(report.actionable().next().is_none());
        assert!(report.repairs().is_empty());
        // Every check is present exactly once.
        for id in WatchdogCheckId::ALL {
            assert!(report.check(id).is_some(), "missing {}", id.as_str());
        }
        assert_eq!(report.findings.len(), WatchdogCheckId::ALL.len());
        assert_eq!(report.generated_at_utc, now());
    }

    #[test]
    fn notification_permission_variants_map_to_severity_and_repair() {
        let cases = [
            (NotificationPermission::Enabled, CheckSeverity::Pass, None),
            (
                NotificationPermission::DisabledForApplication,
                CheckSeverity::Warning,
                Some(RepairAction::OpenNotificationSettings),
            ),
            (
                NotificationPermission::DisabledForUser,
                CheckSeverity::Warning,
                Some(RepairAction::OpenNotificationSettings),
            ),
            (
                NotificationPermission::DisabledByGroupPolicy,
                CheckSeverity::Critical,
                Some(RepairAction::OpenNotificationSettings),
            ),
            (
                NotificationPermission::Unknown,
                CheckSeverity::Info,
                Some(RepairAction::SendTestNotification),
            ),
        ];
        for (permission, severity, repair) in cases {
            let inputs = WatchdogInputs {
                notifications: permission,
                ..WatchdogInputs::default()
            };
            let report = evaluate(&inputs, now());
            let finding = report
                .check(WatchdogCheckId::NotificationPermission)
                .unwrap();
            assert_eq!(finding.severity, severity, "{permission:?}");
            assert_eq!(finding.repair, repair, "{permission:?}");
        }
        // An unknown permission is informational and never makes the report unhealthy.
        let report = evaluate(
            &WatchdogInputs {
                notifications: NotificationPermission::Unknown,
                ..WatchdogInputs::default()
            },
            now(),
        );
        assert!(report.is_healthy());
    }

    #[test]
    fn focus_assist_is_informational_and_never_actionable() {
        for focus in [
            FocusState::QuietTime,
            FocusState::PresentationMode,
            FocusState::Busy,
            FocusState::FullScreen,
            FocusState::NotPresent,
        ] {
            let inputs = WatchdogInputs {
                focus,
                ..WatchdogInputs::default()
            };
            let report = evaluate(&inputs, now());
            let finding = report.check(WatchdogCheckId::FocusAssist).unwrap();
            assert_eq!(finding.severity, CheckSeverity::Info, "{focus:?}");
            assert_eq!(finding.repair, None, "{focus:?}");
            assert!(report.is_healthy(), "{focus:?}");
        }
        let accepts = evaluate(&WatchdogInputs::default(), now());
        assert_eq!(
            accepts
                .check(WatchdogCheckId::FocusAssist)
                .unwrap()
                .severity,
            CheckSeverity::Pass
        );
    }

    #[test]
    fn startup_registration_mismatch_offers_repair() {
        let configured_missing = WatchdogInputs {
            startup_configured: true,
            startup_registered: false,
            ..WatchdogInputs::default()
        };
        let report = evaluate(&configured_missing, now());
        let finding = report.check(WatchdogCheckId::StartupRegistration).unwrap();
        assert_eq!(finding.severity, CheckSeverity::Warning);
        assert_eq!(finding.repair, Some(RepairAction::ReRegisterStartup));
        assert_eq!(report.overall(), CheckSeverity::Warning);

        let leftover = WatchdogInputs {
            startup_configured: false,
            startup_registered: true,
            ..WatchdogInputs::default()
        };
        let report = evaluate(&leftover, now());
        let finding = report.check(WatchdogCheckId::StartupRegistration).unwrap();
        assert_eq!(finding.severity, CheckSeverity::Info);
        assert_eq!(finding.repair, Some(RepairAction::ReRegisterStartup));

        let consistent = WatchdogInputs {
            startup_configured: true,
            startup_registered: true,
            ..WatchdogInputs::default()
        };
        let report = evaluate(&consistent, now());
        assert_eq!(
            report
                .check(WatchdogCheckId::StartupRegistration)
                .unwrap()
                .severity,
            CheckSeverity::Pass
        );
    }

    #[test]
    fn missing_sound_matters_only_when_sounds_are_enabled() {
        let missing = WatchdogInputs {
            sound_enabled: true,
            sound_file_available: false,
            ..WatchdogInputs::default()
        };
        let report = evaluate(&missing, now());
        let finding = report.check(WatchdogCheckId::SoundFile).unwrap();
        assert_eq!(finding.severity, CheckSeverity::Warning);
        assert_eq!(finding.repair, Some(RepairAction::ChooseSoundFile));

        let muted = WatchdogInputs {
            sound_enabled: false,
            sound_file_available: false,
            ..WatchdogInputs::default()
        };
        assert!(evaluate(&muted, now()).is_healthy());
    }

    #[test]
    fn scheduler_heartbeat_detects_stale_and_missing_states() {
        let fresh = WatchdogInputs {
            heartbeat_age_seconds: Some(DEFAULT_HEARTBEAT_STALE_SECONDS),
            ..WatchdogInputs::default()
        };
        assert_eq!(
            evaluate(&fresh, now())
                .check(WatchdogCheckId::SchedulerHeartbeat)
                .unwrap()
                .severity,
            CheckSeverity::Pass
        );

        let stale = WatchdogInputs {
            heartbeat_age_seconds: Some(DEFAULT_HEARTBEAT_STALE_SECONDS + 1),
            ..WatchdogInputs::default()
        };
        let report = evaluate(&stale, now());
        let finding = report.check(WatchdogCheckId::SchedulerHeartbeat).unwrap();
        assert_eq!(finding.severity, CheckSeverity::Critical);
        assert_eq!(finding.repair, Some(RepairAction::RestartScheduler));
        assert_eq!(report.overall(), CheckSeverity::Critical);

        // A negative age means the clock or the timer misbehaved.
        let negative = WatchdogInputs {
            heartbeat_age_seconds: Some(-5),
            ..WatchdogInputs::default()
        };
        assert_eq!(
            evaluate(&negative, now())
                .check(WatchdogCheckId::SchedulerHeartbeat)
                .unwrap()
                .severity,
            CheckSeverity::Critical
        );

        let unknown = WatchdogInputs {
            heartbeat_age_seconds: None,
            ..WatchdogInputs::default()
        };
        let report = evaluate(&unknown, now());
        assert_eq!(
            report
                .check(WatchdogCheckId::SchedulerHeartbeat)
                .unwrap()
                .severity,
            CheckSeverity::Info
        );
        assert!(report.is_healthy());
    }

    #[test]
    fn notifier_error_streak_thresholds() {
        for (streak, severity) in [
            (0, CheckSeverity::Pass),
            (1, CheckSeverity::Pass),
            (NOTIFIER_ERROR_STREAK_WARNING, CheckSeverity::Warning),
            (NOTIFIER_ERROR_STREAK_CRITICAL - 1, CheckSeverity::Warning),
            (NOTIFIER_ERROR_STREAK_CRITICAL, CheckSeverity::Critical),
            (99, CheckSeverity::Critical),
        ] {
            let inputs = WatchdogInputs {
                notifier_error_streak: streak,
                ..WatchdogInputs::default()
            };
            let report = evaluate(&inputs, now());
            assert_eq!(
                report
                    .check(WatchdogCheckId::NotifierErrors)
                    .unwrap()
                    .severity,
                severity,
                "streak {streak}"
            );
        }
        let report = evaluate(
            &WatchdogInputs {
                notifier_error_streak: NOTIFIER_ERROR_STREAK_CRITICAL,
                ..WatchdogInputs::default()
            },
            now(),
        );
        assert_eq!(
            report
                .check(WatchdogCheckId::NotifierErrors)
                .unwrap()
                .repair,
            Some(RepairAction::SendTestNotification)
        );
    }

    #[test]
    fn identity_failure_offers_re_registration() {
        let inputs = WatchdogInputs {
            identity_ready: false,
            ..WatchdogInputs::default()
        };
        let report = evaluate(&inputs, now());
        let finding = report.check(WatchdogCheckId::NotificationIdentity).unwrap();
        assert_eq!(finding.severity, CheckSeverity::Warning);
        assert_eq!(
            finding.repair,
            Some(RepairAction::ReRegisterNotificationIdentity)
        );
    }

    #[test]
    fn repairs_are_unique_in_finding_order_and_overall_ignores_info() {
        let inputs = WatchdogInputs {
            notifications: NotificationPermission::DisabledByGroupPolicy,
            startup_configured: true,
            startup_registered: false,
            sound_enabled: true,
            sound_file_available: false,
            heartbeat_age_seconds: Some(DEFAULT_HEARTBEAT_STALE_SECONDS + 10),
            notifier_error_streak: NOTIFIER_ERROR_STREAK_CRITICAL,
            identity_ready: false,
            ..WatchdogInputs::default()
        };
        let report = evaluate(&inputs, now());
        assert_eq!(report.overall(), CheckSeverity::Critical);
        assert!(!report.is_healthy());
        assert_eq!(
            report.repairs(),
            vec![
                RepairAction::OpenNotificationSettings,
                RepairAction::ReRegisterStartup,
                RepairAction::ChooseSoundFile,
                RepairAction::RestartScheduler,
                RepairAction::SendTestNotification,
                RepairAction::ReRegisterNotificationIdentity,
            ]
        );
        // The same repair is never repeated.
        let mut repairs = report.repairs();
        let before = repairs.len();
        repairs.sort();
        repairs.dedup();
        assert_eq!(repairs.len(), before);

        // Info findings never raise the overall severity.
        let report = evaluate(
            &WatchdogInputs {
                focus: FocusState::QuietTime,
                heartbeat_age_seconds: None,
                notifications: NotificationPermission::Unknown,
                ..WatchdogInputs::default()
            },
            now(),
        );
        assert_eq!(report.overall(), CheckSeverity::Pass);
        assert!(report.is_healthy());
        assert!(report.actionable().next().is_none());
    }

    #[test]
    fn report_roundtrips_through_json() {
        let report = evaluate(
            &WatchdogInputs {
                notifications: NotificationPermission::DisabledForApplication,
                ..WatchdogInputs::default()
            },
            now(),
        );
        let json = serde_json::to_string(&report).unwrap();
        let back: WatchdogReport = serde_json::from_str(&json).unwrap();
        assert_eq!(back, report);
        assert!(json.contains("notification_permission"));
        assert!(json.contains("open_notification_settings"));
    }
}
