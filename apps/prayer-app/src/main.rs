//! SalahTime executable entry point.
//!
//! Acquires the single-instance guard, prepares the data folder, configures logging and hands
//! over to the controller (windows, tray, scheduler, refresh).

// GUI subsystem: no console window is created when the exe is double-clicked. Diagnostics go to
// `%LocalAppData%\SalahTray\logs\salah.log`.
#![windows_subsystem = "windows"]

mod controller;
mod shell_screen;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let minimized = args.iter().any(|arg| arg == "--minimized");

    match shell_windows::single_instance::SingleInstance::acquire() {
        shell_windows::single_instance::Instances::AlreadyRunning => (),
        shell_windows::single_instance::Instances::Primary(instance) => {
            // COM (STA) for the message-loop thread: the tray, shell dialogs and shell
            // integration expect an initialised apartment, initialised once and kept alive.
            shell_windows::system::initialize_com_for_ui_thread();
            shell_windows::paths::ensure_created();
            shell_windows::log::configure(shell_windows::paths::log_file());
            let mut controller = controller::Controller::new(instance);
            let code = controller.run(minimized);
            std::process::exit(code);
        }
    }
}
