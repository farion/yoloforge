//! Local desktop integration. No runner requests and no shell-interpolated paths.
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

pub(super) fn path(app: &crate::app::App, index: usize) -> Option<&str> {
    let tab = &app.tabs[index];
    let id = tab
        .selected_execution
        .or_else(|| {
            app.snapshot
                .as_deref()
                .and_then(|snapshot| crate::model::viewed_execution(snapshot, tab.root, None))
                .map(|command| command.id)
        })
        .unwrap_or(tab.root);
    app.snapshot
        .as_deref()
        .and_then(|snapshot| snapshot.execution_workspaces.get(&id))
        .or_else(|| app.session_workspaces.get(&id))
        .map(String::as_str)
}

#[derive(Default)]
struct Probe {
    path: Option<PathBuf>,
    checked: Option<Instant>,
    pending: bool,
    exists: bool,
    error: Option<String>,
}

fn local_directory(path: &Path) -> bool {
    path.is_absolute() && path.is_dir()
}

fn launch_command(path: &Path, terminal: bool) -> Command {
    #[cfg(target_os = "linux")]
    {
        let mut command = if terminal {
            let mut command = Command::new("xdg-terminal-exec");
            command.arg(format!("--dir={}", path.display()));
            command
        } else {
            let mut command = Command::new("xdg-open");
            command.arg(path);
            command
        };
        command.current_dir(path);
        command
    }
    #[cfg(target_os = "macos")]
    {
        let mut command = Command::new("open");
        if terminal {
            command.args(["-a", "Terminal"]);
        }
        command.arg("--").arg(path).current_dir(path);
        command
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let mut command = Command::new(if terminal { "cmd.exe" } else { "rundll32.exe" });
        if terminal {
            command.arg("/K").creation_flags(0x00000010);
        } else {
            command.arg("url.dll,FileProtocolHandler").arg(path);
        }
        command.current_dir(path);
        command
    }
}

pub(crate) fn open_file(path: &Path) -> std::io::Result<()> {
    let status = launch_command(path, false)
        .current_dir(path.parent().expect("private preview directory"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(std::io::Error::other(status.to_string()))
    }
}

fn launch(path: &Path, terminal: bool) -> Result<(), String> {
    if !local_directory(path) {
        return Err(crate::tr!("Arbeitsverzeichnis existiert lokal nicht.").into());
    }
    let mut command = launch_command(path, terminal);
    // Let Windows create console handles for an interactive terminal.
    // Supplying NUL as stdin would immediately close its shell.
    #[cfg(target_os = "windows")]
    if !terminal {
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
    }
    #[cfg(not(target_os = "windows"))]
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // Debian's registered terminal alternative is an existing desktop mechanism.
    #[cfg(target_os = "linux")]
    if terminal {
        match command.spawn() {
            Ok(mut child) => {
                let status = child.wait().map_err(|error| error.to_string())?;
                return opened(status);
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                command = Command::new("x-terminal-emulator");
                command
                    .current_dir(path)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
            }
            Err(error) => return Err(format!("xdg-terminal-exec: {error}")),
        }
    }
    let status = command
        .status()
        .map_err(|error| format!("{}: {error}", command.get_program().to_string_lossy()))?;
    opened(status)
}

fn opened(status: std::process::ExitStatus) -> Result<(), String> {
    if !status.success() {
        return Err(format!(
            "{}: {status}",
            crate::tr!("Arbeitsverzeichnis konnte nicht geöffnet werden")
        ));
    }
    Ok(())
}

pub(super) fn button(ui: &mut egui::Ui, path: Option<&str>) -> Option<String> {
    let id = ui.id().with("local-worker-directory");
    let state = ui.ctx().data_mut(|data| {
        data.get_temp_mut_or_default::<Arc<Mutex<Probe>>>(id)
            .clone()
    });
    let path = path.map(PathBuf::from);
    let mut probe = state.lock().unwrap();
    if probe.path != path {
        *probe = Probe {
            path: path.clone(),
            ..Default::default()
        };
    }
    if let Some(path) = path.clone().filter(|_| {
        !probe.pending
            && probe
                .checked
                .is_none_or(|at| at.elapsed() >= Duration::from_secs(2))
    }) {
        probe.pending = true;
        let state = state.clone();
        let ctx = ui.ctx().clone();
        std::thread::spawn(move || {
            let exists = local_directory(&path);
            let mut probe = state.lock().unwrap();
            if probe.path.as_ref() == Some(&path) {
                probe.exists = exists;
                probe.pending = false;
                probe.checked = Some(Instant::now());
            }
            ctx.request_repaint();
        });
    }
    let enabled = probe.exists;
    let checking = probe.pending && probe.checked.is_none();
    let check_at = probe.checked.filter(|_| !probe.pending);
    let error = probe.error.take();
    drop(probe);
    let response = control(ui, path.as_deref(), enabled, checking);
    if let Some(at) = check_at.filter(|_| ui.is_rect_visible(response.rect)) {
        ui.ctx()
            .request_repaint_after(Duration::from_secs(2).saturating_sub(at.elapsed()));
    }
    if let Some(terminal) = requested_terminal(ui, &response) {
        let path = path.expect("enabled directory");
        let ctx = ui.ctx().clone();
        std::thread::spawn(move || {
            if let Err(error) = launch(&path, terminal) {
                let mut probe = state.lock().unwrap();
                if probe.path.as_ref() == Some(&path) {
                    probe.error = Some(error);
                }
            }
            ctx.request_repaint();
        });
    }
    error
}

fn requested_terminal(ui: &egui::Ui, response: &egui::Response) -> Option<bool> {
    response
        .clicked()
        .then(|| ui.input(|input| input.modifiers.ctrl))
}

fn control(
    ui: &mut egui::Ui,
    path: Option<&Path>,
    enabled: bool,
    checking: bool,
) -> egui::Response {
    let response = crate::design::flat_icon_button(
        ui,
        egui_phosphor::regular::FOLDER_OPEN,
        crate::tr!("Arbeitsverzeichnis öffnen · Strg+Klick: Terminal"),
        (!enabled).then_some(if checking {
            crate::tr!("Arbeitsverzeichnis wird lokal geprüft.")
        } else {
            crate::tr!("Arbeitsverzeichnis ist lokal nicht verfügbar.")
        }),
    );
    if let Some(path) = path {
        response.clone().on_hover_text(path.display().to_string());
    }
    #[cfg(test)]
    ui.data_mut(|data| {
        data.insert_temp(
            egui::Id::new("test-workspace-button"),
            (response.rect, response.enabled()),
        )
    });
    response
}

#[cfg(test)]
#[path = "../../tests/unit/views/workspace.rs"]
mod tests;
