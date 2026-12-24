use crate::{
    backend::{ArchiveRead, Backend, Event, Failure, InputAttachment},
    design,
    diagnostics::Severity,
    dialogs::{Dialog, ImagePreview},
    model::*,
    persistence::{PendingWrite, Settings},
};
use egui::{self, Color32, RichText};
use factory_core::*;
use factory_protocol::*;
use serde_json::Value;
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet, VecDeque},
    time::{Duration, Instant},
};

pub const BLUE: Color32 = Color32::from_rgb(54, 139, 231);
pub const GREEN: Color32 = Color32::from_rgb(93, 203, 137);
pub const PURPLE: Color32 = Color32::from_rgb(180, 143, 235);
/// Factory provenance, distinct from purple user interaction.
pub const PETROL: Color32 = Color32::from_rgb(65, 173, 181);
pub const RED: Color32 = Color32::from_rgb(248, 116, 107);
pub const MUTED: Color32 = Color32::from_rgb(173, 180, 192);
pub(crate) const WINDOW_TITLE: &str = "YoloForge";

#[cfg(test)]
mod indexed_context_tests {
    use super::*;

    #[test]
    fn completed_archives_do_not_poll_for_retired_order_repairs() {
        let mut app=crate::tests::fixture();
        let snapshot=app.snapshot.as_ref().unwrap().clone();
        let command=snapshot.commands[0].clone();
        app.view_intent_run(snapshot.tickets[0].id,Some(command.id));
        let tab=&mut app.tabs[0];
        tab.initialized.insert(command.id);
        tab.cursors.insert(command.id,100);
        tab.statuses.insert(command.id,ArchiveStatus {session_id:command.session_id(),revision:1,
            captured_unix_ms:1,final_scan_complete:true});
        tab.next_poll=Instant::now();
        app.poll_tabs();
        assert!(!app.tabs[0].loading.contains_key(&command.id));
    }

    #[test]
    fn native_order_repairs_use_update_cursors_not_content_sequences_or_older_anchor_numbers() {
        let mut app=crate::tests::fixture();
        let snapshot=app.snapshot.as_ref().unwrap().clone();
        let command=snapshot.commands[0].clone();
        app.view_intent_run(snapshot.tickets[0].id,Some(command.id));
        let row=|id:&str,sequence,kind:&str|ArchivedMessage {sequence,sample_revision:1,captured_unix_ms:1,
            message:serde_json::json!({"id":id,"type":kind,"text":id})};
        let receive=|app:&mut App,request,mode,entries,positions,after,before| {
            app.tabs[0].loading.insert(command.id,(request,mode));
            app.backend.emit_for_test(Event::Archive(command.id,request,mode,Ok(Box::new(ArchiveWindow {
                status:None,entries,positions,next_after:after,next_before:before,latest_sequence:after,more_newer:false,order_pending:false,
            }))));
            app.receive();
            assert!(!app.tabs[0].archive_errors.contains_key(&command.id));
        };
        receive(&mut app,1,ArchiveRead::Latest,vec![row("new",1,"user"),row("reply",2,"assistant")],
            BTreeMap::from([(1,1),(2,2)]),100,Some(1));
        // The metadata update references old content, so its body sequence is
        // below the forward cursor. Positions must still be replaced.
        receive(&mut app,2,ArchiveRead::Newer(100),
            vec![row("old",3,"user"),row("new",1,"user"),row("reply",2,"assistant")],
            BTreeMap::from([(3,0),(1,47),(2,49)]),200,None);
        assert_eq!(app.tabs[0].message_positions["new"],47);
        let ordered=crate::conversation::ordered_messages(app.tabs[0].archives[&command.id].iter()
            .map(|entry|(command.id,entry.clone())),false,Some(&app.tabs[0].message_positions));
        assert_eq!(ordered.iter().map(|(_,e)|e.message["id"].as_str().unwrap()).collect::<Vec<_>>(),["old","new","reply"]);
        receive(&mut app,4,ArchiveRead::Older(Some(1)),vec![row("new",1,"user")],
            BTreeMap::from([(1,1)]),150,Some(3));
        assert_eq!(app.tabs[0].message_positions["new"],47,"a delayed page cannot undo a later position observation");
        receive(&mut app,3,ArchiveRead::Older(Some(1)),vec![row("old",3,"user")],
            BTreeMap::from([(3,0)]),300,Some(3));
        assert_eq!(app.tabs[0].cursors[&command.id],200,"older pages must not consume forward updates");
        assert_eq!(app.tabs[0].older_cursors[&command.id],3,"history anchors are identities, not ordered counters");
    }

    #[test]
    fn historical_implementer_keeps_receiving_the_final_native_archive() {
        let mut app = crate::tests::fixture();
        let snapshot = app.snapshot.as_ref().unwrap().clone();
        let command = snapshot.commands[0].clone();
        app.view_intent_run(snapshot.tickets[0].id, Some(command.id));
        app.tabs[0].remember_phases([command.clone()]);
        // The compact poll now contains the Reviewer/Integrator, not this run.
        let compact = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        compact.commands.clear();
        compact.tickets[0].status = TicketState::WaitingAcceptance;
        let tool = |status| serde_json::json!({"id":"native-tool","type":"assistant","content":[
            {"type":"tool","id":"call","name":"shell","state":{"status":status,"input":{"command":"cargo check"}}}
        ]});
        let tab = &mut app.tabs[0];
        tab.initialized.insert(command.id);
        tab.cursors.insert(command.id, 1);
        tab.archives.insert(command.id, vec![std::sync::Arc::new(ArchivedMessage {
            sequence: 1, sample_revision: 1, captured_unix_ms: 1, message: tool("running"),
        })]);
        tab.next_poll = Instant::now();
        app.poll_tabs();
        let (request, mode) = *app.tabs[0].loading.get(&command.id)
            .expect("Historical phases must keep reading until their final archive arrives");
        assert_eq!(mode, ArchiveRead::Newer(1));
        app.backend.emit_for_test(Event::Archive(command.id, request, mode, Ok(Box::new(ArchiveWindow {
            status: Some(ArchiveStatus { session_id: command.session_id(), revision: 2,
                captured_unix_ms: 2, final_scan_complete: true }),
            entries: vec![
                ArchivedMessage { sequence: 2, sample_revision: 2, captured_unix_ms: 2, message: tool("completed") },
                ArchivedMessage { sequence: 3, sample_revision: 2, captured_unix_ms: 2,
                    message: serde_json::json!({"id":"native-idle","type":"idle","outcome":"succeeded"}) },
            ],
            positions: BTreeMap::from([(2, 1), (3, 3)]),order_pending:false,
            next_after: 3, latest_sequence: 3, next_before: None, more_newer: false,
        }))));
        app.receive();
        assert_eq!(app.tabs[0].archives[&command.id][0].message, tool("completed"));
        assert!(crate::conversation::current_turn_ended(&app.tabs[0].archives[&command.id],Some(&app.tabs[0].message_positions)));
        assert_eq!(app.tabs[0].cursors[&command.id], 3);
        app.tabs[0].next_poll = Instant::now();
        app.poll_tabs();
        assert!(!app.tabs[0].loading.contains_key(&command.id), "A fully read final archive needs no polling");
    }

    #[test]
    fn open_intent_follows_continuation_for_both_answer_and_composer() {
        let mut app = crate::tests::fixture();
        let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.questions.clear();
        let source = &mut snapshot.commands[0];
        source.state = CommandState::Succeeded;
        source.agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
        source.agent_progress.as_mut().unwrap().summary = "Previous migration summary".into();
        source.result = Some(CommandOutput::Agent { agent: source.agent_progress.clone().unwrap() });
        let source = source.clone();
        let intent = snapshot.tickets[0].id;
        app.view_intent_run(intent, Some(source.id));
        let ctx = app.backend.context().clone();
        let frame = |app: &mut App| {
            let output = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 1000.0))),
                ..Default::default()
            }, |ctx| app.draw_shell(ctx));
            let mut text = vec![];
            for shape in &output.shapes { crate::tests::shape_text(&shape.shape, &mut text); }
            text
        };
        assert!(frame(&mut app).iter().any(|text| text == "Previous migration summary"));
        let mut next = source.clone();
        next.id = CommandId::new();
        next.created_unix_ms += 1;
        next.state = CommandState::Accepted;
        next.result = None;
        next.agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
        next.agent_progress.as_mut().unwrap().summary = "Working on header widgets".into();
        next.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
            root_command_id: source.session_root(), previous_command_id: source.id,
        });
        std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).commands.push(next.clone());
        app.tabs[0].archives.insert(next.id, vec![std::sync::Arc::new(ArchivedMessage {
            sequence: 10, sample_revision: 1, captured_unix_ms: 10,
            message: serde_json::json!({"id":"next-prompt","type":"user","text":"Continue with header widgets"}),
        })]);
        let text = frame(&mut app);
        assert_eq!(app.tabs[0].selected_execution, Some(next.id));
        assert!(text.iter().any(|text| text == "Continue with header widgets"), "{text:?}");
        assert!(!text.iter().any(|text| text == "Previous migration summary"), "{text:?}");
        assert!(ctx.data(|data| data.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-opencode-working")))
            .expect("The current turn has a composer indicator").1);
        // Reopening must not change which execution supplies the answer/status.
        app.view_intent_run(intent, Some(next.id));
        let reopened = frame(&mut app);
        assert!(!reopened.iter().any(|text| text == "Previous migration summary"));
        // Native history is not hidden: the old answer stays before the new
        // prompt once its archive arrives, rather than becoming a tail fallback.
        app.tabs[0].archives.insert(source.id, vec![std::sync::Arc::new(ArchivedMessage {
            sequence: 1, sample_revision: 1, captured_unix_ms: 1,
            message: serde_json::json!({"id":"previous-answer","type":"assistant","text":"Previous migration summary"}),
        })]);
        let text = frame(&mut app);
        assert_eq!(text.iter().filter(|text| text.as_str() == "Previous migration summary").count(), 1);
        assert!(text.iter().position(|text| text == "Previous migration summary")
            < text.iter().position(|text| text == "Continue with header widgets"));
        let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        let next = snapshot.commands.iter_mut().find(|command| command.id == next.id).unwrap();
        next.state = CommandState::Succeeded;
        next.agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
        next.agent_progress.as_mut().unwrap().summary = "Header widgets implemented".into();
        next.result = Some(CommandOutput::Agent { agent: next.agent_progress.clone().unwrap() });
        let text = frame(&mut app);
        assert!(text.iter().any(|text| text == "Header widgets implemented"), "{text:?}");
        assert_eq!(text.iter().filter(|text| text.as_str() == "Previous migration summary").count(), 1);
        assert!(!ctx.data(|data| data.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-opencode-working")))
            .unwrap().1);
    }

    #[test]
    fn phase_continuation_preserves_attempt_phase_and_scroll_selection() {
        let mut app = crate::tests::fixture();
        let snapshot = app.snapshot.as_ref().unwrap().clone();
        let source = snapshot.commands[0].clone();
        app.view_intent_run(snapshot.tickets[0].id, Some(source.id));
        let mut next = source.clone();
        next.id = CommandId::new();
        next.created_unix_ms += 1;
        next.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
            root_command_id: source.session_root(), previous_command_id: source.id,
        });
        let tab = &mut app.tabs[0];
        tab.follow = false;
        tab.scroll_to_end = false;
        // A newly loaded continuation can exist only in the phase cache.
        tab.remember_phases([next.clone()]);
        tab.follow_phase_continuation(&snapshot);
        assert_eq!(tab.selected_execution, Some(next.id));
        assert!(!tab.follow && !tab.scroll_to_end);
        let mut other = next.clone();
        other.id = CommandId::new();
        other.created_unix_ms += 1;
        other.agent_spec.as_mut().unwrap().continuation = None;
        let mut review = next.clone();
        review.id = CommandId::new();
        review.created_unix_ms += 2;
        review.agent_spec.as_mut().unwrap().role = "reviewer".into();
        tab.remember_phases([other, review]);
        tab.follow_phase_continuation(&snapshot);
        assert_eq!(tab.selected_execution, Some(next.id), "Never jump to another attempt or phase");
        tab.intent = None;
        tab.selected_execution = Some(source.id);
        tab.follow_phase_continuation(&snapshot);
        assert_eq!(tab.selected_execution, Some(source.id), "An explicit session history selection stays pinned");
    }

    #[test]
    fn phase_refresh_updates_the_execution_used_by_the_activity_display() {
        let mut app = crate::tests::fixture();
        let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.questions.clear();
        snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
        let source = snapshot.commands[0].clone();
        let intent = snapshot.tickets[0].clone();
        app.view_intent_run(intent.id, Some(source.id));
        let ctx = app.backend.context().clone();
        let working = |app: &mut App| {
            let _ = ctx.run(egui::RawInput::default(), |ctx| app.draw_shell(ctx));
            ctx.data(|data| data.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-opencode-working")))
                .expect("The session composer must show its activity indicator").1
        };
        assert!(working(&mut app));
        let refresh = |command| Event::IntentPhaseRefresh(intent.id, Ok(Box::new(desktop_reads::IntentContext {
            intent: desktop_reads::IntentRow::from_ticket(&intent), commands: vec![command],
            streams: vec![], questions: vec![], next_before: None, problem: None, runner_offline: false,
            integration: None, review_outcomes: Default::default(),
        })));
        let mut ended = source.clone();
        ended.state = CommandState::Succeeded;
        ended.agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
        std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = TicketState::WaitingAcceptance;
        assert!(working(&mut app), "Acceptance must not merely hide a genuinely active native turn");
        app.backend.emit_for_test(refresh(ended));
        app.receive();
        assert_eq!(viewed_execution(app.snapshot.as_ref().unwrap(), source.session_root(), Some(source.id))
            .unwrap().state, CommandState::Succeeded);
        assert!(!working(&mut app), "The terminal execution must stop the composer animation");
        // A delayed active response must not revive an immutable terminal run.
        app.backend.emit_for_test(refresh(source.clone()));
        app.receive();
        assert_eq!(app.tabs[0].phase_commands[&source.id].state, CommandState::Succeeded);
        assert_eq!(app.snapshot.as_ref().unwrap().commands[0].state, CommandState::Succeeded);
    }

    #[test]
    fn intent_tabs_keep_empty_phases_visible_and_disabled() {
        for draft in [false, true] {
            let mut app = crate::tests::fixture();
            let ticket = app.snapshot.as_ref().unwrap().tickets[0].id;
            let source = app.snapshot.as_ref().unwrap().commands[0].clone();
            app.view_intent(ticket);
            app.tabs[0].phase_commands.clear();
            let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
            snapshot.commands.clear();
            snapshot.tickets[0].execution_command = None;
            snapshot.tickets[0].draft = draft;
            snapshot.tickets[0].status = if draft { TicketState::Draft } else { TicketState::Ready };
            let ctx = app.backend.context().clone();
            let _ = ctx.run(egui::RawInput::default(), |ctx| app.draw_shell(ctx));
            for role in ["Orchestrator", "Discussion", "Implementer", "Reviewer", "Integrator"] {
                let rect = ctx.data(|data| data.get_temp::<egui::Rect>(
                    egui::Id::new(("test-session-role", role)))).expect(role);
                let enabled = ctx.data(|data| data.get_temp::<bool>(
                    egui::Id::new(("test-session-role-enabled", role)))).expect(role);
                assert!(rect.is_positive(), "{role}");
                assert_eq!(enabled, !draft && role == "Orchestrator", "{role}");
            }
            if !draft {
                app.tabs[0].remember_phases([source]);
                let _ = ctx.run(egui::RawInput::default(), |ctx| app.draw_shell(ctx));
                for role in ["Orchestrator", "Discussion", "Implementer", "Reviewer", "Integrator"] {
                    let enabled = ctx.data(|data| data.get_temp::<bool>(
                        egui::Id::new(("test-session-role-enabled", role)))).expect(role);
                    assert_eq!(enabled, matches!(role, "Orchestrator" | "Implementer"), "{role}");
                }
            }
        }
    }

    #[test]
    fn phase_refresh_restores_implementer_tab_and_cache_keeps_each_role() {
        let mut app = crate::tests::fixture();
        let original = app.snapshot.as_ref().unwrap().as_ref().clone();
        let source = original.commands[0].clone();
        let intent = &original.tickets[0];
        app.view_intent(intent.id);
        let mut merger = source.clone();
        merger.id = CommandId::new();
        merger.agent_spec.as_mut().unwrap().role = MERGER_ROLE.into();
        merger.agent_spec.as_mut().unwrap().prompt = format!("{DIRECT_MERGE_PREFIX}{}", source.id);
        app.tabs[0].root = merger.id;
        app.tabs[0].selected_execution = Some(merger.id);
        app.tabs[0].phase_commands.clear();
        app.tabs[0].remember_phases([merger.clone()]);
        std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).commands = vec![merger.clone()];
        app.backend.emit_for_test(Event::IntentPhaseRefresh(intent.id, Ok(Box::new(desktop_reads::IntentContext {
            intent: desktop_reads::IntentRow::from_ticket(intent),
            commands: vec![source.clone(), merger.clone()], streams: original.streams,
            questions: vec![], next_before: None, problem: None, runner_offline: false,
            integration: None, review_outcomes: Default::default(),
        }))));
        app.receive();
        assert!(app.tabs[0].phase_commands.contains_key(&source.id));
        for i in 0..60 {
            let mut turn = merger.clone();
            turn.id = CommandId::new();
            turn.created_unix_ms += i + 1;
            app.tabs[0].remember_phases([turn]);
        }
        assert_eq!(app.tabs[0].phase_commands.len(), 50);
        assert!(app.tabs[0].phase_commands.contains_key(&source.id));
        let ctx = app.backend.context().clone();
        let _ = ctx.run(egui::RawInput::default(), |ctx| app.draw_shell(ctx));
        assert!(ctx.data(|data| data.get_temp::<egui::Rect>(
            egui::Id::new(("test-session-role", "Implementer")))).is_some());
        let snapshot = app.snapshot.as_ref().unwrap().clone();
        app.switch_intent_run(0, &snapshot, intent.id, &source);
        assert_eq!(app.tabs[0].root, source.session_root());
        assert_eq!(app.tabs[0].selected_execution, Some(source.id));
    }

    #[test]
    fn compact_poll_preserves_answer_receipts_and_rejects_stale_question_details() {
        let mut app=crate::tests::fixture();
        let mut compact=app.snapshot.as_ref().unwrap().as_ref().clone();
        let root=compact.commands[0].session_root();
        app.open_session(compact.projects[0].id,root);
        let old=compact.questions[0].clone();
        app.tabs[0].remember_question(&old);
        let mut answered=old.clone();
        answered.state=QuestionState::Answered;
        answered.update_seq.0+=1;
        answered.answer=Some(serde_json::json!({"color":"blue"}));
        // This is the state after a successful answer receipt, before a poll.
        std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).questions[0]=answered.clone();
        compact.questions.clear();
        app.backend.emit_for_test(Event::Snapshot(Ok(compact)));
        app.receive();
        assert_eq!(app.tabs[0].question_details[&old.id],answered);
        app.tabs[0].remember_question(&old);
        assert_eq!(app.tabs[0].question_details[&old.id],answered);
        let rows=crate::conversation::transcript_rows_with_history(vec![],app.snapshot.as_deref(),
            root,None,&app.tabs[0].question_details);
        assert!(rows.iter().any(|row|matches!(row,crate::conversation::TranscriptRow::Question(q)
            if q.id==answered.id && q.answer==answered.answer && q.state==QuestionState::Answered)));
    }

    #[test]
    fn pending_discussion_continuation_opens_existing_history_without_runner_progress() {
        let mut app=crate::tests::fixture();
        let mut context=app.snapshot.as_ref().unwrap().as_ref().clone();
        context.server_capabilities.push(desktop_reads::CAPABILITY.into());
        context.questions.clear();
        let root=context.commands[0].id;
        context.commands[0].state=CommandState::Succeeded;
        let mut pending=context.commands[0].clone();
        pending.id=CommandId::new();
        pending.state=CommandState::Pending;
        pending.created_unix_ms+=1;
        pending.agent_progress=None;
        pending.result=None;
        let spec=pending.agent_spec.as_mut().unwrap();
        spec.read_only=true;
        spec.discussion=true;
        spec.manual_turn=true;
        spec.continuation=Some(SessionContinuation {root_command_id:root,previous_command_id:root});
        spec.prompt="Kann das jetzt umgesetzt werden?".into();
        let pending_id=pending.id;
        context.commands.push(pending);
        let intent=&mut context.tickets[0];
        intent.status=TicketState::DiscussionPreparing;
        intent.execution_command=Some(pending_id);
        let id=intent.id;
        let mut list=context.clone();
        list.commands.retain(|c|c.id==pending_id);
        app.snapshot=Some(std::sync::Arc::new(list));
        app.view_intent(id);
        app.backend.emit_for_test(Event::IntentContext(id,Ok(desktop_reads::IntentContext {
            review_outcomes: Default::default(),
            integration:None,
            intent:desktop_reads::IntentRow::from_ticket(&context.tickets[0]),commands:context.commands,
            streams:context.streams,questions:vec![],next_before:None, problem:None, runner_offline:false,
        })));
        app.receive();
        assert_eq!(app.tabs.len(),1);
        let tab=&app.tabs[0];
        assert_eq!(tab.root,root,"A queued continuation must not open an empty Intent placeholder");
        assert!(!tab.awaiting_session);
        assert_eq!(tab.selected_execution,Some(pending_id));
        assert_eq!(tab.archive_sources(app.snapshot.as_ref().unwrap()),vec![root]);
        app.poll_tabs();
        let (request,mode)=app.tabs[0].loading[&root];
        assert_eq!(mode,ArchiveRead::Latest);
        app.backend.emit_for_test(Event::Archive(root,request,mode,Ok(Box::new(ArchiveWindow {
            status:None,
            entries:vec![ArchivedMessage {sequence:40,sample_revision:1,captured_unix_ms:1,
                message:serde_json::json!({"id":"previous-answer","type":"assistant","text":"Bisherige Diskussion"})}],
            positions:BTreeMap::from([(40,40)]),next_after:40,next_before:Some(40),
            latest_sequence:40,more_newer:false,order_pending:false,
        }))));
        app.receive();
        assert_eq!(app.tabs[0].archives[&root].len(),1);
        assert_eq!(app.tabs[0].older_archive(app.snapshot.as_ref().unwrap()),Some((root,Some(40))));
        let ctx=app.backend.context().clone();
        for size in [egui::vec2(820.0,560.0),egui::vec2(1440.0,1000.0)] {
            let mut text=Vec::new();
            for _ in 0..3 {
                let output=ctx.run(egui::RawInput {
                    screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,size)),
                    ..Default::default()
                },|ctx|app.draw_shell(ctx));
                text.clear();
                for shape in output.shapes {crate::tests::shape_text(&shape.shape,&mut text);}
            }
            assert!(text.iter().any(|line|line.contains("Bisherige Diskussion")),
                "The existing discussion must actually be visible at {size:?}");
        }
        assert!(app.settings.pending.is_empty(),"Reading history must not replay or approve the prompt");
        let snapshot=app.snapshot.as_ref().unwrap();
        let queued=snapshot.commands.iter().find(|c|c.id==pending_id).unwrap();
        assert_eq!(queued.state,CommandState::Pending);
        assert!(queued.agent_spec.as_ref().is_some_and(|s|s.discussion&&s.read_only));
    }

    #[test]
    fn indexed_intent_opens_only_after_targeted_context_and_survives_small_state_updates() {
        let mut app=crate::tests::fixture();
        let original=app.snapshot.as_ref().unwrap().as_ref().clone();
        let id=original.tickets[0].id;
        let root=original.commands[0].session_root();
        let mut list=original.clone();
        list.server_capabilities.push(desktop_reads::CAPABILITY.into());
        list.payloads_deferred=true;
        list.tickets[0].description="Only a list preview".into();
        list.commands.clear();list.streams.clear();list.questions.clear();
        app.tabs.clear();app.active_tab=0;
        app.snapshot=Some(std::sync::Arc::new(list.clone()));
        app.view_intent(id);
        assert_eq!(app.opening_indexed_intent,Some((id,None,false)));
        assert!(app.tabs.is_empty(),"A list row must not be mistaken for loaded details");
        app.backend.emit_for_test(Event::IntentContext(id,Ok(desktop_reads::IntentContext {
            review_outcomes: Default::default(),
            integration:None,
            intent:desktop_reads::IntentRow::from_ticket(&original.tickets[0]),commands:original.commands,
            streams:original.streams,questions:original.questions,next_before:Some(100), problem:None, runner_offline:false,
        })));
        app.receive();
        assert_eq!(app.tabs.len(),1);
        assert_eq!(app.tabs[0].intent,Some(id));
        assert_eq!(app.tabs[0].root,root);
        assert_eq!(app.intent_context_next.get(&id),Some(&100));
        list.tickets.clear();
        app.backend.emit_for_test(Event::Snapshot(Ok(list)));
        app.receive();
        let snapshot=app.snapshot.as_ref().unwrap();
        assert!(snapshot.tickets.iter().any(|ticket|ticket.id==id));
        assert!(snapshot.commands.iter().any(|command|command.session_root()==root));
    }

    #[test]
    fn acceptance_intent_opens_from_overview_when_phase_context_fails() {
        let mut app = crate::tests::fixture();
        app.settings.page = Page::Overview;
        app.factory_flow.motion = false;
        let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.server_capabilities.push(desktop_reads::CAPABILITY.into());
        snapshot.payloads_deferred = true;
        snapshot.tickets[0].status = TicketState::WaitingAcceptance;
        snapshot.commands[0].state = CommandState::Succeeded;
        snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
        snapshot.questions.clear();
        let id = snapshot.tickets[0].id;
        let root = snapshot.commands[0].session_root();

        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1340.0, 900.0))),
            events,
            ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        for _ in 0..3 { draw(&mut app, vec![]); }
        let card = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-flow-task", id)))).unwrap();
        draw(&mut app, crate::tests::click_events(card.center()));
        assert_eq!(app.opening_indexed_intent, Some((id, None, false)));
        app.backend.emit_for_test(Event::IntentContext(id, Err("Request timed out".into())));
        app.receive();

        assert_eq!(app.active_tab, 1);
        assert_eq!(app.tabs[0].intent, Some(id));
        assert_eq!(app.tabs[0].root, root);
        assert!(!app.tabs[0].awaiting_session);
        assert!(app.opening_indexed_intent.is_none());
        assert!(!app.indexed_contexts.contains(&id), "A partial view must not prevent a retry");
        app.poll_tabs();
        assert_eq!(app.tabs[0].loading[&root].1, ArchiveRead::Latest);
    }

    #[test]
    fn failed_intent_context_does_not_open_a_different_explicit_execution() {
        let mut app = crate::tests::fixture();
        let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.server_capabilities.push(desktop_reads::CAPABILITY.into());
        let id = snapshot.tickets[0].id;

        app.view_intent_run(id, Some(CommandId::new()));
        app.backend.emit_for_test(Event::IntentContext(id, Err("Request timed out".into())));
        app.receive();

        assert!(app.tabs.is_empty());
        assert!(app.opening_indexed_intent.is_none());
    }

    #[test]
    fn completed_reviewer_from_compact_poll_remains_selectable_in_opencode() {
        let mut app = crate::tests::fixture();
        let original = app.snapshot.as_deref().unwrap().clone();
        let intent = &original.tickets[0];
        let implementation = &original.commands[0];
        let mut compact = original.clone();
        compact.questions.clear();
        compact.server_capabilities.push(desktop_reads::CAPABILITY.into());
        app.snapshot = Some(std::sync::Arc::new(compact.clone()));
        app.view_intent_run(intent.id, Some(implementation.id));
        app.backend.emit_for_test(Event::IntentContext(intent.id, Ok(desktop_reads::IntentContext {
            review_outcomes: Default::default(),
            integration:None,
            intent: desktop_reads::IntentRow::from_ticket(intent), commands: compact.commands.clone(),
            streams: compact.streams.clone(), questions: vec![], next_before: None, problem:None, runner_offline:false,
        })));
        app.receive();
        assert_eq!(app.tabs[app.active_tab - 1].selected_execution, Some(implementation.id));

        let mut review = implementation.clone();
        review.id = CommandId::new();
        review.created_unix_ms += 1;
        review.state = CommandState::Succeeded;
        review.agent_progress = None;
        let mut controller = original.streams.iter().find(|s| s.id == implementation.stream_id).unwrap().clone();
        controller.id = StreamId::new();
        controller.ticket_ids.clear();
        review.stream_id = controller.id;
        let spec = review.agent_spec.as_mut().unwrap();
        spec.role = "reviewer".into();
        spec.read_only = true;
        spec.review_of = Some(intent.id);
        spec.review_source = Some(implementation.id);
        let mut with_review = compact.clone();
        with_review.streams.push(controller);
        with_review.commands.push(review.clone());
        app.backend.emit_for_test(Event::Snapshot(Ok(with_review)));
        app.receive();
        app.backend.emit_for_test(Event::Snapshot(Ok(compact)));
        app.receive();

        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(820.0, 560.0))),
            events, ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let _ = draw(&mut app, vec![]);
        let mut text = Vec::new();
        for shape in draw(&mut app, vec![]).shapes { crate::tests::shape_text(&shape.shape, &mut text); }
        assert!(text.iter().any(|line| line == "Reviewer"));
        let rect = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-session-role", "Reviewer")))).unwrap();
        let _ = draw(&mut app, crate::tests::click_events(rect.center()));
        assert_eq!(app.tabs.len(), 1);
        let tab = &app.tabs[app.active_tab - 1];
        assert_eq!(tab.intent, Some(intent.id));
        assert_eq!(tab.root, review.session_root());
        // The Reviewer phase opens its whole session, so follow-up reviews
        // are visible instead of filtering the transcript to a single turn.
        assert_eq!(tab.selected_execution, None);
    }

    #[test]
    fn indexed_list_preview_without_attachments_still_requires_full_intent_read() {
        let mut app=crate::tests::fixture();
        let snapshot=std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.server_capabilities.push(desktop_reads::CAPABILITY.into());
        snapshot.payloads_deferred=true;
        let ticket=snapshot.tickets[0].clone();
        assert!(app.task_data(&ticket).is_none());
        assert!(app.task_loading.contains_key(&ticket.id));
        assert!(!app.task_payloads.contains_key(&ticket.id));
    }
}

fn session_prompt_target(request: &PendingWrite) -> Option<(CommandId, bool)> {
    if request.method != "POST" { return None; }
    let (path, direct) = if let Some(path) = request.path.strip_prefix("/v1/commands/") {
        (path, false)
    } else {
        (request.path.strip_prefix("/v1/directs/")?, true)
    };
    let (id, action) = path.split_once('/')?;
    if !(if direct {matches!(action,"prompt"|"idle/prompt")}
        else {matches!(action,"prompt"|"queued-prompt"|"manual-prompt"|"idle/manual-prompt")}) {
        return None;
    }
    Some((id.parse().ok()?, direct))
}

fn completed_prompt_target(request: &PendingWrite) -> Option<(TicketId, bool)> {
    let (id, action) = request.path.strip_prefix("/v1/tasks/")?.split_once('/')?;
    let implementation = match action { "implementation-prompt" => true, "discussion-prompt" => false, _ => return None };
    Some((id.parse().ok()?, implementation))
}

fn prompt_targets_root(request: &PendingWrite, tab: &SessionTab, root: CommandId) -> bool {
    session_prompt_target(request).is_some_and(|(target, direct)| {
        if direct { tab.direct_id == Some(target) } else { root == target }
    }) || completed_prompt_target(request).is_some_and(|(id, _)| tab.intent == Some(id))
        || request.method=="POST" && tab.intent.is_some_and(|id|request.path==format!("/v1/tasks/{id}/inputs"))
}
pub const AMBER: Color32 = Color32::from_rgb(244, 190, 84);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ToastKind { Info, Success, Warning, Action, Error }

impl ToastKind {
    fn severity(self) -> Severity {
        match self {
            Self::Info | Self::Success => Severity::Info,
            Self::Warning | Self::Action => Severity::Warn,
            Self::Error => Severity::Error,
        }
    }

    fn color(self) -> Color32 {
        match self {
            Self::Info => BLUE,
            Self::Success => GREEN,
            Self::Warning => AMBER,
            Self::Action => PURPLE,
            Self::Error => RED,
        }
    }
}

#[derive(Debug)]
pub(crate) struct Toast(pub String, pub Instant, pub ToastKind, pub Option<(Option<ProjectLogo>, String)>, RequestId);

impl Toast {
    fn new(message: String, kind: ToastKind, logo: Option<(Option<ProjectLogo>, String)>) -> Self {
        Self(message, Instant::now(), kind, logo, RequestId::new())
    }
}

pub struct SessionTab {
    pub(crate) merger: bool,
    pub(crate) merger_draft: String,
    pub(crate) merger_prompt_request: Option<u64>,
    pub(crate) merger_sent_prompt: Option<String>,
    pub(crate) merger_poll: Instant,
    pub(crate) merger_reading: bool,
    pub(crate) merger_read_error: Option<String>,
    pub(crate) merger_blocker: Option<String>,
    pub(crate) merger_preparing: bool,
    pub(crate) merger_git: Vec<std::sync::Arc<factory_protocol::project_sync::MergerGitOperation>>,
    pub(crate) merger_events: Vec<std::sync::Arc<factory_protocol::project_sync::MergerIntegrationEvent>>,
    pub(crate) merger_handoffs: Vec<factory_protocol::project_checks::Handoff>,
    pub(crate) merger_validations: Vec<std::sync::Arc<factory_protocol::project_checks::Run>>,
    pub(crate) merger_integration: Option<factory_protocol::project_sync::MergerIntegrationProgress>,
    pub(crate) merger_tasks: Vec<factory_protocol::project_sync::MergerTask>,
    pub(crate) merger_git_before: Option<u64>,
    pub(crate) merger_tasks_before: Option<u64>,
    pub(crate) merger_tasks_next: Option<u64>,
    pub(crate) merger_cleared_through_ms: Option<u64>,
    pub(crate) merger_git_next: Option<u64>,
    pub intent: Option<TicketId>,
    pub(crate) phase_log: Option<&'static str>,
    // A settled None inside the load means this Factory lacks the Settings route.
    pub(crate) intent_settings: crate::model_settings::Load<Option<factory_protocol::IntentSettings>>,
    pub(crate) intent_history: crate::intent_history_view::State,
    pub(crate) sidebar_visible: bool,
    pub awaiting_session: bool,
    pub(crate) implementation_after: Option<Revision>,
    pub(crate) discussion_after: Option<Revision>,
    pub(crate) phase_commands: BTreeMap<CommandId,RunnerCommand>,
    pub direct_id: Option<CommandId>,
    pub direct_options: crate::directs::Options,
    pub(crate) scroll_to_end: bool,
    pub selected_execution: Option<CommandId>,
    pub initialized: BTreeSet<CommandId>,
    pub message_positions: BTreeMap<String, u64>,
    pub position_observed_at: BTreeMap<String,u64>,
    pub root: CommandId,
    pub project: ProjectId,
    pub title: String,
    intent_caption: Option<String>,
    pub archives: BTreeMap<CommandId, Vec<std::sync::Arc<ArchivedMessage>>>,
    pub(crate) execution_details: BTreeMap<CommandId, RunnerCommand>,
    pub(crate) question_details: BTreeMap<QuestionId, Question>,
    pub(crate) question_details_failed: bool,
    pub(crate) question_details_loading: BTreeSet<QuestionId>,
    execution_details_loading: BTreeSet<CommandId>,
    pub cursors: BTreeMap<CommandId, u64>,
    pub(crate) older_cursors: BTreeMap<CommandId, u64>,
    older_requested: bool,
    pub(crate) history_prepended: bool,
    pub statuses: BTreeMap<CommandId, ArchiveStatus>,
    pub loading: BTreeMap<CommandId, (u64, ArchiveRead)>,
    pub(crate) archive_errors: BTreeMap<CommandId, String>,
    pub follow: bool,
    pub show_versions: bool,
    pub next_poll: Instant,
    archive_poll_offset: usize,
}

impl SessionTab {
    pub(crate) fn follow_phase_continuation(&mut self, snapshot: &Snapshot) {
        if self.intent.is_none() || self.phase_log.is_some() { return; }
        let Some(selected) = self.selected_execution else { return; };
        let commands = || snapshot.commands.iter().chain(self.phase_commands.values());
        let Some(current) = commands().find(|command| command.id == selected) else { return; };
        let stage = intent_run_stage(current);
        if !matches!(stage, "Implementer" | "Discussion" | "Reviewer") { return; }
        // Phase attempts are conversations, not individual turns. Their tabs
        // already display the latest turn per root; the result and composer
        // must use that same execution without resetting the viewport.
        if let Some(latest) = commands().filter(|command| command.kind == CommandKind::RunAgent
            && command.session_root() == self.root && intent_run_stage(command) == stage)
            .max_by_key(|command| (command.created_unix_ms, command.id)) {
            self.selected_execution = Some(latest.id);
        }
    }

    fn remember_phases(&mut self,commands: impl IntoIterator<Item=RunnerCommand>) {
        for mut command in commands {
            if let Some(current)=self.intent_history.commands.get(&command.id) {
                if matches!(current.state,CommandState::Succeeded|CommandState::Failed)
                    && matches!(command.state,CommandState::Pending|CommandState::Accepted) {
                    command=current.clone();
                } else if command.state==current.state && command.result.is_none() {
                    // Phase pages contain headers, not the full execution output.
                    command.result=current.result.clone();
                }
            }
            self.intent_history.commands.insert(command.id,command.clone());
            if command.kind==CommandKind::RunAgent {
                self.phase_commands.insert(command.id,command);
            }
        }
        while self.phase_commands.len()>50 {
            // Keep at least one run per phase, even when a long-lived Integrator
            // has more turns than the history cache can hold.
            let replaceable = |c: &&RunnerCommand| self.phase_commands.values().any(|other|
                other.id != c.id && intent_run_stage(other) == intent_run_stage(c));
            let oldest=self.phase_commands.values().filter(replaceable).filter(|c|c.session_root()!=self.root)
                .min_by_key(|c|(c.created_unix_ms,c.id)).map(|c|c.id)
                .or_else(||self.phase_commands.values().filter(replaceable).filter(|c|Some(c.id)!=self.selected_execution)
                    .min_by_key(|c|(c.created_unix_ms,c.id)).map(|c|c.id));
            let Some(id)=oldest else {break;};
            self.phase_commands.remove(&id);
        }
    }

    pub(crate) fn showing_intent_integrator(&self, snapshot: Option<&Snapshot>) -> bool {
        if self.intent.is_none() { return false; }
        if let Some(role) = self.phase_log { return role == "integrator"; }
        let id = self.selected_execution.unwrap_or(self.root);
        self.phase_commands.get(&id).or_else(|| snapshot?.commands.iter().find(|c| c.id == id))
            .is_some_and(|c| matches!(intent_run_stage(c), "Integrator" | "Git Merge"))
    }

    // The project Integrator can reuse a session across Intents. Ownership
    // comes from the Intent's runs, not from a shared OpenCode session root.
    pub(crate) fn intent_integrator_runs<'a>(&'a self, snapshot: Option<&'a Snapshot>) -> Vec<&'a RunnerCommand> {
        let mut runs = self.intent.zip(snapshot).and_then(|(id, s)|
            s.tickets.iter().find(|t| t.id == id).map(|t| intent_runs(s, t))).unwrap_or_default();
        for command in self.phase_commands.values() {
            if !runs.iter().any(|c| c.id == command.id) { runs.push(command); }
        }
        for command in snapshot.into_iter().flat_map(|s|&s.commands).filter(|command|
            self.merger_tasks.iter().any(|task|task.commands.contains(&command.id))) {
            if !runs.iter().any(|c|c.id==command.id) {runs.push(command);}
        }
        if !self.merger_tasks.is_empty() {
            runs.retain(|command|self.merger_tasks.iter().any(|task|task.commands.contains(&command.id)));
        }
        runs.retain(|c| matches!(intent_run_stage(c), "Integrator" | "Git Merge"));
        runs.sort_by_key(|c| (c.created_unix_ms, c.id));
        runs
    }

    pub(crate) fn archive_in_phase(&self,snapshot: Option<&Snapshot>,id: CommandId) -> bool {
        if self.intent.is_some() && snapshot.is_some_and(|s|server_supports(s,factory_protocol::intent_history::CAPABILITY)) {
            return self.intent_history.commands.contains_key(&id);
        }
        if self.showing_intent_integrator(snapshot) {
            return self.intent_integrator_runs(snapshot).iter().any(|run| run.id == id);
        }
        id==self.root || snapshot.into_iter().flat_map(|s|&s.commands).chain(self.phase_commands.values())
            .any(|command|command.id==id&&command.session_root()==self.root)
    }

    fn remember_question(&mut self,question: &Question) {
        if question_metadata_only(question) || self.question_details.get(&question.id)
            .is_some_and(|old|old.update_seq.0>question.update_seq.0) {return;}
        let mut question=question.clone();
        question.observed_unix_ms=question.observed_unix_ms.or_else(||self.question_details.get(&question.id)?.observed_unix_ms);
        let id=question.id;
        self.question_details.insert(id,question);
        if self.question_details.len()>64 {
            let oldest=self.question_details.values().filter(|q|q.id!=id&&!question_blocks_prompt(q))
                .min_by_key(|q|(q.update_seq.0,q.id)).map(|q|q.id);
            if let Some(id)=oldest {self.question_details.remove(&id);}
        }
    }

    pub(crate) fn title_intent<'a>(&self, snapshot: &'a Snapshot) -> Option<&'a Ticket> {
        let tickets = || snapshot.tickets.iter().filter(|ticket| ticket.project_id == self.project);
        // A tab opened from an Intent keeps that context even when several
        // Intents have run in the same OpenCode session.
        if let Some(id) = self.intent {
            return tickets().find(|ticket| ticket.id == id);
        }
        {
            let commands = || snapshot.commands.iter().filter(|command|
                command.kind == CommandKind::RunAgent && command.session_root() == self.root);
            let command = self.selected_execution.and_then(|id| commands().find(|command| command.id == id))
                .or_else(|| commands().next())?;
            merger_ticket(snapshot, command)
                .or_else(|| tickets().filter(|ticket|
                    snapshot.intent_routing_commands.get(&ticket.id) == Some(&command.id))
                    .max_by_key(|ticket| (ticket.created_unix_ms, ticket.id)))
                .or_else(|| session_last_task(snapshot, command))
                .filter(|ticket| ticket.project_id == self.project)
        }
    }

    fn intent_title(&self, snapshot: &Snapshot) -> Option<String> {
        let ticket = self.title_intent(snapshot)?;
        let title = task_intent_text(ticket);
        Some(if ticket.key.is_empty() { title } else { format!("{}: {title}", ticket.key) })
    }

    pub(crate) fn display_title(&self, snapshot: Option<&Snapshot>) -> Cow<'_, str> {
        if self.merger {return Cow::Borrowed(&self.title);}
        if let Some(id) = self.direct_id {
            return snapshot.and_then(|s| s.directs.iter().find(|direct| direct.id == id)
                .map(|direct| Cow::Owned(crate::directs::title(s, direct))))
                .unwrap_or(Cow::Borrowed(&self.title));
        }
        snapshot.and_then(|snapshot| self.intent_title(snapshot))
            .map_or_else(|| Cow::Borrowed(self.intent_caption.as_deref().unwrap_or(&self.title)), Cow::Owned)
    }

    fn archive_sources(&self, snapshot: &Snapshot) -> Vec<CommandId> {
        if self.intent.is_some() && server_supports(snapshot,factory_protocol::intent_history::CAPABILITY) {
            let mut commands=self.intent_history.commands.values().filter(|c|c.kind==CommandKind::RunAgent && c.state!=CommandState::Pending).collect::<Vec<_>>();
            commands.sort_by_key(|c|std::cmp::Reverse((c.created_unix_ms,c.id)));
            return commands.into_iter().map(|c|c.id).collect();
        }
        if self.showing_intent_integrator(Some(snapshot)) {
            return self.intent_integrator_runs(Some(snapshot)).into_iter().rev()
                .filter(|c| c.state != CommandState::Pending).map(|c| c.id).collect();
        }
        // Historical phases can disappear from the compact snapshot before
        // their final native archive has reached this tab. Keep their sources
        // alive independently of that snapshot's current phase.
        let mut sources = self.phase_commands.iter().map(|(id, c)| (*id, c)).collect::<BTreeMap<_, _>>();
        sources.extend(snapshot.commands.iter().map(|c| (c.id, c)));
        let mut commands = sources.into_values().filter(|c|
            c.kind == CommandKind::RunAgent && c.session_root() == self.root
                && c.state != CommandState::Pending).collect::<Vec<_>>();
        commands.sort_by_key(|c| std::cmp::Reverse((c.created_unix_ms, c.id)));
        commands.into_iter().map(|c| c.id).collect()
    }

    pub(crate) fn older_archive(&self, snapshot: &Snapshot) -> Option<(CommandId, Option<u64>)> {
        let sources = self.archive_sources(snapshot);
        if self.intent.is_some() && server_supports(snapshot,factory_protocol::intent_history::CAPABILITY) {
            let oldest=sources.iter().rposition(|id|self.initialized.contains(id))?;
            if let Some(before)=self.older_cursors.get(&sources[oldest]) {return Some((sources[oldest],Some(*before)));}
            return sources.get(oldest+1).map(|id|(*id,None));
        }
        if !sources.first().is_some_and(|id| self.initialized.contains(id)) { return None; }
        sources.into_iter().find_map(|id| {
            if let Some(&cursor) = self.older_cursors.get(&id) { Some((id, Some(cursor))) }
            else if !self.initialized.contains(&id) { Some((id, None)) }
            else { None }
        })
    }

    pub(crate) fn loading_older(&self) -> bool {
        self.older_requested || self.loading.values().any(|(_, mode)| matches!(mode, ArchiveRead::Older(_)))
    }

    fn start_requested_older(&mut self, snapshot: &Snapshot, backend: &Backend, next_request: &mut u64) {
        if !self.older_requested { return; }
        let Some((id, before)) = self.older_archive(snapshot) else {
            self.older_requested = false;
            return;
        };
        // Let the background read finish before reading the other end of the same archive.
        if self.loading.contains_key(&id) { return; }
        self.older_requested = false;
        let request = *next_request;
        *next_request += 1;
        let mode = ArchiveRead::Older(before);
        self.loading.insert(id, (request, mode));
        self.follow = false;
        backend.archive(id, mode, request, self.show_versions);
    }

    pub(crate) fn has_question(&self, snapshot: &Snapshot, question: &Question) -> bool {
        if self.intent.is_some() && server_supports(snapshot,factory_protocol::intent_history::CAPABILITY) {
            return self.intent_history.commands.contains_key(&question.command_id);
        }
        if self.showing_intent_integrator(Some(snapshot)) {
            return self.archive_in_phase(Some(snapshot), question.command_id);
        }
        snapshot.commands.iter().any(|c| c.id == question.command_id && c.session_root() == self.root)
            || self.direct_id.is_some_and(|id| snapshot.directs.iter().any(|direct|
                direct.id == id && direct.current_command_id == Some(question.command_id)))
    }

    pub(crate) fn select_intent(&mut self, intent: TicketId, execution: Option<CommandId>) {
        if self.intent.is_some_and(|id| id != intent) {
            self.intent_caption = None;
            self.phase_commands.clear();
            self.intent_history=Default::default();
        }
        if self.intent != Some(intent) || self.selected_execution != execution {
            self.intent = Some(intent);
            self.selected_execution = execution;
            self.follow = true;
            self.next_poll = Instant::now();
        }
    }
}

pub struct App {
    /// Native project selection is a request to the window manager, not navigation.
    pub(crate) project_window_request: Option<ProjectId>,
    pub(crate) native_project_windows: bool,
    pub(crate) statistics: crate::statistics::State,
    pub(crate) agents: crate::project_agents::View,
    pub(crate) releases: crate::releases::State,
    pub session_prompts: BTreeMap<CommandId, Box<crate::dialogs::TaskDialog>>,
    pub(crate) last_chat: Option<(String, directs::Direct, bool)>,
    pub(crate) chat_creation: Option<(u64, usize, Page)>,
    pub(crate) session_attachment_target: Option<(CommandId, RequestId)>,
    pub(crate) question_attachment_target: Option<(CommandId, QuestionId)>,
    pub(crate) queued_session_prompts: BTreeMap<(CommandId, u64), (Option<TicketId>, Option<CommandId>, crate::conversation::SubmittedPrompt)>,
    reported_session_failures: BTreeSet<CommandId>,
    pub confirmed_session_prompts: BTreeMap<RequestId, Ticket>,
    pub local_runners: Vec<crate::local_runners::LocalRunner>,
    pub(crate) local_startup: Option<crate::local_startup::Progress>,
    pub(crate) sync_details: crate::project_sync_view::Details,
    pub(crate) sync_status: crate::project_sync_view::StatusRead,
    pub(crate) ai_providers: crate::ai_providers::State,
    pub(crate) tab_activity: crate::tab_activity::Read,
    pub(crate) local_copy_status: BTreeMap<ProjectId, factory_protocol::project_sync::TargetReport>,
    local_copy_error_toasts: BTreeMap<ProjectId, RequestId>,
    pub(crate) header_presence: Option<crate::connection_info::HeaderPresence>,
    pub(crate) local_copy_picker: Option<(String, ProjectId)>,
    local_copy_generation: u64,
    pub local_runners_busy: bool,
    pub(crate) restarting_runner: Option<RunnerId>,
    pub(crate) restoring_local_runners: bool,
    pub action_errors: Vec<(u64, String)>,
    pub(crate) restore_local_runners_at: Option<Instant>,
    pub factory_flow: crate::overview::FlowState,
    pub markdown_cache: egui_commonmark::CommonMarkCache,
    pub task_payloads: BTreeMap<TicketId, std::sync::Arc<Ticket>>,
    pub(crate) intent_archive: crate::intent_archive::Archive,
    pub(crate) intent_archive_refs: BTreeSet<TicketId>,
    pub(crate) desktop_window: Option<(factory_protocol::desktop_reads::ViewQuery, Option<factory_protocol::desktop_reads::PageCursor>,
        Option<u64>, Vec<factory_protocol::desktop_reads::IntentCounts>, Option<factory_protocol::desktop_reads::PageCursor>)>,
    pub(crate) desktop_attachments: BTreeMap<TicketId,usize>,
    pub(crate) navigation_counts: Option<desktop_reads::NavigationCounts>,
    pub(crate) project_picker: std::collections::BTreeMap<ProjectId, desktop_reads::ProjectPickerEntry>,
    pub(crate) activity_counts: Option<desktop_reads::ActivityCounts>,
    pub(crate) direct_counts: Option<desktop_reads::ActivityCounts>,
    pub(crate) desktop_cached_pages: usize,
    pub(crate) desktop_pages: Vec<crate::scroll_window::PageView>,
    indexed_contexts: BTreeSet<TicketId>,
    pub(crate) offline_restart_revisions: BTreeMap<TicketId, Revision>,
    pub(crate) intent_context_next: BTreeMap<TicketId,u64>,
    pub(crate) intent_context_pending: BTreeSet<TicketId>,
    pub(crate) intent_integrations: BTreeMap<TicketId, std::sync::Arc<desktop_reads::IntentIntegration>>,
    pub(crate) intent_review_outcomes: BTreeMap<TicketId, BTreeMap<CommandId, desktop_reads::ReviewOutcome>>,
    intent_phase_poll: Option<(TicketId,Revision,Instant)>,
    opening_indexed_intent: Option<(TicketId, Option<CommandId>, bool)>,
    pub(crate) session_context_next: BTreeMap<CommandId,u64>,
    pub(crate) session_context_loading: BTreeSet<CommandId>,
    pub(crate) session_context_errors: BTreeMap<CommandId, String>,
    pub(crate) session_context_loaded: BTreeSet<CommandId>,
    pub(crate) opening_archived_intent: Option<(u64, TicketId, ProjectId, u64)>,
    pub task_loading: BTreeMap<TicketId, u64>,
    pub task_errors: BTreeMap<TicketId, (Revision, String)>,
    lists: BTreeMap<String, CachedList>,
    view_states: BTreeMap<(Option<ProjectId>, Page), ViewState>,
    pub backend: Backend,
    pub settings: Settings,
    pub server: String,
    pending_credential: Option<ConnectionCredential>,
    pub(crate) server_peer: Option<std::net::IpAddr>,
    pub(crate) internet_tunnel_endpoint: Option<String>,
    pub snapshot: Option<std::sync::Arc<Snapshot>>,
    pub online: bool,
    pub(crate) connecting: bool,
    pub access: Option<AccessView>,
    pub updated: Option<Instant>,
    pub error: Option<String>,
    pub instances: Vec<OpenCodeInstance>,
    pub clients: Vec<ClientPresence>,
    pub client_error: Option<String>,
    pub instance_error: Option<String>,
    pub notifications: Vec<Notification>,
    pub(crate) unread_notifications: Vec<Notification>,
    pub(crate) unread_notifications_before: Option<u64>,
    pub(crate) unread_notifications_loading: bool,
    pub(crate) show_unread_notifications: bool,
    pub notification_error: Option<String>,
    pub unread: u64,
    pub notification_before: Option<u64>,
    pub notifications_initialized: bool,
    pub latest_notification: u64,
    pub events: crate::log_view::Events,
    pub event_cursor: u64,
    confirmed_intent_deletions: BTreeSet<TicketId>,
    pub events_loading: bool,
    pub event_before: Option<u64>,
    pub next_events_poll: Instant,
    pub tabs: Vec<SessionTab>,
    pub active_tab: usize,
    pub dialog: Option<Dialog>,
    pending_chat_archive_questions: Vec<(String, CommandId)>,
    pub(crate) image_preview: Option<ImagePreview>,
    pub factory_settings: Option<crate::project_settings::ProjectSettings>,
    pub models: crate::model_settings::Models,
    pub skill_settings: BTreeMap<ProjectId, crate::skill_settings::Pane>,
    pub factory_skills: crate::factory_skills::Catalog,
    pub mcp_settings: crate::mcp_settings::Settings,
    pub detail: Option<TicketId>,
    pub query: String,
    pub task_filter: usize,
    pub sessions_closed: bool,
    pub(crate) log_source: Option<crate::views::LogSource>,
    pub(crate) log_severity: crate::diagnostics::Severity,
    pub(crate) log_export_options: Option<bool>,
    pub(crate) log_view: crate::log_view::View,
    pub(crate) gui_log: VecDeque<(u64, Severity, String)>,
    pub(crate) runner_log: VecDeque<(u64, RunnerId, crate::diagnostics::Severity, String)>,
    pub(crate) runner_process_logs: crate::runner_logs::Monitor,
    pub responses: BTreeMap<u64, Result<Value, Failure>>,
    pub(crate) subagents: crate::views::SubagentView,
    pub in_flight: BTreeSet<u64>,
    discussion_implementation_requests: BTreeMap<u64, CommandId>,
    delivery_retry_after: BTreeMap<u64, Instant>,
    pub(crate) notices: Vec<Toast>,
    pub next_request: u64,
    pub settings_dirty: bool,
    pub language_save: Option<(crate::i18n::Language, std::sync::mpsc::Receiver<anyhow::Result<()>>)>,
    pub next_save: Instant,
    pub previews: BTreeMap<String, Option<Result<egui::TextureHandle, String>>>,
    pub started: Instant,
    pub screenshot: Option<std::path::PathBuf>,
    pub screenshot_requested: bool,
    pub exit_after_ms: Option<u64>,
}
#[derive(Clone, Default)]
struct ViewState {
    query: String,
    filter: usize,
    sessions_closed: bool,
    detail: Option<TicketId>,
}
enum ConnectionCredential {
    Existing(std::path::PathBuf),
    New(String),
}
pub struct CachedList {
    pub list: egui_virtual_list::VirtualList,
    version: u64,
}
impl App {
    pub(crate) fn load_question_details(&mut self, question: &Question, retry: bool) {
        let Some(index)=self.tabs.iter().position(|tab|
            tab.archive_in_phase(self.snapshot.as_deref(),question.command_id)) else {return;};
        self.load_question_details_for_tab(index,question,retry);
    }

    pub(crate) fn load_question_details_for_tab(&mut self, index: usize, question: &Question, retry: bool) {
        let Some(tab)=self.tabs.get_mut(index) else {return;};
        if retry {tab.question_details_failed=false;}
        if tab.question_details_failed || !tab.question_details_loading.is_empty() {return;}
        let mut ids=vec![question.id];
        if let Some(snapshot)=&self.snapshot {
            for q in &snapshot.questions {
                if ids.len()>=25 {break;}
                if q.id!=question.id && question_metadata_only(q)
                    && tab.archive_in_phase(Some(snapshot),q.command_id) {
                    ids.push(q.id);
                }
            }
        }
        tab.question_details_loading.extend(ids.iter().copied());
        self.backend.session_questions(tab.root,ids);
    }
    pub fn new(
        ctx: &egui::Context,
        server: String,
        screenshot: Option<std::path::PathBuf>,
        exit_after_ms: Option<u64>,
    ) -> Self {
        Self::new_impl(ctx, server, screenshot, exit_after_ms, None)
    }

    pub(crate) fn project_window(ctx: &egui::Context, source: &App, project: ProjectId) -> Self {
        Self::new_impl(ctx, source.server.clone(), None, None, Some((source, project)))
    }

    fn new_impl(
        ctx: &egui::Context,
        server: String,
        screenshot: Option<std::path::PathBuf>,
        exit_after_ms: Option<u64>,
        source: Option<(&App, ProjectId)>,
    ) -> Self {
        configure_style(ctx);
        egui_extras::install_image_loaders(ctx);
        let loaded = if let Some((source, _)) = source {
            Ok(source.settings.clone())
        } else if cfg!(test) {
            Ok(Settings::default())
        } else {
            crate::persistence::load_settings()
        };
        let mut settings = loaded.as_ref().cloned().unwrap_or_default();
        // Navigation is session-local; start in Overview even with older saved state.
        settings.page = Page::default();
        let mut remembered_local = None;
        let connection_load_failed = if cfg!(test) || source.is_some() {
            false
        } else {
            match crate::persistence::load_remembered_factory() {
                Ok(Some(connection)) => {
                    if let crate::persistence::RememberedConnection::Connected(profile) = &connection {
                        remembered_local = Some(profile.starts_local());
                    }
                    settings.apply_remembered_factory(connection);
                    false
                }
                Ok(None) => false, // Existing installations still read the old settings.
                Err(_) => true,
            }
        };
        #[cfg(test)]
        let settings = Settings { language: crate::i18n::Language::German, ..settings };
        crate::i18n::set_language(settings.language);
        let explicit = !server.is_empty();
        let server = settings.startup_server(server);
        let stored_credential = settings.credential_for(&server).cloned();
        let backend = source.map_or_else(|| Backend::new(ctx.clone()),
            |(source, project)| source.backend.project_window(ctx.clone(), project));
        let next_request = settings.pending.iter().map(|r| r.id)
            .chain(settings.merger_submissions.iter().map(|s|s.local_request))
            .chain(settings.project_saves.iter().map(|s| s.request())).max().unwrap_or(0) + 1;
        let mut app = Self {
            project_window_request: None,
            native_project_windows: source.is_some(),
            factory_flow: crate::overview::FlowState::default(),
            local_runners: vec![],
            local_startup: None,
            sync_details: Default::default(),
            sync_status: Default::default(),
            ai_providers: Default::default(),
            statistics: Default::default(),
            tab_activity: Default::default(),
            local_copy_status: Default::default(),
            local_copy_error_toasts: Default::default(),
            header_presence: None,
            local_copy_picker: None,
            local_copy_generation:0,
            session_prompts: BTreeMap::new(),
            last_chat: None,
            chat_creation: None,
            session_attachment_target: None,
            question_attachment_target: None,
            queued_session_prompts: BTreeMap::new(),
            reported_session_failures: BTreeSet::new(),
            confirmed_session_prompts: BTreeMap::new(),
            local_runners_busy: false,
            restarting_runner: None,
            restoring_local_runners: false,
            action_errors: vec![],
            restore_local_runners_at: None,
            markdown_cache: egui_commonmark::CommonMarkCache::default(),
            task_payloads: BTreeMap::new(),
            intent_archive: Default::default(),
            intent_archive_refs: BTreeSet::new(),
            desktop_window: None,
            activity_counts: None,
            direct_counts: None,
            desktop_cached_pages: 0,
            desktop_pages: Vec::new(),
            desktop_attachments: BTreeMap::new(),
            navigation_counts: None,
            project_picker: Default::default(),
            indexed_contexts: BTreeSet::new(),
            offline_restart_revisions: BTreeMap::new(),
            intent_context_next: BTreeMap::new(),
            intent_context_pending: BTreeSet::new(),
            intent_integrations: BTreeMap::new(),
            intent_review_outcomes: BTreeMap::new(),
            intent_phase_poll: None,
            opening_indexed_intent: None,
            session_context_next: BTreeMap::new(),
            session_context_loading: BTreeSet::new(),
            session_context_errors: BTreeMap::new(),
            session_context_loaded: BTreeSet::new(),
            opening_archived_intent: None,
            task_loading: BTreeMap::new(),
            task_errors: BTreeMap::new(),
            lists: BTreeMap::new(),
            view_states: BTreeMap::new(),
            backend,
            settings,
            server: server.clone(),
            pending_credential: None,
            server_peer: None,
            internet_tunnel_endpoint: std::env::var("YOLOFORGE_INTERNET_TUNNEL_ENDPOINT").ok(),
            snapshot: None,
            online: false,
            connecting: false,
            access: None,
            updated: None,
            error: loaded
                .err()
                .map(|e| crate::tr!("Einstellungen konnten nicht geladen werden: {e}", e = e)),
            instances: vec![],
            clients: vec![],
            client_error: None,
            instance_error: None,
            notifications: vec![],
            unread_notifications: vec![],
            unread_notifications_before: None,
            unread_notifications_loading: false,
            show_unread_notifications: false,
            notification_error: None,
            unread: 0,
            notification_before: None,
            notifications_initialized: false,
            latest_notification: 0,
            events: Default::default(),
            event_cursor: 0,
            confirmed_intent_deletions: BTreeSet::new(),
            events_loading: false,
            event_before: None,
            next_events_poll: Instant::now(),
            tabs: vec![],
            active_tab: 0,
            dialog: None,
            pending_chat_archive_questions: Vec::new(),
            image_preview: None,
            factory_settings: None,
            models: Default::default(),
            detail: None,
            query: String::new(),
            task_filter: 0,
            sessions_closed: false,
            log_source: None,
            log_severity: crate::diagnostics::Severity::default(),
            log_export_options: None,
            log_view: Default::default(),
            gui_log: VecDeque::new(),
            runner_log: VecDeque::new(),
            runner_process_logs: crate::runner_logs::Monitor::default(),
            skill_settings: BTreeMap::new(),
            factory_skills: Default::default(),
            mcp_settings: Default::default(),
            responses: BTreeMap::new(),
            subagents: Default::default(),
            releases: Default::default(),
            in_flight: BTreeSet::new(),
            discussion_implementation_requests: BTreeMap::new(),
            delivery_retry_after: BTreeMap::new(),
            notices: vec![],
            next_request,
            agents: Default::default(),
            settings_dirty: false,
            language_save: None,
            next_save: Instant::now(),
            previews: BTreeMap::new(),
            started: Instant::now(),
            screenshot,
            screenshot_requested: false,
            exit_after_ms,
        };
        if let Some((source, project)) = source {
            app.settings.project = Some(project);
            app.snapshot = source.snapshot.clone();
            app.online = source.online;
            app.connecting = source.connecting;
            app.access = source.access.clone();
            app.local_runners = source.local_runners.clone();
            app.next_request = source.next_request;
            return app;
        }
        if connection_load_failed {
            app.notice(crate::tr!("Gespeicherte Factory-Verbindung konnte nicht geladen werden."));
        }
        if !cfg!(test) {
            match crate::local_runners::load() {
                Ok(runners) => app.local_runners = runners,
                Err(e) => {
                    app.error = Some(e.to_string());
                    app.notice_error(crate::tr!("Gespeicherte lokale Runner konnten nicht geladen werden."));
                }
            }
        }
        if app.resume_local_factory(explicit, remembered_local) {
            return app;
        }
        let (token, credential_file) = match (
            explicit.then(|| std::env::var("FACTORY_TOKEN")).transpose(),
            explicit.then(|| std::env::var_os("FACTORY_TOKEN_FILE")).flatten(),
        ) {
            (Ok(Some(token)), None) => (Some(token), None),
            (Ok(None) | Err(_), source) => {
                let (file, keep_path) = match source {
                    Some(path) => (Some(std::path::PathBuf::from(path)), false),
                    None => (stored_credential, true),
                };
                let token = file.as_ref().and_then(|path| {
                    match std::fs::read_to_string(path) {
                        Ok(token) => Some(token.trim_end_matches(['\r', '\n']).to_owned()),
                        Err(_) => {
                            app.notice_error(crate::tr!("Gespeichertes Zugangstoken konnte nicht gelesen werden."));
                            None
                        }
                    }
                });
                (token, if keep_path { file } else { None })
            }
            (Ok(Some(_)), Some(_)) => {
                let error = crate::tr!("Nur FACTORY_TOKEN oder FACTORY_TOKEN_FILE setzen, nicht beides.");
                app.error = Some(error.into());
                app.notice_error(error);
                (None, None)
            }
        };
        if let Some(token) = token {
            if cfg!(test) {
                return app;
            }
            if let Err(error) = app.connect_with_credential(server, token, credential_file) {
                app.error = Some(error);
                app.notice_error(crate::tr!("Factory-Verbindung konnte nicht eingerichtet werden."));
                app.dialog = Some(Dialog::connection(app.server.clone()));
            }
        } else {
            app.dialog = Some(if server.is_empty() { Dialog::Onboarding }
                else { Dialog::connection(server) });
        }
        app
    }
    pub fn connect(&mut self, server: String, token: String) -> Result<(), String> {
        self.connect_with_credential(server, token, None)?;
        self.local_startup = None;
        Ok(())
    }

    fn connect_with_credential(
        &mut self, server: String, token: String, credential_file: Option<std::path::PathBuf>,
    ) -> Result<(), String> {
        if self.connection_active() {
            return Err(crate::tr!("Bitte zuerst die bestehende Verbindung trennen.").into());
        }
        if let Err(error) = self.backend.connect(&server, &token) {
            let error = error.to_string();
            self.record_gui_log(Severity::Error, format!("Factory connection setup failed: {error}"));
            return Err(error);
        }
        if let Some(settings) = self.factory_settings.take() {
            settings.persist(self);
        }
        self.pending_credential = Some(match credential_file {
            Some(path) => ConnectionCredential::Existing(path),
            None => ConnectionCredential::New(token),
        });
        self.server = server;
        self.server_peer = None;
        self.restore_local_runners_at = Some(Instant::now());
        self.snapshot = None;
        self.header_presence = None;
        self.factory_flow.cancel_activity_requests();
        self.confirmed_session_prompts.clear();
        self.updated = None;
        self.online = false;
        self.begin_connection_attempt();
        self.access = None;
        self.error = None;
        self.instances.clear();
        self.instance_error = None;
        self.clients.clear();
        self.client_error = None;
        self.previews.clear();
        self.task_payloads.clear();
        self.intent_archive = Default::default();
        self.intent_archive_refs.clear();
        self.desktop_window=None;
        self.activity_counts=None;
        self.direct_counts=None;
        self.desktop_cached_pages=0;
        self.desktop_pages.clear();
        self.desktop_attachments.clear();
        self.navigation_counts=None;
        self.project_picker.clear();
        self.indexed_contexts.clear();
        self.offline_restart_revisions.clear();
        self.intent_context_next.clear();
        self.intent_context_pending.clear();
        self.intent_integrations.clear();
        self.intent_review_outcomes.clear();
        self.intent_phase_poll=None;
        self.opening_indexed_intent=None;
        self.session_context_next.clear();
        self.session_context_loading.clear();
        self.session_context_errors.clear();
        self.session_context_loaded.clear();
        self.opening_archived_intent = None;
        self.confirmed_intent_deletions.clear();
        self.task_loading.clear();
        self.task_errors.clear();
        self.lists.clear();
        self.view_states.clear();
        self.notifications.clear();
        self.unread_notifications.clear();
        self.unread_notifications_before = None;
        self.unread_notifications_loading = false;
        self.events.clear();
        self.log_view = Default::default();
        self.event_cursor = 0;
        self.event_before = None;
        self.events_loading = false;
        self.tabs.clear();
        self.queued_session_prompts.clear();
        self.reported_session_failures.clear();
        for (_, composer) in std::mem::take(&mut self.session_prompts) { composer.persist(self); }
        self.active_tab = 0;
        self.detail = None;
        self.responses.clear();
        self.releases = Default::default();
        self.models = Default::default();
        self.skill_settings.clear();
        self.factory_skills = Default::default();
        self.mcp_settings = Default::default();
        self.in_flight.clear();
        self.delivery_retry_after.clear();
        self.notifications_initialized = false;
        self.latest_notification = 0;
        Ok(())
    }

    fn remember_confirmed_connection(
        &mut self,
        save_token: impl FnOnce(&str, &str) -> anyhow::Result<std::path::PathBuf>,
        save_connection: impl FnOnce(&crate::persistence::RememberedFactory) -> anyhow::Result<()>,
    ) -> anyhow::Result<bool> {
        let Some(credential) = self.pending_credential.take() else { return Ok(false); };
        let path = match credential {
            ConnectionCredential::Existing(path) => path,
            ConnectionCredential::New(token) => save_token(&self.server, &token)?,
        };
        save_connection(&crate::persistence::RememberedFactory {
            local: Some(self.local_startup.is_some()),
            server: self.server.clone(), credential_file: path.clone(),
        })?;
        if self.settings.server == self.server && self.settings.credential_file.as_ref() == Some(&path) {
            return Ok(false);
        }
        self.settings.server = self.server.clone();
        self.settings.credential_file = Some(path);
        Ok(true)
    }
    pub fn connection_active(&self) -> bool {
        self.online || self.backend.is_connected()
    }
    pub fn runner_removed(&self, id: RunnerId) -> bool {
        self.local_runners.iter().any(|runner|
            runner.id == id && runner.server == self.server && runner.removed)
    }
    pub fn manage_local_runners(&mut self, action: crate::local_runners::Action) {
        let local_restart=matches!(&action,crate::local_runners::Action::Restart {..});
        if self.local_runners_busy || (!local_restart && (!self.online || !self.backend.is_connected())) { return; }
        self.local_runners_busy = true;
        self.restoring_local_runners = matches!(&action, crate::local_runners::Action::Restore);
        if let crate::local_runners::Action::Restart { id, .. } = &action {
            self.restarting_runner = Some(*id);
            self.notice(crate::tr!("Lokaler Runner wird neu gestartet …"));
            self.backend.context().request_repaint();
        }
        self.backend.local_runners(self.server.clone(), action);
    }
    pub(crate) fn take_due_local_runner_restore(&mut self, now: Instant) -> bool {
        if !self.online || !self.backend.is_connected() || self.local_runners_busy {
            return false;
        }
        let Some(at) = self.restore_local_runners_at else { return false; };
        if at > now {
            self.backend.context().request_repaint_after(at - now);
            return false;
        }
        self.restore_local_runners_at = None;
        true
    }
    pub fn disconnect(&mut self) {
        crate::directs::leave_current_chat(self);
        self.local_startup = None;
        if !cfg!(test) {
            if let Err(error) = crate::persistence::save_disconnected_factory() {
                self.record_gui_log(Severity::Error, format!("Could not save disconnected Factory preference: {error:#}"));
                self.notice_error(crate::tr!("Trennen konnte nicht für den nächsten Start gespeichert werden."));
            }
        }
        egui::Popup::close_all(self.backend.context());
        self.backend.disconnect();
        self.header_presence = None;
        self.intent_archive.invalidate();
        self.opening_archived_intent = None;
        self.factory_flow.cancel_activity_requests();
        self.pending_credential = None;
        self.server_peer = None;
        self.online = false;
        self.connecting = false;
        self.access = None;
        self.error = None;
        self.notice(crate::tr!("Verbindung zur Factory getrennt."));
        self.enter_offline_mode();
        self.dialog = Some(Dialog::Onboarding);
    }
    pub fn project(&self) -> Option<&Project> {
        self.available_projects()
            .iter()
            .find(|p| Some(p.id) == self.settings.project)
    }

    pub(crate) fn start_local_factory(&mut self) {
        if self.local_startup.as_ref().is_some_and(|progress|
            progress.error.is_none() && progress.connected_at.is_none()) {
            self.dialog = Some(Dialog::LocalFactory);
            return;
        }
        self.local_startup = Some(Default::default());
        self.dialog = Some(Dialog::LocalFactory);
        if !cfg!(test) {
            if let Err(error) = crate::persistence::save_local_factory_choice() {
                self.record_gui_log(Severity::Error, format!("Could not save local Factory preference: {error:#}"));
                self.notice_error(crate::tr!("Lokale Factory wird gestartet, aber die Auswahl konnte nicht für den nächsten Start gespeichert werden."));
            }
        }
        self.backend.start_local();
    }

    fn resume_local_factory(&mut self, explicit: bool, remembered_local: Option<bool>) -> bool {
        let local = !explicit && remembered_local
            .unwrap_or(self.server.trim_end_matches('/') == crate::persistence::LOCAL_FACTORY_URL);
        if local { self.start_local_factory(); }
        local
    }
    pub fn page(&self) -> Page {
        if self.settings.page == Page::Overview && !self.online && (!self.connecting || self.error.is_some()) {
            Page::Tasks
        } else {
            self.settings.page
        }
    }
    pub fn navigate(&mut self, target: Target) {
        if !self.online && !matches!(target, Target::Diagnose(_)) {
            self.enter_offline_mode();
            return;
        }
        match target {
            Target::Task(_, task) => self.view_task(task),
            Target::Questions(project, session) => {
                self.set_project(Some(project));
                let root = self.snapshot.as_ref().and_then(|s| s.commands.iter().find(|c|
                    c.session_id() == session && command_project(s, c) == Some(project)
                )).map(|c| c.session_root());
                if let Some(root) = root {
                    self.open_question_session(project, root);
                } else {
                    self.notice(crate::tr!("Session ist im aktuellen Serverstand nicht verfügbar. Projekt und Verbindung prüfen."));
                }
            }
            Target::IntentProblem(project, ticket) => { self.set_project(Some(project)); self.open_intent(ticket, None, true); }
            Target::Session(project, root) => self.open_session(project, root),
            Target::RunDetails(id) => self.read(crate::tr!("Laufdetails …"), format!("/v1/commands/{id}")),
            Target::Release(project, id) => crate::releases::open(self, project, id),
            Target::Diagnose(project) => {
                if let Some(p) = project {
                    self.set_project(Some(p));
                }
                self.set_page(Page::Diagnostics);
                self.log_source = None;
            }
        }
        self.settings_dirty = true;
    }
    pub fn set_page(&mut self, page: Page) {
        if !self.online && !page.available_offline() { return; }
        if page == Page::Settings {
            self.dialog = Some(Dialog::FactorySettings);
            return;
        }
        if self.page() == Page::Settings && page != Page::Settings {
            if let Some(settings) = self.factory_settings.take() {
                settings.persist(self);
                self.factory_settings = Some(settings);
            }
        }
        self.remember_view();
        self.settings.page = page;
        self.active_tab = 0;
        self.restore_view();
        self.settings_dirty = true;
        if page == Page::Diagnostics && self.online && !self.events.initialized && !self.events_loading {
            self.events_loading = true;
            self.backend.history(None);
        }
    }
    fn view_key(&self) -> (Option<ProjectId>, Page) {
        (
            if self.page().global() {
                None
            } else {
                self.settings.project
            },
            self.page(),
        )
    }
    fn remember_view(&mut self) {
        self.view_states.insert(
            self.view_key(),
            ViewState {
                query: self.query.clone(),
                filter: self.task_filter,
                sessions_closed: self.sessions_closed,
                detail: self.detail,
            },
        );
    }
    fn restore_view(&mut self) {
        let state = self
            .view_states
            .get(&self.view_key())
            .cloned()
            .unwrap_or_default();
        self.query = state.query;
        self.task_filter = state.filter;
        self.sessions_closed = state.sessions_closed;
        self.detail = state.detail;
    }
    pub fn set_project(&mut self, project: Option<ProjectId>) {
        if self.settings.project != project {
            self.remember_view();
            self.settings.project = project;
            self.restore_view();
            self.settings_dirty = true;
        }
    }

    pub(crate) fn select_project(&mut self, project: Option<ProjectId>) {
        if self.settings.project == project { return; }
        if self.native_project_windows {
            self.project_window_request = project;
        } else {
            self.set_project(project);
            self.active_tab = 0;
        }
    }
    pub fn open_session(&mut self, project: ProjectId, root: CommandId) {
        let intent=self.snapshot.as_ref().filter(|s|server_supports(s,factory_protocol::intent_history::CAPABILITY))
            .and_then(|s|s.commands.iter().filter(|c|c.session_root()==root)
                .max_by_key(|c|(c.created_unix_ms,c.id))
                .and_then(|c|session_last_task(s,c).map(|ticket|(ticket.id,c.id))));
        if let Some((intent,execution))=intent {
            self.view_intent_run(intent,Some(execution));
            return;
        }
        self.open_session_view(project, root, None);
    }

    pub(crate) fn manual_session_idle(&self, root: CommandId) -> bool {
        // Turn settlement is independent of manual ownership. A failed native
        // handoff tool must not hide a successful Factory turn's fallback.
        self.snapshot.as_ref().is_some_and(|s| s.commands.iter().any(|c| c.session_root() == root)
            && !s.deferred_manual_turns.iter().any(|c| c.session_root() == root && c.state == CommandState::Pending)
            && !s.commands.iter().any(|c| c.session_root() == root
                && matches!(c.state, CommandState::Pending | CommandState::Accepted))
            && !s.questions.iter().any(|q| q.session_id == agent_session_id(root) && question_blocks_prompt(q))
            && !self.settings.pending.iter().any(|r| r.server == self.server
                && (r.path == format!("/v1/commands/{root}/manual") || r.path == format!("/v1/commands/{root}/manual-prompt")
                    || r.path == format!("/v1/commands/{root}/queued-prompt"))))
    }

    pub(crate) fn native_prompt_queue(&self, root: CommandId) -> bool {
        self.snapshot.as_ref().is_some_and(|s| server_supports(s, SESSION_PROMPT_QUEUE_CAPABILITY)
            && s.commands.iter().any(|c| c.session_root() == root && matches!(c.state, CommandState::Pending | CommandState::Accepted)
                && c.agent_progress.as_ref().is_none_or(|p| matches!(p.phase, AgentPhase::Starting | AgentPhase::Running | AgentPhase::WaitingInput))
                && (implementer_needs_review_snapshot(c) || c.agent_spec.as_ref().is_some_and(|spec| spec.manual_turn || spec.discussion
                    || factory_protocol::directs::is_manual_role(&spec.role)))
                && s.runners.iter().any(|runner| runner.id == c.runner_id
                    && runner.capabilities.iter().any(|cap| cap == SESSION_PROMPT_QUEUE_CAPABILITY))))
    }

    pub(crate) fn session_chat_blocker(&self, root: CommandId) -> Option<&'static str> {
        design::pending(self.settings.pending.iter().any(|r| r.server == self.server
            && (r.path == format!("/v1/commands/{root}/manual") || r.path == format!("/v1/commands/{root}/manual-prompt")
                || r.path == format!("/v1/commands/{root}/queued-prompt"))))
            .or_else(|| self.snapshot.as_ref().and_then(|s| s.deferred_manual_turns.iter().find(|c|
                c.session_root() == root)).map(|turn| if turn.state == CommandState::Failed {
                    crate::tr!("Diese Session kann nicht fortgesetzt werden. Starte den Intent über „Jetzt implementieren“ neu.")
                } else {
                    crate::tr!("Ein Chat-Prompt wartet bereits auf den laufenden Turn.")
                }))
    }

    pub(crate) fn open_question_session(&mut self, project: ProjectId, root: CommandId) {
        self.open_session(project, root);
        if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.root == root && tab.project == project) {
            tab.selected_execution = None;
            tab.scroll_to_end = true;
            tab.follow = true;
            tab.next_poll = Instant::now();
        }
    }

    pub(crate) fn open_intent_execution(&mut self, project: ProjectId, root: CommandId, execution: CommandId) {
        self.open_session_view(project, root, Some(execution));
    }

    pub(crate) fn open_intent_session(&mut self, project: ProjectId, root: CommandId, execution: CommandId, status: TicketState) {
        if status.completed() {
            self.open_session(project, root);
        } else {
            self.open_intent_execution(project, root, execution);
        }
    }

    pub(crate) fn submitted_session_prompts(&mut self, index: usize) -> BTreeMap<u64, (crate::conversation::SubmittedPrompt, Color32)> {
        let tab = &self.tabs[index];
        let mut prompts = BTreeMap::new();
        let archived_messages: BTreeSet<_> = tab.archives.values().flatten()
            .filter_map(|entry| entry.message["id"].as_str()).collect();
        // The delivery ledger is not transcript history. A consumed prompt must
        // not become a new tail placeholder when its native message is outside
        // the loaded history window (including after reopening a session).
        let terminal_prompts: BTreeSet<_> = self.snapshot.iter()
            .flat_map(|s| &s.prompt_deliveries).filter(|s| s.is_terminal())
            .map(|s| queued_prompt_message_id(s.prompt_request_id)).collect();

        for request in self.settings.pending.iter().filter(|r| r.server == self.server && prompt_targets_root(r, tab, tab.root)) {
            if let Some(mut prompt) = crate::conversation::SubmittedPrompt::from_request(&request.body) {
                if request.path.ends_with("/queued-prompt") {
                    prompt.native_message_id = serde_json::from_value(request.body["request_id"].clone())
                        .ok().map(queued_prompt_message_id);
                }
                if !prompt.native_message_id.as_ref().is_some_and(|id|
                    archived_messages.contains(id.as_str()) || terminal_prompts.contains(id)) {
                    prompts.insert(request.id, (prompt, crate::conversation::PENDING_PROMPT_MARKER));
                }
            }
        }
        let mut archived = Vec::new();
        let direct = tab.direct_id.and_then(|id| self.snapshot.as_ref()?.directs.iter().find(|d| d.id == id));
        let queue = |id| self.queued_session_prompts.range((id, 0)..=(id, u64::MAX));
        for (&key, (ticket_id, execution, prompt)) in queue(tab.root).chain(
            tab.direct_id.filter(|id| *id != tab.root).into_iter().flat_map(queue)) {
            let ticket = self.snapshot.as_ref().and_then(|s| s.tickets.iter().find(|t| Some(t.id) == *ticket_id));
            let preparing_direct = direct.filter(|d| key.0 == d.id && execution.is_none());
            let command = execution.or_else(|| ticket.and_then(|t| t.execution_command))
                .or_else(|| preparing_direct.and_then(|d| d.root_command_id));
            let durable_history = tab.direct_id.is_none() && prompt.native_message_id.is_none() && command.is_some_and(|id|
                self.snapshot.as_ref().is_some_and(|snapshot| snapshot.commands.iter().any(|command|
                    command.id == id && matches!(command.state, CommandState::Succeeded | CommandState::Failed)
                        && command.agent_spec.as_ref().is_some_and(|spec| spec.manual_turn))));
            if prompt.native_message_id.as_ref().is_some_and(|id|
                archived_messages.contains(id.as_str()) || terminal_prompts.contains(id))
                || (prompt.native_message_id.is_none() && command.is_some_and(|id| archived_messages.contains(agent_message_id(id).as_str())))
                || durable_history || prompt.steering.is_some_and(|(command,prompt)|self.snapshot.as_ref().is_some_and(|s|
                    s.prompt_deliveries.iter().any(|d|d.command_id==command && d.prompt_request_id==prompt && d.is_terminal()))) {
                archived.push(key);
                continue;
            }
            let run = command.and_then(|id| self.snapshot.as_ref().and_then(|s|
                s.commands.iter().chain(&s.deferred_manual_turns).find(|c| c.id == id)));
            let color = if ticket.is_some_and(|t| t.status == TicketState::Cancelled)
                || preparing_direct.is_some_and(|d| d.preparation_failed)
                || run.is_some_and(|c| c.state == CommandState::Failed) {
                RED
            } else if direct.is_some() && prompt.native_message_id.is_none()
                && (run.is_some_and(crate::directs::prompt_received)
                    || command == direct.and_then(|d| d.current_command_id)
                        && crate::tab_activity::session(self, index) == Some(factory_protocol::desktop_reads::TabSessionStatus::Working)) {
                BLUE
            } else {
                crate::conversation::PENDING_PROMPT_MARKER
            };
            let mut prompt=prompt.clone();
            prompt.execution=command;
            prompts.insert(key.1, (prompt, color));
        }
        for key in archived { self.queued_session_prompts.remove(&key); }
        if let Some(snapshot)=&self.snapshot {
            for state in &snapshot.prompt_deliveries {
                let id=queued_prompt_message_id(state.prompt_request_id);
                if state.is_terminal() || archived_messages.contains(id.as_str())
                    || !snapshot.commands.iter().any(|c|c.id==state.command_id && c.session_root()==tab.root)
                    || prompts.values().any(|(p,_)|p.native_message_id.as_deref()==Some(&id)) {continue;}
                let mut prompt=crate::conversation::SubmittedPrompt::new(&state.prompt,state.attachments.iter().map(String::as_str));
                prompt.native_message_id=Some(id);
                prompt.steering=Some((state.command_id,state.prompt_request_id));
                prompt.execution=Some(state.command_id);
                prompts.insert(u64::MAX-state.sequence,(prompt,crate::conversation::PENDING_PROMPT_MARKER));
            }
        }
        if let Some(deferred) = self.snapshot.as_ref().and_then(|s| s.deferred_manual_turns.iter()
            .find(|c| c.session_root() == tab.root)).filter(|c| !self.queued_session_prompts
                .range((tab.root, 0)..=(tab.root, u64::MAX)).any(|(_, (_, execution, _))| *execution == Some(c.id)))
        {
            if let Some(spec) = &deferred.agent_spec {
                let color = if deferred.state == CommandState::Failed { RED }
                    else { crate::conversation::PENDING_PROMPT_MARKER };
                prompts.insert(u64::MAX, (crate::conversation::SubmittedPrompt::from_agent(spec), color));
            }
        }
        prompts
    }

    pub(crate) fn session_prompt_pending(&self, index: usize) -> bool {
        let tab = &self.tabs[index];
        (tab.selected_execution.is_none() || crate::intent_history_view::enabled(self,index)) && self.tab_prompt_pending(index)
    }

    pub(crate) fn tab_prompt_pending(&self, index: usize) -> bool {
        self.tab_prompt_pending_for(index, self.tabs[index].root)
    }

    pub(crate) fn tab_prompt_pending_for(&self, index: usize, root: CommandId) -> bool {
        let tab = &self.tabs[index];
        self.settings.pending.iter().any(|r|
            r.server == self.server && prompt_targets_root(r, tab, root))
    }

    pub(crate) fn question_answer_pending(&self, question: &Question) -> bool {
        let path = format!("/v1/questions/{}/answer", question.id);
        self.settings.pending.iter().any(|r| r.server == self.server && r.method == "POST" && r.path == path)
    }

    fn open_session_view(&mut self, project: ProjectId, root: CommandId, execution: Option<CommandId>) {
        if self.snapshot.as_ref().is_some_and(|s|s.server_capabilities.iter()
            .any(|c|c==factory_protocol::desktop_reads::CAPABILITY)) && self.session_context_loading.insert(root) {
            self.backend.session_context(root,None);
        }
        if !self.online { return; }
        if let Some(direct) = self.snapshot.as_ref().and_then(|s|
            s.directs.iter().find(|d| d.project_id == project && d.root_command_id == Some(root))).cloned()
        {
            self.open_direct(&direct);
            return;
        }
        if self.snapshot.as_ref().is_none_or(|s| {
            !s.commands
                .iter()
                .any(|c| c.session_root() == root && command_project(s, c) == Some(project))
        }) {
            self.notice(crate::tr!("Session ist im aktuellen Serverstand nicht verfügbar. Projekt und Verbindung prüfen."));
            return;
        }
        if let Some(index) = self.tabs.iter().position(|t| t.root == root) {
            let tab = &mut self.tabs[index];
            if tab.selected_execution != execution {
                tab.selected_execution = execution;
                tab.follow = true;
                tab.next_poll = Instant::now();
            }
            self.active_tab = index + 1;
            return;
        }
        let title = self
            .snapshot
            .as_ref()
            .and_then(|s| {
                s.commands
                    .iter()
                    .find(|c| c.session_root() == root)
                    .map(|c| session_title(s, c))
            })
            .unwrap_or_else(|| root.to_string());
        self.push_session_tab(project, root, title, None);
        self.tabs.last_mut().unwrap().selected_execution = execution;
    }
    pub(crate) fn open_direct(&mut self, direct: &directs::Direct) {
        let title = self.snapshot.as_ref().map(|s| crate::directs::title(s, direct))
            .unwrap_or_else(|| crate::tr!("Chat").into());
        self.open_direct_tab(direct.project_id, direct.id, direct.root_command_id, title);
    }
    pub(crate) fn open_direct_tab(&mut self, project: ProjectId, id: CommandId, root: Option<CommandId>, title: String) {
        if let Some(index) = self.tabs.iter().position(|tab| tab.direct_id == Some(id)) {
            self.active_tab = index + 1;
        } else if let Some(index) = self.tabs.iter().position(|tab| tab.direct_id.is_none()
            && tab.intent.is_none() && !tab.merger && tab.project == project && root == Some(tab.root)) {
            self.tabs[index].direct_id = Some(id);
            self.active_tab = index + 1;
        } else {
            self.push_session_tab(project, root.unwrap_or(id), title, Some(id));
        }
    }
    pub(crate) fn push_session_tab(&mut self, project: ProjectId, root: CommandId, title: String, direct_id: Option<CommandId>) {
        self.tabs.push(Self::new_session_tab(project, root, title, direct_id));
        self.active_tab = self.tabs.len();
    }

    pub(crate) fn new_session_tab(project: ProjectId, root: CommandId, title: String, direct_id: Option<CommandId>) -> SessionTab {
        SessionTab {
            merger:false,
            merger_draft:String::new(),
            merger_prompt_request:None,
            merger_sent_prompt:None,
            merger_poll:Instant::now(),
            merger_reading:false,
            merger_read_error:None,
            merger_blocker:None,
            merger_preparing:true,
            merger_git:Vec::new(),
            merger_events:Vec::new(),
            merger_handoffs:Vec::new(),
            merger_validations:Vec::new(),
            merger_integration:None,
            merger_tasks:Vec::new(),
            merger_git_before:None,
            merger_tasks_before:None,
            merger_tasks_next:None,
            merger_cleared_through_ms:None,
            merger_git_next:None,
            execution_details: BTreeMap::new(),
            question_details: BTreeMap::new(),
            question_details_failed: false,
            question_details_loading: BTreeSet::new(),
            execution_details_loading: BTreeSet::new(),
            intent_caption: None,
            intent: None,
            phase_log: None,
            intent_settings: Default::default(),
            intent_history: Default::default(),
            sidebar_visible: false,
            awaiting_session: false,
            implementation_after: None,
            discussion_after: None,
            phase_commands:BTreeMap::new(),
            direct_id,
            direct_options: Default::default(),
            scroll_to_end: false,
            selected_execution: None,
            initialized: BTreeSet::new(),
            message_positions: BTreeMap::new(),
            position_observed_at: BTreeMap::new(),
            root,
            project,
            title,
            archives: BTreeMap::new(),
            cursors: BTreeMap::new(),
            older_cursors: BTreeMap::new(),
            older_requested: false,
            history_prepended: false,
            statuses: BTreeMap::new(),
            loading: BTreeMap::new(),
            archive_errors: BTreeMap::new(),
            follow: true,
            show_versions: false,
            next_poll: Instant::now(),
            archive_poll_offset: 0,
        }
    }
    pub fn write(&mut self, label: &str, method: &str, path: String, body: Value) -> u64 {
        self.write_with_local_copy(label, method, path, body, None, false)
    }

    pub(crate) fn create_project(&mut self, label: &str, body: Value, local_copy_path: Option<String>, import_existing: bool) -> u64 {
        self.write_with_local_copy(label, "POST", "/v1/projects".into(), body, local_copy_path, import_existing)
    }

    fn write_with_local_copy(&mut self, label: &str, method: &str, path: String, body: Value, local_copy_path: Option<String>, import_existing: bool) -> u64 {
        if method == "POST" && path.starts_with("/v1/directs/") && path.ends_with("/prompt") {
            if let Some(id) = body["request_id"].as_str().and_then(|id| id.parse::<RequestId>().ok()) {
                eprintln!("direct_start event=sent client=desktop command={} at_ms={}",
                    directs::prompt_command_id(id), crate::overview::now_ms());
            }
        }
        let saved_body = if crate::backend::oauth_completion_path(method, &path) {
            serde_json::json!({"attempt_id":body["attempt_id"]})
        } else { body.clone() };
        let id = self.next_request;
        self.next_request += 1;
        self.settings.pending.push(PendingWrite {
            import_existing,
            local_copy_path,
            id,
            server: self.server.clone(),
            method: method.into(),
            path: path.clone(),
            body: saved_body,
            label: label.into(),
        });
        self.settings_dirty = true;
        self.in_flight.insert(id);
        // Persist intent before HTTP, even if the process is closed during admission.
        // Backend serializes this write before starting the request.
        self.backend
            .durable_request(id, self.settings.clone(), method.into(), path, body);
        id
    }

    pub(crate) fn set_discussion_exit(&mut self, root: CommandId, ticket: TicketId, label: &str, action: DiscussionAction) {
        if self.discussion_blocker(root, ticket).is_some()
            || self.snapshot.as_ref().is_none_or(|s| !s.tickets.iter().any(|t|
                t.id == ticket && action.clone().permitted_by(t.status))) { return; }
        let implement = matches!(action, DiscussionAction::Implement);
        let request = self.write(label, "POST", format!("/v1/tasks/{ticket}/discussion"),
            serde_json::json!(SetDiscussion { request_id: RequestId::new(), action }));
        if implement {
            self.discussion_implementation_requests.insert(request, root);
        }
    }

    pub fn requeue_task(&mut self, ticket: &Ticket) {
        if self.snapshot.as_ref().is_none_or(|s| !retryable_task(s, ticket)) { return; }
        let Some(previous_command) = ticket.execution_command else { return; };
        let path = format!("/v1/tasks/{}/retry", ticket.id);
        if !self.online || self.settings.pending.iter().any(|r| r.server == self.server && r.path == path) {
            return;
        }
        self.write(crate::tr!("Intent erneut einreihen"), "POST", path, serde_json::json!(factory_protocol::RetryTask {
            request_id: RequestId::new(), expected_revision: ticket.revision, previous_command,
        }));
    }
    pub(crate) fn project_pause_pending(&self, project: ProjectId) -> bool {
        let path = format!("/v1/projects/{project}/pause");
        self.settings.pending.iter().any(|r| r.server == self.server && r.path == path)
    }
    pub(crate) fn toggle_project_pause(&mut self, project: &Project) {
        if !self.online || self.project_pause_pending(project.id) {
            return;
        }
        self.write(
            if project.paused { crate::tr!("Intent-Verarbeitung fortsetzen") } else { crate::tr!("Intent-Verarbeitung pausieren") },
            "POST", format!("/v1/projects/{}/pause", project.id),
            serde_json::json!(PauseProject { request_id: RequestId::new(),
                expected_revision: project.revision, paused: !project.paused }),
        );
    }
    pub fn retry(&mut self, id: u64) {
        if !self.online || self.in_flight.contains(&id) {
            return;
        }
        if let Some(r) = self
            .settings
            .pending
            .iter()
            .find(|r| r.id == id && r.server == self.server)
        {
            self.in_flight.insert(id);
            self.delivery_retry_after.insert(id, Instant::now() + Duration::from_secs(15));
            self.responses.remove(&id);
            self.backend.reconcile(id, r.method.clone(), r.path.clone(), r.body.clone());
        }
    }

    pub(crate) fn delivery_waiting(&self, id: u64) -> bool {
        self.delivery_retry_after.contains_key(&id) || (!self.in_flight.contains(&id)
            && self.settings.pending.iter().any(|r| r.id == id && r.server == self.server))
    }

    fn reconcile_deliveries(&mut self, now: Instant, reconnected: bool) {
        if !self.online { return; }
        let due: Vec<_> = self.settings.pending.iter()
            .filter(|r| r.server == self.server && !self.in_flight.contains(&r.id))
            .filter(|r| crate::backend::journal_reconcilable(&r.method, &r.path, &r.body))
            .filter(|r| reconnected || self.delivery_retry_after.get(&r.id).is_none_or(|t| now >= *t))
            .map(|r| r.id)
            .collect();
        for id in due {
            self.retry(id);
        }
    }
    pub fn notice(&mut self, message: impl Into<String>) {
        self.project_notice(ToastKind::Info, None, message);
    }

    pub(crate) fn notice_error(&mut self, message: impl Into<String>) {
        self.project_notice(ToastKind::Error, None, message);
    }

    pub(crate) fn notice_success(&mut self, message: impl Into<String>) {
        self.project_notice(ToastKind::Success, None, message);
    }

    fn write_failure_notice(&mut self, error: &Failure, project: Option<ProjectId>, message: impl Into<String>) {
        // A request awaiting automatic recovery is not a user-facing failure.
        // Keep its technical details in the log while the saved request retries.
        if error.uncertain {
            self.record_gui_log(Severity::Warn, error.message.clone());
        } else {
            self.project_notice(ToastKind::Error, project, message);
        }
    }

    pub(crate) fn project_notice(&mut self, kind: ToastKind, project: Option<ProjectId>, message: impl Into<String>) {
        self.push_toast(kind, self.toast_logo(project), message.into());
    }

    fn push_toast(&mut self, kind: ToastKind, logo: Option<(Option<ProjectLogo>, String)>, message: String) -> RequestId {
        self.record_gui_log(kind.severity(), message.clone());
        let toast = Toast::new(message, kind, logo);
        let id = toast.4;
        self.notices.push(toast);
        id
    }

    pub(crate) fn clear_local_copy_error(&mut self, project: ProjectId) {
        if let Some(id) = self.local_copy_error_toasts.remove(&project) {
            self.notices.retain(|toast| toast.4 != id);
        }
    }

    fn toast_logo(&self, project: Option<ProjectId>) -> Option<(Option<ProjectLogo>, String)> {
        let id = project?;
        let project = self.available_projects().iter().find(|p| p.id == id)?;
        Some((project.logo.clone(), project.name.clone()))
    }

    fn request_project(&self, request: &PendingWrite) -> Option<ProjectId> {
        if let Some(task) = crate::model_settings::pending_task(&request.path, &request.body) {
            return task["project_id"].as_str()?.parse().ok();
        }
        let mut path = request.path.strip_prefix("/v1/")?.split('/');
        let (collection, id) = (path.next()?, path.next()?);
        if collection == "projects" { return id.parse().ok(); }
        let snapshot = self.snapshot.as_ref()?;
        if collection == "tasks" {
            let id: TicketId = id.parse().ok()?;
            return snapshot.tickets.iter().find(|ticket| ticket.id == id).map(|ticket| ticket.project_id);
        }
        let command = match collection {
            "commands" => id.parse().ok()?,
            "questions" => {
                let id: QuestionId = id.parse().ok()?;
                snapshot.questions.iter().find(|q| q.id == id)?.command_id
            }
            _ => return None,
        };
        let stream = snapshot.commands.iter().find(|c| c.id == command)?.stream_id;
        snapshot.streams.iter().find(|s| s.id == stream).map(|s| s.project_id)
    }

    pub(crate) fn draw_toasts(&mut self, ctx: &egui::Context) {
        if self.notices.is_empty() { return; }
        const CLOSE_SIZE: f32 = 24.0;
        const GAP: f32 = 10.0;
        let mut dismissed = Vec::new();
        let toast_area = egui::Area::new("notifications-toast".into())
            .anchor(egui::Align2::RIGHT_BOTTOM, [-20.0, -20.0])
            .order(egui::Order::Foreground)
            .sense(egui::Sense::hover())
            .show(ctx, |ui| {
                for Toast(message, _, kind, logo, id) in self.notices.iter().rev().take(3) {
                    let color = kind.color();
                    ui.push_id(id, |ui| {
                        egui::Frame::popup(ui.style())
                            .fill(ui.visuals().window_fill().lerp_to_gamma(color, 0.18))
                            .stroke(egui::Stroke::new(1.0_f32, color))
                            .inner_margin(egui::Margin::symmetric(14, 8))
                            .show(ui, |ui| {
                                ui.set_width((ctx.content_rect().width() - 68.0).clamp(80.0, 400.0));
                                ui.spacing_mut().interact_size.y = CLOSE_SIZE;
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = GAP;
                                    if let Some((logo, name)) = logo {
                                        crate::project_logo::show_logo(ui, logo.as_ref(), name, 24.0);
                                    }
                                    ui.scope(|ui| {
                                        ui.set_width((ui.available_width() - CLOSE_SIZE - GAP).max(1.0));
                                        ui.add(egui::Label::new(message).wrap());
                                    });
                                    ui.spacing_mut().button_padding = egui::vec2(3.0, 3.0);
                                    let close = design::button(ui, egui::Button::new(
                                        RichText::new(egui_phosphor::regular::X).size(16.0),
                                    ).min_size(egui::Vec2::splat(CLOSE_SIZE)).frame_when_inactive(false), None);
                                    let label = crate::tr!("Meldung schließen");
                                    close.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, close.enabled(), label));
                                    #[cfg(test)]
                                    ctx.data_mut(|d| d.insert_temp(egui::Id::new(("test-toast-close", id)), close.rect));
                                    if close.on_hover_text(label).clicked() {
                                        dismissed.push(*id);
                                    }
                                });
                            });
                    });
                }
            });
        // Keep the close buttons reachable when a toast overlaps an open modal.
        ctx.move_to_top(toast_area.response.layer_id);
        if !dismissed.is_empty() {
            self.notices.retain(|toast| !dismissed.contains(&toast.4));
            ctx.request_repaint();
        }
    }
    fn begin_connection_attempt(&mut self) {
        if !self.online && !self.connecting {
            self.connecting = true;
            self.record_gui_log(Severity::Info, "Connecting to the Factory…".into());
        }
    }

    fn connection_lost(&mut self, error: String) {
        if self.online {
            self.record_gui_log(Severity::Warn, format!("Factory connection lost: {error}"));
        } else if self.error.as_deref() != Some(&error) {
            self.record_gui_log(Severity::Error, format!("Factory connection attempt failed: {error}"));
        }
        if !self.backend.is_connected() && matches!(self.dialog, Some(Dialog::Connection { .. })) {
            self.project_notice(ToastKind::Action, None, crate::tr!("Die Factory hat den Zugang abgelehnt. Bitte im Verbindungsdialog einen gültigen Zugangstoken eingeben."));
        } else if self.online {
            egui::Popup::close_all(self.backend.context());
        } else if !self.backend.is_connected() && (self.error.is_none() || self.connecting) {
            self.notice_error(crate::tr!("Verbindung zur Factory fehlgeschlagen. Bitte die Factory-Adresse und den Zugangstoken im Verbindungsdialog prüfen."));
        }
        self.online = false;
        self.error = Some(error);
        // The backend keeps retrying between snapshot requests. Only an ended
        // connection (for example rejected credentials) should show Offline.
        if self.backend.is_connected() {
            self.begin_connection_attempt();
        } else {
            self.connecting = false;
        }
        self.enter_offline_mode();
    }
    fn record_gui_log(&mut self, severity: Severity, message: String) {
        if self.gui_log.len() >= 200 {
            self.gui_log.pop_front();
        }
        self.gui_log.push_back((crate::overview::now_ms(), severity, message));
    }
    pub fn task_data(&mut self, ticket: &Ticket) -> Option<std::sync::Arc<Ticket>> {
        if let Some(data) = self
            .task_payloads
            .get(&ticket.id)
            .filter(|data| data.revision == ticket.revision)
        {
            return Some(data.clone());
        }
        if self.snapshot.as_ref().is_none_or(|s| !s.payloads_deferred)
            || (ticket.images.is_empty() && ticket.files.is_empty()
                && !self.intent_archive_refs.contains(&ticket.id)
                && self.snapshot.as_ref().is_none_or(|s| !s.server_capabilities.iter()
                    .any(|c| c==factory_protocol::desktop_reads::CAPABILITY)))
        {
            return Some(std::sync::Arc::new(ticket.clone()));
        }
        if self
            .task_errors
            .get(&ticket.id)
            .is_some_and(|(revision, _)| *revision != ticket.revision)
        {
            self.task_errors.remove(&ticket.id);
        }
        if !self.task_errors.contains_key(&ticket.id)
            && self.online
            && !self.task_loading.contains_key(&ticket.id)
        {
            let request = self.next_request;
            self.next_request += 1;
            self.task_loading.insert(ticket.id, request);
            self.backend
                .task_payload(ticket.id, ticket.revision, request);
        }
        None
    }

    fn remember_task_payload(&mut self, ticket: Ticket) {
        if self.task_payloads.len() >= 24 {
            if let Some(old) = self.task_payloads.keys().find(|key| **key != ticket.id
                && !self.tabs.iter().any(|tab| tab.intent == Some(**key))).copied()
                .or_else(|| self.task_payloads.keys().find(|key| **key != ticket.id).copied())
            {
                self.task_payloads.remove(&old);
            }
        }
        self.task_payloads.insert(ticket.id, std::sync::Arc::new(ticket));
    }

    pub(crate) fn ticket_for_view<'a>(&'a self, snapshot: &'a Snapshot, id: TicketId) -> Option<&'a Ticket> {
        let current = snapshot.tickets.iter().find(|ticket| ticket.id == id);
        if current.is_some() && !self.intent_archive_refs.contains(&id)
            && !snapshot.server_capabilities.iter().any(|c|c==desktop_reads::CAPABILITY) { return current; }
        self.task_payloads.get(&id).filter(|full| current.is_none_or(|ticket| full.revision.0 >= ticket.revision.0))
            .map(|ticket| ticket.as_ref()).or(current)
    }

    pub(crate) fn open_intent_archive_row(&mut self, project: ProjectId, id: TicketId) {
        if !self.online {
            return;
        }
        let request = self.next_request;
        self.next_request += 1;
        if self.backend.open_archived_intent(id, request) {
            self.opening_archived_intent = Some((request, id, project, self.intent_archive.generation));
        }
    }
    pub fn edit_task(&mut self, id: TicketId) {
        let queued = self.snapshot.as_ref().is_some_and(|s| s.tickets.iter().any(|t| t.id == id && t.status != TicketState::Draft));
        self.open_task_for_edit(id, false, queued);
    }

    pub(crate) fn take_out_of_queue(&mut self, id: TicketId) {
        if self.snapshot.as_ref().is_some_and(|s| s.editable_tasks.contains_key(&id)
            && s.tickets.iter().any(|t| t.id == id && t.status != TicketState::Draft))
        {
            self.open_task_for_edit(id, false, false);
        }
    }

    pub(crate) fn enqueue_draft(&mut self, id: TicketId) {
        self.open_task_for_edit(id, true, false);
    }

    fn apply_queued_draft(&mut self, submitted: &SaveTask, value: &Value) {
        let (Some(id), Ok(mut ticket), Some(snapshot)) = (
            submitted.id, serde_json::from_value::<Ticket>(value.clone()), &mut self.snapshot,
        ) else { return; };
        if ticket.id != id || ticket.project_id != submitted.project_id || ticket.status == TicketState::Draft
            || ticket.revision.0 <= submitted.expected_revision.0
        {
            return;
        }
        let Some(index) = snapshot.tickets.iter().position(|t|
            t.id == id && t.status == TicketState::Draft && t.revision.0 < ticket.revision.0)
        else { return; };
        if snapshot.payloads_deferred {
            for image in &mut ticket.images { image.data.clear(); }
            for file in &mut ticket.files { file.data.clear(); }
        }
        std::sync::Arc::make_mut(snapshot).tickets[index] = ticket;
    }

    fn open_task_for_edit(&mut self, id: TicketId, enqueue: bool, keep_queued: bool) {
        let ticket = self
            .snapshot
            .as_ref()
            .and_then(|s| s.tickets.iter().find(|t| t.id == id))
            .cloned();
        if let Some(ticket) = ticket {
            if !self.online {
                self.notice(if enqueue { crate::tr!("Zum Einreihen zuerst mit der Factory verbinden und erneut versuchen.") }
                    else { crate::tr!("Zum sicheren Bearbeiten zuerst mit der Factory verbinden.") });
                return;
            }
            if enqueue && ticket.status != TicketState::Draft { return; }
            if let Some(pending) = self
                .settings
                .pending
                .iter()
                .find(|p| {
                    p.server == self.server
                        && crate::model_settings::pending_task(&p.path, &p.body)
                            .is_some_and(|task| task["id"] == serde_json::json!(id))
                })
                .cloned()
            {
                if let Some((submitted, implementer, local_mcps)) = crate::model_settings::submitted(&pending.path, &pending.body) {
                    if enqueue && submitted.draft {
                        self.retry(pending.id);
                        self.notice(crate::tr!("Der Entwurf wird noch gespeichert. Bitte danach erneut einreihen."));
                        return;
                    }
                    let mut dialog = Dialog::task(self.server.clone(), ticket.project_id, None);
                    if let Dialog::Task(task) = &mut dialog {
                        task.draft = crate::persistence::TaskDraft {
                            base: None,
                            queue_resolution: None,
                            edit_token: submitted.edit_token,
                            server: self.server.clone(),
                            project: submitted.task.project_id,
                            ticket: submitted.task.id,
                            revision: submitted.task.expected_revision,
                            prompt: submitted.task.prompt,
                            images: submitted.task.images,
                            files: submitted.files,
                            requested_session: submitted.task.requested_session,
                            requested_runner: submitted.runner_selection.and_then(|selection| selection.runner_id),
                            include_project_knowledge: submitted.include_project_knowledge.unwrap_or(false),
                            grill_me: submitted.grill_me,
                            implementer,
                            local_mcps,
                            model_loaded: true,
                        };
                        task.request = Some(pending.id);
                    }
                    self.retry(pending.id);
                    if enqueue {
                        let Dialog::Task(task) = dialog else { unreachable!() };
                        dialog = Dialog::TaskQueue(task);
                    }
                    self.dialog = Some(dialog);
                    return;
                }
            }
            if self
                .snapshot
                .as_ref()
                .is_none_or(|s| ticket.status != TicketState::Draft && !s.editable_tasks.contains_key(&id))
            {
                self.notice(crate::tr!("Diese Aufgabe kann nicht mehr bearbeitet werden oder der Server benötigt ein Update."));
                return;
            }
            let path = format!("/v1/tasks/{id}/edit");
            let pending = self
                .settings
                .pending
                .iter()
                .find(|p| p.server == self.server && p.path == path);
            if pending.is_some_and(|p| p.body["keep_queued"].as_bool().unwrap_or(false) != keep_queued) {
                return;
            }
            let request = if let Some(request) = pending.map(|p| p.id) {
                self.retry(request);
                request
            } else {
                let edit_token = (!keep_queued).then(|| self
                    .settings
                    .task_drafts
                    .iter()
                    .find(|d| d.server == self.server && d.ticket == Some(id))
                    .and_then(|d| d.edit_token)).flatten();
                self.write(
                    if enqueue { crate::tr!("Aufgabe einreihen") } else { crate::tr!("Aufgabe zum Bearbeiten sichern") },
                    "POST",
                    path,
                    serde_json::json!(BeginTaskEdit {
                        request_id: RequestId::new(),
                        expected_revision: ticket.revision,
                        edit_token,
                        keep_queued,
                    }),
                )
            };
            self.dialog = Some(Dialog::TaskEditing { id, request, enqueue });
        } else {
            self.notice(crate::tr!("Aufgabe nicht mehr vorhanden."));
        }
    }
    pub fn view_task(&mut self, id: TicketId) {
        let Some(ticket) = self
            .snapshot
            .as_ref()
            .and_then(|s| self.ticket_for_view(s, id))
            .cloned()
        else {
            self.notice(crate::tr!("Aufgabe nicht mehr vorhanden."));
            return;
        };
        let data = self.task_data(&ticket);
        self.dialog = Some(Dialog::task_read_only(
            self.server.clone(),
            ticket.project_id,
            data.as_deref().unwrap_or(&ticket),
            data.is_some(),
        ));
    }

    pub(crate) fn view_intent(&mut self, id: TicketId) {
        self.view_intent_run(id, None);
    }
    fn poll_intent_phases(&mut self) {
        let active = self.active_tab.checked_sub(1).and_then(|i| self.tabs.get(i));
        let Some((id, revision, integration)) = active.and_then(|tab| {
            let snapshot=self.snapshot.as_deref()?;
            if !self.online || !server_supports(snapshot,desktop_reads::CAPABILITY) {return None;}
            let id=tab.intent?;
            let revision=snapshot.tickets.iter().find(|t|t.id==id)?.revision;
            let run=viewed_execution(snapshot,tab.root,tab.selected_execution)
                .or_else(||tab.phase_commands.get(&tab.selected_execution.unwrap_or(tab.root)));
            let integration = tab.phase_log == Some("integrator")
                || run.is_some_and(|run| matches!(intent_run_stage(run),"Git Merge" | "Integrator"))
                || self.intent_integrations.get(&id).is_some_and(|data|data.progress.working);
            Some((id,revision,integration))
        }) else {self.intent_phase_poll=None;return;};
        if self.intent_phase_poll.is_none_or(|(last,rev,at)| last!=id || rev!=revision
            || integration && at.elapsed()>=Duration::from_secs(5)) {
            self.intent_phase_poll=Some((id,revision,Instant::now()));
            self.backend.refresh_intent_phases(id);
        }
        if integration { self.backend.context().request_repaint_after(Duration::from_secs(5)); }
    }
    pub(crate) fn retain_indexed_contexts(&mut self) {
        self.indexed_contexts.retain(|id|self.tabs.iter().any(|tab|tab.intent==Some(*id)));
        self.offline_restart_revisions.retain(|id,_|self.tabs.iter().any(|tab|tab.intent==Some(*id)));
        self.intent_context_next.retain(|id,_|self.tabs.iter().any(|tab|tab.intent==Some(*id)));
        self.intent_integrations.retain(|id,_|self.tabs.iter().any(|tab|tab.intent==Some(*id)));
        self.intent_review_outcomes.retain(|id,_|self.tabs.iter().any(|tab|tab.intent==Some(*id)));
        self.session_context_next.retain(|root,_|self.tabs.iter().any(|tab|tab.root==*root));
        self.session_context_loaded.retain(|root|self.tabs.iter().any(|tab|tab.root==*root));
    }

    pub(crate) fn view_intent_run(&mut self, id: TicketId, execution: Option<CommandId>) {
        self.open_intent(id, execution, false);
    }

    fn open_intent(&mut self, id: TicketId, execution: Option<CommandId>, details: bool) {
        if self.snapshot.as_ref().is_some_and(|s| s.server_capabilities.iter()
            .any(|c| c==factory_protocol::desktop_reads::CAPABILITY)) && !self.indexed_contexts.contains(&id) {
            if self.opening_indexed_intent.is_none() {
                self.opening_indexed_intent=Some((id,execution,details));
                self.intent_context_pending.insert(id);
                self.backend.intent_context(id,None);
            }
            return;
        }
        self.finish_open_intent(id, execution, details);
    }

    fn finish_open_intent(&mut self, id: TicketId, execution: Option<CommandId>, details: bool) -> bool {
        if self.snapshot.as_ref().is_some_and(|s| s.tickets.iter().any(|t| t.id == id && t.draft)) {
            self.edit_task(id);
            return true;
        }
        if self.select_intent_tab(id, execution) {
            if details {
                self.tabs[self.active_tab - 1].phase_log = Some("intent");
            }
            self.dialog = None;
            true
        } else {
            false
        }
    }

    pub(crate) fn switch_intent_run(&mut self, index: usize, snapshot: &Snapshot, intent: TicketId, run: &RunnerCommand) {
        let project = self.tabs[index].project;
        self.tabs[index].phase_log = None;
        self.activate_intent_tab(project, intent, run.session_root(), session_title(snapshot, run),
            (intent_run_stage(run) != "Reviewer").then_some(run.id), false, Some(index));
    }

    pub(crate) fn view_intent_question(&mut self, snapshot: &Snapshot, ticket: &Ticket, run: &RunnerCommand) {
        if !self.online { return; }
        let index = self.activate_intent_tab(ticket.project_id, ticket.id, run.session_root(),
            session_title(snapshot, run), None, false, None);
        let tab = &mut self.tabs[index];
        tab.scroll_to_end = true;
        tab.follow = true;
        tab.next_poll = Instant::now();
    }

    fn select_intent_tab(&mut self, id: TicketId, execution: Option<CommandId>) -> bool {
        let Some((project, title, session)) = self.snapshot.as_ref().and_then(|snapshot| {
            let ticket = self.ticket_for_view(snapshot, id)?;
            let command = Self::intent_tab_command(snapshot, ticket, execution);
            let session = command.map(|command| {
                // The default view of a completed Intent is the whole session.
                // A link from the history still points to a specific execution.
                let selected = (execution.is_some() || !ticket.status.completed() && intent_run_stage(command) != "Reviewer")
                    .then_some(command.id);
                (command.session_root(), selected, session_title(snapshot, command),
                    execution.is_none() && intent_run_stage(command) == "Orchestrator")
            });
            Some((ticket.project_id, task_intent_text(ticket), session))
        }) else {
            self.notice(crate::tr!("Aufgabe nicht mehr vorhanden."));
            return false;
        };
        if execution.is_none() {
            if let Some(index) = self.tabs.iter().position(|tab| tab.project == project && tab.intent == Some(id)
                && (tab.implementation_after.is_some() || tab.discussion_after.is_some()))
            {
                self.active_tab = index + 1;
                return true;
            }
        }
        match session {
            Some((root, execution, title, awaiting)) => self.activate_intent_tab(project, id, root, title, execution, awaiting, None),
            // An Intent without a session still needs a stable key for its prompt draft.
            None => self.activate_intent_tab(project, id, CommandId(id.0), title, None, true, None),
        };
        true
    }

    fn intent_tab_command<'a>(snapshot: &'a Snapshot, ticket: &Ticket, execution: Option<CommandId>) -> Option<&'a RunnerCommand> {
        match execution {
            Some(id) => snapshot.commands.iter().find(|command| command.id == id
                && command.kind == CommandKind::RunAgent
                && command_project(snapshot, command) == Some(ticket.project_id)),
            None => current_intent_run(snapshot, ticket),
        }
    }

    fn activate_intent_tab(&mut self, project: ProjectId, intent: TicketId, root: CommandId, title: String,
        execution: Option<CommandId>, awaiting_session: bool, source: Option<usize>) -> usize
    {
        if !awaiting_session && self.snapshot.as_ref().is_some_and(|s|s.server_capabilities.iter()
            .any(|c|c==desktop_reads::CAPABILITY)) && !self.session_context_loaded.contains(&root)
            && self.session_context_loading.insert(root) {
            self.backend.session_context(root,None);
        }
        let by_intent = self.tabs.iter().position(|tab| tab.project == project && tab.intent == Some(intent));
        let shared_role = self.snapshot.as_ref().and_then(|s| s.commands.iter().find(|c| c.id == execution.unwrap_or(root)))
            .is_some_and(|c| matches!(intent_run_stage(c), "Orchestrator" | "Integrator"));
        let by_root = self.tabs.iter().position(|tab| tab.project == project && tab.root == root
            && (!shared_role || tab.intent == Some(intent)));
        let index = if let Some(existing) = by_root {
            if let Some(old) = by_intent.filter(|&old| old != existing) {
                // Keep the destination session's archive and in-flight reads.
                self.tabs.remove(old);
                existing - usize::from(existing > old)
            } else {
                existing
            }
        } else if let Some(index) = by_intent.or(source) {
            if self.tabs[index].intent==Some(intent) {
                // Native archives remain keyed by their real execution. The
                // viewport filters by root; changing phase must not erase the
                // previously opened discussion or its pagination state.
                self.tabs[index].root=root;
                self.tabs[index].implementation_after=None;
                self.tabs[index].discussion_after=None;
            } else {
            // Archive state belongs to the old root; prompt drafts are stored separately.
            let mut tab = Self::new_session_tab(project, root, title.clone(), None);
            tab.sidebar_visible = self.tabs[index].sidebar_visible;
            self.tabs[index] = tab;
            }
            index
        } else {
            self.push_session_tab(project, root, title.clone(), None);
            self.tabs.len() - 1
        };
        let tab = &mut self.tabs[index];
        if tab.intent != Some(intent) { tab.intent_settings = Default::default(); }
        tab.phase_log = None;
        tab.awaiting_session = awaiting_session;
        tab.title = title;
        tab.select_intent(intent, execution);
        tab.intent_caption = self.snapshot.as_deref().and_then(|s| tab.intent_title(s));
        self.active_tab = index + 1;
        index
    }

    fn follow_discussion_implementation(&mut self, source: CommandId, ticket: &Ticket) {
        if self.dialog.is_some() || !self.active_tab.checked_sub(1).and_then(|i| self.tabs.get(i))
            .is_some_and(|tab| tab.root == source)
        {
            return; // Don't steal focus if the user left the discussion before the receipt.
        }
        let index=self.active_tab-1;
        let commands=self.snapshot.iter().flat_map(|s|&s.commands)
            .filter(|command|command.session_root()==source).cloned().collect::<Vec<_>>();
        let tab=&mut self.tabs[index];
        tab.remember_phases(commands);
        tab.select_intent(ticket.id,None);
        tab.awaiting_session=false;
        tab.implementation_after=Some(ticket.revision);
    }

    pub(crate) fn waiting_for_implementation_followup(&self, index: usize) -> bool {
        let tab = &self.tabs[index];
        tab.implementation_after.is_some() && self.queued_session_prompts
            .range((tab.root, 0)..=(tab.root, u64::MAX))
            .any(|(_, (intent, _, _))| intent.is_some() && *intent == tab.intent)
    }

    fn resolve_discussion_transition(&mut self, index: usize) -> usize {
        let tab = &self.tabs[index];
        let discussion = tab.discussion_after.is_some();
        let followup = self.waiting_for_implementation_followup(index);
        let Some((revision, intent)) = tab.implementation_after.or(tab.discussion_after).zip(tab.intent) else { return index; };
        if self.snapshot.as_ref().is_some_and(|s| s.tickets.iter().any(|t|
            t.id == intent && t.revision.0 >= revision.0 && t.status == TicketState::Cancelled))
        {
            self.tabs[index].discussion_after = None;
            self.tabs[index].implementation_after = None;
            return index;
        }
        let Some((root, execution, title, terminal)) = self.snapshot.as_ref().and_then(|s| {
            // Until the scheduler assigns a RunAgent, the ticket can still point
            // at workspace preparation. Wait for the requested phase.
            let ticket = s.tickets.iter().find(|t| t.id == intent && t.revision.0 >= revision.0)?;
            let execution = ticket.execution_command?;
            let command = s.commands.iter().find(|c| c.id == execution && c.kind == CommandKind::RunAgent
                && if discussion { c.agent_spec.as_ref().is_some_and(|spec| spec.discussion) }
                    else { (followup || c.state != CommandState::Pending) && intent_run_stage(c) == "Implementer" })?;
            Some((command.session_root(), execution, session_title(s, command),
                !matches!(command.state,CommandState::Pending|CommandState::Accepted)))
        }) else { return index; };
        if !discussion && !followup && root!=tab.root && !terminal
            && tab.archives.get(&execution).is_none_or(Vec::is_empty) {
            // Acceptance is not native content. Read the new phase separately
            // while the completed discussion stays visible in the viewport.
            if Instant::now()>=tab.next_poll && !tab.loading.contains_key(&execution) {
                let request=self.next_request;
                self.next_request+=1;
                let tab=&mut self.tabs[index];
                let mode=if tab.initialized.contains(&execution) {
                    ArchiveRead::Newer(tab.cursors.get(&execution).copied().unwrap_or(0))
                } else {ArchiveRead::Latest};
                tab.loading.insert(execution,(request,mode));
                tab.next_poll=Instant::now()+Duration::from_secs(2);
                self.backend.archive(execution,mode,request,tab.show_versions);
            }
            return index;
        }
        let placeholder = tab.root;
        let active = self.active_tab == index + 1;
        let index = if let Some(existing) = self.tabs.iter().enumerate()
            .find_map(|(i, tab)| (i != index && tab.root == root).then_some(i)) {
            self.tabs.remove(index);
            if self.active_tab > index + 1 { self.active_tab -= 1; }
            let existing = existing - usize::from(existing > index);
            if active { self.active_tab = existing + 1; }
            existing
        } else {
            index
        };
        if root != placeholder {
            let queued: Vec<_> = self.queued_session_prompts.range((placeholder, 0)..=(placeholder, u64::MAX))
                .filter_map(|(&key, (ticket, _, _))| (*ticket == Some(intent)).then_some(key)).collect();
            for key in queued {
                if let Some(mut prompt) = self.queued_session_prompts.remove(&key) {
                    prompt.1 = Some(execution);
                    self.queued_session_prompts.insert((root, key.1), prompt);
                }
            }
        }
        let tab = &mut self.tabs[index];
        tab.root = root;
        tab.title = title;
        tab.awaiting_session = false;
        tab.implementation_after = None;
        tab.discussion_after = None;
        if followup {
            tab.scroll_to_end = true;
            tab.remember_phases(self.snapshot.iter().flat_map(|s| &s.commands)
                .filter(|command| command.session_root() == placeholder || command.id == execution).cloned());
        }
        tab.select_intent(intent, (!discussion).then_some(execution));
        tab.next_poll = Instant::now();
        index
    }

    pub(crate) fn view_intent_history(&mut self, id: TicketId) {
        let Some(ticket) = self.snapshot.as_ref().and_then(|s| self.ticket_for_view(s, id)) else { return; };
        let Dialog::Task(task) = Dialog::task_read_only(self.server.clone(), ticket.project_id, ticket, false) else { unreachable!() };
        self.dialog = Some(Dialog::IntentHistory { task });
    }

    pub(crate) fn draw_dialog(&mut self, ctx: &egui::Context) {
        if let Some(mut dialog) = self.dialog.take() {
            let close = dialog.show(ctx, self);
            if !close && self.dialog.is_none() {
                self.dialog = Some(dialog);
            }
        }
        if self.dialog.is_none() {
            if let Some(index) = self.pending_chat_archive_questions.iter().position(|(server, _)| server == &self.server) {
                let (_, id) = self.pending_chat_archive_questions.remove(index);
                crate::directs::confirm_archive_id(self, id);
                ctx.request_repaint();
            }
        }
        // Draw last so the image owns the backdrop and Escape, not the dialog below.
        if let Some(preview) = self.image_preview.take() {
            if !preview.show(ctx, self) {
                self.image_preview = Some(preview);
            }
        }
    }
    pub(crate) fn accept_task_edit(&mut self, request: u64, edit: TaskEdit) {
        let ticket = edit.ticket;
        let enqueue = match self.dialog {
            Some(Dialog::TaskEditing { request: pending, enqueue, .. }) if pending == request => Some(enqueue),
            _ => None,
        };
        let reserved_from = self.settings.pending.iter().find(|r| r.id == request)
            .and_then(|r| r.body["expected_revision"].as_u64());
        let newer = self
            .snapshot
            .as_ref()
            .and_then(|s| {
                s.tickets
                    .iter()
                    .find(|t| t.id == ticket.id && t.revision.0 > ticket.revision.0)
            })
            .cloned();
        if newer.as_ref().is_some_and(|t| t.status != TicketState::Draft) {
            self.notice(crate::tr!("Aufgabe wurde inzwischen geändert. Bitte den aktuellen Stand prüfen; lokale Entwürfe bleiben erhalten."));
            return;
        }
        if let Some(snapshot) = self.snapshot.as_mut().filter(|_| newer.is_none()) {
            let snapshot = std::sync::Arc::make_mut(snapshot);
            if let Some(current) = snapshot.tickets.iter_mut().find(|t| t.id == ticket.id) {
                *current = ticket.clone();
                if snapshot.payloads_deferred {
                    for image in &mut current.images {
                        image.data.clear();
                    }
                    for file in &mut current.files {
                        file.data.clear();
                    }
                }
            }
            snapshot.editable_tasks.insert(ticket.id, ticket.revision);
        }
        let mut dialog = Dialog::task(self.server.clone(), ticket.project_id, Some(&ticket));
        if let Dialog::Task(task) = &mut dialog {
            use crate::persistence::{DraftQueueResolution, TaskDraftBase};
            task.keep_queued = ticket.status != TicketState::Draft;
            task.draft.edit_token = (ticket.status == TicketState::Draft).then_some(edit.edit_token);
            task.draft.local_mcps = Some(edit.local_mcps.clone());
            task.draft.include_project_knowledge = edit.include_project_knowledge;
            task.draft.grill_me = edit.grill_me.then_some(true);
            task.draft.base = Some(TaskDraftBase {
                content: task.draft.content_digest(), model_known: false, implementer: None,
            });
            let mut keep_local = false;
            if let Some(draft) = self
                .settings
                .task_drafts
                .iter_mut()
                .find(|d| d.server == self.server && d.ticket == Some(ticket.id))
            {
                // Acquiring or renewing our reservation may increment the revision without
                // changing the draft content. Only advance a local draft based on that input.
                if reserved_from == Some(draft.revision.0)
                    && draft.revision.0.checked_add(1) == Some(ticket.revision.0) {
                    draft.revision = ticket.revision;
                }
                draft.edit_token = task.draft.edit_token;
                self.settings_dirty = true;
                if draft.queue_resolution != Some(DraftQueueResolution::LocalCopySaved) {
                    if enqueue == Some(true) && draft.revision != ticket.revision {
                        // Compare with the full server payload (including its model) before
                        // writing anything over this local draft.
                        keep_local = true;
                    } else {
                        task.draft = draft.clone();
                        if task.draft.local_mcps.is_none() {
                            task.draft.local_mcps = Some(edit.local_mcps.clone());
                        }
                        if task.draft.grill_me.is_none() {
                            task.draft.grill_me = edit.grill_me.then_some(true);
                        }
                    }
                }
            }
            if !keep_local {
                task.persist(self);
            }
        }
        if newer.is_none() {
            self.task_payloads
                .insert(ticket.id, std::sync::Arc::new(ticket));
        }
        if let Some(enqueue) = enqueue {
            self.dialog = Some(if enqueue {
                let Dialog::Task(task) = dialog else { unreachable!() };
                Dialog::TaskQueue(task)
            } else { dialog });
        }
    }
    pub fn take_list(&mut self, key: &str, version: u64) -> CachedList {
        let mut cache = self.lists.remove(key).unwrap_or_else(|| CachedList {
            list: egui_virtual_list::VirtualList::new(),
            version,
        });
        cache.list.hide_on_resize(None);
        if cache.version != version {
            cache.list.reset();
            cache.version = version;
        }
        cache
    }
    pub fn put_list(&mut self, key: String, cache: CachedList) {
        if self.lists.len() >= 64 {
            if let Some(old) = self.lists.keys().next().cloned() {
                self.lists.remove(&old);
            }
        }
        self.lists.insert(key, cache);
    }
    pub(crate) fn image_thumbnail(
        &mut self,
        ui: &mut egui::Ui,
        key: String,
        image: &PromptImage,
        size: egui::Vec2,
    ) -> egui::Response {
        let response = self.preview_image_surface(ui, key, image, size, false);
        if response.clicked() {
            self.image_preview = Some(ImagePreview::new(image.clone()));
        }
        response
    }
    pub(crate) fn preview_image_surface(
        &mut self,
        ui: &mut egui::Ui,
        key: String,
        image: &PromptImage,
        size: egui::Vec2,
        full: bool,
    ) -> egui::Response {
        if !ui.is_rect_visible(egui::Rect::from_min_size(ui.next_widget_position(), size)) {
            return ui.allocate_exact_size(size, egui::Sense::hover()).1;
        }
        if !self.previews.contains_key(&key) {
            if self.previews.len() >= 128 {
                if let Some(old) = self.previews.keys().find(|k| *k != &key).cloned() {
                    self.previews.remove(&old);
                }
            }
            self.previews.insert(key.clone(), None);
            let max_texture_side = ui.ctx().input(|input| input.max_texture_side);
            self.backend
                .preview(key.clone(), image.clone(), full, max_texture_side);
        }
        let sense = if full { egui::Sense::hover() } else { egui::Sense::click() };
        let response = match self.previews.get(&key).and_then(Option::as_ref) {
            Some(Ok(texture)) => {
                ui.add(egui::Image::new(texture).max_size(size).sense(sense))
            }
            Some(Err(error)) => ui
                .add_sized(
                    size,
                    egui::Label::new(crate::tr!("Bildvorschau nicht verfügbar")).wrap().sense(sense),
                )
                .on_hover_text(error),
            None => ui.add_sized(size, egui::Label::new(crate::tr!("Bild lädt …")).sense(sense)),
        };
        #[cfg(test)]
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-image-surface", &key)), response.rect));
        if !full {
            response.widget_info(|| egui::WidgetInfo::labeled(
                egui::WidgetType::Button, ui.is_enabled(),
                crate::tr!("Bild {name} vergrößern", name = image.name),
            ));
        }
        response
    }
    pub fn read(&mut self, title: &str, path: String) {
        self.read_with_method(title, "GET", path);
    }
    pub fn read_with_method(&mut self, title: &str, method: &str, path: String) {
        let id = self.next_request;
        self.next_request += 1;
        self.in_flight.insert(id);
        self.backend
            .request(id, method.into(), path.clone(), Value::Null);
        self.dialog = Some(Dialog::read(title.into(), id, path));
    }
    pub(crate) fn publication_notification_status(&self, n: &Notification) -> Option<&'static str> {
        if n.kind != "command.updated" { return None; }
        let command = self.snapshot.as_ref().and_then(|s| s.commands.iter().find(|c| Some(c.id) == n.command_id));
        if command.is_some_and(command_publication_blocked) || n.title == "Intent: Übernahme blockiert" {
            Some(crate::tr!("Übernahme blockiert"))
        } else if n.title == "Intent: Übernahme noch nicht bestätigt" {
            Some(crate::tr!("Agentenlauf abgeschlossen"))
        } else {
            None
        }
    }

    pub(crate) fn notification_label(&self, n: &Notification) -> String {
        let snapshot = self.snapshot.as_deref();
        let project = n.project_id.and_then(|id| snapshot?.projects.iter().find(|p| p.id == id));
        let project_name = project.map_or("Factory", |p| p.name.as_str());
        let ticket = snapshot.and_then(|s| {
            let mut matches = s.tickets.iter().filter(|t| Some(t.project_id) == n.project_id
                && n.ticket_id.map_or_else(|| n.command_id.is_some() && t.execution_command == n.command_id, |id| t.id == id));
            let ticket = matches.next()?;
            matches.next().is_none().then_some(ticket)
        });
        let key = ticket.filter(|t| !t.key.is_empty()).map(|t| t.key.as_str());
        if let Some(status) = self.publication_notification_status(n) {
            return format!("{}: {status}", key.unwrap_or(project_name));
        }
        if n.kind == "command.updated" {
            if n.title == "Aufgabe abgeschlossen" {
                return key.map_or_else(|| format!("{project_name}: {}", crate::tr!("Intent abgeschlossen")),
                    |key| crate::tr!("{key} abgeschlossen", key = key));
            }
        }
        if n.kind == INTENT_ATTENTION_EVENT {
            return format!("{}: {}", key.unwrap_or(project_name), crate::tr!("Intent braucht Aufmerksamkeit"));
        }
        format!("{project_name}: {}", n.title)
    }

    fn notification_needs_attention(&self, n: &Notification) -> bool {
        if n.read { return false; }
        match n.kind.as_str() {
            INTENT_ATTENTION_EVENT => n.ticket_id.is_some_and(|id|
                self.snapshot.as_ref().and_then(|s| s.tickets.iter().find(|t| t.id == id))
                    .is_none_or(|t| t.status.requires_attention() && t.execution_command == n.command_id
                        && matches!(t.status.lifecycle(), TicketState::RecoveryQueued | TicketState::InProgress)
                        || t.status.requires_attention() && t.execution_command.is_none() && t.requested_session == n.command_id
                            && matches!(t.status.lifecycle(), TicketState::Backlog | TicketState::Ready))),
            "scheduler.blocked" => true,
            "question.created" | "question.updated" => n.question_id.is_some_and(|id|
                self.snapshot.as_ref().and_then(|s| s.questions.iter().find(|q| q.id == id))
                    .is_none_or(|q| needs_answer(q) && visible_question(q))),
            _ => false,
        }
    }

    #[cfg(test)]
    pub fn notification_target(&self, n: &Notification) -> Option<Target> {
        let Some(project) = n.project_id else { return Some(Target::Diagnose(None)) };
        if let Some(q) = n.question_id {
            let session = self
                .snapshot
                .as_ref()?
                .questions
                .iter()
                .find(|v| v.id == q)?
                .session_id
                .clone();
            return Some(Target::Questions(project, session));
        }
        if let Some(t) = n.ticket_id
            .filter(|id| self.snapshot.as_ref().is_some_and(|s| s.tickets.iter().any(|t| t.id == *id)))
        {
            return Some(if n.kind == INTENT_ATTENTION_EVENT {
                Target::IntentProblem(project, t)
            } else { Target::Task(project, t) });
        }
        if let Some(id) = n.command_id {
            let snapshot = self.snapshot.as_ref()?;
            let c = snapshot.commands.iter().find(|c| c.id == id)?;
            if c.kind != CommandKind::RunAgent {
                if c.kind == CommandKind::PrepareWorkspace
                    && snapshot.streams.iter().any(|w| w.id == c.stream_id && w.goal == "Orchestrator")
                {
                    return Some(Target::RunDetails(c.id));
                }
                return Some(Target::Diagnose(Some(project)));
            }
            return Some(Target::Session(project, c.session_root()));
        }
        Some(Target::Diagnose(Some(project)))
    }

    pub(crate) fn receive(&mut self) {
        for _ in 0..128 {
            let Ok(envelope) = self.backend.rx.try_recv() else {
                break;
            };
            if envelope.generation != self.backend.generation && envelope.generation != u64::MAX {
                continue;
            }
            let raw_event=match envelope.event {
                Event::NotificationRead(epoch,event) if epoch==self.backend.notification_epoch()=>*event,
                Event::NotificationRead(_,_)=>continue,
                event=>event,
            };
            let event=match raw_event {
                Event::DesktopView(query,view,pages)=>{
                    if !self.backend.desktop_query_is_current(&query) {continue;}
                    self.backend.desktop_loaded();
                    self.desktop_cached_pages=pages.len();
                    self.desktop_pages=pages;
                    if let Some(id) = query.intent {
                        self.offline_restart_revisions.remove(&id);
                        if let Some(row) = view.rows.iter().find(|row| row.id == id && view.runner_offline) {
                            self.offline_restart_revisions.insert(id, row.revision);
                        }
                    }
                    self.desktop_window=Some((query,view.next,view.next_sequence,view.counts,view.previous));
                    self.desktop_attachments=view.rows.iter().map(|r|(r.id,r.attachment_count)).collect();
                    self.navigation_counts=view.navigation;
                    self.project_picker=view.project_picker;
                    self.activity_counts=view.activity_counts;
                    self.direct_counts=view.direct_counts;
                    Event::Snapshot(Ok(view.snapshot))
                }
                Event::SnapshotAuthRejected(error) => {
                    if let Some(progress) = self.local_startup.as_mut().filter(|progress|
                        progress.current == crate::local_startup::Step::Connection && progress.connected_at.is_none()) {
                        progress.fail(error.clone());
                    }
                    self.pending_credential = None;
                    self.backend.disconnect();
                    if self.dialog.is_none() {
                        self.dialog = Some(Dialog::connection(self.server.clone()));
                    }
                    if (self.online || self.error.is_none()) && self.settings.pending.iter().any(|r| r.server == self.server) {
                        self.notice_error(crate::tr!("Die Anfrage bleibt gespeichert. Melde dich erneut bei derselben Factory an."));
                    }
                    Event::Snapshot(Err(error))
                }
                event=>event,
            };
            match event {
                Event::DesktopView(..) | Event::SnapshotAuthRejected(_) => continue, // normalized above
                Event::SnapshotPeer(peer) => self.server_peer = peer,
                Event::Snapshot(Ok(mut s)) => {
                    // A delayed poll from this boot is not a server reset and
                    // must not resurrect the Engineer's pre-clear native root.
                    if self.snapshot.as_ref().is_some_and(|old|
                        old.boot_id==s.boot_id && old.event_cursor>s.event_cursor) {
                        continue;
                    }
                    if self.snapshot.as_ref().is_some_and(|old| old.boot_id != s.boot_id) {
                        self.header_presence = None;
                    }
                    // Question receipts can update the current snapshot before
                    // the next compact poll drops all answered-question rows.
                    // Preserve that full revision in the selected session, not
                    // the older version from its initial context read.
                    for tab in &mut self.tabs {
                        for source in self.snapshot.iter().map(|s|s.as_ref()).chain(std::iter::once(&s)) {
                            let questions=source.questions.iter().filter(|q|tab.has_question(source,q))
                                .cloned().collect::<Vec<_>>();
                            for question in questions {tab.remember_question(&question);}
                        }
                    }
                    if s.server_capabilities.iter().any(|c| c==factory_protocol::desktop_reads::CAPABILITY) {
                        if let Some(tab)=self.active_tab.checked_sub(1).and_then(|i|self.tabs.get_mut(i)) {
                            let refreshed=s.commands.iter().filter(|c|tab.phase_commands.contains_key(&c.id)
                                || tab.intent.is_some_and(|id| c.agent_spec.as_ref()
                                    .is_some_and(|spec| spec.role == "reviewer" && spec.review_of == Some(id))))
                                .cloned().collect::<Vec<_>>();
                            tab.remember_phases(refreshed);
                            for command in tab.phase_commands.values() {
                                if !s.commands.iter().any(|c|c.id==command.id) {s.commands.push(command.clone());}
                            }
                            s.commands.sort_by_key(|c|(c.created_unix_ms,c.id));
                        }
                        if let Some(tab)=self.active_tab.checked_sub(1).and_then(|i|self.tabs.get(i)) {
                            if let Some(old)=&self.snapshot {
                                for ticket in old.tickets.iter().filter(|t| Some(t.id)==tab.intent) {
                                    if !s.tickets.iter().any(|t| t.id==ticket.id) { s.tickets.push(ticket.clone()); }
                                }
                                for command in old.commands.iter().filter(|c| c.session_root()==tab.root) {
                                    if !s.commands.iter().any(|c| c.id==command.id) { s.commands.push(command.clone()); }
                                }
                                for stream in old.streams.iter().filter(|stream| s.commands.iter().any(|c| c.stream_id==stream.id)) {
                                    if !s.streams.iter().any(|w| w.id==stream.id) { s.streams.push(stream.clone()); }
                                }
                                for question in &mut s.questions {
                                    if let Some(full)=tab.question_details.get(&question.id)
                                        .filter(|q|q.update_seq==question.update_seq && q.state==question.state
                                            && !question_metadata_only(q))
                                        .or_else(||old.questions.iter().find(|q|q.id==question.id
                                            && q.update_seq==question.update_seq && q.state==question.state
                                            && !question_metadata_only(q))) {
                                        *question=full.clone();
                                    }
                                }
                                if old.questions.iter().any(|q|q.state!=QuestionState::Answered
                                    && old.commands.iter().any(|c|c.id==q.command_id && c.session_root()==tab.root)
                                    && !s.questions.iter().any(|new|new.id==q.id))
                                    && !tab.question_details_failed && self.session_context_loading.insert(tab.root) {
                                    self.backend.session_context(tab.root,None);
                                }
                            }
                        }
                    }
                    s.intent_archive_context.retain(|ticket| !self.confirmed_intent_deletions.contains(&ticket.id));
                    self.intent_archive_refs = s.intent_archive_context.iter().map(|ticket| ticket.id).collect();
                    s.tickets.append(&mut s.intent_archive_context);
                    if let Some(old) = &self.snapshot {
                        let previous = old.event_cursor;
                        for failure in s.release_failures.iter().filter(|f| f.sequence > previous) {
                            self.project_notice(ToastKind::Error, Some(failure.project), crate::tr!("Release fehlgeschlagen. Details stehen im Release-Log."));
                        }
                    }
                    // A poll started before a successful DELETE can arrive
                    // after its receipt. It must not resurrect the intent.
                    s.tickets.retain(|ticket| !self.confirmed_intent_deletions.contains(&ticket.id));
                    if let Some(previous) = &self.snapshot {
                        let offline: Vec<_> = s.runners.iter().filter(|runner|
                            runner.connection == ConnectionState::Unreachable && previous.runners.iter().any(|old|
                                old.id == runner.id && old.connection != ConnectionState::Unreachable))
                            .map(|runner| runner.name.clone()).collect();
                        for name in offline {
                            self.project_notice(ToastKind::Warning, None, crate::tr!("Runner offline: {name}", name = name));
                        }
                    }
                    if let Some(previous) = &self.snapshot {
                        for runner in &s.runners {
                            if previous.runners.iter().any(|old| old.id == runner.id && old.connection != runner.connection) {
                                if self.runner_log.len() >= 200 {
                                    self.runner_log.pop_front();
                                }
                                let severity = if runner.connection == ConnectionState::Online {
                                    crate::diagnostics::Severity::Info
                                } else { crate::diagnostics::Severity::Warn };
                                self.runner_log.push_back((crate::overview::now_ms(), runner.id, severity,
                                    format!("Runner connection state: {:?}", runner.connection)));
                            }
                        }
                    }
                    let became_online = !self.online;
                    let restored = became_online && self.updated.is_some();
                    let reconnected = restored || (became_online && self.error.is_some());
                    let direct_preparation_failed = self.snapshot.as_ref().is_some_and(|old|
                        s.directs.iter().any(|direct| direct.preparation_failed
                            && old.directs.iter().any(|previous|
                            previous.id == direct.id && !previous.preparation_failed))
                    );
                    if let Some(old) = &self.snapshot {
                        for direct in &s.directs {
                            if let Some(command) = s.commands.iter().find(|c| Some(c.id) == direct.current_command_id
                                && c.kind == CommandKind::RunAgent && crate::directs::prompt_received(c)) {
                                if !old.commands.iter().any(|c| c.id == command.id && crate::directs::prompt_received(c)) {
                                    eprintln!("direct_start event=marker_blue client=desktop command={} at_ms={}", command.id, crate::overview::now_ms());
                                }
                            }
                        }
                    }
                    // Acceptance of a prompt is not confirmation that OpenCode received it.
                    // Report later Runner failures too, once, without replaying historical errors.
                    let failed_prompts: Vec<_> = s.commands.iter().chain(&s.deferred_manual_turns)
                        .filter(|command| command.state == CommandState::Failed
                            && command.agent_spec.as_ref().is_some_and(|spec| spec.manual_turn)
                            && !self.reported_session_failures.contains(&command.id)
                            && (self.queued_session_prompts.values().any(|(_, execution, _)|
                                *execution == Some(command.id))
                                || self.snapshot.as_ref().is_some_and(|old|
                                    old.boot_id == s.boot_id && old.commands.iter().chain(&old.deferred_manual_turns)
                                        .any(|previous| previous.id == command.id && previous.state != CommandState::Failed))))
                        .map(|command| {
                            let project = s.streams.iter().find(|stream| stream.id == command.stream_id).map(|stream| stream.project_id);
                            let progress = match &command.result {
                                Some(CommandOutput::Agent { agent }) => Some(agent),
                                _ => command.agent_progress.as_ref(),
                            };
                            let summary = progress.map_or("", |progress| progress.summary.as_str());
                            let message = match summary {
                                _ if summary.starts_with(factory_protocol::releases::CONTINUATION_NOT_SENT) => crate::tr!(
                                    "Der Folgeprompt wurde nicht gesendet."),
                                WORKSPACE_IDENTITY_FAILURE => crate::tr!(
                                    "Worktree konnte nicht verifiziert werden. Der Prompt wurde nicht gesendet. Runner-Zuordnung und Worktree prüfen."),
                                WORKSPACE_SCRATCH_WRITE_FAILURE => crate::tr!(
                                    "Workspace-Prüfung konnte nicht schreiben. Der Prompt wurde nicht gesendet. Speicherplatz und Schreiblimit des Runners prüfen."),
                                _ => crate::tr!("Session-Prompt fehlgeschlagen. Details stehen im Log."),
                            };
                            (command.id, project, message, summary.to_owned())
                        }).collect();
                    for (id, project, message, summary) in failed_prompts {
                        self.reported_session_failures.insert(id);
                        self.project_notice(ToastKind::Error, project, message);
                        self.action_errors.push((crate::overview::now_ms(), format!("Session-Prompt ({id}): {summary}")));
                        if self.action_errors.len() > 50 { self.action_errors.remove(0); }
                    }
                    if self
                        .snapshot
                        .as_ref()
                        .is_some_and(|old| old.event_cursor > s.event_cursor)
                    {
                        self.intent_archive = Default::default();
                        self.opening_archived_intent = None;
                        self.task_payloads.clear();
                        self.events.clear();
                        self.log_view = Default::default();
                        self.event_cursor = 0;
                        self.event_before = None;
                        self.events_loading = false;
                        self.notifications.clear();
                        self.notifications_initialized = false;
                        self.latest_notification = 0;
                        self.factory_flow.clear_activity();
                        for tab in &mut self.tabs {
                            tab.archives.clear();
                            tab.phase_commands.clear();
                            tab.question_details.clear();
                            tab.question_details_loading.clear();
                            tab.question_details_failed=false;
                            tab.initialized.clear();
                            tab.message_positions.clear();
                            tab.position_observed_at.clear();
                            tab.cursors.clear();
                            tab.older_cursors.clear();
                            tab.older_requested = false;
                            tab.history_prepended = false;
                            tab.follow = true;
                            tab.statuses.clear();
                            tab.loading.clear();
                            tab.archive_errors.clear();
                            tab.discussion_after = None;
                        }
                        self.notice(crate::tr!("Serverstand zurückgesetzt. Verlaufsdaten werden neu abgeglichen; offene Anfragen bleiben zur Prüfung erhalten."));
                    }
                    if self
                        .settings
                        .project
                        .is_none_or(|p| !s.projects.iter().any(|v| v.id == p))
                    {
                        self.settings.project = s.projects.first().map(|p| p.id);
                    }
                    if let Some(old)=self.snapshot.as_ref().filter(|old|old.boot_id==s.boot_id) {
                        // Scoped snapshots may omit the Engineer; omission is
                        // not deletion of its persistent project entry.
                        for direct in old.directs.iter().filter(|d| d.release_agent) {
                            if !s.directs.iter().any(|d|d.id==direct.id) {
                                s.directs.push(direct.clone());
                            }
                        }
                    }
                    if let Some(old) = self.snapshot.as_ref().filter(|old|
                        old.boot_id == s.boot_id && old.event_cursor <= s.event_cursor)
                    {
                        // A poll started before a repair receipt can still carry the old queue.
                        for (project, state) in &mut s.project_sync {
                            if let Some(newer) = old.project_sync.get(project).filter(|old| old.revision > state.revision) {
                                *state = newer.clone();
                            }
                        }
                        // A snapshot in flight can predate the answer's write receipt.
                        let previous: std::collections::HashMap<_, _> =
                            old.questions.iter().map(|q| (q.id, q)).collect();
                        for question in &mut s.questions {
                            if let Some(newer) = previous.get(&question.id)
                                .filter(|newer| newer.update_seq.0 > question.update_seq.0)
                            {
                                *question = (**newer).clone();
                            }
                        }
                        // A poll in flight must not undo an accepted queue or discussion prompt.
                        let queued: std::collections::HashMap<_, _> = old.tickets.iter()
                            .filter(|t| t.status != TicketState::Draft).map(|t| (t.id, t)).collect();
                        let reopening: BTreeSet<_> = self.tabs.iter()
                            .filter_map(|tab| tab.discussion_after.or(tab.implementation_after).and(tab.intent)).collect();
                        for ticket in s.tickets.iter_mut().filter(|t| t.status == TicketState::Draft || reopening.contains(&t.id)) {
                            if let Some(newer) = queued.get(&ticket.id)
                                .filter(|newer| newer.revision.0 > ticket.revision.0)
                            {
                                *ticket = (**newer).clone();
                            }
                        }
                    }
                    self.cache_projects(&s.projects);
                    self.confirmed_session_prompts.retain(|_, confirmed|
                        !s.tickets.iter().any(|ticket| ticket.id == confirmed.id));
                    let before = self.settings.question_drafts.len();
                    self.settings.question_drafts.retain(|draft| draft.server != self.server
                        || !s.questions.iter().any(|q| q.id == draft.question && q.state == QuestionState::Answered));
                    self.settings_dirty |= self.settings.question_drafts.len() != before;
                    for state in &s.prompt_deliveries {
                        if let Some(error)=state.error.as_ref().filter(|error|!self.snapshot.as_ref().is_some_and(|old|
                            old.prompt_deliveries.iter().any(|previous|previous.operation_id==state.operation_id && previous.error.as_ref()==Some(error)))) {
                            self.notice_error(error.clone());
                        }
                    }
                    self.snapshot = Some(std::sync::Arc::new(s));
                    if direct_preparation_failed {
                        self.notice_error(crate::tr!("Chat konnte nicht gestartet werden. Details stehen im Log."));
                    }
                    self.updated = Some(Instant::now());
                    self.online = true;
                    // Reconcile on every actual connection, not only when the
                    // user configures it. A Factory outage can outlive a runner.
                    if became_online {
                        self.restore_local_runners_at = Some(Instant::now());
                    }
                    self.connecting = false;
                    if let Some(progress) = self.local_startup.as_mut().filter(|progress|
                        progress.current == crate::local_startup::Step::Connection
                            && progress.error.is_none() && progress.connected_at.is_none()) {
                        progress.connected();
                    }
                    self.error = None;
                    if restored {
                        self.record_gui_log(Severity::Info, crate::tr!("Wieder mit der Factory verbunden.").into());
                    } else if became_online {
                        self.record_gui_log(Severity::Info, "Factory connection established.".into());
                    }
                    let save_connection = |connection: &crate::persistence::RememberedFactory| {
                        if cfg!(test) { Ok(()) } else { crate::persistence::save_remembered_factory(connection) }
                    };
                    match self.remember_confirmed_connection(crate::persistence::save_connection_token, save_connection) {
                        Ok(true) if !cfg!(test) => self.backend.persist(self.settings.clone()),
                        Ok(_) => {},
                        Err(_) => self.project_notice(ToastKind::Warning, None, crate::tr!("Verbunden, aber die Verbindung konnte nicht für den nächsten Start gespeichert werden.")),
                    }
                    self.sync_offline_tasks(reconnected);
                    self.reconcile_deliveries(Instant::now(), reconnected);
                }
                Event::Snapshot(Err(e)) => {
                    self.header_presence = None;
                    if self.online {
                        self.intent_archive.invalidate();
                        self.opening_archived_intent = None;
                        self.backend.cancel_intent_archive_read();
                    }
                    self.server_peer = None;
                    // A slow first snapshot must not stop automatic reconnects
                    // or discard credentials awaiting successful confirmation.
                    // Rejected credentials are handled by SnapshotAuthRejected.
                    self.connection_lost(e);
                }
                Event::Presence(presence) => {
                    if let Some(snapshot) = &mut self.snapshot {
                        let snapshot = std::sync::Arc::make_mut(snapshot);
                        snapshot.server_resources = presence.server_resources;
                        snapshot.runners.clone_from(&presence.runners);
                    }
                    self.header_presence = Some(crate::connection_info::HeaderPresence {
                        runners: presence.runners,
                        projects: presence.project_sync,
                        activity: presence.runner_activity,
                        work: presence.runner_work,
                    });
                    self.instances = presence.instances;
                    self.clients = presence.clients;
                    self.instance_error = None;
                    self.client_error = None;
                }
                Event::Instances(result) => match result {
                    Ok(v) => {
                        self.instances = v;
                        self.instance_error = None;
                    }
                    Err(e) => {
                        self.instances.clear();
                        self.instance_error = Some(e);
                    }
                },
                Event::Clients(result) => match result {
                    Ok(clients) => {
                        self.clients = clients;
                        self.client_error = None;
                    }
                    Err(error) => {
                        self.client_error = Some(error);
                        self.clients.clear();
                    }
                },
                Event::UnreadNotifications(result, append) => {
                    self.unread_notifications_loading = false;
                    match result {
                        Ok(page) => {
                            self.unread = page.unread;
                            if !append { self.unread_notifications.clear(); }
                            for notification in page.entries {
                                if !self.unread_notifications.iter().any(|n| n.id == notification.id) {
                                    self.unread_notifications.push(notification);
                                }
                            }
                            self.unread_notifications.truncate(500);
                            self.unread_notifications_before = page.next_before;
                        }
                        Err(error) => {
                            self.record_gui_log(Severity::Error, error);
                            self.notice_error(crate::tr!("Benachrichtigungen konnten nicht geladen werden."));
                        }
                    }
                }
                Event::Notifications(result, append) => match result {
                    Ok(page) => {
                        if !append {
                            if self.notifications_initialized {
                                let latest = self.latest_notification;
                                for n in page
                                    .entries
                                    .iter()
                                    .rev()
                                    .filter(|n| n.id > latest)
                                {
                                    if !self.notification_needs_attention(n) { continue; }
                                    let label = self.notification_label(n);
                                    self.project_notice(ToastKind::Action, n.project_id, label);
                                }
                            }
                            self.latest_notification = self
                                .latest_notification
                                .max(page.entries.first().map_or(0, |n| n.id));
                            self.notifications_initialized = true;
                            // Keep already loaded older pages, refresh changed read flags in the head.
                            let min = page.entries.last().map_or(u64::MAX, |n| n.id);
                            self.notifications.retain(|n| n.id < min);
                            self.notifications.splice(0..0, page.entries);
                        } else {
                            for n in page.entries {
                                if !self.notifications.iter().any(|v| v.id == n.id) {
                                    self.notifications.push(n);
                                }
                            }
                        }
                        self.unread = page.unread;
                        if self.show_unread_notifications && !self.unread_notifications_loading {
                            self.unread_notifications_loading = true;
                            self.backend.unread_notifications(None);
                        }
                        if append || self.notifications.len() <= 100 {
                            self.notification_before = page.next_before;
                        }
                        self.notification_error = None;
                    }
                    Err(e) => {
                        if self.notification_error.as_ref() != Some(&e) {
                            self.record_gui_log(Severity::Error, e.clone());
                            self.notice_error(crate::tr!("Benachrichtigungen konnten nicht geladen werden."));
                        }
                        self.notification_error = Some(e);
                    }
                },
                Event::Events(result) => {
                    self.events_loading = false;
                    match result {
                        Ok(p) => {
                            self.event_cursor = p.next_cursor;
                            for event in p.events {
                                self.events.push(event);
                            }
                        }
                        Err(e) => self.notice_error(e),
                    }
                }
                Event::Request(id, result) => {
                    if crate::project_agents::response(self, id, &result) { continue; }
                    if crate::releases::response(self, id, &result) { continue; }
                    if result.is_ok() && self.settings.pending.iter().any(|r| r.id == id && r.server == self.server
                        && r.path.starts_with("/v1/projects/") && (r.path.ends_with("/agents/engineer/cleanup") || r.path.ends_with("/agents/engineer/reset"))) {
                        crate::releases::refresh_engineer_timeline(self);
                        crate::project_agents::refresh_sessions_after_cleanup(self);
                    }
                    if result.is_ok() && self.settings.pending.iter().any(|r| r.id == id && r.server == self.server
                        && r.path.starts_with("/v1/projects/") && r.path.ends_with("/agents/merger/cleanup")) {
                        crate::project_merger_view::refresh_after_cleanup(self);
                        crate::project_agents::refresh_sessions_after_cleanup(self);
                    }
                    if result.is_ok() && self.settings.pending.iter().any(|r| r.id==id && r.server==self.server
                        && matches!(r.path.as_str(),"/v1/notifications/read"|"/v1/notifications/read-all")) {
                        self.backend.invalidate_notification_reads();
                        self.unread_notifications_loading=false;
                    }
                    if self.settings.pending.iter().any(|r| r.id==id && r.server==self.server
                        && r.path=="/v1/notifications/read-all") {
                        if let Ok(value)=&result {
                            if let Ok(receipt)=serde_json::from_value::<NotificationReadReceipt>(value.clone()) {
                                self.unread=receipt.unread;
                                self.notifications.clear();
                                self.unread_notifications.clear();
                                self.notification_before=None;
                                self.unread_notifications_before=None;
                                self.backend.notification_head();
                                if self.show_unread_notifications {
                                    self.unread_notifications_loading=true;
                                    self.backend.unread_notifications(None);
                                }
                            }
                        }
                    }
                    let toast_project = self.settings.pending.iter().find(|r| r.id == id && r.server == self.server)
                        .and_then(|r| self.request_project(r));
                    let toast_logo = self.toast_logo(toast_project);
                    // Cleanup has no form left to consume its response: the
                    // confirmation closes when submitted. Surface rejections
                    // here before removing the durable write, just as on Android.
                    if let Some(request) = self.settings.pending.iter().find(|r| r.id == id && r.server == self.server
                        && r.method == "POST" && r.path.starts_with("/v1/projects/")
                        && r.path.contains("/agents/") && (r.path.ends_with("/cleanup") || r.path.ends_with("/engineer/reset"))) {
                        if let Err(error) = &result {
                            self.action_errors.push((crate::overview::now_ms(), format!("{}: {}", request.label, error.message)));
                            if self.action_errors.len() > 50 { self.action_errors.remove(0); }
                            self.write_failure_notice(error, toast_project, error.message.clone());
                        }
                    }
                    self.next_events_poll = Instant::now();
                    self.in_flight.remove(&id);
                    let mut result = result;
                    if let Some(request)=self.settings.pending.iter().find(|r|r.id==id && r.server==self.server
                        && r.path.starts_with("/v1/tasks/") && r.path.ends_with("/inputs")) {
                        if let Ok(value)=&result {
                            let receipt=serde_json::from_value::<factory_protocol::intent_history::InputReceipt>(value.clone()).ok()
                                .filter(|r|request.path==format!("/v1/tasks/{}/inputs",r.ticket_id)
                                    && request.body["request_id"]==serde_json::json!(r.request_id));
                            if let Some(receipt)=receipt {
                                for tab in self.tabs.iter_mut().filter(|t|t.intent==Some(receipt.ticket_id)) {
                                    tab.intent_history.inputs.entry(receipt.sequence).or_insert(factory_protocol::intent_history::Input {
                                        sequence:receipt.sequence,request_id:receipt.request_id,command_id:None,
                                        accepted_unix_ms:receipt.accepted_unix_ms,delivered_unix_ms:None,processed_unix_ms:None,
                                        prompt:request.body["prompt"].as_str().unwrap_or_default().into(),
                                        images:serde_json::from_value(request.body["images"].clone()).unwrap_or_default(),
                                        attachments:request.body["files"].as_array().into_iter().flatten()
                                            .filter_map(|v|v["name"].as_str().map(str::to_owned)).collect(),
                                    });
                                }
                            } else {
                                result=Err(Failure {message:crate::tr!("Die Factory-Antwort passt nicht zum gesendeten Prompt.").into(),uncertain:true});
                            }
                        }
                    }
                    let mut retry_draft_admission = None;
                    if let Some(local) = self.settings.pending.iter().find(|r| r.id == id && r.server == self.server
                        && matches!(r.method.as_str(), "LOCAL_SSH_SAVE" | "RUNNER_HELPER")) {
                        if let Err(error) = &result {
                            let next = if local.method == "LOCAL_SSH_SAVE" {
                                crate::tr!("Öffne das SSH-Profil des Runners erneut und vergleiche die gespeicherte Konfiguration mit deinem Entwurf.")
                            } else if local.body["operation"] == "readiness" {
                                crate::tr!("Prüfe die Verbindung zum gewählten Runner und öffne die Bereitschaftsprüfung erneut.")
                            } else { crate::operations::helper_next_step(&local.body) };
                            self.action_errors.push((crate::overview::now_ms(), error.message.clone()));
                            self.notice_error(next);
                        }
                    }
                    if self.settings.pending.iter().any(|r| r.id == id && r.server == self.server
                        && crate::backend::oauth_completion_path(&r.method, &r.path)) {
                        crate::model_settings::observe_completion(self, id, &result);
                    }
                    crate::releases::write_response(self, id, &mut result);
                    crate::project_sync_view::write_response(self, id, toast_project, &result);
                    if let Ok(value) = &result {
                        if let Some(request) = self.settings.pending.iter().find(|request| request.id == id
                            && request.server == self.server && request.method == "POST"
                            && request.path == "/v1/projects").cloned()
                        {
                            if let Ok(project) = serde_json::from_value::<Project>(value.clone()) {
                                if !project.deleted {
                                    if let Some(path) = request.local_copy_path {
                                        self.settings.local_copies.retain(|copy| copy.server != request.server || copy.project != project.id);
                                        self.settings.local_copies.push(crate::persistence::LocalCopy {
                                            import_existing: request.import_existing,
                                            server: request.server, project: project.id, path,
                                        });
                                        self.settings_dirty = true;
                                    }
                                    // The selector reads the snapshot, but the write receipt can
                                    // arrive before the event-driven snapshot refresh.
                                    let mut projects = self.available_projects().to_vec();
                                    if !projects.iter().any(|current| current.id == project.id) {
                                        projects.push(project);
                                        if let Some(snapshot) = &mut self.snapshot {
                                            std::sync::Arc::make_mut(snapshot).projects.clone_from(&projects);
                                        }
                                        self.cache_projects(&projects);
                                    }
                                }
                            }
                        }
                    }
                    if let Some(read) = self.settings.pending.iter()
                        .find(|r| r.id == id && r.path == "/v1/notifications/read")
                        .and_then(|r| serde_json::from_value::<MarkNotifications>(r.body.clone()).ok())
                    {
                        match &result {
                            Ok(_) => {
                                let mut changed = BTreeSet::new();
                                for notification in self.notifications.iter_mut().chain(self.unread_notifications.iter_mut()) {
                                    if read.ids.contains(&notification.id) && notification.read != read.read {
                                        notification.read = read.read;
                                        changed.insert(notification.id);
                                    }
                                }
                                self.unread = if read.read { self.unread.saturating_sub(changed.len() as u64) }
                                    else { self.unread + changed.len() as u64 };
                            }
                            Err(error) => self.action_errors.push((crate::overview::now_ms(), error.message.clone())),
                        }
                    }
                    if let Some(request) = self
                        .settings
                        .pending
                        .iter()
                        .find(|r| {
                            r.id == id
                                && r.path.starts_with("/v1/tasks/")
                                && r.path.ends_with("/edit")
                        })
                        .cloned()
                    {
                        if let Ok(value) = &result {
                            let token = request
                                .body
                                .get("edit_token")
                                .filter(|v| !v.is_null())
                                .or_else(|| request.body.get("request_id"))
                                .and_then(|v| serde_json::from_value::<RequestId>(v.clone()).ok());
                            match serde_json::from_value::<TaskEdit>(value.clone()) {
                                Ok(edit) if (edit.ticket.status == TicketState::Draft) != request.body["keep_queued"].as_bool().unwrap_or(false) && request.path==format!("/v1/tasks/{}/edit",edit.ticket.id) && token==Some(edit.edit_token)=>self.accept_task_edit(id,edit),
                                _=>result=Err(Failure {message:crate::tr!("Reservierung nicht eindeutig bestätigt. Bitte dieselbe gespeicherte Anfrage abgleichen; keinen neuen Bearbeitungsversuch erzeugen.").into(),uncertain:true}),
                            }
                        }
                        if let Err(error) = &result {
                            let enqueue = match self.dialog {
                                Some(Dialog::TaskEditing { id: ticket, request: pending, enqueue: true, .. })
                                    if pending == id => Some(ticket),
                                _ => None,
                            };
                            if let (Some(ticket), Some(expected)) = (enqueue, request.body["expected_revision"].as_u64()) {
                                if !error.uncertain && self.online && request.server == self.server
                                    && self.snapshot.as_ref().is_some_and(|s| s.tickets.iter().any(|t|
                                        t.id == ticket && t.status == TicketState::Draft && t.revision.0 > expected))
                                {
                                    retry_draft_admission = Some(ticket);
                                }
                            }
                            if retry_draft_admission.is_none() {
                                self.write_failure_notice(error, toast_project, if enqueue.is_some() {
                                    crate::tr!("Intent konnte nicht eingereiht werden. Warte auf die Aktualisierung der Entwurfsliste und klicke erneut auf „Einreihen“.")
                                } else {
                                    crate::tr!("Intent konnte nicht zum Bearbeiten geöffnet werden. Details stehen im Log.")
                                });
                            }
                            self.action_errors.push((crate::overview::now_ms(), format!("{}: {}", request.label, error.message)));
                            if self.action_errors.len() > 50 { self.action_errors.remove(0); }
                        }
                    }
                    if let Some(request) = self.settings.pending.iter().find(|r| r.id == id
                        && r.server == self.server && r.path.starts_with("/v1/projects/")
                        && r.path.ends_with("/pause"))
                    {
                        if let Ok(value) = &result {
                            match serde_json::from_value::<Project>(value.clone()) {
                                Ok(project) if request.path == format!("/v1/projects/{}/pause", project.id)
                                    && request.body["paused"].as_bool() == Some(project.paused) =>
                                {
                                    let paused = project.paused;
                                    if let Some(snapshot) = &mut self.snapshot {
                                        if let Some(current) = std::sync::Arc::make_mut(snapshot).projects.iter_mut()
                                            .find(|p| p.id == project.id && p.revision.0 < project.revision.0)
                                        {
                                            *current = project;
                                        }
                                    }
                                     self.project_notice(ToastKind::Success, toast_project, if paused { crate::tr!("Projekt pausiert.") } else { crate::tr!("Projekt fortgesetzt.") });
                                }
                                _ => result = Err(Failure { message: crate::tr!("Projektpause nicht eindeutig bestätigt.").into(), uncertain: true }),
                            }
                        }
                        if let Err(error) = &result {
                            self.write_failure_notice(error, toast_project, error.message.clone());
                        }
                    }
                    let mut task_notice = None;
                    if let Some(request) = self.settings.pending.iter().find(|r| r.id == id && r.method == "POST"
                        && r.path.starts_with("/v1/tasks/") && r.path.ends_with("/return-to-draft")).cloned()
                    {
                        if let Ok(value) = &result {
                            match serde_json::from_value::<DraftReset>(value.clone()) {
                                Ok(reset) if request.path == format!("/v1/tasks/{}/return-to-draft", reset.ticket_id)
                                    && request.body["previous_command"] == serde_json::json!(reset.command_id)
                                    && request.body["request_id"] == serde_json::json!(reset.request_id) =>
                                {
                                    if request.server == self.server {
                                        if let Some(s) = &mut self.snapshot {
                                            let s = std::sync::Arc::make_mut(s);
                                            if s.tickets.iter().any(|t| t.id == reset.ticket_id && t.execution_command == Some(reset.command_id))
                                                && !s.draft_resets.iter().any(|d| d.request_id == reset.request_id)
                                            {
                                                s.draft_resets.push(reset);
                                            }
                                        }
                                    }
                                }
                                _ => result = Err(Failure { message: crate::tr!("Zurück zum Entwurf konnte nicht angefordert werden. Details stehen im Log.").into(), uncertain: true }),
                            }
                        }
                        if let Err(error) = &result {
                            self.write_failure_notice(error, toast_project,
                                crate::tr!("Zurück zum Entwurf konnte nicht angefordert werden. Details stehen im Log."));
                            self.action_errors.push((crate::overview::now_ms(), format!("{}: {}", request.label, error.message)));
                        }
                    }
                    if let Some(request) = self.settings.pending.iter().find(|r| r.id == id
                        && r.method == "POST" && r.path.starts_with("/v1/tasks/") && r.path.ends_with("/action")).cloned()
                    {
                        if let Ok(value) = &result {
                            let receipt = serde_json::from_value::<RunIntentAction>(request.body.clone()).ok()
                                .zip(serde_json::from_value::<Ticket>(value.clone()).ok())
                                .filter(|(action, ticket)| request.path == format!("/v1/tasks/{}/action", ticket.id)
                                    && ticket.revision.0 > action.expected_revision.0
                                    && (action.action != IntentAction::Accept || ticket.status == TicketState::Accepted));
                            if let Some((action, ticket)) = receipt {
                                if let Some(snapshot) = self.snapshot.as_mut().filter(|_| request.server == self.server) {
                                    if let Some(current) = std::sync::Arc::make_mut(snapshot).tickets.iter_mut()
                                        .find(|t| t.id == ticket.id && t.revision.0 < ticket.revision.0)
                                    { *current = ticket; }
                                }
                                task_notice = Some(match action.action {
                                    IntentAction::Requeue => crate::tr!("Intent erneut eingereiht."),
                                    IntentAction::Implement => crate::tr!("Implementierung eingereiht."),
                                    IntentAction::Validate => crate::tr!("Validierung eingereiht."),
                                    IntentAction::Merge => crate::tr!("Merge-Auftrag eingereiht."),
                                    IntentAction::Accept => crate::tr!("Intent abgenommen."),
                                }.into());
                            } else {
                                result = Err(Failure { message: "Unexpected intent action receipt".into(), uncertain: true });
                            }
                        }
                        if let Err(error) = &result {
                            self.write_failure_notice(error, toast_project,
                                crate::tr!("Aktion konnte nicht eingereiht werden. Öffne das Menü erneut. Details stehen im Log."));
                            self.action_errors.push((crate::overview::now_ms(), format!("{}: {}", request.label, error.message)));
                        }
                    }
                    if let Some(request) = self.settings.pending.iter().find(|r| r.id == id
                        && r.method == "POST" && r.path.starts_with("/v1/tasks/")
                        && (r.path.ends_with("/retry") || r.path.ends_with("/accept-solution"))).cloned()
                    {
                        let accept = request.path.ends_with("/accept-solution");
                        let action = if accept { "accept-solution" } else { "retry" };
                        if let Ok(value) = &result {
                            match serde_json::from_value::<Ticket>(value.clone()) {
                                Ok(ticket) if request.path == format!("/v1/tasks/{}/{action}", ticket.id)
                                    && ((ticket.execution_command.is_some()
                                        && serde_json::to_value(ticket.execution_command).ok().as_ref() != Some(&request.body["previous_command"]))
                                        || (ticket.status != TicketState::Draft && ticket.execution_command.is_none()
                                            && ticket.requested_session.is_none()
                                            && matches!(ticket.status.lifecycle(), TicketState::Backlog | TicketState::Ready))
                                         || (accept && ticket.status == TicketState::IntegrationCheckoutResume
                                            && serde_json::to_value(ticket.execution_command).ok().as_ref() == Some(&request.body["previous_command"]))) =>
                                {
                                    if request.server == self.server {
                                        let intent = ticket.id;
                                        if let Some(snapshot) = &mut self.snapshot {
                                            if let Some(current) = std::sync::Arc::make_mut(snapshot).tickets.iter_mut()
                                                .find(|t| t.id == intent && t.revision.0 <= ticket.revision.0)
                                            { *current = ticket; }
                                        }
                                        if !accept && self.active_tab.checked_sub(1).and_then(|index| self.tabs.get(index))
                                            .is_some_and(|tab| tab.intent == Some(intent))
                                        {
                                            self.select_intent_tab(intent, None);
                                        }
                                    }
                                    task_notice = Some(if accept { crate::tr!("Lösung angenommen.") } else { crate::tr!("Intent erneut eingereiht.") }.into());
                                }
                                _ => result = Err(Failure { message: crate::tr!("Erneutes Einreihen nicht eindeutig bestätigt.").into(), uncertain: true }),
                            }
                        }
                        if let Err(error) = &result {
                             self.write_failure_notice(error, toast_project, if accept {
                                 crate::tr!("Lösung konnte nicht angenommen werden. Details stehen im Log.")
                             } else { crate::tr!("Intent konnte nicht erneut eingereiht werden. Details stehen im Log.") });
                            self.action_errors.push((crate::overview::now_ms(), format!("{}: {}", request.label, error.message)));
                        }
                    }
                    if let Some(request) = self.settings.pending.iter().find(|request| request.id == id
                        && request.method == "DELETE"
                        && request.path.strip_prefix("/v1/projects/").is_some_and(|id| id.parse::<ProjectId>().is_ok())).cloned()
                    {
                        if let Ok(value) = &result {
                            match serde_json::from_value::<Project>(value.clone()) {
                                Ok(project) if project.deleted && request.path == format!("/v1/projects/{}", project.id) => {
                                    if request.server == self.server {
                                        if let Some(snapshot) = &mut self.snapshot {
                                            std::sync::Arc::make_mut(snapshot).projects.retain(|current| current.id != project.id);
                                        }
                                        if self.settings.project == Some(project.id) {
                                            self.set_project(None);
                                        }
                                    }
                                    task_notice = Some(crate::tr!("Projekt gelöscht.").into());
                                }
                                _ => result = Err(Failure {
                                    message: crate::tr!("Löschen des Projekts nicht eindeutig bestätigt.").into(),
                                    uncertain: true,
                                }),
                            }
                        }
                        if let Err(error) = &result {
                            self.write_failure_notice(error, toast_project,
                                crate::tr!("Projekt konnte nicht gelöscht werden. Bitte den aktuellen Projektstand prüfen."));
                            self.action_errors.push((crate::overview::now_ms(), format!("{}: {}", request.label, error.message)));
                        }
                    }
                    let offline_task = self.settings.offline_tasks.iter().find(|t| t.sync_request == Some(id)).cloned();
                    if let (Some(task), Ok(value)) = (&offline_task, &result) {
                        let confirmed = serde_json::from_value::<Ticket>(value.clone()).ok().is_some_and(|ticket|
                            ticket.status == TicketState::Draft && ticket.project_id == task.draft.project
                                && ticket.prompt.as_deref() == Some(task.draft.prompt.as_str())
                                && ticket.images == task.draft.images && ticket.files == task.draft.files);
                        if !confirmed {
                            result = Err(Failure { message: crate::tr!("Offline-Übertragung nicht eindeutig als Server-Entwurf bestätigt.").into(), uncertain: true });
                        }
                    }
                    if let Some((request, intent, implementation)) = self.settings.pending.iter().find(|r| r.id == id)
                        .and_then(|r| completed_prompt_target(r).map(|(intent, implementation)| (r.clone(), intent, implementation)))
                    {
                        if let Ok(value) = &result {
                            if let Some(mut ticket) = serde_json::from_value::<Ticket>(value.clone()).ok()
                                 .filter(|t| t.id == intent && if implementation { t.status == TicketState::ImplementationQueued }
                                     else { t.status.is_discussion() && !t.status.completed() })
                            {
                                let saved_root = self.settings.session_prompts.iter().find(|saved|
                                    saved.draft.server == request.server && serde_json::json!(saved.id) == request.body["request_id"])
                                    .and_then(|saved| saved.draft.requested_session);
                                self.settings.session_prompts.retain(|saved| saved.draft.server != request.server
                                    || serde_json::json!(saved.id) != request.body["request_id"]);
                                if request.server == self.server {
                                    if let Some(tab) = self.tabs.iter_mut().find(|tab| Some(tab.root) == saved_root) {
                                        tab.intent = Some(intent);
                                        if implementation { tab.implementation_after = Some(ticket.revision); }
                                        else { tab.discussion_after = Some(ticket.revision); }
                                        if let Some(prompt) = crate::conversation::SubmittedPrompt::from_request(&request.body) {
                                            self.queued_session_prompts.insert((tab.root, id), (Some(intent), ticket.execution_command, prompt));
                                        }
                                    }
                                    if let Some(snapshot) = &mut self.snapshot {
                                        if let Some(current) = std::sync::Arc::make_mut(snapshot).tickets.iter_mut()
                                            .find(|t| t.id == intent && t.revision.0 < ticket.revision.0)
                                        {
                                            for image in &mut ticket.images { image.data.clear(); }
                                            for file in &mut ticket.files { file.data.clear(); }
                                            *current = ticket;
                                        }
                                    }
                                    task_notice = Some(if implementation { crate::tr!("Folgeprompt zur Umsetzung eingereiht.") }
                                        else { crate::tr!("Diskussionsprompt eingereiht.") }.into());
                                }
                            } else {
                                 result = Err(Failure { message: "Die Factory-Antwort passt nicht zum gesendeten Prompt.".into(), uncertain: true });
                            }
                        }
                        if let Err(error) = &result {
                            if !error.uncertain || !self.delivery_retry_after.contains_key(&id) {
                                self.write_failure_notice(error, toast_project,
                                    if implementation { crate::tr!("Folgeprompt konnte nicht eingereiht werden. Der Entwurf bleibt erhalten.") }
                                    else { crate::tr!("Diskussionsprompt konnte nicht gesendet werden. Der Entwurf bleibt erhalten.") });
                                self.action_errors.push((crate::overview::now_ms(), error.message.clone()));
                                if self.action_errors.len() > 50 { self.action_errors.remove(0); }
                            }
                        }
                    }
                    if let Some(request) = self.settings.pending.iter().find(|r| r.id == id
                        && r.server == self.server && r.path.starts_with("/v1/tasks/")
                        && r.path.ends_with("/discussion")).cloned()
                    {
                        if let Ok(value) = &result {
                            let ticket_id = request.path.split('/').nth(3).and_then(|id| id.parse::<TicketId>().ok());
                            if let Some(ticket) = serde_json::from_value::<Ticket>(value.clone()).ok()
                                .filter(|ticket| Some(ticket.id) == ticket_id)
                            {
                                task_notice = match request.body["action"].as_str() {
                                    Some("close") => Some(crate::tr!("Diskussion abgeschlossen.").into()),
                                    Some("resume") => Some(crate::tr!("Diskussion fortgesetzt.").into()),
                                    Some("implement") => Some(crate::tr!("Umsetzung eingereiht.").into()),
                                    _ => None,
                                };
                                if let Some(s) = self.snapshot.as_mut() {
                                    let s = std::sync::Arc::make_mut(s);
                                    if let Some(current) = s.tickets.iter_mut().find(|t| t.id == ticket.id && t.revision.0 < ticket.revision.0) {
                                        if let Some(root) = current.execution_command.and_then(|id| s.commands.iter().find(|c| c.id == id))
                                            .map(RunnerCommand::session_root)
                                        {
                                             if ticket.status.is_discussion() && !ticket.status.completed() {
                                                if !s.manual_sessions.contains(&root) { s.manual_sessions.push(root); }
                                            } else {
                                                s.manual_sessions.retain(|id| *id != root);
                                            }
                                        }
                                        *current = ticket.clone();
                                    }
                                }
                                if let Some(source) = self.discussion_implementation_requests.get(&id).copied() {
                                    self.follow_discussion_implementation(source, &ticket);
                                }
                            }
                        } else if let Err(error) = &result {
                            self.write_failure_notice(error, toast_project,
                                crate::tr!("Diskussionsaktion abgelehnt. Prüfe, ob die laufende Antwort abgeschlossen ist."));
                        }
                    }
                    if let Some(request) = self.settings.pending.iter().find(|r| r.id == id
                        && r.server == self.server && r.path.starts_with("/v1/commands/") && r.path.ends_with("/steer-prompt")).cloned()
                    {
                        if let Ok(value) = &result {
                            if *value == request.body {
                                let target = serde_json::from_value::<SteerSessionPrompt>(request.body).ok()
                                    .map(|r| (r.command_id, r.prompt_request_id));
                                for (_, _, prompt) in self.queued_session_prompts.values_mut() {
                                    if prompt.steering == target { prompt.steering = None; }
                                }
                            } else {
                                result = Err(Failure { message: crate::tr!("Session-Prompt nicht eindeutig bestätigt.").into(), uncertain: true });
                            }
                        }
                        if let Err(error) = &result {
                            if !error.uncertain || !self.delivery_retry_after.contains_key(&id) {
                                self.write_failure_notice(error, toast_project,
                                    crate::tr!("Jetzt senden war nicht möglich. Die normale Zustellung bleibt unverändert."));
                                self.action_errors.push((crate::overview::now_ms(), error.message.clone()));
                                if self.action_errors.len() > 50 { self.action_errors.remove(0); }
                            }
                        }
                    }
                    if let Some(request) = self.settings.pending.iter().find(|r| r.id == id
                        && r.path.starts_with("/v1/commands/") && r.path.ends_with("/queued-prompt")).cloned()
                    {
                        if let Ok(value) = &result {
                            match serde_json::from_value::<QueuedPromptReceipt>(value.clone()) {
                                Ok(receipt) if request.path == format!("/v1/commands/{}/queued-prompt", receipt.root)
                                    && request.body["request_id"] == serde_json::json!(receipt.request_id) => {
                                    if request.server == self.server {
                                        if let Some(mut prompt) = crate::conversation::SubmittedPrompt::from_request(&request.body) {
                                             if !receipt.continuation {
                                                 prompt.native_message_id = Some(queued_prompt_message_id(receipt.request_id));
                                                 prompt.steering = Some((receipt.command_id, receipt.request_id));
                                             }
                                             self.queued_session_prompts.insert((receipt.root, id), (None, Some(receipt.command_id), prompt));
                                             crate::tab_activity::prompt_accepted(self,receipt.root);
                                        }
                                    }
                                    self.settings.session_prompts.retain(|saved| saved.draft.server != request.server || saved.id != receipt.request_id);
                                }
                                _ => result = Err(Failure { message: crate::tr!("Session-Prompt nicht eindeutig bestätigt.").into(), uncertain: true }),
                            }
                        }
                    }
                    if let Some(request) = self.settings.pending.iter().find(|r| r.id == id
                        && r.path.starts_with("/v1/commands/")
                        && (r.path.ends_with("/manual") || r.path.ends_with("/manual-prompt"))).cloned()
                    {
                        let is_prompt = request.path.ends_with("/manual-prompt");
                        let root = request.path.split('/').nth(3).and_then(|part| part.parse::<CommandId>().ok());
                        if let (Ok(value), Some(root)) = (&result, root) {
                            if is_prompt {
                                if let Some(ManualPromptReceipt { command: mut cmd, waiting_for_previous }) =
                                    serde_json::from_value::<ManualPromptReceipt>(value.clone()).ok()
                                    .filter(|receipt| receipt.command.session_root() == root
                                        && receipt.command.agent_spec.as_ref().is_some_and(|s| s.manual_turn))
                                {
                                    if request.server == self.server {
                                        if let Some(prompt) = crate::conversation::SubmittedPrompt::from_request(&request.body) {
                                             self.queued_session_prompts.insert((root, id), (None, Some(cmd.id), prompt));
                                             crate::tab_activity::prompt_accepted(self,root);
                                        }
                                    }
                                    self.settings.session_prompts.retain(|saved| saved.draft.server != request.server
                                        || serde_json::json!(saved.id) != request.body["request_id"]);
                                    if let Some(s) = self.snapshot.as_mut().filter(|_| request.server == self.server) {
                                        let s = std::sync::Arc::make_mut(s);
                                        if let Some(spec) = cmd.agent_spec.as_mut() {
                                            for image in &mut spec.images { image.data.clear(); }
                                            for file in &mut spec.files { file.data.clear(); }
                                        }
                                        if let Some(previous) = cmd.agent_spec.as_ref().and_then(|spec| spec.continuation.as_ref()) {
                                            // Don't override a snapshot that already includes a later handoff.
                                            if s.tickets.iter().any(|t| t.execution_command == Some(previous.previous_command_id)
                                                && !matches!(t.status.lifecycle(), TicketState::Done | TicketState::Cancelled))
                                                && !s.manual_sessions.contains(&root) && !s.commands.iter().any(|c| c.id == cmd.id)
                                            {
                                                if cmd.agent_spec.as_ref().is_some_and(|spec|spec.discussion) {
                                                    s.manual_sessions.push(root);
                                                }
                                                s.session_closures.retain(|closure| closure.root_command_id != root);
                                            }
                                        }
                                        if !s.commands.iter().chain(&s.deferred_manual_turns).any(|current| current.id == cmd.id) {
                                            if waiting_for_previous { s.deferred_manual_turns.push(cmd); }
                                            else { s.commands.push(cmd); }
                                        }
                                    }
                                } else {
                                    result = Err(Failure { message: crate::tr!("Session-Prompt nicht eindeutig bestätigt.").into(), uncertain: true });
                                }
                            } else if let (Some(manual), Some(s)) = (value.as_bool(),
                                self.snapshot.as_mut().filter(|_| request.server == self.server))
                            {
                                let sessions = &mut std::sync::Arc::make_mut(s).manual_sessions;
                                sessions.retain(|session| *session != root);
                                if manual { sessions.push(root); }
                            }
                        }
                        if let Err(error) = &result {
                            if !is_prompt {
                                self.write_failure_notice(error, toast_project,
                                    crate::tr!("Die Session-Steuerung konnte nicht gewechselt werden."));
                                self.action_errors.push((crate::overview::now_ms(), error.message.clone()));
                            }
                        }
                    }
                    if let Some((project, desktop)) = self.settings.pending.iter()
                        .find(|r| r.id == id && r.server == self.server)
                        .and_then(|r| crate::project_sync_view::local_target_removal(&r.method, &r.path))
                        .filter(|_| result.is_ok())
                    {
                        crate::project_sync_view::target_removed(self, project, desktop);
                        task_notice = Some(crate::tr!("Registrierung entfernt. Dateien bleiben erhalten.").into());
                    }
                    if let Some(request) = self.settings.pending.iter().find(|r| r.id == id &&
                        r.path.starts_with("/v1/devices/") && r.path.ends_with("/revoke")).cloned()
                    {
                        if let Ok(value) = &result {
                            match serde_json::from_value::<Device>(value.clone()) {
                                Ok(device) if device.revoked && request.path == format!("/v1/devices/{}/revoke", device.id) => {
                                    for cached in self.responses.values_mut() {
                                        if let Ok(serde_json::Value::Array(entries)) = cached {
                                            for entry in entries {
                                                if entry["id"] == serde_json::json!(device.id) && entry.get("revoked").is_some() {
                                                    *entry = serde_json::json!(device);
                                                }
                                            }
                                        }
                                    }
                                    task_notice = Some(crate::tr!("Gerätezugang widerrufen.").into());
                                }
                                _ => result = Err(Failure { message: crate::tr!("Gerätewiderruf nicht eindeutig bestätigt.").into(), uncertain: true }),
                            }
                        }
                        if let Err(error) = &result {
                            if !error.uncertain { self.notice_error(crate::tr!("Widerruf abgelehnt. Prüfe deinen Admin-Zugang.")); }
                            self.action_errors.push((crate::overview::now_ms(), crate::tr!("Gerätezugang: {}", error.message)));
                        }
                    }
                     // A follow-up submission returns an Intent receipt, not a Chat.
                     if let Some(request) = self.settings.pending.iter().find(|r| r.id == id &&
                         (r.path == "/v1/directs" || r.path.starts_with("/v1/directs/") && !r.path.contains("/finish/intent/"))).cloned()
                    {
                        match &result {
                            Ok(value) if request.method == "DELETE"
                                && !(request.body["only_if_empty"] == true
                                    && serde_json::from_value::<directs::Direct>(value.clone())
                                        .is_ok_and(|direct| !direct.is_unused())) => {
                                if request.server == self.server {
                                    if let Ok(direct) = serde_json::from_value::<CommandId>(value["id"].clone()) {
                                        // Deletion also ends navigation ownership of an unused chat.
                                        // Otherwise the next frame tries to discard the removed row again.
                                        if self.last_chat.as_ref().is_some_and(|(server, previous, _)|
                                            *server == request.server && previous.id == direct) {
                                            self.last_chat = None;
                                        }
                                        if let Some(s) = &mut self.snapshot {
                                            std::sync::Arc::make_mut(s).directs.retain(|d| d.id != direct);
                                        }
                                        if let Some(index) = self.tabs.iter().position(|tab| tab.direct_id == Some(direct)) {
                                            self.tabs.remove(index);
                                            if self.active_tab == index + 1 { self.active_tab = 0; }
                                            else if self.active_tab > index + 1 { self.active_tab -= 1; }
                                        }
                                        self.session_prompts.remove(&direct);
                                    }
                                }
                            }
                            Ok(_) if request.server != self.server && request.path.ends_with("/archive") => {}
                            Ok(value) => {
                                if let Ok(direct) = serde_json::from_value::<directs::Direct>(value.clone()) {
                                    if request.path == "/v1/directs" {
                                        crate::directs::seed_created_chat(self, id, &request.server, &direct);
                                    }
                                    if let Some(s) = &mut self.snapshot {
                                        let directs = &mut std::sync::Arc::make_mut(s).directs;
                                        directs.retain(|previous| previous.id != direct.id);
                                        directs.insert(0, direct.clone());
                                    }
                                      if request.path == "/v1/directs" && request.server == self.server {
                                          let open = self.chat_creation.take().is_some_and(|(request_id, tab, page)|
                                              request_id == id && tab == self.active_tab && page == self.page()
                                                  && self.settings.project == Some(direct.project_id));
                                          if open {
                                              if self.page() == Page::Sessions { self.sessions_closed = false; }
                                              self.open_direct(&direct);
                                          } else if request.server == self.server {
                                              crate::directs::discard_unused_chat(self, &direct);
                                          }
                                     } else if request.path == format!("/v1/directs/{}/archive", direct.id)
                                         && direct.state == directs::DirectState::Archived {
                                         task_notice = Some(crate::tr!("Chat archiviert.").into());
                                     } else if request.path.ends_with("/prompt") {
                                        if request.server == self.server {
                                             if let Some(prompt) = crate::conversation::SubmittedPrompt::from_request(&request.body) {
                                                 // A durable receipt may still point at an earlier turn.
                                                 let execution = self.snapshot.as_ref().filter(|s|
                                                     crate::directs::durable_prompt_queue(s, &direct))
                                                     .and_then(|_| serde_json::from_value(request.body["request_id"].clone()).ok())
                                                     .map(directs::prompt_command_id)
                                                     .or_else(|| direct.root_command_id.and(direct.current_command_id));
                                                 if execution.is_none() {
                                                     self.queued_session_prompts.retain(|(session, _), (_, command, _)|
                                                         *session != direct.id || command.is_some());
                                                 }
                                                  self.queued_session_prompts.insert((direct.id, id), (None, execution, prompt));
                                                  crate::tab_activity::prompt_accepted(self,direct.id);
                                             }
                                        }
                                        self.settings.session_prompts.retain(|saved|
                                            saved.draft.server != request.server || serde_json::json!(saved.id) != request.body["request_id"]);
                                    }
                                }
                            }
                            Err(error) if session_prompt_target(&request).is_none() => {
                                self.write_failure_notice(error, toast_project, error.message.clone());
                                self.action_errors.push((crate::overview::now_ms(), error.message.clone()));
                            }
                            Err(_) => {}
                        }
                    }
                    if let Some(request) = self.settings.pending.iter().find(|r| r.id == id &&
                        r.path.starts_with("/v1/commands/") && r.path.ends_with("/prompt")).cloned()
                    {
                        if let Ok(value) = &result {
                            match serde_json::from_value::<Ticket>(value.clone()) {
                                 Ok(mut ticket) if ticket.requested_session.is_some_and(|root|
                                     request.path == format!("/v1/commands/{root}/prompt")) => {
                                     if request.server == self.server && !self.snapshot.as_ref().is_some_and(|s|
                                         s.tickets.iter().any(|current| current.id == ticket.id && current.session_prompt_request.is_some())) {
                                         if let Ok(request_id) = serde_json::from_value(request.body["request_id"].clone()) {
                                             for image in &mut ticket.images { image.data.clear(); }
                                             for file in &mut ticket.files { file.data.clear(); }
                                             self.confirmed_session_prompts.insert(request_id, ticket.clone());
                                         }
                                     }
                                    self.settings.session_prompts.retain(|saved|
                                        saved.draft.server != request.server || serde_json::json!(saved.id) != request.body["request_id"]);
                                    if request.server == self.server {
                                        let root = ticket.requested_session.unwrap();
                                        if let Some(prompt) = crate::conversation::SubmittedPrompt::from_request(&request.body) {
                                            self.queued_session_prompts.insert((root, id), (Some(ticket.id), ticket.execution_command, prompt));
                                        }
                                        if let Some(tab) = self.tabs.iter_mut().find(|tab| Some(tab.root) == ticket.requested_session) {
                                            tab.next_poll = Instant::now();
                                        }
                                    }
                                }
                                _ => result = Err(Failure { message: crate::tr!("Session-Prompt nicht eindeutig bestätigt.").into(), uncertain: true }),
                            }
                        }
                    }
                    if let Err(error) = &result {
                        if let Some(request) = self.settings.pending.iter().find(|r| r.id == id && session_prompt_target(r).is_some()) {
                            self.action_errors.push((crate::overview::now_ms(), format!("Session-Prompt ({} · {}): {}", request.server, request.path, error.message)));
                            if self.action_errors.len() > 50 { self.action_errors.remove(0); }
                            if !error.uncertain || !self.delivery_retry_after.contains_key(&id) {
                                self.write_failure_notice(error, toast_project,
                                    crate::tr!("Session-Prompt nicht gesendet: {}", error.message));
                            }
                        }
                    }
                    if let Some(ticket_id) = self.settings.pending.iter().find(|r| r.id == id && r.method == "DELETE" && r.server == self.server)
                        .and_then(|r| r.path.strip_prefix("/v1/tasks/"))
                        .and_then(|raw| raw.strip_suffix("/intent").or_else(|| raw.strip_suffix("/inactive")).unwrap_or(raw).parse::<TicketId>().ok())
                    {
                        if result.as_ref().is_ok_and(|value|
                            value["id"] == serde_json::json!(ticket_id) && value["status"] == "cancelled")
                        {
                            self.confirmed_intent_deletions.insert(ticket_id);
                            self.intent_archive.remove(ticket_id);
                            self.task_payloads.remove(&ticket_id);
                            if let Some(snapshot) = &mut self.snapshot {
                                std::sync::Arc::make_mut(snapshot).tickets.retain(|t| t.id != ticket_id);
                            }
                            self.notice(crate::tr!("Intent gelöscht."));
                        } else {
                            if result.is_ok() {
                                result = Err(Failure { message: "Unexpected delete receipt".into(), uncertain: true });
                            }
                            if let Err(error) = &result {
                                self.action_errors.push((crate::overview::now_ms(), error.message.clone()));
                                if self.action_errors.len() > 50 { self.action_errors.remove(0); }
                                self.write_failure_notice(error, toast_project,
                                    crate::tr!("Der Intent konnte nicht gelöscht werden."));
                            }
                        }
                    }
                    let project_update = self.settings.pending.iter().any(|r| r.id == id
                        && crate::dialogs::is_project_update(&r.method, &r.path));
                    if let Err(error) = &result {
                        if self.settings.pending.iter().any(|r| r.id == id
                            && r.method == "POST" && r.path.starts_with("/v1/questions/") && r.path.ends_with("/answer"))
                        {
                            self.write_failure_notice(error, toast_project,
                                crate::tr!("Antwort konnte nicht abgegeben werden. Der Entwurf bleibt erhalten."));
                            self.action_errors.push((crate::overview::now_ms(), error.message.clone()));
                            if self.action_errors.len() > 50 { self.action_errors.remove(0); }
                        }
                    }
                    let batch_update = self.settings.project_saves.iter().any(|save| save.server == self.server && save.request() == id);
                    if project_update {
                        match &result {
                            Ok(value) => {
                                if let (Ok(project), Some(snapshot)) = (
                                    serde_json::from_value::<Project>(value.clone()), &mut self.snapshot,
                                ) {
                                    if let Some(current) = std::sync::Arc::make_mut(snapshot).projects.iter_mut()
                                        .find(|p| p.id == project.id && p.revision.0 < project.revision.0)
                                    {
                                        *current = project;
                                    }
                                }
                                 if !batch_update { self.project_notice(ToastKind::Success, toast_project, crate::tr!("Projekteinstellungen gespeichert.")); }
                            }
                            Err(error) if !batch_update => self.write_failure_notice(error, toast_project,
                                crate::tr!("Projekteinstellungen konnten nicht gespeichert werden.")),
                            Err(_) => {}
                        }
                    }
                    if let Ok(value) = &result {
                        let mut queued_submission = None;
                        if let Some(request) = self.settings.pending.iter().find(|r| r.id == id) {
                            if request.method == "DELETE" {
                                let deleted = request.path.strip_prefix("/v1/tasks/").and_then(|path| {
                                    let (id, suffix) = path.split_once('/').unwrap_or((path, ""));
                                    if !matches!(suffix, "" | "intent" | "inactive") { return None; }
                                    id.parse::<TicketId>().ok()
                                });
                                if let Some(ticket) = deleted {
                                    self.settings.task_drafts.retain(|d| d.server != request.server || d.ticket != Some(ticket));
                                }
                            }
                            self.settings.form_drafts.retain(|draft| {
                                draft.server != request.server
                                    || draft.path != request.path
                                    || draft.method != request.method
                                    || !crate::dialogs::same_form_body(&request.method, &request.path, &draft.body, &request.body)
                            });
                            if let Some((submitted, implementer, local_mcps)) =
                                crate::model_settings::submitted(&request.path, &request.body)
                            {
                                let matches_draft = |d: &crate::persistence::TaskDraft| {
                                    d.server == request.server
                                        && d.project == submitted.task.project_id
                                        && d.ticket == submitted.task.id
                                        && d.revision == submitted.task.expected_revision
                                        && d.requested_session == submitted.task.requested_session
                                        && d.requested_runner == submitted.runner_selection.and_then(|selection| selection.runner_id)
                                        && d.prompt == submitted.task.prompt
                                        && d.images == submitted.task.images
                                        && d.files == submitted.files
                                        && d.implementer == implementer
                                        && d.local_mcps == local_mcps
                                };
                                if request.path.starts_with("/v1/directs/") {
                                    let direct=request.path.split('/').nth(3).and_then(|id|id.parse::<CommandId>().ok());
                                    self.settings.direct_intent_drafts.retain(|d| Some(d.direct)!=direct || !matches_draft(&d.draft));
                                } else {
                                    self.settings.task_drafts.retain(|d| !matches_draft(d));
                                }
                                 task_notice = Some(if request.path.starts_with("/v1/directs/") && value["status"] == "done" {
                                     crate::tr!("Intent archiviert.").into()
                                 } else if submitted.draft {
                                    crate::tr!("Entwurf gespeichert.").into()
                                } else if let Some(key) = value["key"].as_str().filter(|key| !key.trim().is_empty()) {
                                    crate::tr!("Intent {key} eingereiht.", key = key)
                                } else {
                                    crate::tr!("Aufgabe eingereiht.").into()
                                });
                                if !submitted.draft && submitted.task.id.is_some() && request.server == self.server {
                                    queued_submission = Some(submitted.task);
                                }
                            }
                            if request.path.starts_with("/v1/questions/") && request.path.ends_with("/answer") {
                                if let Ok(question) =
                                    serde_json::from_value::<Question>(value.clone())
                                {
                                    if request.path == format!("/v1/questions/{}/answer", question.id)
                                        && question.answer_request.is_some_and(|id|
                                            serde_json::json!(id) == request.body["request_id"])
                                    {
                                        if question.state == QuestionState::Answered {
                                            self.settings.question_drafts.retain(|d| {
                                                d.server != request.server || d.question != question.id
                                            });
                                        }
                                        if let Some(snapshot) = self.snapshot.as_mut().filter(|_| request.server == self.server) {
                                            if let Some(current) = std::sync::Arc::make_mut(snapshot)
                                                .questions.iter_mut().find(|q| q.id == question.id
                                                    && q.update_seq.0 < question.update_seq.0)
                                            {
                                                *current = question;
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        if let Some(submitted) = queued_submission {
                            self.apply_queued_draft(&submitted, value);
                        }
                    }
                    if let Some(local) = offline_task {
                        match &result {
                            Ok(value) => {
                                self.settings.offline_tasks.retain(|task| task.id != local.id);
                                if let (Ok(ticket), Some(snapshot)) = (serde_json::from_value::<Ticket>(value.clone()), &mut self.snapshot) {
                                    let snapshot = std::sync::Arc::make_mut(snapshot);
                                    if !snapshot.tickets.iter().any(|t| t.id == ticket.id) { snapshot.tickets.push(ticket); }
                                }
                                task_notice = Some(crate::tr!("Offline-Aufgabe als Server-Entwurf übertragen.").into());
                            }
                            Err(error) => {
                                if let Some(task) = self.settings.offline_tasks.iter_mut().find(|t| t.id == local.id) {
                                    task.sync_error = Some(error.message.clone());
                                    if !error.uncertain { task.sync_request = None; }
                                }
                                self.action_errors.push((crate::overview::now_ms(), crate::tr!("Offline-Aufgabe ({}): {}", local.project_name, error.message)));
                                 self.write_failure_notice(error, toast_project, crate::tr!("Offline-Aufgabe konnte noch nicht übertragen werden. Sie bleibt lokal erhalten."));
                            }
                        }
                        self.settings_dirty = true;
                    }
                    if let Some(message) = task_notice {
                           self.push_toast(ToastKind::Success, toast_logo, message);
                    }
                    if let Err(error) = &result {
                        let task_submission = self.settings.pending.iter().any(|r| r.id == id
                            && crate::model_settings::submitted(&r.path, &r.body).is_some());
                        let first_failure = !self.delivery_retry_after.contains_key(&id);
                        if task_submission {
                            self.action_errors.push((crate::overview::now_ms(), error.message.clone()));
                            if self.action_errors.len() > 50 { self.action_errors.remove(0); }
                            if !error.uncertain || first_failure {
                                self.write_failure_notice(error, toast_project,
                                    crate::tr!("Intent konnte nicht gespeichert werden. Dein Entwurf bleibt erhalten. Details stehen im Log."));
                            }
                        }
                        if error.uncertain {
                            self.delivery_retry_after.insert(id, Instant::now() + Duration::from_secs(15));
                        }
                    }
                    if result.is_ok() {
                        if let Some((server, direct)) = self.settings.pending.iter().find(|r| r.id == id)
                            .and_then(|r| r.path.strip_prefix("/v1/directs/")
                                .and_then(|rest| rest.split_once("/finish/intent/"))
                                .and_then(|(raw, _)| raw.parse::<CommandId>().ok())
                                .map(|direct| (r.server.clone(), direct)))
                        {
                            self.pending_chat_archive_questions.push((server, direct));
                        }
                    }
                    if let Some(request) = self.settings.pending.iter().find(|r| r.id == id).cloned() {
                        if result.as_ref().is_err_and(|error| !error.uncertain) {
                            let roots: Vec<_> = self.tabs.iter()
                                .filter(|tab| tab.direct_id.is_some() && prompt_targets_root(&request, tab, tab.root))
                                .filter_map(|tab| tab.direct_id).collect();
                            for root in roots {
                                if let Some(mut composer) = self.session_prompts.remove(&root) {
                                    composer.restore_rejected_session_prompt(&request);
                                    composer.persist(self);
                                    self.session_prompts.insert(root, composer);
                                }
                            }
                        }
                        let composers: Vec<_> = self.session_prompts.iter()
                            .filter(|(_, composer)| composer.draft.server == request.server
                                && serde_json::json!(composer.id) == request.body["request_id"])
                            .map(|(&root, _)| root).collect();
                        for root in composers {
                            let mut composer = self.session_prompts.remove(&root).unwrap();
                            if composer.complete_session_prompt(&request, &result) { composer.persist(self); }
                            self.session_prompts.insert(root, composer);
                        }
                    }
                    if result.is_ok() || result.as_ref().is_err_and(|e| !e.uncertain) {
                        if let Some(key) = self.settings.pending_direct_actions.remove(&id) {
                            if result.is_ok() {
                                self.settings.executed_direct_actions.insert(key);
                            }
                        }
                        self.settings.pending.retain(|r| r.id != id);
                        self.settings.pending_chat_prompts.remove(&id);
                        self.delivery_retry_after.remove(&id);
                        self.discussion_implementation_requests.remove(&id);
                        self.settings_dirty = true;
                    }
                    self.factory_flow.accept_result(id, result.as_ref().err().map(|error| error.message.as_str()),
                        result.as_ref().is_err_and(|error| error.uncertain));
                    self.responses.insert(id, result);
                    if let Some(ticket) = retry_draft_admission {
                        self.enqueue_draft(ticket);
                    }
                }
                Event::OverviewArchive(root, request, result) => {
                    crate::overview::receive_activity(self, root, request, result);
                }
                Event::SessionQuestions(root,ids,result) => {
                    if let Some(tab)=self.tabs.iter_mut().find(|tab|tab.root==root) {
                        for id in &ids {tab.question_details_loading.remove(id);}
                        match result {
                            Ok(questions)=>{
                                tab.question_details_failed=false;
                                for question in questions {
                                    if !ids.contains(&question.id) || question_metadata_only(&question) {continue;}
                                    if let Some(current)=self.snapshot.as_mut().and_then(|s|
                                        std::sync::Arc::make_mut(s).questions.iter_mut().find(|q|q.id==question.id)) {
                                        if current.update_seq!=question.update_seq || current.state!=question.state {continue;}
                                        *current=question.clone();
                                    }
                                    tab.remember_question(&question);
                                }
                                if tab.question_details.len()>64 {
                                    let visible=self.snapshot.as_ref().map(|s|s.questions.iter().map(|q|q.id).collect::<BTreeSet<_>>()).unwrap_or_default();
                                    tab.question_details.retain(|id,_|visible.contains(id));
                                }
                            }
                            Err(error)=>{
                                tab.question_details_failed=true;
                                self.notice_error(crate::tr!("Frage konnte nicht geladen werden. Bitte erneut versuchen."));
                                self.record_gui_log(Severity::Error, error);
                            }
                        }
                    }
                }
                Event::Archive(id, request, mode, result) => {
                    let mut failed_history = None;
                    if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.loading.get(&id) == Some(&(request, mode))) {
                        tab.loading.remove(&id);
                        let validated = result.and_then(|p| {
                            let valid_cursor = match mode {
                                ArchiveRead::Newer(after) => p.next_before.is_none() && p.next_after >= after
                                    && (!p.more_newer || p.next_after > after)
                                    && p.entries.iter().all(|e|e.sequence>after
                                        || p.next_after>after && p.positions.contains_key(&e.sequence)),
                                ArchiveRead::Older(Some(before)) => !p.more_newer
                                    && p.next_before.is_none_or(|next| next > 0 && next != before),
                                _ => !p.more_newer && p.next_before != Some(0),
                            };
                            if !valid_cursor || p.entries.iter().any(|e| e.sequence == 0 || e.sample_revision == 0)
                            {
                                Err(crate::tr!("Ungültige Archivseite; bisheriger Verlauf bleibt erhalten.").into())
                            } else {
                                Ok(p)
                            }
                        });
                        match validated {
                            Ok(p) => {
                                tab.archive_errors.remove(&id);
                                tab.initialized.insert(id);
                                if !matches!(mode, ArchiveRead::Older(_)) && !p.entries.is_empty()
                                    && tab.archives.values().all(Vec::is_empty)
                                {
                                    // A reopened tab can inherit an egui scroll offset. Start at
                                    // the end again when the first actual messages arrive.
                                    tab.follow = true;
                                    tab.scroll_to_end = true;
                                }
                                if !matches!(mode, ArchiveRead::Newer(_)) {
                                    tab.older_cursors.remove(&id);
                                    if let Some(before) = p.next_before { tab.older_cursors.insert(id, before); }
                                }
                                if matches!(mode, ArchiveRead::Older(_)) {
                                    tab.history_prepended = true;
                                }
                                // An older page can observe a newer server revision. Never advance
                                // the forward cursor (or conclude the live scan) from that page.
                                if !matches!(mode, ArchiveRead::Older(Some(_))) {
                                    tab.cursors.insert(id, p.next_after);
                                    if p.more_newer { tab.next_poll = Instant::now(); }
                                    if let Some(status) = &p.status {
                                        let mut status = status.clone();
                                        status.final_scan_complete &= p.next_after >= p.latest_sequence;
                                        tab.statuses.insert(id, status);
                                    }
                                }
                                let values = tab.archives.entry(id).or_default();
                                let first_load = matches!(mode, ArchiveRead::Latest | ArchiveRead::Older(None)) && values.is_empty();
                                for entry in p.entries {
                                    let message_id =
                                        entry.message["id"].as_str().unwrap_or("").to_string();
                                    let position = p.positions.get(&entry.sequence).copied().unwrap_or(entry.sequence);
                                    // A position repair can arrive with the SAME content
                                    // revision. It is not a new message or a minimum cursor.
                                    if !tab.show_versions && tab.position_observed_at.get(&message_id).is_none_or(|seen|*seen<=p.latest_sequence) {
                                        tab.message_positions.insert(message_id.clone(),position);
                                        tab.position_observed_at.insert(message_id.clone(),p.latest_sequence);
                                    }
                                    if first_load {
                                        values.push(std::sync::Arc::new(entry));
                                        continue;
                                    }
                                    if !tab.show_versions {
                                        if values.iter().any(|old| {
                                            old.message["id"] == message_id
                                                && old.sequence >= entry.sequence
                                        }) {
                                            continue;
                                        }
                                        values.retain(|old| old.message["id"] != message_id);
                                    }
                                    if !values.iter().any(|v| v.sequence == entry.sequence) {
                                        values.push(std::sync::Arc::new(entry));
                                    }
                                }
                            }
                            Err(e) => {
                                if matches!(mode, ArchiveRead::Older(_)) {
                                    self.action_errors.push((crate::overview::now_ms(), e));
                                    if self.action_errors.len() > 50 { self.action_errors.remove(0); }
                                    failed_history = Some(tab.project);
                                } else {
                                    tab.archive_errors.insert(id, e);
                                }
                            }
                        }
                        if let Some(snapshot) = self.snapshot.as_ref().filter(|_| self.online) {
                            tab.start_requested_older(snapshot, &self.backend, &mut self.next_request);
                        }
                    }
                    if let Some(project) = failed_history {
                        self.project_notice(ToastKind::Warning, Some(project),
                            crate::tr!("Ältere OpenCode-Einträge konnten nicht geladen werden. Bitte „Ältere Einträge laden“ erneut wählen. Der bisherige Verlauf bleibt erhalten."));
                    }
                }
                Event::QuestionImage(server, question, result) if server == self.server => {
                    let pending = self.settings.pending.iter().any(|r| r.server == server
                        && r.path == format!("/v1/questions/{question}/answer"));
                    if !pending && self.snapshot.as_ref().is_some_and(|s| s.questions.iter()
                        .any(|q| q.id == question && crate::model::needs_answer(q))) {
                        match result {
                            Ok(image) => if let Some(draft) = self.settings.question_drafts.iter_mut()
                                .find(|draft| draft.server == server && draft.question == question) {
                                draft.images.push(image);
                                if let Err(error) = validate_images(&draft.images) {
                                    draft.images.pop();
                                    self.notice_error(error);
                                } else { self.settings_dirty = true; }
                            },
                            Err(error) => self.notice_error(error),
                        }
                    }
                }
                Event::QuestionImage(..) => {},
                Event::Attachment(target, result) => match result {
                    Ok(attachment) => {
                        let dialog_task = match &mut self.dialog {
                            Some(Dialog::Task(task)) if !task.read_only && task.id == target && task.request.is_none() => Some(task.as_mut()),
                            _ => None,
                        };
                        let session_prompt = dialog_task.is_none();
                        let task = dialog_task.or_else(|| self.session_prompts.values_mut()
                            .find(|task| task.id == target && task.request.is_none()).map(|task| task.as_mut()));
                        if let Some(task) = task {
                            match attachment {
                                InputAttachment::Image(v) => task.draft.images.push(v),
                                InputAttachment::File(v) => task.draft.files.push(v),
                            }
                            let error = validate_images(&task.draft.images)
                                .and_then(|()| validate_files(&task.draft.files)).err();
                            let project = task.draft.project;
                            if !session_prompt {
                                task.error = error.map(str::to_string);
                            }
                            task.dirty = true;
                            task.refocus_prompt();
                            if let Some(error) = error.filter(|_| session_prompt) {
                                self.project_notice(ToastKind::Error, Some(project), error);
                            }
                        } else {
                            self.notice(crate::tr!("Anhang gehört zu einem anderen oder bereits gesendeten Entwurf und wurde nicht übernommen."));
                        }
                    }
                    Err(e) => self.notice_error(e),
                },
                Event::ProjectSyncStatus(project, request, view) => {
                    crate::project_sync_view::receive_status(self, project, request, view);
                }
                Event::Statistics(target,request,result) => crate::statistics::receive(self,target,request,result),
                Event::StatisticsChanged(id) => crate::statistics::changed(self,&id),
                Event::ProviderUsage(request, rows) => crate::ai_providers::receive(self,request,rows),
                Event::TabStatus(request, statuses) => {
                    crate::tab_activity::receive(self, request, statuses);
                }
                Event::IntegrationPage(project, revision, result) => {
                    crate::project_sync_view::receive_integrations(self, project, revision, result);
                }
                Event::LocalCopyFolder(project, path) => {
                    if self.local_copy_picker.as_ref().is_some_and(|(_, id)| *id == project) {
                        if let (Some((server, _)), Some(path)) = (self.local_copy_picker.take(), path) {
                            self.settings.local_copies.retain(|c| c.server != server || c.project != project);
                            self.settings.local_copies.push(crate::persistence::LocalCopy { import_existing: false, server: server.clone(), project, path });
                            self.backend.persist(self.settings.clone());
                            if self.server == server {
                                self.local_copy_status.remove(&project);
                                self.clear_local_copy_error(project);
                                self.sync_details.refresh = true;
                                self.project_notice(ToastKind::Success, Some(project), crate::tr!("Lokaler Ordner zugeordnet."));
                            }
                        }
                    }
                }
                Event::Merger(project,result)=>crate::project_merger_view::receive(self,project,result),
                Event::MergerTask(project,id,intent,result)=>crate::project_merger_view::receive_task(self,project,id,intent,result),
                Event::LocalTargets(project, request, result) => {
                    crate::project_sync_view::receive_targets(self, project, request, result);
                }
                Event::LocalTarget(project,report)=>{
                    let failed=report.phase==factory_protocol::project_sync::TargetPhase::Unavailable;
                    let changed=self.local_copy_status.get(&project).is_none_or(|old|old.phase!=report.phase);
                    self.local_copy_status.insert(project,report);
                    if failed && changed && !self.local_copy_error_toasts.contains_key(&project) {
                        let id = self.push_toast(ToastKind::Error, self.toast_logo(Some(project)),
                            crate::tr!("Lokale Kopie konnte nicht synchronisiert werden. Pfad, Dateirechte und Git-Zustand prüfen.").into());
                        self.local_copy_error_toasts.insert(project, id);
                    } else if self.local_copy_status.get(&project).is_some_and(|report|
                        report.phase == factory_protocol::project_sync::TargetPhase::Current) {
                        self.clear_local_copy_error(project);
                    }
                }
                Event::LocalSyncFailure(project,error)=>{
                    self.clear_local_copy_error(project);
                    let id=self.push_toast(ToastKind::Error,self.toast_logo(Some(project)),error.clone());
                    self.local_copy_error_toasts.insert(project,id);
                    let error=format!("Local checkout {project}: {error}");
                    if self.action_errors.last().is_none_or(|(_,old)|old!=&error) {
                        self.action_errors.push((crate::overview::now_ms(),error));
                        if self.action_errors.len()>50 {self.action_errors.remove(0);}
                    }
                }
                Event::TaskHistory(dialog, before, result) => {
                    if let Some(Dialog::Task(task) | Dialog::IntentHistory { task, .. }) = &mut self.dialog {
                        if task.id == dialog {
                            task.receive_history(before, result);
                        }
                    }
                }
                Event::TaskPayload(id, revision, request, result) => {
                    if self.task_loading.get(&id) != Some(&request) {
                        continue;
                    }
                    self.task_loading.remove(&id);
                    match result {
                        Ok(ticket)
                            if ticket.revision == revision
                                && self.snapshot.as_ref().is_some_and(|s| {
                                    s.tickets
                                        .iter()
                                        .any(|t| t.id == id && t.revision == revision)
                                }) =>
                        {
                            self.task_errors.remove(&id);
                            self.remember_task_payload(ticket);
                        }
                        Ok(_) => {
                            self.task_errors.insert(id, (revision, crate::tr!("Aufgabe während des Ladens geändert. Aktuellen Stand prüfen und erneut laden.").into()));
                        }
                        Err(error) => {
                            self.task_errors.insert(id, (revision, error));
                        }
                    }
                }
                Event::IntentContext(id,result) => {
                    self.intent_context_pending.remove(&id);
                    match result {
                        Ok(context) => {
                            self.intent_review_outcomes.entry(id).or_default().extend(context.review_outcomes);
                            if let Some(integration) = context.integration {
                                self.intent_integrations.insert(id,std::sync::Arc::new(integration));
                            }
                            self.offline_restart_revisions.remove(&id);
                            if context.runner_offline { self.offline_restart_revisions.insert(id, context.intent.revision); }
                            let phases=context.commands.clone();
                            self.session_context_loaded.extend(context.commands.iter().map(RunnerCommand::session_root));
                            if let Some(next)=context.next_before { self.intent_context_next.insert(id,next); }
                            else { self.intent_context_next.remove(&id); }
                            if let Some(snapshot)=&mut self.snapshot {
                                let snapshot=std::sync::Arc::make_mut(snapshot);
                                snapshot.intent_problems.retain(|problem| problem.ticket_id != id);
                                snapshot.intent_problems.extend(context.problem);
                                if !snapshot.tickets.iter().any(|t|t.id==context.intent.id && t.revision.0>context.intent.revision.0) {
                                    snapshot.tickets.retain(|t| t.id!=context.intent.id);
                                    snapshot.tickets.push(context.intent.list_ticket());
                                }
                                for command in context.commands {
                                    if snapshot.commands.iter().any(|c|c.id==command.id
                                        && matches!(c.state,CommandState::Succeeded|CommandState::Failed)
                                        && matches!(command.state,CommandState::Pending|CommandState::Accepted)) {continue;}
                                    snapshot.commands.retain(|c| c.id!=command.id);
                                    snapshot.commands.push(command);
                                }
                                snapshot.commands.sort_by_key(|c|(c.created_unix_ms,c.id));
                                for stream in context.streams {
                                    snapshot.streams.retain(|w| w.id!=stream.id);
                                    snapshot.streams.push(stream);
                                }
                                for question in context.questions {
                                    snapshot.questions.retain(|q| q.id!=question.id);
                                    snapshot.questions.push(question);
                                }
                            }
                            self.indexed_contexts.insert(id);
                            if let Some((_,execution,details))=self.opening_indexed_intent.filter(|(ticket,_,_)| *ticket==id) {
                                self.opening_indexed_intent=None;
                                self.finish_open_intent(id,execution,details);
                            }
                            for tab in self.tabs.iter_mut().filter(|tab|tab.intent==Some(id)) {
                                tab.remember_phases(phases.clone());
                            }
                        }
                        Err(error) => {
                            if let Some((_, execution, details)) = self.opening_indexed_intent.filter(|(ticket, _, _)| *ticket == id) {
                                self.opening_indexed_intent=None;
                                // The selected Intent can use the compact view and read its
                                // transcript independently of the additional phase history.
                                let can_open = !self.confirmed_intent_deletions.contains(&id) && self.snapshot.as_ref().is_some_and(|snapshot| {
                                    self.ticket_for_view(snapshot, id).is_some_and(|ticket|
                                        execution.is_none() || Self::intent_tab_command(snapshot, ticket, execution).is_some())
                                });
                                if !can_open || !self.finish_open_intent(id, execution, details) {
                                    self.notice_error(crate::tr!("Intent-Daten konnten nicht geladen werden. Kachel erneut öffnen, um es noch einmal zu versuchen."));
                                }
                            }
                             self.record_gui_log(Severity::Error, format!("Intent context {id}: {error}"));
                        }
                    }
                }
                Event::IntentPhaseRefresh(id,result) => {
                    if self.tabs.iter().any(|tab|tab.intent==Some(id)) {
                        match result {
                            Ok(context) => {
                                self.intent_review_outcomes.entry(id).or_default().extend(context.review_outcomes);
                                // Activity and execution detail refreshes read the
                                // snapshot, not only the phase navigation cache.
                                // A finished command cannot become active again
                                // through a delayed context response.
                                let phases = context.commands.into_iter().map(|command| {
                                    let Some(snapshot) = self.snapshot.as_mut() else { return command; };
                                    let snapshot = std::sync::Arc::make_mut(snapshot);
                                    if let Some(current) = snapshot.commands.iter_mut().find(|c| c.id == command.id) {
                                        if matches!(current.state, CommandState::Pending | CommandState::Accepted)
                                            || matches!(command.state, CommandState::Succeeded | CommandState::Failed) {
                                            *current = command;
                                        }
                                        current.clone()
                                    } else {
                                        snapshot.commands.push(command.clone());
                                        command
                                    }
                                }).collect::<Vec<_>>();
                                if let Some(snapshot) = &mut self.snapshot {
                                    std::sync::Arc::make_mut(snapshot).commands.sort_by_key(|c| (c.created_unix_ms, c.id));
                                }
                                for tab in self.tabs.iter_mut().filter(|tab| tab.intent == Some(id)) {
                                    tab.remember_phases(phases.iter().cloned());
                                }
                                if let Some(integration) = context.integration {
                                    self.intent_integrations.insert(id,std::sync::Arc::new(integration));
                                } else {self.intent_integrations.remove(&id);}
                            }
                             Err(error) => self.record_gui_log(Severity::Error, format!("Intent phases {id}: {error}")),
                        }
                    }
                }
                Event::NotificationRead(_,_) => continue,
                Event::SessionExecution(root, id, result) => {
                    if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.root == root) {
                        tab.execution_details_loading.remove(&id);
                        match result {
                            Ok(command) if command.id == id && (command.session_root() == root
                                || tab.intent.is_some() && tab.intent_history.commands.contains_key(&id)) => {
                                if tab.intent.is_some() && tab.intent_history.commands.contains_key(&id) {
                                    tab.remember_phases([command.clone()]);
                                }
                                if tab.execution_details.len() >= 8 && !tab.execution_details.contains_key(&id) {
                                    if let Some(old) = tab.execution_details.keys().copied().find(|old| *old != id) {
                                        tab.execution_details.remove(&old);
                                    }
                                }
                                tab.execution_details.insert(id, command);
                            }
                            Ok(_) => {}
                            Err(error) => {
                                 self.record_gui_log(Severity::Error,
                                    format!("Session execution {id}: {error}"));
                                self.notice_error(crate::tr!("Archivierter Intent konnte nicht geöffnet werden."));
                            }
                        }
                    }
                }
                Event::SessionContext(root,before,result) => {
                    self.session_context_loading.remove(&root);
                    match result {
                        Ok(context) => {
                            self.session_context_errors.remove(&root);
                            if let Some(tab)=self.tabs.iter_mut().find(|tab|tab.root==root) {
                                tab.question_details_failed=false;
                                for question in &context.questions {
                                    if !question_metadata_only(question) {
                                        tab.remember_question(question);
                                    }
                                }
                                if tab.question_details.len()>64 {
                                    let keep=context.questions.iter().map(|q|q.id).collect::<BTreeSet<_>>();
                                    tab.question_details.retain(|id,q|keep.contains(id) || question_blocks_prompt(q));
                                }
                            }
                            self.session_context_loaded.insert(root);
                            if let Some(next)=context.next_before { self.session_context_next.insert(root,next); }
                            else { self.session_context_next.remove(&root); }
                            if let Some(snapshot)=&mut self.snapshot {
                                let snapshot=std::sync::Arc::make_mut(snapshot);
                                let ids=context.commands.iter().map(|c|c.id).collect::<BTreeSet<_>>();
                                if before.is_none() { snapshot.questions.retain(|q|!ids.contains(&q.command_id)); }
                                for command in context.commands {
                                    snapshot.commands.retain(|c|c.id!=command.id);
                                    snapshot.commands.push(command);
                                }
                                snapshot.commands.sort_by_key(|c|(c.created_unix_ms,c.id));
                                for stream in context.streams {
                                    snapshot.streams.retain(|w|w.id!=stream.id);
                                    snapshot.streams.push(stream);
                                }
                                for question in context.questions {
                                    snapshot.questions.retain(|q|q.id!=question.id);
                                    snapshot.questions.push(question);
                                }
                            }
                        }
                        Err(error) => {
                            self.session_context_errors.insert(root, error.clone());
                             self.record_gui_log(Severity::Error, format!("Session context {root}: {error}"));
                            self.notice_error(crate::tr!("Archivierter Intent konnte nicht geöffnet werden."));
                        }
                    }
                }
                Event::IntentArchivePage(request, result) => {
                    if let Some(error) = self.intent_archive.receive(request, result, &self.confirmed_intent_deletions) {
                         self.record_gui_log(Severity::Error, format!("Intent archive: {error}"));
                        self.notice_error(crate::tr!("Intent-Archiv konnte nicht geladen werden."));
                    }
                }
                Event::OpenArchivedIntent(request, result) => {
                    let Some((_, id, project, generation)) = self.opening_archived_intent.filter(|open| open.0 == request) else { continue; };
                    self.opening_archived_intent = None;
                    if self.confirmed_intent_deletions.contains(&id) { continue; }
                    match result {
                        Ok(ticket) if ticket.id == id && ticket.project_id == project => {
                            self.remember_task_payload(ticket);
                            if self.active_tab == 0 && self.page() == Page::Tasks && self.task_filter == 2
                                && self.settings.project == Some(project) && self.intent_archive.generation == generation
                            {
                                self.view_intent(id);
                            }
                        }
                        result => {
                             if let Err(error) = result { self.record_gui_log(Severity::Error, format!("Archived intent {id}: {error}")); }
                            self.notice_error(crate::tr!("Archivierter Intent konnte nicht geöffnet werden."));
                        }
                    }
                }
                Event::Preview(key, result) => {
                    for cache in self.lists.values_mut() {
                        cache.list.reset();
                    }
                    let max_texture_side = self
                        .backend
                        .context()
                        .input(|input| input.max_texture_side);
                    let result = result.and_then(|pixels| {
                        if pixels.width() <= max_texture_side
                            && pixels.height() <= max_texture_side
                        {
                            Ok(pixels)
                        } else {
                            Err(crate::tr!(
                                "Bildvorschau überschreitet die maximale Texturgröße des Geräts."
                            )
                            .into())
                        }
                    });
                    self.previews.insert(
                        key.clone(),
                        Some(result.map(|pixels| {
                            self.backend.context().load_texture(
                                key,
                                pixels,
                                egui::TextureOptions::LINEAR,
                            )
                        })),
                    );
                }
                Event::Saved(result) => match result {
                    Ok(v) => self.notice_success(crate::tr!("Gespeichert: {v}", v = v)),
                    Err(e) => self.notice_error(e),
                },
                Event::LocalRunners(report) => {
                    use crate::local_runners::{Outcome, Report};
                    let Report { runners, outcome } = report;
                    crate::model_settings::claude_runner_result(self, &outcome);
                    self.local_runners_busy = false;
                    self.restarting_runner = None;
                    self.restoring_local_runners = false;
                    if let Some(runners) = runners { self.local_runners = runners; }
                    match outcome {
                        Outcome::ClaudeConsentSaved(message) => {
                            self.restore_local_runners_at = Some(Instant::now());
                            self.notice(message);
                        }
                        Outcome::Finished(Some(message)) | Outcome::Waiting(message) => self.notice(message),
                        Outcome::Finished(None) => {},
                        Outcome::RetryRestore { server } => {
                            if self.server == server && self.backend.is_connected() {
                                self.restore_local_runners_at = Some(Instant::now() + Duration::from_secs(5));
                            }
                        }
                        Outcome::Failed { diagnostic, message } => {
                            let message = message.unwrap_or_else(|| diagnostic.clone());
                            self.action_errors.push((crate::overview::now_ms(), diagnostic));
                            if self.action_errors.len() > 50 {
                                self.action_errors.remove(0);
                            }
                            self.notice_error(message);
                        }
                    }
                },
                Event::LocalProgress(step) => {
                    if let Some(progress) = &mut self.local_startup { progress.advance(step); }
                },
                Event::Local(result) => match result {
                    Ok(c) => {
                        let runner_error = c.runner_error;
                        if let Some(progress) = &mut self.local_startup {
                            progress.advance(crate::local_startup::Step::Connection);
                            progress.runner_warning = runner_error.as_ref()
                                .map(|error| crate::local_runners::local_factory_runner_notice(error).to_owned())
                                .or_else(|| (!c.runner_ready).then(|| crate::tr!("Runner wird nach der Verbindung automatisch weiter gestartet.").into()));
                        }
                        if let Err(e) = self.connect_with_credential(c.server, c.token, Some(c.credential_file)) {
                            if let Some(progress) = &mut self.local_startup { progress.fail(e.clone()); }
                            self.notice_error(e);
                        } else {
                            if self.local_startup.is_none() { self.dialog = None; }
                            if let Some(error) = runner_error {
                                let message = crate::local_runners::local_factory_runner_notice(&error);
                                self.action_errors.push((crate::overview::now_ms(), error));
                                if self.action_errors.len() > 50 { self.action_errors.remove(0); }
                                self.notice_error(message);
                            }
                        }
                    }
                    Err(e) => {
                        self.local_startup.get_or_insert_with(Default::default).fail(e.clone());
                        self.notice_error(e);
                    }
                },
                Event::Access(result) => {
                    self.access = result.ok();
                }
                Event::History(result) => {
                    self.events_loading = false;
                    match result {
                        Ok(p) => {
                            self.events.initialized = true;
                            self.event_before = p.next_before;
                            for event in p.events {
                                self.event_cursor = self.event_cursor.max(event.sequence);
                                self.events.push(event);
                            }
                        }
                        Err(e) => self.notice_error(e),
                    }
                }
            }
        }
        if !cfg!(test) && self.take_due_local_runner_restore(Instant::now()) {
            self.manage_local_runners(crate::local_runners::Action::Restore);
        }
        crate::project_settings::advance_background(self);
    }
    pub(crate) fn poll_tabs(&mut self) {
        if !self.online {
            return;
        }
        let assigned_intent = self.active_tab.checked_sub(1).and_then(|index| self.tabs.get(index))
            .filter(|tab| tab.awaiting_session && tab.implementation_after.is_none() && tab.discussion_after.is_none())
            .and_then(|tab| tab.intent)
            .filter(|id| self.snapshot.as_ref().is_some_and(|s| s.tickets.iter()
                .find(|ticket| ticket.id == *id)
                .is_some_and(|ticket| current_intent_run(s, ticket)
                    .is_some_and(|run| intent_run_stage(run) != "Orchestrator"))));
        if let Some(id) = assigned_intent {
            let phase = self.tabs[self.active_tab - 1].phase_log;
            self.select_intent_tab(id, None);
            self.tabs[self.active_tab - 1].phase_log = phase;
        }
        let index = self.active_tab.checked_sub(1).filter(|&index| index < self.tabs.len())
            .map(|index| self.resolve_discussion_transition(index));
        let Some(snapshot) = &self.snapshot else {
            return;
        };
        if let Some(tab) = index.and_then(|index| self.tabs.get_mut(index)).filter(|tab| !tab.awaiting_session) {
            tab.start_requested_older(snapshot, &self.backend, &mut self.next_request);
            if Instant::now() < tab.next_poll {
                return;
            }
            tab.next_poll = Instant::now() + Duration::from_secs(2);
            if let Some(command) = viewed_execution(snapshot, tab.root, tab.selected_execution) {
                let stale = tab.execution_details.get(&command.id).is_none_or(|detail|
                    detail.state != command.state || detail.agent_progress.as_ref().map(|p| p.phase)
                        != command.agent_progress.as_ref().map(|p| p.phase));
                if stale && tab.execution_details_loading.insert(command.id) {
                    self.backend.session_execution(tab.root, command.id);
                }
            }
            // Start with just the newest run. Older runs belong to backward
            // pagination; only follow live changes for runs we have opened.
            let integration = tab.showing_intent_integrator(Some(snapshot));
            let mut commands = tab.archive_sources(snapshot).into_iter().enumerate().filter_map(|(i, id)|
                ((integration || i == 0 || tab.initialized.contains(&id)) && !tab.loading.contains_key(&id)
                    && !tab.statuses.get(&id).is_some_and(|s| s.final_scan_complete)).then_some(id)
            ).collect::<Vec<_>>();
            if !commands.is_empty() {
                let count = commands.len();
                commands.rotate_left(tab.archive_poll_offset % count);
                let slots = 4usize.saturating_sub(tab.loading.len());
                tab.archive_poll_offset = (tab.archive_poll_offset % count + slots.min(count)) % count;
                for id in commands.into_iter().take(slots) {
                    let request = self.next_request;
                    self.next_request += 1;
                    let mode = if tab.initialized.contains(&id) {
                        ArchiveRead::Newer(tab.cursors.get(&id).copied().unwrap_or(0))
                    } else {
                        ArchiveRead::Latest
                    };
                    tab.loading.insert(id, (request, mode));
                    self.backend.archive(id, mode, request, tab.show_versions);
                }
            }
        }
    }

    pub(crate) fn load_older_archive(&mut self, index: usize) {
        let Some(snapshot) = &self.snapshot else { return; };
        let tab = &mut self.tabs[index];
        if !self.online || tab.loading_older() || tab.older_archive(snapshot).is_none() { return; }
        tab.older_requested = true;
        tab.start_requested_older(snapshot, &self.backend, &mut self.next_request);
    }
}
impl App {
    pub(crate) fn native_attachment_target(&self) -> Option<crate::backend::AttachmentTarget> {
        if let Some(target) = self.clipboard_image_target() {
            return Some(crate::backend::AttachmentTarget::Prompt(target));
        }
        if !self.online || self.dialog.is_some() || self.image_preview.is_some() { return None; }
        let (root, question) = self.question_attachment_target?;
        let index=self.active_tab.checked_sub(1)?;
        let tab = self.tabs.get(index)?;
        let current=self.snapshot.as_ref()?.questions.iter().find(|q|q.id==question && crate::model::needs_answer(q))?;
        let visible=if crate::intent_history_view::enabled(self,index) {
            tab.intent_history.commands.get(&current.command_id).map(RunnerCommand::session_root)
                .or_else(||tab.intent.map(|intent|CommandId(intent.0)))?
        } else {tab.direct_id.unwrap_or(tab.root)};
        if root != visible
            || self.settings.pending.iter().any(|r| r.server == self.server
                && r.path == format!("/v1/questions/{question}/answer"))
        { return None; }
        Some(crate::backend::AttachmentTarget::Question(question))
    }

    pub fn on_exit(&mut self) {
        if let Some((language, ack)) = self.language_save.take() {
            if matches!(ack.recv_timeout(Duration::from_secs(5)), Ok(Ok(()))) {
                self.settings.language = language;
            }
        }
        self.persist_window_drafts();
        if let Err(error) = self.backend.flush(self.settings.clone()) {
            eprintln!("{}", crate::tr!("YoloForge: Desktop-Settings beim Beenden: {error:#}", error = error));
        }
    }

    /// Window teardown saves local input only; chat/Intent lifecycle belongs to
    /// explicit user actions, not to the lifetime of a native window.
    pub(crate) fn persist_window_drafts(&mut self) {
        for (_, composer) in std::mem::take(&mut self.session_prompts) { composer.persist(self); }
        if let Some(settings) = self.factory_settings.take() {
            settings.persist(self);
        }
        if let Some(dialog) = self.dialog.take() {
            dialog.persist_drafts(self);
        }
    }
    pub fn clipboard_image_target(&self) -> Option<RequestId> {
        if self.image_preview.is_some() {
            return None;
        }
        let tab = match &self.dialog {
            Some(Dialog::Task(task)) if !task.read_only && task.request.is_none() => return Some(task.id),
            Some(_) => None,
            None => self.active_tab.checked_sub(1).and_then(|index| self.tabs.get(index)),
        }?;
        // The rendered composer already accounts for the current phase, questions,
        // session capabilities, and completed Intent follow-ups.
        let (root, target) = self.session_attachment_target?;
        let visible = tab.intent.filter(|_| self.active_tab.checked_sub(1)
            .is_some_and(|index| crate::intent_history_view::enabled(self, index)))
            .map(|intent| CommandId(intent.0)).unwrap_or(tab.direct_id.unwrap_or(tab.root));
        if !self.online || root != visible { return None; }
        self.session_prompts.get(&root)
            .filter(|composer| composer.id == target && composer.request.is_none())
            .map(|composer| composer.id)
    }

    pub(crate) fn poll_language_save(&mut self) {
        use std::sync::mpsc::TryRecvError;
        let result = self.language_save.as_ref().and_then(|(_, rx)| match rx.try_recv() {
            Ok(result) => Some(result.is_ok()),
            Err(TryRecvError::Disconnected) => Some(false),
            Err(TryRecvError::Empty) => None,
        });
        if let Some(saved) = result {
            let (language, _) = self.language_save.take().unwrap();
            if saved {
                self.settings.language = language;
                crate::i18n::set_language(language);
                // Persist the latest drafts too, in case another write was queued while saving.
                self.settings_dirty = true;
                self.notice_success(crate::tr!("Language saved."));
            } else {
                self.notice_error(crate::tr!("Could not save language. Please try again."));
            }
        }
    }

    pub(crate) fn window_title(&self) -> Cow<'static, str> {
        let tab = self.active_tab.checked_sub(1).and_then(|index| self.tabs.get(index));
        let caption = tab.and_then(|tab| self.snapshot.as_deref().and_then(|s| tab.intent_title(s))
            .or_else(|| tab.intent_caption.clone()))
            .unwrap_or_else(|| WINDOW_TITLE.to_owned());
        self.settings.project.and_then(|id| self.available_projects().iter().find(|p| p.id == id))
            .map_or_else(|| Cow::Owned(caption.clone()),
                |project| Cow::Owned(format!("{} — {caption}", project.name)))
    }

    pub fn update(&mut self, ctx: &egui::Context) {
        let preparation = crate::render_profile::Span::new("app.prepare");
        crate::directs::leave_unused_chat(self);
        self.poll_language_save();
        crate::i18n::set_language(self.settings.language);
        // Tiling compositors can ignore the requested minimum size. Keep controls
        // reachable even when native DPI scaling leaves fewer than 820 points.
        let native_size = ctx.content_rect().size() * ctx.zoom_factor();
        let zoom = (native_size.x / 820.0)
            .min(native_size.y / 560.0)
            .clamp(0.5, 1.0);
        if (ctx.zoom_factor() - zoom).abs() > 0.01 {
            ctx.set_zoom_factor(zoom);
        }
        if self.local_copy_generation!=self.backend.generation {
            self.local_copy_generation=self.backend.generation;
            self.local_copy_status.clear();
            for project in self.local_copy_error_toasts.keys().copied().collect::<Vec<_>>() {
                self.clear_local_copy_error(project);
            }
        }
        {
            let _span = crate::render_profile::Span::new("app.receive");
            self.receive();
        }
        crate::session_interrupt::input(ctx, self);
        crate::mcp_settings::tick(self);
        crate::project_merger_view::tick(self);
        self.poll_intent_phases();
        if self.snapshot.as_ref().is_some_and(|s|crate::model::server_supports(s,factory_protocol::project_sync::TARGETS_CAPABILITY)) {
            crate::project_sync_view::migrate_local_copy(self);
            self.backend.configure_local_copies(&self.server,&self.settings.local_copies);
        }
        // Delivery recovery must not depend on snapshot events: a timed-out
        // write may produce no event at all, especially on a quiet Factory.
        self.reconcile_deliveries(Instant::now(), false);
        crate::model_settings::tick(self);
        if let Some(snapshot) = &self.snapshot {
            for tab in &mut self.tabs {
                if tab.merger {continue;}
                if let Some(caption) = tab.intent_title(snapshot) {
                    tab.intent_caption = Some(caption);
                }
                if let Some(direct) = snapshot.directs.iter().find(|direct| match tab.direct_id {
                    Some(id) => direct.id == id,
                    None => tab.intent.is_none() && tab.project == direct.project_id
                        && direct.root_command_id == Some(tab.root),
                })
                {
                    tab.direct_id = Some(direct.id);
                    tab.root = direct.root_command_id.unwrap_or(direct.id);
                    tab.title = crate::directs::title(snapshot, direct);
                } else if let Some(command) = snapshot
                    .commands
                    .iter()
                    .find(|c| c.session_root() == tab.root)
                {
                    tab.title = session_title(snapshot, command);
                }
            }
        }
        self.poll_tabs();
        crate::releases::poll(self);
        if self.page() == Page::Diagnostics
            && self.active_tab == 0
            && self.online
            && !self.events_loading
            && Instant::now() >= self.next_events_poll
        {
            self.events_loading = true;
            self.next_events_poll = Instant::now() + Duration::from_secs(2);
            if !self.events.initialized {
                self.backend.history(None);
            } else {
                self.backend.events(self.event_cursor);
            }
        }
        drop(preparation);
        {
            let _span = crate::render_profile::Span::new("app.shell");
            self.draw_shell(ctx);
        }
        let _overlays = crate::render_profile::Span::new("app.overlays");
        self.handle_file_drop(ctx);
        self.draw_dialog(ctx);
        crate::statistics::show(ctx,self);
        if self.dialog.is_none() && self.image_preview.is_none() { crate::releases::show_dialog(ctx, self); }
        if self.dialog.is_none() && self.image_preview.is_none() {
            crate::project_merger_view::load_intent_validation_log(ctx,self);
            crate::project_merger_view::load_git_log(ctx,self);
            crate::project_merger_view::show_script_dialog(ctx,self);
            crate::conversation::show_transcript_dialog(ctx);
            crate::conversation::show_file_preview(ctx, self);
        }
        crate::design::file_drop_overlay(
            ctx,
            self.native_attachment_target().is_some(),
        );
        if self.settings_dirty && Instant::now() >= self.next_save {
            self.backend.persist(self.settings.clone());
            self.settings_dirty = false;
            self.next_save = Instant::now() + Duration::from_millis(500);
        }
        self.notices.retain(|toast| toast.1.elapsed() < Duration::from_secs(12));
        self.draw_toasts(ctx);
        ctx.request_repaint_after(Duration::from_millis(500));
        if self.screenshot.is_some()
            && !self.screenshot_requested
            && self.started.elapsed() > Duration::from_secs(3)
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            self.screenshot_requested = true;
        }
        for event in ctx.input(|i| i.events.clone()) {
            if let egui::Event::Screenshot { image, .. } = event {
                if let Some(path) = self.screenshot.take() {
                    self.backend.save_screenshot(path, image);
                }
            }
        }
        if self
            .exit_after_ms
            .is_some_and(|ms| self.started.elapsed() > Duration::from_millis(ms))
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        crate::directs::leave_unused_chat(self);
    }
}

pub(crate) fn configure_style(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "factory-bold".into(),
        egui::FontData::from_static(include_bytes!("../assets/DejaVuSans-Bold.ttf")).into(),
    );
    fonts.families.insert(
        egui::FontFamily::Name("factory-bold".into()),
        vec!["factory-bold".into()],
    );
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    fonts
        .families
        .entry(egui::FontFamily::Monospace)
        .or_default()
        .push("phosphor".into());
    ctx.set_fonts(fonts);
    ctx.set_visuals(egui::Visuals::dark());
    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(10.0, 10.0);
    style.spacing.button_padding = egui::vec2(14.0, 9.0);
    style.spacing.interact_size.y = 36.0;
    style.spacing.icon_spacing = 12.0;
    // Let popup placement and the viewport limit dropdowns, not an arbitrary
    // number of rows. ComboBox's ScrollArea still handles actual overflow.
    style.spacing.combo_height = f32::INFINITY;
    // Popup Areas otherwise start at 400 pt and their ScrollArea cannot grow
    // beyond that initial size. Areas constrain this to the actual viewport.
    style.spacing.default_area_size.y = f32::INFINITY;
    style.spacing.scroll = egui::style::ScrollStyle::solid();
    style.visuals.panel_fill = Color32::from_rgb(22, 25, 31);
    style.visuals.window_fill = Color32::from_rgb(30, 34, 42);
    style.visuals.extreme_bg_color = Color32::from_rgb(18, 21, 27);
    style.visuals.faint_bg_color = Color32::from_rgb(32, 37, 46);
    style.visuals.selection.bg_fill = Color32::from_rgb(35, 86, 142);
    style.visuals.widgets.inactive.bg_fill = Color32::from_rgb(42, 48, 59);
    style.visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(42, 48, 59);
    style.visuals.widgets.hovered.bg_fill = crate::design::HOVER_FILL;
    style.visuals.widgets.hovered.weak_bg_fill = crate::design::HOVER_FILL;
    style.visuals.widgets.active.bg_fill = crate::design::SELECTED_FILL;
    style.visuals.widgets.active.weak_bg_fill = crate::design::SELECTED_FILL;
    style.visuals.widgets.open.bg_fill = crate::design::HOVER_FILL;
    style.visuals.widgets.open.weak_bg_fill = crate::design::HOVER_FILL;
    for widget in [
        &mut style.visuals.widgets.inactive,
        &mut style.visuals.widgets.hovered,
        &mut style.visuals.widgets.active,
        &mut style.visuals.widgets.open,
    ] {
        widget.bg_stroke = egui::Stroke::NONE;
        widget.expansion = 0.0;
    }
    let divider = egui::Stroke::new(1.0_f32,crate::design::SEPARATOR_COLOR);
    style.visuals.widgets.noninteractive.bg_stroke = divider;
    style.visuals.window_stroke = divider;
    style.visuals.override_text_color = Some(Color32::from_rgb(231, 234, 240));
    style.visuals.interact_cursor = Some(egui::CursorIcon::PointingHand);
    style
        .text_styles
        .insert(egui::TextStyle::Body, egui::FontId::proportional(16.0));
    style
        .text_styles
        .insert(egui::TextStyle::Button, egui::FontId::proportional(16.0));
    style
        .text_styles
        .insert(egui::TextStyle::Heading, egui::FontId::proportional(27.0));
    style
        .text_styles
        .insert(egui::TextStyle::Small, egui::FontId::proportional(13.0));
    ctx.set_style(style);
    crate::design::install_interact_cursor(ctx);
}

pub fn badge(ui: &mut egui::Ui, text: impl Into<String>, color: Color32) {
    crate::design::badge_frame(crate::design::pill_fill(color)).show(ui, |ui| {
        ui.label(RichText::new(text.into()).color(Color32::WHITE).strong());
    });
}
pub fn status_badge(ui: &mut egui::Ui, text: impl Into<String>, color: Color32) {
    crate::design::status_badge(ui, text.into(), color, true);
}
pub fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(Color32::from_rgb(29, 33, 41))
        .stroke(egui::Stroke::new(1.0_f32, crate::design::SEPARATOR_COLOR))
        .corner_radius(10)
        .inner_margin(20)
        .outer_margin(egui::Margin::symmetric(0, 6))
}

#[cfg(test)]
mod toast_tests {
    use super::*;

    fn close_rect(ctx: &egui::Context, id: RequestId) -> egui::Rect {
        ctx.data(|d| d.get_temp(egui::Id::new(("test-toast-close", id)))).unwrap()
    }

    #[test]
    fn fresh_gui_has_no_active_factory_or_default_endpoint() {
        let app = App::new(&egui::Context::default(), String::new(), None, None);
        assert!(app.server.is_empty());
        assert!(!app.connection_active());
    }

    #[test]
    fn toast_vertical_padding_is_smaller_than_horizontal_padding() {
        fn frame(shape: &egui::Shape) -> Option<egui::Rect> {
            match shape {
                egui::Shape::Rect(rect) if rect.stroke.color == BLUE => Some(rect.rect),
                egui::Shape::Vec(shapes) => shapes.iter().find_map(frame),
                _ => None,
            }
        }
        let mut app = crate::tests::fixture();
        let message = "Global notice";
        app.notice(message);
        let ctx = app.backend.context().clone();
        let _ = ctx.run(egui::RawInput::default(), |ctx| app.draw_toasts(ctx));
        let output = ctx.run(egui::RawInput { time: Some(1.0), ..Default::default() }, |ctx| app.draw_toasts(ctx));
        let outer = output.shapes.iter().find_map(|shape| frame(&shape.shape)).unwrap();
        let text = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == message =>
                Some(text.galley.rect.translate(text.pos.to_vec2())),
            _ => None,
        }).unwrap();
        let close = close_rect(&ctx, app.notices[0].4);
        assert!(close.left() > text.right());
        let row = text.union(close);
        let (left, right) = (row.left() - outer.left(), outer.right() - row.right());
        let (top, bottom) = (row.top() - outer.top(), outer.bottom() - row.bottom());
        assert!((left - right).abs() <= 1.0 && (top - bottom).abs() <= 1.0);
        assert!(top.min(bottom) > 0.0 && top.max(bottom) < left.min(right));
    }

    #[test]
    fn desktop_toasts_have_equal_width_and_aligned_close_buttons() {
        fn frames(shape: &egui::Shape, rects: &mut Vec<egui::Rect>) {
            match shape {
                egui::Shape::Rect(rect) if rect.stroke.color == BLUE => rects.push(rect.rect),
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| frames(shape, rects)),
                _ => {}
            }
        }
        for width in [280.0, 1200.0] {
            let mut app = crate::tests::fixture();
            app.notice("OK");
            app.notice("A notification with a longer message that wraps onto several lines.");
            let mut png = std::io::Cursor::new(Vec::new());
            image::DynamicImage::new_rgba8(1, 1).write_to(&mut png, image::ImageFormat::Png).unwrap();
            let logo = ProjectLogo {
                png_base64: base64::Engine::encode(&base64::engine::general_purpose::STANDARD, png.get_ref()),
            };
            app.push_toast(ToastKind::Info, Some((Some(logo), "Project".into())), "Project notice".into());
            let ctx = app.backend.context().clone();
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 560.0));
            for time in [0.0, 1.0, 2.0] {
                let output = ctx.run(egui::RawInput {
                    screen_rect: Some(screen), time: Some(time), ..Default::default()
                }, |ctx| app.draw_toasts(ctx));
                if time == 0.0 { continue; } // Area sizing pass is not painted.
                let mut rects = Vec::new();
                for shape in &output.shapes {
                    frames(&shape.shape, &mut rects);
                }
                assert_eq!(rects.len(), 3);
                let expected_width = (width - 68.0).clamp(80.0, 400.0) + 30.0;
                let close = close_rect(&ctx, app.notices[0].4);
                for (rect, toast) in rects.iter().zip(app.notices.iter().rev()) {
                    assert!((rect.width() - expected_width).abs() <= 1.0, "{rect:?}, expected width {expected_width}");
                    let other = close_rect(&ctx, toast.4);
                    assert!((other.left() - close.left()).abs() <= 1.0);
                    assert!((other.right() - close.right()).abs() <= 1.0);
                    if time > 0.0 {
                        assert!(screen.contains_rect(*rect));
                        assert!(screen.contains_rect(other));
                    }
                }
            }
        }
    }

    #[test]
    fn desktop_toast_close_dismisses_only_the_clicked_notice_even_over_a_modal() {
        for width in [280.0, 1200.0] {
            let mut app = crate::tests::fixture();
            let ctx = app.backend.context().clone();
            for _ in 0..3 {
                app.notice("This notification has a longer message that wraps on narrow windows.");
            }
            let ids: Vec<_> = app.notices.iter().map(|toast| toast.4).collect();
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 560.0));
            let mut modal_closed = false;
            let mut run = |time, events| {
                ctx.run(egui::RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() }, |ctx| {
                    if time > 0.0 {
                        let modal = egui::Modal::new(egui::Id::new("test-toast-modal"))
                            .show(ctx, |ui| ui.label("An open dialog"));
                        modal_closed |= modal.should_close();
                    }
                    app.draw_toasts(ctx);
                })
            };
            let _ = run(0.0, vec![]);
            let _ = run(1.0, vec![]);
            let _ = run(2.0, vec![]);
            let close = close_rect(&ctx, ids[1]);
            assert!(screen.contains_rect(close));
            let pos = close.center();
            let click = |pressed| egui::Event::PointerButton {
                pos, pressed, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE,
            };
            let _ = run(3.0, vec![egui::Event::PointerMoved(pos), click(true)]);
            let _ = run(3.1, vec![click(false)]);
            assert_eq!(app.notices.iter().map(|toast| toast.4).collect::<Vec<_>>(), [ids[0], ids[2]]);
            assert!(!modal_closed, "Dismissing a toast must not close the dialog behind it");
        }
    }
}

#[cfg(test)]
mod remembered_connection_tests {
    use super::*;

    #[test]
    fn follow_up_save_asks_before_archiving_and_cancel_keeps_chat_open() {
        for success in [true, false] {
            for draft in [true, false] {
                let mut app = crate::tests::fixture();
                let direct = CommandId::new();
                app.settings.pending.push(PendingWrite {
                    import_existing: false, local_copy_path: None, id: 41,
                    server: app.server.clone(), method: "POST".into(),
                    path: format!("/v1/directs/{direct}/finish/intent/none/without-changes"),
                    body: serde_json::json!({"submission":{"draft":draft}}), label: "Test".into(),
                });
                let result = if success { Ok(serde_json::json!({})) } else {
                    Err(Failure { message: "rejected".into(), uncertain: false })
                };
                app.backend.emit_for_test(Event::Request(41, result));
                app.receive();
                assert_eq!(app.pending_chat_archive_questions.len(), usize::from(success));
                assert!(app.settings.pending.is_empty(), "Saving never submits an archive request");
                let ctx = app.backend.context().clone();
                let _ = ctx.run(egui::RawInput::default(), |ctx| app.draw_dialog(ctx));
                if success {
                    let path = format!("/v1/directs/{direct}/archive");
                    assert!(matches!(app.dialog, Some(Dialog::Form(ref form))
                        if form.path == path && form.body["archived"] == true && form.request.is_none()));
                    assert!(app.pending_chat_archive_questions.is_empty());
                    // Closing the confirmation is not permission to archive.
                    app.dialog = None;
                    let _ = ctx.run(egui::RawInput::default(), |ctx| app.draw_dialog(ctx));
                }
                assert!(app.dialog.is_none());
                assert!(app.settings.pending.is_empty());
            }
        }
    }

    #[test]
    fn follow_up_archive_question_waits_for_existing_dialog_and_its_own_server() {
        let mut app = crate::tests::fixture();
        let direct = CommandId::new();
        app.pending_chat_archive_questions.push(("other-server".into(), direct));
        app.dialog = Some(Dialog::task(app.server.clone(), ProjectId::new(), None));
        let ctx = app.backend.context().clone();
        let _ = ctx.run(egui::RawInput::default(), |ctx| app.draw_dialog(ctx));
        assert!(matches!(app.dialog, Some(Dialog::Task(_))));
        app.dialog = None;
        let _ = ctx.run(egui::RawInput::default(), |ctx| app.draw_dialog(ctx));
        assert!(app.dialog.is_none(), "Never archive a chat on a different Factory");
        app.pending_chat_archive_questions[0].0 = app.server.clone();
        let _ = ctx.run(egui::RawInput::default(), |ctx| app.draw_dialog(ctx));
        assert!(matches!(app.dialog, Some(Dialog::Form(_))));
    }

    #[test]
    fn follow_up_link_is_consumed_only_on_success_even_after_its_dialog_closes() {
        for result in [
            Ok(serde_json::json!({})),
            Err(Failure { message: "rejected".into(), uncertain: false }),
            Err(Failure { message: "timeout".into(), uncertain: true }),
        ] {
            let mut app = crate::tests::fixture();
            let key = (app.server.clone(), CommandId::new(), "answer".to_owned());
            app.settings.pending_direct_actions.insert(41, key.clone());
            app.settings = serde_json::from_value(serde_json::to_value(&app.settings).unwrap()).unwrap();
            app.dialog = None;
            let success = result.is_ok();
            let retry = result.as_ref().is_err_and(|e| e.uncertain);
            app.backend.emit_for_test(Event::Request(41, result));
            app.receive();
            assert_eq!(app.settings.executed_direct_actions.contains(&key), success);
            assert_eq!(app.settings.pending_direct_actions.contains_key(&41), retry);
            if retry {
                app.backend.emit_for_test(Event::Request(41, Ok(serde_json::json!({}))));
                app.receive();
                assert!(app.settings.executed_direct_actions.contains(&key));
                assert!(app.settings.pending_direct_actions.is_empty());
            }
        }
    }

    #[test]
    fn automatic_write_recovery_has_no_toast_but_rejection_does() {
        let target = RequestId::new();
        for (method, path) in [
            ("POST", format!("/v1/tasks/{target}/edit")),
            ("POST", format!("/v1/tasks/{target}/return-to-draft")),
            ("POST", format!("/v1/tasks/{target}/action")),
            ("POST", format!("/v1/tasks/{target}/retry")),
            ("POST", format!("/v1/tasks/{target}/accept-solution")),
            ("POST", format!("/v1/tasks/{target}/discussion")),
            ("POST", format!("/v1/tasks/{target}/discussion-prompt")),
            ("POST", format!("/v1/tasks/{target}/implementation-prompt")),
            ("DELETE", format!("/v1/tasks/{target}")),
            ("POST", format!("/v1/commands/{target}/manual")),
            ("POST", format!("/v1/commands/{target}/steer-prompt")),
            ("POST", format!("/v1/commands/{target}/prompt")),
            ("POST", "/v1/directs".into()),
            ("POST", format!("/v1/questions/{target}/answer")),
            ("POST", format!("/v1/projects/{target}/pause")),
            ("DELETE", format!("/v1/projects/{target}")),
            ("PATCH", format!("/v1/projects/{target}")),
        ] {
            let mut app = crate::tests::fixture();
            let body = serde_json::json!({"request_id": RequestId::new()});
            app.settings.pending.push(PendingWrite {
                import_existing: false, local_copy_path: None, id: 41,
                server: app.server.clone(), method: method.into(), path: path.clone(),
                body: body.clone(), label: "Test".into(),
            });
            for _ in 0..2 {
                app.in_flight.insert(41);
                app.backend.emit_for_test(Event::Request(41, Err(Failure {
                    message: "timeout".into(), uncertain: true,
                })));
                app.receive();
                assert!(app.notices.is_empty(), "{method} {path}: recovery must be silent");
                assert_eq!(app.settings.pending[0].body, body);
                assert!(app.delivery_retry_after.contains_key(&41));
            }
            app.backend.emit_for_test(Event::Request(41, Err(Failure {
                message: "request rejected".into(), uncertain: false,
            })));
            app.receive();
            assert_eq!(app.notices.len(), 1, "{method} {path}: show the actual failure");
            assert_eq!(app.notices[0].2, ToastKind::Error);
            assert!(app.settings.pending.is_empty());
            assert!(!app.delivery_retry_after.contains_key(&41));
        }
    }

    #[test]
    fn remembered_local_choice_restarts_without_services_and_disconnect_stops_restoration() {
        for remembered in [None, Some(true), Some(false)] {
            let mut app = crate::tests::fixture();
            app.server = crate::persistence::LOCAL_FACTORY_URL.into();
            app.dialog = None;
            assert!(!app.resume_local_factory(true, remembered), "An explicit server overrides saved choices");
            let starts = app.resume_local_factory(false, remembered);
            assert_eq!(starts, remembered != Some(false));
            if starts {
                assert!(matches!(app.dialog, Some(Dialog::LocalFactory)));
                assert_eq!(app.local_startup.as_ref().unwrap().current, crate::local_startup::Step::Environment);
                app.disconnect();
                app.settings.apply_remembered_factory(crate::persistence::RememberedConnection::Disconnected(()));
                app.server = app.settings.startup_server(String::new());
                assert!(!app.resume_local_factory(false, None));
                assert!(matches!(app.dialog, Some(Dialog::Onboarding)));
            }
        }
    }

    #[test]
    fn uncertain_delivery_retries_without_another_snapshot() {
        let mut app = crate::tests::fixture();
        let body = serde_json::json!({"request_id": RequestId::new(), "prompt": "keep"});
        app.settings.pending.push(PendingWrite { import_existing: false, local_copy_path: None, id: 41, server: app.server.clone(),
            method: "POST".into(), path: "/v1/tasks".into(),
            body: body.clone(), label: "Intent".into() });
        app.in_flight.insert(41);
        app.backend.emit_for_test(Event::Request(41, Err(Failure {
            message: "timeout".into(), uncertain: true,
        })));
        app.receive();
        assert!(!app.in_flight.contains(&41));
        assert!(app.delivery_retry_after[&41] > Instant::now());
        app.reconcile_deliveries(Instant::now(), false);
        assert!(!app.in_flight.contains(&41));
        app.delivery_retry_after.insert(41, Instant::now());
        let ctx = app.backend.context().clone();
        let _ = ctx.run(egui::RawInput::default(), |ctx| app.update(ctx));
        assert!(app.in_flight.contains(&41));
        assert_eq!(app.settings.pending[0].id, 41);
        assert_eq!(app.settings.pending[0].body, body);
    }

    #[test]
    fn model_task_delivery_retries_the_original_nested_request_after_timeout_or_restart() {
        for (restart, size) in [
            (false, egui::vec2(820.0, 560.0)), (true, egui::vec2(820.0, 560.0)),
            (false, egui::vec2(1360.0, 900.0)), (true, egui::vec2(1360.0, 900.0)),
        ] {
            let mut app = crate::tests::fixture();
            let project = app.settings.project.unwrap();
            let request_id = RequestId::new();
            let body = serde_json::json!({
                "submission": {
                    "task": {
                        "request_id": request_id,
                        "project_id": project,
                        "id": null,
                        "expected_revision": 0,
                        "prompt": "Entwurf nach Windows-Timeout erhalten",
                        "images": []
                    },
                    "draft": false,
                    "files": []
                },
                "implementer": null,
                "local_mcps": []
            });
            let pending = PendingWrite { import_existing: false, local_copy_path: None, id: 41, server: app.server.clone(),
                method: "POST".into(), path: "/v1/tasks/submit-with-model".into(),
                body: body.clone(), label: "Intent".into() };
            app.settings.pending.push(pending);
            if restart {
                // Reload just the durable state; no in-memory failure or timer survives.
                app.settings = serde_json::from_value(serde_json::to_value(&app.settings).unwrap()).unwrap();
            } else {
                app.in_flight.insert(41);
                app.backend.emit_for_test(Event::Request(41, Err(Failure {
                    message: "timeout".into(), uncertain: true,
                })));
                app.receive();
                assert!(!app.in_flight.contains(&41));
                app.delivery_retry_after.insert(41, Instant::now());
            }
            let ctx = app.backend.context().clone();
            let _ = ctx.run(egui::RawInput::default(), |ctx| app.update(ctx));
            assert!(app.in_flight.contains(&41), "restart={restart}");
            assert_eq!(app.settings.pending.len(), 1);
            assert_eq!(app.settings.pending[0].id, 41);
            assert_eq!(app.settings.pending[0].body, body);
            assert_eq!(app.settings.pending[0].body["submission"]["task"]["request_id"],
                serde_json::json!(request_id));
            let mut dialog = crate::dialogs::Dialog::task(app.server.clone(), project, None);
            let crate::dialogs::Dialog::Task(task) = &mut dialog else { unreachable!() };
            task.draft.prompt = body["submission"]["task"]["prompt"].as_str().unwrap().into();
            let _ = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            }, |ctx| { assert!(!dialog.show(ctx, &mut app)); });
            let crate::dialogs::Dialog::Task(task) = &dialog else { unreachable!() };
            assert_eq!(task.request, Some(41), "Reopening must follow the original submission");
            let mut ticket = app.snapshot.as_ref().unwrap().tickets[0].clone();
            ticket.id = TicketId::new();
            app.backend.emit_for_test(Event::Request(41, Ok(serde_json::json!(ticket))));
            app.receive();
            assert!(app.settings.pending.is_empty(), "A receipt must release the form lock");
            assert!(!app.in_flight.contains(&41));
            let _ = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            }, |ctx| { assert!(dialog.show(ctx, &mut app), "The confirmed dialog must close"); });
        }
    }

    #[test]
    fn reconnect_reconciles_the_same_journal_entry_and_never_another_factory() {
        let mut app = crate::tests::fixture();
        let snapshot = app.snapshot.as_deref().unwrap().clone();
        app.server = "https://bound.example".into();
        let body = serde_json::json!({"request_id": RequestId::new(), "prompt": "keep"});
        for (id, server) in [(41, app.server.clone()), (42, "https://other.example".into())] {
            app.settings.pending.push(PendingWrite { import_existing: false, local_copy_path: None, id, server, method: "POST".into(),
                path: "/v1/tasks".into(), body: body.clone(), label: "Intent".into() });
        }
        app.online = false;
        app.reconcile_deliveries(Instant::now(), true);
        assert!(app.in_flight.is_empty());
        app.backend.emit_for_test(Event::Snapshot(Ok(snapshot.clone())));
        app.receive();
        assert_eq!(app.in_flight, BTreeSet::from([41]));
        app.backend.emit_for_test(Event::Request(41, Err(Failure { message: "network".into(), uncertain: true })));
        app.backend.emit_for_test(Event::Snapshot(Ok(snapshot)));
        app.receive();
        assert!(app.in_flight.is_empty(), "normal snapshots respect the retry delay");
        app.reconcile_deliveries(Instant::now(), true);
        assert_eq!(app.in_flight, BTreeSet::from([41]));
        assert_eq!(app.settings.pending[0].body, body);
        app.backend.emit_for_test(Event::Request(41, Ok(serde_json::json!({}))));
        app.receive();
        assert_eq!(app.settings.pending.iter().map(|r| r.id).collect::<Vec<_>>(), vec![42]);
    }

    #[test]
    fn only_a_confirmed_snapshot_replaces_the_saved_factory_and_token_reference() {
        let mut app = crate::tests::fixture();
        let snapshot = app.snapshot.as_deref().unwrap().clone();
        app.settings.server = "https://old.example".into();
        app.settings.credential_file = Some("old.token".into());
        app.server = "https://remote.example".into();
        app.online = false;
        app.backend.connect(&app.server, &"x".repeat(32)).unwrap();
        app.pending_credential = Some(ConnectionCredential::Existing("remote.token".into()));

        app.backend.emit_for_test(Event::Snapshot(Err("not connected".into())));
        app.receive();
        assert_eq!(app.settings.server, "https://old.example");
        assert_eq!(app.settings.credential_file.as_deref(), Some(std::path::Path::new("old.token")));
        assert!(app.connection_active(), "initial network failures must keep automatic reconnects active");
        assert!(app.pending_credential.is_some());

        app.backend.emit_for_test(Event::Snapshot(Ok(snapshot)));
        app.receive();
        assert_eq!(app.settings.server, app.server);
        assert_eq!(app.settings.credential_file.as_deref(), Some(std::path::Path::new("remote.token")));
        app.disconnect();
        assert_eq!(app.settings.server, "https://remote.example");
        assert!(app.settings.credential_file.is_some());
    }

    #[test]
    fn rejected_startup_credentials_stop_retries_without_replacing_saved_credentials() {
        let mut app=crate::tests::fixture();
        app.online=false;
        app.backend.use_manual_snapshots_for_test();
        app.connect_with_credential("https://remote.example".into(), "x".repeat(32), Some("rejected.token".into())).unwrap();
        assert!(app.connecting);
        app.backend.emit_for_test(Event::SnapshotAuthRejected("HTTP 401".into()));
        app.receive();
        assert!(!app.connection_active());
        assert!(app.pending_credential.is_none());
        assert!(!app.connecting);
        assert_eq!(app.error.as_deref(), Some("HTTP 401"));
        assert!(matches!(&app.dialog, Some(Dialog::Connection { server, .. }) if server == "https://remote.example"));
        assert!(app.notices.iter().any(|toast| toast.2 == ToastKind::Action
            && toast.0 == crate::tr!("Die Factory hat den Zugang abgelehnt. Bitte im Verbindungsdialog einen gültigen Zugangstoken eingeben.")));
        assert!(app.gui_log.iter().any(|(_, level, line)| *level == Severity::Error && line.contains("HTTP 401")));
    }

    #[test]
    fn gui_log_tracks_factory_connection_lifecycle_without_repeating_normal_snapshots() {
        let mut app = crate::tests::fixture();
        let snapshot = app.snapshot.as_deref().unwrap().clone();
        app.online = false;
        app.backend.use_manual_snapshots_for_test();
        let token = "sensitive-test-token-not-for-the-log";
        app.connect_with_credential("https://factory.example".into(), token.into(), Some("test.token".into())).unwrap();
        app.backend.emit_for_test(Event::Snapshot(Err("timeout".into())));
        app.backend.emit_for_test(Event::Snapshot(Err("timeout".into())));
        app.backend.emit_for_test(Event::Snapshot(Ok(snapshot.clone())));
        app.backend.emit_for_test(Event::Snapshot(Ok(snapshot.clone())));
        app.backend.emit_for_test(Event::Snapshot(Err("network down".into())));
        app.backend.emit_for_test(Event::Snapshot(Ok(snapshot)));
        app.receive();
        app.disconnect();
        let entries: Vec<_> = app.gui_log.iter().map(|(_, level, line)| (*level, line.as_str())).collect();
        let relevant: Vec<_> = entries.iter().copied().filter(|(_, line)| line.contains("Factory")).collect();
        assert_eq!(relevant, [
            (Severity::Info, "Connecting to the Factory…"),
            (Severity::Error, "Factory connection attempt failed: timeout"),
            (Severity::Info, "Factory connection established."),
            (Severity::Warn, "Factory connection lost: network down"),
            (Severity::Info, "Connecting to the Factory…"),
            (Severity::Info, crate::tr!("Wieder mit der Factory verbunden.")),
            (Severity::Info, crate::tr!("Verbindung zur Factory getrennt.")),
        ]);
        assert!(entries.iter().all(|(_, line)| !line.contains(token)));
    }

    #[test]
    fn toast_text_and_severity_remain_in_gui_log_after_toasts_are_removed() {
        let mut app = crate::tests::fixture();
        let project = app.snapshot.as_ref().unwrap().projects[0].id;
        let cases = [
            (ToastKind::Info, Severity::Info, "info"),
            (ToastKind::Success, Severity::Info, "success"),
            (ToastKind::Warning, Severity::Warn, "warning"),
            (ToastKind::Action, Severity::Warn, "action"),
            (ToastKind::Error, Severity::Error, "error"),
        ];
        for (kind, _, text) in cases {
            app.project_notice(kind, Some(project), text);
        }
        for (_, _, text) in cases {
            assert!(app.notices.iter().any(|toast| toast.0 == text));
        }
        app.notices.clear();
        for (_, severity, text) in cases {
            assert!(app.gui_log.iter().any(|(time, level, line)| *time > 0 && *level == severity && line == text));
        }
    }

    #[test]
    fn newly_entered_token_survives_restart_without_being_written_to_settings() {
        let mut app = crate::tests::fixture();
        app.server = "https://remote.example".into();
        let token = "a-fake-token-from-the-dialog-or-environment";
        app.pending_credential = Some(ConnectionCredential::New(token.into()));
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("remote.token");
        assert!(app.remember_confirmed_connection(|server, secret| {
            assert_eq!(server, "https://remote.example");
            crate::persistence::write_new(&path, secret.as_bytes())?;
            Ok(path.clone())
        }, |_| Ok(())).unwrap());
        let json = serde_json::to_string(&app.settings).unwrap();
        assert!(!json.contains(token));
        let restored: Settings = serde_json::from_str(&json).unwrap();
        let server = restored.startup_server(String::new());
        assert_eq!(server, "https://remote.example");
        assert_eq!(restored.startup_server("http://127.0.0.1:7432".into()), "http://127.0.0.1:7432");
        assert_eq!(std::fs::read_to_string(restored.credential_for(&server).unwrap()).unwrap(), token);
        assert!(restored.credential_for("https://other.example").is_none());
    }
}
