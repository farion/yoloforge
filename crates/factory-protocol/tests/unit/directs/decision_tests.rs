use super::*;
use serde_json::json;

#[test]
fn minimal_assistant_facts_match_native_decision_semantics() {
    for text in ["Fertig.","Bereit.\n\n[Release anlegen](yoloforge://direct/release)",
        "Weiter.\n\n[Folge-Intent erstellen](yoloforge://direct/follow-up)",
        "```md\nWeiter.\n\n[Folge-Intent erstellen](yoloforge://direct/follow-up)"] {
        for stopped in [false,true] {
            for needs_input in [false,true] {
                let mut native=answer(text);
                native["finish"]=json!(if stopped {"stop"} else {"tool-calls"});
                native["content"].as_array_mut().unwrap().extend(signal(if needs_input {"needs_input"} else {"idle"})["content"]
                    .as_array().unwrap().iter().cloned());
                assert_eq!(assistant_decision(stopped,text,needs_input),pending_turn_decision(&[native],""));
            }
        }
    }
}

fn answer(text: &str) -> serde_json::Value {
    json!({"type":"assistant","finish":"stop","content":[{"type":"text","text":text}]})
}

fn signal(status: &str) -> serde_json::Value {
    json!({"type":"assistant","content":[{"type":"tool","name":"factory_turn_signal",
        "state":{"status":"completed","input":{"status":status,"reason":"Turn finished"}}}]})
}

#[test]
fn padded_action_labels_keep_exact_destinations_and_markdown_context() {
    let brief = "Blockierten Chat automatisch freigeben\n\nBeendete Läufe blockieren keine weiteren Prompts.";
    for padding in [" ", "  ", "\t"] {
        let offer = format!("{brief}\n\n[{padding}Folge-Intent erstellen{padding}](yoloforge://direct/follow-up)");
        assert_eq!(suggestion(&offer), Some((SuggestedAction::FollowUp, brief)));
        assert!(pending_turn_decision(&[answer(&offer)], ""));
        for invalid in [
            offer.replace("/follow-up", "/follow-up?project=other"),
            format!("```md\n{offer}"),
            format!("> {}", offer.replace('\n', "\n> ")),
            format!("{offer}\nWeiterer Text"),
        ] {
            assert!(suggestion(&invalid).is_none(), "{invalid}");
        }
    }
    assert_eq!(suggestion("Bereit.\n\n[ Release anlegen ](yoloforge://direct/release)"),
        Some((SuggestedAction::Release, "Bereit.")));
    assert!(suggestion("Bereit.\n\n[ Release anlegen ](yoloforge://direct/follow-up)").is_none());
}

#[test]
fn offered_follow_up_wins_over_idle_and_completed_answers_until_user_decides() {
    let offer = "Statusermittlung korrigieren.\n\n[Folge-Intent erstellen](yoloforge://direct/follow-up)";
    let mut messages = vec![json!({"type":"user"}), signal("idle"), answer(offer)];
    assert!(pending_turn_decision(&messages, offer));
    messages.extend([signal("idle"), answer("Antwort abgeschlossen.")]);
    assert!(pending_turn_decision(&messages, "Antwort abgeschlossen."));
    messages.extend([json!({"type":"user","id":"msg_factory_signal_repair"}), signal("idle")]);
    assert!(pending_turn_decision(&messages, ""));
    messages.extend([json!({"type":"user","content":[{"type":"text","text":"Nein, danke."}]}),
        signal("idle"), answer("In Ordnung.")]);
    assert!(!pending_turn_decision(&messages, "In Ordnung."));
    assert!(pending_turn_decision(&[], offer), "Completion covers the archive sync interval");
}

#[test]
fn explicit_decisions_survive_completion_but_plain_answers_need_no_input() {
    assert!(pending_turn_decision(&[signal("needs_input"), answer("Fertig.")], "Fertig."));
    assert!(!pending_turn_decision(&[signal("needs_input"), json!({"type":"user"}),
        signal("idle"), answer("Erledigt.")], "Erledigt."));
    for text in ["Fertig.", "Ein Folge-Intent ist nicht nötig.",
        "```md\nBeispiel\n\n[Folge-Intent erstellen](yoloforge://direct/follow-up)\n```",
        "> Beispiel\n>\n> [Folge-Intent erstellen](yoloforge://direct/follow-up)"] {
        assert!(!pending_turn_decision(&[signal("idle"), answer(text)], text), "{text}");
    }
}
