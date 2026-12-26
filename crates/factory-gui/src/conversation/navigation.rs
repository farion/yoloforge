use super::*;
use factory_protocol::subagents::SubagentPage;

#[derive(Clone)]
pub(crate) struct NavigationControls {
    pub root:CommandId,
    pub page:SubagentPage,
    pub selected:Option<String>,
}

#[derive(Clone,Debug)]
pub(crate) enum NavigationAction { Select(Option<String>), Shell(String), More(String) }

pub(crate) fn navigation_key(root:CommandId)->egui::Id {egui::Id::new(("session-navigation",root))}

pub(crate) fn native_status(status:Option<&str>)->(&'static str,Color32,&'static str) {
    use egui_phosphor::regular::*;
    match status {
        Some("working")=>(crate::tr!("Arbeitet"),BLUE,CIRCLE),
        Some("needs_input")=>(crate::tr!("Antwort benötigt"),PURPLE,CHAT_CIRCLE_TEXT),
        Some("succeeded")=>(crate::tr!("Abgeschlossen"),GREEN,CHECK_CIRCLE),
        Some("failed")=>(crate::tr!("Fehlgeschlagen"),RED,WARNING_CIRCLE),
        Some("interrupted")=>(crate::tr!("Unterbrochen"),MUTED,PAUSE_CIRCLE),
        Some("idle")=>(crate::tr!("Bereit"),GREEN,CLOCK),
        Some("removed")=>(crate::tr!("Native Session entfernt"),MUTED,ARCHIVE),
        _=>(crate::tr!("Archiviert"),MUTED,ARCHIVE),
    }
}

pub(crate) fn navigation_controls(ui:&mut egui::Ui,root:CommandId) {
    let Some(state)=ui.ctx().data(|d|d.get_temp::<NavigationControls>(navigation_key(root))) else {return;};
    let mut action=None;
    let selected=state.selected.as_ref().and_then(|id|state.page.entries.iter().find(|s|&s.session_id==id));
    let label=format!("{} {}/{}{}",egui_phosphor::regular::ROBOT,state.page.working,state.page.count,
        selected.map(|s|format!(" · {}",s.title)).unwrap_or_default());
    let button=ui.add_sized([220.0_f32.min(ui.available_width()*0.4),28.0],egui::Button::new(label).truncate());
    button.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::Button,true,crate::tr!("Subagents")));
    #[cfg(test)]
    ui.data_mut(|d|d.insert_temp(navigation_key(root).with("agents"),button.rect));
    let tooltip=selected.map_or_else(||crate::tr!("Subagents").to_owned(),|s|s.title.clone());
    egui::Popup::menu(&button).show(|ui|{
        ui.set_min_width(300.0);
        let main=design::picker_row(ui,crate::tr!("Hauptsession"),state.selected.is_none());
        #[cfg(test)]
        ui.data_mut(|d|d.insert_temp(navigation_key(root).with("main"),main.rect));
        if main.clicked() {
            action=Some(NavigationAction::Select(None));ui.close();
        }
        for child in &state.page.entries {
            let (label,color,glyph)=native_status(child.status.as_deref());
            let title=format!("{} · {label}",child.title);
            let selected=state.selected.as_ref()==Some(&child.session_id);
            let row=if child.status.as_deref()==Some("working") {
                design::navigation_row_with_activity(ui,egui_phosphor::regular::ROBOT,&title,selected,true,color,label)
            }else{
                design::navigation_row_with_status_icon(ui,egui_phosphor::regular::ROBOT,&title,selected,glyph,color,label)
            };
            #[cfg(test)]
            ui.data_mut(|d|d.insert_temp(navigation_key(root).with(&child.session_id),row.rect));
            if row.on_hover_text(&child.title).clicked() {
                action=Some(NavigationAction::Select(Some(child.session_id.clone())));ui.close();
            }
        }
        if let Some(after)=&state.page.next_after {
            if ui.button(crate::tr!("Weitere laden")).clicked(){action=Some(NavigationAction::More(after.clone()));}
        }
    });
    button.on_hover_text(tooltip);
    ui.add_space(12.0);
    let button=ui.button(format!("{} {}",egui_phosphor::regular::TERMINAL_WINDOW,state.page.shells.len()));
    button.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::Button,true,crate::tr!("Shells")));
    #[cfg(test)]
    ui.data_mut(|d|d.insert_temp(navigation_key(root).with("shells"),button.rect));
    egui::Popup::menu(&button).show(|ui|{
        ui.set_min_width(300.0);
        for shell in &state.page.shells {
            let origin=state.page.entries.iter().find(|s|s.session_id==shell.session_id)
                .map(|s|s.title.as_str()).unwrap_or(crate::tr!("Hauptsession"));
            let text=format!("{origin} · {}",shell.command.lines().next().unwrap_or(&shell.command));
            let response=design::picker_row(ui,&text,false).on_hover_text(&shell.command);
            #[cfg(test)]
            ui.data_mut(|d|d.insert_temp(navigation_key(root).with(&shell.id),response.rect));
            if response.clicked(){action=Some(NavigationAction::Shell(shell.id.clone()));ui.close();}
        }
        if state.page.shells.is_empty(){ui.label(crate::tr!("Keine laufenden Shells"));}
    });
    button.on_hover_text(crate::tr!("Shells"));
    if let Some(action)=action {ui.ctx().data_mut(|d|d.insert_temp(navigation_key(root).with("action"),action));}
}
