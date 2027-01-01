//! Native, read-only OpenCode observation and dialog-driven Factory management.
mod ai_providers;
#[cfg(test)]
#[path = "../tests/unit/allocation.rs"]
mod allocation;
mod app;
mod backend;
mod chat_sync_view;
mod connection_info;
mod conversation;
mod design;
mod diagnostics;
mod dialogs;
mod directs;
mod glb_preview;
mod i18n;
mod image_viewer;
mod infrastructure;
mod intent_archive;
mod intent_details_view;
mod intent_history_view;
mod list_scroll;
mod personal_checkout;
mod project_agents;
mod project_merger_view;
mod project_sync_view;
mod render_profile;
mod scroll_window;
mod session_interrupt;
mod skeleton;
mod statistics;
mod tab_activity;
pub(crate) use i18n::tr;
mod claude_consent;
mod factory_skills;
#[cfg(test)]
#[path = "../tests/unit/language_tests.rs"]
mod language_tests;
mod local_runners;
mod local_startup;
mod log_view;
mod login_path;
mod mcp_settings;
mod model;
mod model_settings;
mod native;
mod native_dialog;
mod offline;
mod operations;
mod overview;
mod patch_view;
mod persistence;
mod project_logo;
mod project_settings;
mod releases;
mod runner_logs;
mod runner_status;
mod skill_settings;
#[cfg(test)]
#[path = "../tests/unit/status_presentation_tests.rs"]
mod status_presentation_tests;
#[cfg(test)]
#[path = "../tests/unit/tests.rs"]
mod tests;
mod values_settings;
mod view_background;
mod views;

use clap::Parser;

#[derive(Parser)]
#[command(version, about = "YoloForge Desktop — native Factory interface")]
struct Args {
    #[arg(long)]
    server: Option<String>,
    /// Save this window only, for repeatable visual smoke tests.
    #[arg(long, hide = true)]
    screenshot: Option<std::path::PathBuf>,
    #[arg(long, hide = true)]
    exit_after_ms: Option<u64>,
    #[arg(long, hide = true)]
    verify_local_runtime: Option<std::path::PathBuf>,
    /// Deployment uses the same authenticated restart as the infrastructure view.
    #[arg(long, hide = true)]
    restart_local_runners: bool,
}

fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    if args.restart_local_runners {
        return local_runners::restart_after_update();
    }
    if let Some(path) = args.verify_local_runtime {
        return persistence::verify_local_runtime(&path);
    }
    #[cfg(target_os = "macos")]
    login_path::adopt();
    let _local_services = persistence::LocalServicesGuard;
    native::run(
        args.server.unwrap_or_default(),
        args.screenshot,
        args.exit_after_ms,
    )
}
