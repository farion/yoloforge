//! Native, read-only OpenCode observation and dialog-driven Factory management.
mod app;
mod backend;
mod connection_info;
mod conversation;
mod glb_preview;
mod image_viewer;
mod design;
mod diagnostics;
mod render_profile;
mod dialogs;
mod session_interrupt;
mod directs;
mod chat_sync_view;
mod infrastructure;
mod intent_archive;
mod intent_history_view;
mod intent_details_view;
mod scroll_window;
mod skeleton;
mod list_scroll;
mod project_sync_view;
mod ai_providers;
mod tab_activity;
mod statistics;
mod personal_checkout;
mod project_merger_view;
mod project_agents;
mod i18n;
pub(crate) use i18n::tr;
mod local_runners;
mod local_startup;
mod native_dialog;
mod login_path;
mod runner_logs;
mod log_view;
mod model;
mod model_settings;
mod claude_consent;
mod mcp_settings;
mod native;
mod operations;
mod offline;
mod overview;
mod runner_status;
mod patch_view;
mod persistence;
mod project_settings;
mod values_settings;
mod releases;
mod project_logo;
mod skill_settings;
mod factory_skills;
#[cfg(test)]
#[path = "../tests/unit/tests.rs"]
mod tests;
#[cfg(test)]
#[path = "../tests/unit/language_tests.rs"]
mod language_tests;
#[cfg(test)]
#[path = "../tests/unit/status_presentation_tests.rs"]
mod status_presentation_tests;
mod views;
mod view_background;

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
}

fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    if let Some(path) = args.verify_local_runtime {
        return persistence::verify_local_runtime(&path);
    }
    #[cfg(target_os = "macos")]
    login_path::adopt();
    let _local_services = persistence::LocalServicesGuard;
    native::run(args.server.unwrap_or_default(), args.screenshot, args.exit_after_ms)
}
