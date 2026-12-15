//! Native dialogs are requested on the GUI thread. Cocoa panels must also be
//! opened there: SDL's event loop does not run NSApplication::run, which rfd
//! requires before it can dispatch a dialog from a background thread.
pub(crate) fn spawn(task: impl FnOnce() + Send + 'static) {
    // Render/interaction tests must never open operating-system dialogs.
    #[cfg(test)]
    let _ = task;
    #[cfg(all(not(test), target_os = "macos"))]
    task();
    #[cfg(all(not(test), not(target_os = "macos")))]
    {
        std::thread::spawn(task);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn interaction_tests_never_execute_a_native_dialog() {
        super::spawn(|| panic!("Tests must not open operating-system dialogs"));
    }
}
