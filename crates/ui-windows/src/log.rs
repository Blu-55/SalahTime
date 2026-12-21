//! Optional diagnostic sink: the application installs its logger so the UI layer can report
//! Direct2D/layered-surface failures without depending on the shell crate.

use std::sync::OnceLock;

static SINK: OnceLock<fn(&str)> = OnceLock::new();

/// Installs the process-wide log sink (first call wins).
pub fn set_sink(sink: fn(&str)) {
    let _ = SINK.set(sink);
}

/// Writes a diagnostic line when a sink is installed.
pub fn debug(message: &str) {
    if let Some(sink) = SINK.get() {
        sink(message);
    }
}
