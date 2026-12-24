//! Native Windows toast notifications for prayer-time alerts.
//!
//! Alerts go through the built-in Windows notification system
//! (`Windows.UI.Notifications.ToastNotificationManager`): Windows draws the banner, stores the
//! notification in Notification Centre, plays the notification sound and honours Focus Assist /
//! Do Not Disturb. The application stays responsible for calculating times, scheduling and
//! deduplication — it never creates its own alert window for prayer alerts.
//!
//! Unpackaged desktop applications need an application identity: the process-wide AppUserModelID
//! is set once at start-up, and a Start Menu shortcut carrying the same
//! `System.AppUserModel.ID` property is created/updated so Windows can display the app's name
//! and icon with the notification. The installer performs the same registration for the
//! Start Menu shortcut it creates (`AppUserModelID` in the `[Icons]` section).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Data::Xml::Dom::XmlDocument;
use windows::UI::Notifications::{
    NotificationSetting, ToastNotification, ToastNotificationManager,
};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PropVariantClear};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemAlloc, CoTaskMemFree, IPersistFile,
};
use windows::Win32::System::Variant::VT_LPWSTR;
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{
    FOLDERID_Programs, IShellLinkW, KNOWN_FOLDER_FLAG, QUNS_ACCEPTS_NOTIFICATIONS, QUNS_APP,
    QUNS_BUSY, QUNS_NOT_PRESENT, QUNS_PRESENTATION_MODE, QUNS_QUIET_TIME,
    QUNS_RUNNING_D3D_FULL_SCREEN, SHGetKnownFolderPath, SHQueryUserNotificationState,
    SetCurrentProcessExplicitAppUserModelID,
};
use windows::core::{GUID, HSTRING, Interface, PCWSTR, PWSTR};

/// The permanent application identity. Must match the installer's `AppUserModelID` and never
/// change between updates.
pub const APP_USER_MODEL_ID: &str = "SalahTime.App";

/// Set once [`register_identity`] has successfully assigned the process AppUserModelID.
static IDENTITY_READY: AtomicBool = AtomicBool::new(false);

/// True when the process-wide AppUserModelID was registered successfully.
pub fn identity_ready() -> bool {
    IDENTITY_READY.load(Ordering::Relaxed)
}

/// Start Menu shortcuts considered for the identity registration. The first existing file wins;
/// when neither exists the flat shortcut is created.
const SHORTCUT_NAMES: [&str; 2] = [r"SalahTime\SalahTime.lnk", r"SalahTime.lnk"];

/// `System.AppUserModel.ID` (`{9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3}`, pid 5).
fn property_key_app_user_model_id() -> PROPERTYKEY {
    PROPERTYKEY {
        fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3),
        pid: 5,
    }
}

/// Converts a string to a null-terminated UTF-16 buffer.
fn wide_null(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Escapes text before it is embedded into the toast XML document.
fn escape_xml(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            _ => escaped.push(character),
        }
    }
    escaped
}

/// Builds the standard Windows toast payload (`ToastGeneric`): title, body and, when `silent`,
/// an explicit no-audio element so the notification does not double up with the application's
/// own Adhan/chime playback.
fn prayer_notification_xml(title: &str, body: &str, silent: bool) -> String {
    let audio = if silent {
        r#"<audio silent="true"/>"#
    } else {
        // No audio element: Windows uses its normal notification sound and preferences.
        ""
    };
    format!(
        concat!(
            "<toast>",
            "<visual>",
            "<binding template=\"ToastGeneric\">",
            "<text>{}</text>",
            "<text>{}</text>",
            "</binding>",
            "</visual>",
            "{}",
            "</toast>"
        ),
        escape_xml(title),
        escape_xml(body),
        audio
    )
}

/// Shows one native Windows notification. Safe to call from the UI thread: COM is already
/// initialised there (`initialize_com_for_ui_thread`), and Windows supports toast activation
/// from an STA thread.
pub fn show(title: &str, body: &str, silent: bool) -> Result<(), String> {
    let xml = prayer_notification_xml(title, body, silent);
    // Every WinRT call here is safe in the current `windows` bindings; each result is checked.
    let document = XmlDocument::new().map_err(|e| format!("XmlDocument::new: {e}"))?;
    document
        .LoadXml(&HSTRING::from(xml))
        .map_err(|e| format!("LoadXml: {e}"))?;
    let notification = ToastNotification::CreateToastNotification(&document)
        .map_err(|e| format!("CreateToastNotification: {e}"))?;
    let notifier =
        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_USER_MODEL_ID))
            .map_err(|e| format!("CreateToastNotifierWithId: {e}"))?;
    notifier
        .Show(&notification)
        .map_err(|e| format!("Show: {e}"))
}

/// Windows toast permission for this application.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastPermission {
    Enabled,
    DisabledForApplication,
    DisabledForUser,
    DisabledByGroupPolicy,
    DisabledByManifest,
    /// The platform query failed (for example COM was not initialised).
    Unknown,
}

/// Queries whether Windows will currently show toasts for SalahTime. Never panics; an
/// unavailable platform API is reported as [`ToastPermission::Unknown`].
pub fn toast_permission() -> ToastPermission {
    let Ok(notifier) =
        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_USER_MODEL_ID))
    else {
        return ToastPermission::Unknown;
    };
    match notifier.Setting() {
        Ok(setting) if setting == NotificationSetting::Enabled => ToastPermission::Enabled,
        Ok(setting) if setting == NotificationSetting::DisabledForApplication => {
            ToastPermission::DisabledForApplication
        }
        Ok(setting) if setting == NotificationSetting::DisabledForUser => {
            ToastPermission::DisabledForUser
        }
        Ok(setting) if setting == NotificationSetting::DisabledByGroupPolicy => {
            ToastPermission::DisabledByGroupPolicy
        }
        Ok(setting) if setting == NotificationSetting::DisabledByManifest => {
            ToastPermission::DisabledByManifest
        }
        _ => ToastPermission::Unknown,
    }
}

/// Interruption state reported by the Windows shell (Focus Assist, presentation mode, a
/// full-screen application, the lock screen).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UserNotificationState {
    AcceptsNotifications,
    QuietTime,
    PresentationMode,
    Busy,
    FullScreen,
    NotPresent,
    App,
    Unknown,
}

/// Reads [`SHQueryUserNotificationState`]. This only reports state; the app never changes it.
pub fn user_notification_state() -> UserNotificationState {
    // SAFETY: the call takes no arguments and writes into a value owned by the wrapper.
    match unsafe { SHQueryUserNotificationState() } {
        Ok(state) if state == QUNS_ACCEPTS_NOTIFICATIONS => {
            UserNotificationState::AcceptsNotifications
        }
        Ok(state) if state == QUNS_QUIET_TIME => UserNotificationState::QuietTime,
        Ok(state) if state == QUNS_PRESENTATION_MODE => UserNotificationState::PresentationMode,
        Ok(state) if state == QUNS_BUSY => UserNotificationState::Busy,
        Ok(state) if state == QUNS_RUNNING_D3D_FULL_SCREEN => UserNotificationState::FullScreen,
        Ok(state) if state == QUNS_NOT_PRESENT => UserNotificationState::NotPresent,
        Ok(state) if state == QUNS_APP => UserNotificationState::App,
        _ => UserNotificationState::Unknown,
    }
}

/// Registers the application identity once at start-up:
///
/// 1. sets the process-wide AppUserModelID (required for `CreateToastNotifierWithId`), and
/// 2. creates or updates the Start Menu shortcut with the `System.AppUserModel.ID` property so
///    Windows shows "SalahTime" and the application icon on the notification.
///
/// Failures are reported through the log channel — the application keeps working; until the
/// shortcut is registered the notification may only show a generic name.
pub fn register_identity(executable: &Path, log: &dyn Fn(&str)) {
    if let Err(error) = set_process_app_id() {
        IDENTITY_READY.store(false, Ordering::Relaxed);
        log(&format!("Application identity: {error}"));
        return;
    }
    IDENTITY_READY.store(true, Ordering::Relaxed);
    match start_menu_shortcut_path() {
        Some(path) => {
            if let Err(error) = write_shortcut_with_identity(&path, executable) {
                log(&format!(
                    "Start Menu identity shortcut failed: {error} (the installer registration still applies)"
                ));
            }
        }
        None => log("Start Menu identity shortcut: the Programs folder is unavailable."),
    }
}

fn set_process_app_id() -> Result<(), String> {
    let app_id = wide_null(APP_USER_MODEL_ID);
    // SAFETY: `app_id` is a valid null-terminated UTF-16 buffer and stays alive for the call.
    unsafe {
        SetCurrentProcessExplicitAppUserModelID(PCWSTR(app_id.as_ptr()))
            .map_err(|e| format!("SetCurrentProcessExplicitAppUserModelID: {e}"))
    }
}

/// The per-user Start Menu `Programs` folder.
fn programs_folder() -> Option<PathBuf> {
    // SAFETY: the returned PWSTR is allocated by the shell and released with CoTaskMemFree.
    unsafe {
        let path = SHGetKnownFolderPath(&FOLDERID_Programs, KNOWN_FOLDER_FLAG(0), None).ok()?;
        let converted = path.to_string().unwrap_or_default();
        CoTaskMemFree(Some(path.0.cast()));
        (!converted.is_empty()).then(|| PathBuf::from(converted))
    }
}

fn start_menu_shortcut_path() -> Option<PathBuf> {
    let programs = programs_folder()?;
    // An existing shortcut (typically the installer's, inside the group folder) is reused so
    // the Start Menu does not show two entries for the same application.
    let existing = SHORTCUT_NAMES
        .iter()
        .map(|name| programs.join(name))
        .find(|path| path.exists());
    Some(existing.unwrap_or_else(|| programs.join(SHORTCUT_NAMES[1])))
}

/// Creates (or overwrites) a Start Menu shortcut that points at `executable` and carries the
/// `System.AppUserModel.ID` property.
fn write_shortcut_with_identity(path: &Path, executable: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    // SAFETY: all COM objects are used on the thread that initialised COM (the UI thread);
    // every result is checked and the PROPVARIANT is cleared after the property store copied it.
    unsafe {
        // CLSID_ShellLink ({00021401-0000-0000-C000-000000000046}).
        let shell_link: IShellLinkW = CoCreateInstance(
            &GUID::from_u128(0x0002_1401_0000_0000_c000_0000_0000_0046),
            None,
            CLSCTX_INPROC_SERVER,
        )
        .map_err(|e| format!("CoCreateInstance(ShellLink): {e}"))?;

        let exe = wide_null(&executable.display().to_string());
        shell_link
            .SetPath(PCWSTR(exe.as_ptr()))
            .map_err(|e| format!("IShellLinkW::SetPath: {e}"))?;
        shell_link
            .SetIconLocation(PCWSTR(exe.as_ptr()), 0)
            .map_err(|e| format!("IShellLinkW::SetIconLocation: {e}"))?;
        let description = wide_null("SalahTime prayer times");
        shell_link
            .SetDescription(PCWSTR(description.as_ptr()))
            .map_err(|e| format!("IShellLinkW::SetDescription: {e}"))?;

        let store: IPropertyStore = shell_link
            .cast()
            .map_err(|e| format!("IPropertyStore: {e}"))?;
        let mut value = prop_variant_string(APP_USER_MODEL_ID)?;
        let key = property_key_app_user_model_id();
        let result = store.SetValue(&key, &value).and_then(|_| store.Commit());
        let _ = PropVariantClear(&mut value);
        result.map_err(|e| format!("SetValue(System.AppUserModel.ID): {e}"))?;

        let persist: IPersistFile = shell_link
            .cast()
            .map_err(|e| format!("IPersistFile: {e}"))?;
        let target = wide_null(&path.display().to_string());
        persist
            .Save(PCWSTR(target.as_ptr()), true)
            .map_err(|e| format!("IPersistFile::Save: {e}"))
    }
}

/// A `VT_LPWSTR` property value whose string buffer is owned by the COM allocator
/// (`CoTaskMemAlloc`) and is released by `PropVariantClear` after use.
fn prop_variant_string(value: &str) -> Result<PROPVARIANT, String> {
    let wide = wide_null(value);
    let bytes = wide.len() * 2;
    // SAFETY: the buffer is allocated with the COM allocator as required for VT_LPWSTR values,
    // filled before use and later released by `PropVariantClear`.
    unsafe {
        let buffer = CoTaskMemAlloc(bytes);
        if buffer.is_null() {
            return Err("CoTaskMemAlloc failed".to_string());
        }
        core::ptr::copy_nonoverlapping(wide.as_ptr().cast::<u8>(), buffer.cast::<u8>(), bytes);
        let mut variant = PROPVARIANT::default();
        // The union payload lives behind `ManuallyDrop`, which is dereferenced explicitly:
        // writing through it with an implicit deref is a hard error, and the value is
        // zero-initialised, so there is nothing to drop first.
        let inner = &mut *variant.Anonymous.Anonymous;
        inner.vt = VT_LPWSTR;
        inner.Anonymous.pwszVal = PWSTR(buffer.cast::<u16>());
        Ok(variant)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_xml_special_characters() {
        assert_eq!(
            escape_xml("Fajr & prayer <test>"),
            "Fajr &amp; prayer &lt;test&gt;"
        );
    }

    #[test]
    fn creates_native_generic_toast() {
        let xml =
            prayer_notification_xml("Time for Dhuhr", "Dhuhr prayer time has started.", false);
        assert!(xml.contains(r#"template="ToastGeneric""#));
        assert!(xml.contains("<text>Time for Dhuhr</text>"));
        assert!(xml.contains("<text>Dhuhr prayer time has started.</text>"));
    }

    #[test]
    fn uses_windows_sound_when_adhan_is_not_separate() {
        let xml = prayer_notification_xml("Time for Asr", "Asr prayer time has started.", false);
        assert!(!xml.contains("<audio"));
    }

    #[test]
    fn silences_toast_when_adhan_plays_separately() {
        let xml =
            prayer_notification_xml("Time for Maghrib", "Maghrib prayer time has started.", true);
        assert!(xml.contains(r#"<audio silent="true"/>"#));
    }

    #[test]
    fn prayer_name_cannot_inject_xml_markup() {
        let xml = prayer_notification_xml("Time for Fajr & <test>", "Message with A&B.", false);
        assert!(xml.contains("Time for Fajr &amp; &lt;test&gt;"));
        assert!(xml.contains("Message with A&amp;B."));
        assert!(!xml.contains("<test>"));
    }

    #[test]
    fn app_id_is_stable() {
        assert_eq!(APP_USER_MODEL_ID, "SalahTime.App");
    }
}
