use super::*;
use serde_json::json;

#[test]
fn minimal_assistant_facts_match_native_decision_semantics() {
    for text in [
        "Fertig.",
        "Bereit.\n\n[Release anlegen](yoloforge://direct/release)",
        "Weiter.\n\n[Folge-Intent erstellen](yoloforge://direct/follow-up)",
        "```md\nWeiter.\n\n[Folge-Intent erstellen](yoloforge://direct/follow-up)",
    ] {
        for stopped in [false, true] {
            for needs_input in [false, true] {
                let mut native = answer(text);
                native["finish"] = json!(if stopped { "stop" } else { "tool-calls" });
                native["content"].as_array_mut().unwrap().extend(
                    signal(if needs_input {
                        "needs_input"
                    } else {
                        "completed"
                    })["content"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .cloned(),
                );
                assert_eq!(
                    assistant_decision(stopped, text, needs_input),
                    pending_turn_decision(&[native], "")
                );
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
        let offer = format!(
            "{brief}\n\n[{padding}Folge-Intent erstellen{padding}](yoloforge://direct/follow-up)"
        );
        assert_eq!(suggestion(&offer), Some((SuggestedAction::FollowUp, brief)));
        assert!(pending_turn_decision(&[answer(&offer)], ""));
        for invalid in [
            offer.replace("/follow-up", "/follow-up?project=other"),
            format!("```md\n{offer}"),
            format!("> {}", offer.replace('\n', "\n> ")),
        ] {
            assert!(suggestion(&invalid).is_none(), "{invalid}");
        }
    }
    assert_eq!(
        suggestion("Bereit.\n\n[ Release anlegen ](yoloforge://direct/release)"),
        Some((SuggestedAction::Release, "Bereit."))
    );
    assert!(suggestion("Bereit.\n\n[ Release anlegen ](yoloforge://direct/follow-up)").is_none());
}

#[test]
fn each_markdown_offer_owns_only_its_brief() {
    let link = "[Folge-Intent erstellen](yoloforge://direct/follow-up)";
    let second = format!("B\n\n```md\nBeispiel\n\n{link}\n```");
    let text = format!("A\r\n\r\n{link}\r\n\r\n{second}\n\n{link}\n\nC\n\n{link}\nHinweis");
    let (offers, tail) = suggestions(&text);
    assert_eq!(
        offers,
        ["A", &second, "C"].map(|s| (SuggestedAction::FollowUp, s))
    );
    assert_eq!(tail, "Hinweis");
    assert!(pending_turn_decision(
        &[signal("completed"), answer(&text)],
        ""
    ));
}

#[test]
fn offered_follow_up_wins_over_idle_and_completed_answers_until_user_decides() {
    let offer =
        "Statusermittlung korrigieren.\n\n[Folge-Intent erstellen](yoloforge://direct/follow-up)";
    let mut messages = vec![json!({"type":"user"}), signal("idle"), answer(offer)];
    assert!(pending_turn_decision(&messages, offer));
    messages.extend([signal("idle"), answer("Antwort abgeschlossen.")]);
    assert!(pending_turn_decision(&messages, "Antwort abgeschlossen."));
    messages.extend([
        json!({"type":"user","id":"msg_factory_signal_repair"}),
        signal("idle"),
    ]);
    assert!(pending_turn_decision(&messages, ""));
    messages.extend([
        json!({"type":"user","content":[{"type":"text","text":"Nein, danke."}]}),
        signal("completed"),
        answer("In Ordnung."),
    ]);
    assert!(!pending_turn_decision(&messages, "In Ordnung."));
    assert!(
        pending_turn_decision(&[], offer),
        "Completion covers the archive sync interval"
    );
}

#[test]
fn explicit_decisions_survive_completion_but_explicitly_completed_requests_need_no_input() {
    assert!(pending_turn_decision(
        &[signal("needs_input"), answer("Fertig.")],
        "Fertig."
    ));
    assert!(!pending_turn_decision(
        &[
            signal("needs_input"),
            json!({"type":"user"}),
            signal("completed"),
            answer("Erledigt.")
        ],
        "Erledigt."
    ));
    for text in [
        "Fertig.",
        "Ein Folge-Intent ist nicht nötig.",
        "```md\nBeispiel\n\n[Folge-Intent erstellen](yoloforge://direct/follow-up)\n```",
        "> Beispiel\n>\n> [Folge-Intent erstellen](yoloforge://direct/follow-up)",
    ] {
        assert!(
            !pending_turn_decision(&[signal("completed"), answer(text)], text),
            "{text}"
        );
    }
}

#[test]
fn answer_completion_and_legacy_idle_do_not_complete_the_chat() {
    for text in [
        "Fertig.",
        "Soll ich weitermachen?",
        "Bitte prüfen und archivieren.",
    ] {
        assert!(pending_turn_decision(&[answer(text)], text));
        assert!(pending_turn_decision(&[signal("idle"), answer(text)], text));
        assert!(
            pending_turn_decision(&[], text),
            "Archive synchronization gap"
        );
    }
    assert!(!pending_turn_decision(&[], ""));
    assert!(!pending_turn_decision(&[json!({"type":"user"})], ""));
    let mut failed_signal = signal("completed");
    failed_signal["content"][0]["state"]["status"] = json!("error");
    assert!(pending_turn_decision(
        &[failed_signal, answer("Fertig.")],
        "Fertig."
    ));
}

#[test]
fn explicit_completion_cannot_dismiss_offers_or_native_user_decisions() {
    let offer = "Weiter.\n\n[Release vorbereiten](yoloforge://direct/release)";
    assert!(pending_turn_decision(
        &[answer(offer), signal("completed")],
        ""
    ));
    assert!(pending_turn_decision(
        &[
            signal("needs_input"),
            signal("completed"),
            answer("Fertig.")
        ],
        ""
    ));
    assert!(pending_turn_decision(
        &[
            signal("completed"),
            json!({"type":"user"}),
            answer("Weitere Antwort.")
        ],
        ""
    ));
    let mut decision = TurnDecision::default();
    assert!(
        decision.needs_input(),
        "No execution outcome implies chat completion"
    );
    decision.observe(true, "Fertig.", false, false);
    assert!(decision.needs_input());
    decision.observe(false, "", false, true);
    assert!(!decision.needs_input());
    decision.observe(true, offer, false, false);
    assert!(decision.needs_input());
}
