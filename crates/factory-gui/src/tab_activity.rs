//! Status for open tabs, independent of the currently displayed transcript.
use std::{collections::BTreeMap, time::{Duration, Instant}};

use factory_core::{BootId, CommandId};
use factory_protocol::desktop_reads::TAB_ACTIVITY_CAPABILITY;

use crate::{app::App, model::server_supports};

#[derive(Default)]
pub(crate) struct Read {
    server: Option<(u64, BootId)>,
    roots: Vec<CommandId>,
    request: u64,
    loading: bool,
    polled: Option<Instant>,
    activity: BTreeMap<CommandId, bool>,
}

fn server(app: &App) -> Option<(u64, BootId)> {
    let snapshot = app.snapshot.as_deref()?;
    server_supports(snapshot, TAB_ACTIVITY_CAPABILITY).then_some((app.backend.generation, snapshot.boot_id))
}

pub(crate) fn poll(app: &mut App, ctx: &egui::Context) {
    let server = server(app);
    let mut roots = app.tabs.iter().map(|tab| tab.root).collect::<Vec<_>>();
    roots.sort_unstable();
    roots.dedup();
    let read = &mut app.tab_activity;
    if read.server != server || read.roots != roots {
        if read.server != server { read.activity.clear(); }
        read.activity.retain(|root, _| roots.binary_search(root).is_ok());
        read.server = server;
        read.roots = roots;
        read.request = read.request.wrapping_add(1);
        read.loading = false;
        read.polled = None;
    }
    if server.is_none() || read.roots.is_empty() || !app.online || !app.backend.is_connected() || read.loading { return; }
    let remaining = read.polled.map_or(Duration::ZERO, |t| Duration::from_secs(3).saturating_sub(t.elapsed()));
    if remaining.is_zero() {
        read.request = read.request.wrapping_add(1);
        read.loading = true;
        app.backend.tab_activity(read.roots.clone(), read.request);
    } else {
        ctx.request_repaint_after(remaining);
    }
}

pub(crate) fn receive(app: &mut App, request: u64, activity: BTreeMap<CommandId, bool>) {
    let server = server(app);
    let read = &mut app.tab_activity;
    if read.server.is_none() || read.server != server || read.request != request { return; }
    read.loading = false;
    read.polled = Some(Instant::now());
    read.activity = activity;
}

pub(crate) fn working(app: &App, root: CommandId) -> Option<bool> {
    let read = &app.tab_activity;
    if read.server != server(app) { return None; }
    read.activity.get(&root).map(|working| app.online && *working)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_tab_works_without_its_execution_in_the_current_view() {
        let mut app = crate::tests::fixture();
        let project = app.settings.project.unwrap();
        let first = app.snapshot.as_ref().unwrap().commands[0].id;
        app.open_session(project, first);
        let second = CommandId::new();
        app.push_session_tab(project, second, "Second".into(), None);
        let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.commands.clear();
        snapshot.server_capabilities.push(TAB_ACTIVITY_CAPABILITY.into());
        let ctx = app.backend.context().clone();
        poll(&mut app, &ctx);
        let request = app.tab_activity.request;
        receive(&mut app, request, BTreeMap::from([(first, true), (second, false)]));
        assert!(app.top_tab_status(0).working);
        assert!(!app.top_tab_status(1).working);
        app.active_tab = 1;
        poll(&mut app, &ctx);
        assert!(app.top_tab_status(0).working);
        receive(&mut app, request, BTreeMap::from([(first, false)]));
        assert!(!app.top_tab_status(0).working);
    }
}
