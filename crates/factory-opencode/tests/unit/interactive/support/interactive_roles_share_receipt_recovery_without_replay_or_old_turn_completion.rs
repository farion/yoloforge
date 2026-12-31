#[test]
fn interactive_roles_share_receipt_recovery_without_replay_or_old_turn_completion() {
    use serde_json::json;
    use InteractiveTurn::*;
    for role in ["engineer", "chat", "implementer"] {
        let prompt = json!({"id":"msg_current","type":"user","time":{"created":100}});
        let mut session = json!({"outcome":"succeeded","time":{"busy":10,"idle":20}});
        let reply =
            json!({"type":"assistant","finish":"stop","time":{"created":110,"completed":120}});
        assert_eq!(
            interactive_turn(&prompt, &session, None, false, false, false, 200.0),
            Recovering,
            "{role}"
        );
        assert_eq!(
            interactive_turn(&prompt, &session, None, false, false, false, 30100.0),
            Stopped
        );
        assert!(
            !Stopped.terminal(false),
            "A long-running turn must still get an idle-observation grace"
        );
        assert!(
            Stopped.terminal(true),
            "A stopped accepted turn cannot keep the FIFO blocked"
        );
        assert_eq!(
            interactive_turn(
                &prompt,
                &session,
                Some(&reply),
                false,
                false,
                false,
                30100.0
            ),
            Succeeded
        );
        assert!(
            Succeeded.terminal(false),
            "A delayed native receipt is adopted during the grace period"
        );
        let old_reply =
            json!({"type":"assistant","finish":"stop","time":{"created":11,"completed":12}});
        assert_eq!(
            interactive_turn(
                &prompt,
                &session,
                Some(&old_reply),
                false,
                false,
                false,
                30100.0
            ),
            Stopped
        );
        for outcome in ["succeeded", "failed", "interrupted"] {
            session = json!({"outcome":outcome,"time":{"busy":101,"idle":120}});
            let expected = match outcome {
                "succeeded" => Succeeded,
                "failed" => Failed,
                _ => Interrupted,
            };
            assert_eq!(
                interactive_turn(&prompt, &session, None, false, false, false, 200.0),
                expected
            );
            assert_eq!(
                interactive_turn(&prompt, &session, Some(&reply), true, false, false, 30100.0),
                Working
            );
            assert_eq!(
                interactive_turn(&prompt, &session, Some(&reply), false, true, false, 30100.0),
                Delivering
            );
            assert_eq!(
                interactive_turn(&prompt, &session, Some(&reply), false, false, true, 30100.0),
                NeedsInput
            );
        }
        session["time"]["busy"] = json!(50000);
        assert_eq!(
            interactive_turn(
                &prompt,
                &session,
                Some(&reply),
                false,
                false,
                false,
                50001.0
            ),
            Recovering
        );
    }
}
