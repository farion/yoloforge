use super::*;

/// Replace this command's typed question details inside the caller's
/// transaction. Any unsupported attribute aborts the save, so the command and
/// its original questions remain unchanged.
pub(in super::super) fn save(tx: &Transaction<'_>, record: &Record) -> Result<()> {
    let command = record.command.id.to_string();
    let session = record.command.session_id();
    let old_payloads = load_payloads(tx, &command)?;
    let old_snapshot = load_snapshot(tx, &command, &old_payloads)?;
    let old_replies = load_replies(tx, &command, &old_payloads)?;
    if let Some(old) = &old_snapshot {
        let Some(new) = &record.question_snapshot else {
            bail!("Command {command}: a stale command save cannot remove its question snapshot; reload the committed command before retrying");
        };
        ensure!(
            old.session == session,
            "Command {command}: question session identity changed from {:?} to {session:?}; restore the original command before retrying",
            old.session
        );
        for previous in &old.questions {
            if let Some(current) = new.iter().find(|q| q.external_id == previous.external_id) {
                ensure!(
                    current.kind == previous.kind,
                    "Command {command}, question {}: kind changed from {} to {}; restore the original question before retrying",
                    previous.external_id,
                    kind_name(previous.kind),
                    kind_name(current.kind)
                );
            }
        }
    }
    for (request, old) in &old_replies {
        let new = record.replies.get(request).with_context(|| {
            format!("Command {command}, reply {request}: a stale command save cannot remove a committed reply; reload the committed command before retrying")
        })?;
        ensure!(
            exact(&ReceiptFields::of(old)?.question)? == exact(&ReceiptFields::of(new)?.question)?,
            "Command {command}, reply {request}: question kind, external identity, session or payload changed; restore the original receipt before retrying"
        );
    }

    tx.execute(
        "DELETE FROM question_payloads WHERE command_id=?1",
        [&command],
    )?;
    tx.execute(
        "DELETE FROM question_snapshot_items WHERE command_id=?1",
        [&command],
    )?;
    tx.execute(
        "DELETE FROM question_replies WHERE command_id=?1",
        [&command],
    )?;
    tx.execute(
        "DELETE FROM question_snapshots WHERE command_id=?1",
        [&command],
    )?;

    if let Some(snapshot) = &record.question_snapshot {
        tx.execute(
            "INSERT INTO question_snapshots(command_id,session_id) VALUES(?1,?2)",
            params![command, session],
        )?;
        for (position, question) in snapshot.iter().enumerate() {
            let position = position as i64;
            let payload = save_payload(
                tx,
                &command,
                "snapshot",
                position,
                &question.external_id,
                question.kind,
                &session,
                &question.payload,
            )?;
            tx.execute(
                "INSERT INTO question_snapshot_items(command_id,position,external_id,kind,payload_id)
                 VALUES(?1,?2,?3,?4,?5)",
                params![command, position, question.external_id, kind_name(question.kind), payload],
            )?;
        }
    }

    for (position, (request, receipt)) in record.replies.iter().enumerate() {
        let fields = ReceiptFields::of(receipt)
            .with_context(|| format!("Command {command}, reply {request}"))?;
        let question = &fields.question;
        let payload = save_payload(
            tx,
            &command,
            "reply",
            position as i64,
            &question.external.external_id,
            question.external.kind,
            &question.session_id,
            &question.external.payload,
        )?;
        let answer = match &question.answer {
            None => None,
            Some(value) => Some(parse_answer(value).with_context(|| {
                format!(
                    "Command {command}, reply {request}, question {}",
                    question.id
                )
            })?),
        };
        tx.execute(
            "INSERT INTO question_replies(command_id,request_id,payload_id,delivery_request,state,
                reported,answered_at_ms,reply_started_at_ms,continuation_prompt,question_id,
                question_command_id,session_id,orchestration_note,revision,question_state,
                answer_present,answer_request,external_id,kind)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19)",
            params![
                command,
                request.to_string(),
                payload,
                fields.delivery_request.to_string(),
                fields.state.map(state_name),
                i64::from(fields.reported),
                fields.answered_at_ms.map(|value| value.to_string()),
                fields.reply_started_at_ms.map(|value| value.to_string()),
                fields.continuation_prompt,
                question.id.to_string(),
                question.command_id.to_string(),
                question.session_id,
                question.orchestration_note,
                question.update_seq.0.to_string(),
                state_name(question.state),
                i64::from(answer.is_some()),
                question.answer_request.map(|value| value.to_string()),
                question.external.external_id,
                kind_name(question.external.kind),
            ],
        )?;
        if let Some(answer) = answer {
            save_reply_answer(tx, &command, &request.to_string(), &answer)?;
        }
    }

    // Prove the typed codec before the caller commits. A future contract
    // attribute must fail here, never disappear from the journal.
    let (snapshot, replies) = load(tx, record.command.id)?;
    ensure!(
        exact(&snapshot)? == exact(&record.question_snapshot)?,
        "Command {command}: question snapshot is not losslessly representable; extend the typed adapter before saving"
    );
    ensure!(
        replies.len() == record.replies.len(),
        "Command {command}: reply receipt count changed during storage"
    );
    for (request, receipt) in &record.replies {
        let restored = replies.get(request).with_context(|| {
            format!("Command {command}, reply {request}: receipt missing after storage")
        })?;
        ensure!(
            exact(restored)? == exact(receipt)?,
            "Command {command}, reply {request}: receipt is not losslessly representable; extend the typed adapter before saving"
        );
    }
    Ok(())
}

pub(super) fn parse_answer(value: &serde_json::Value) -> Result<NativeFormAnswer> {
    let answer: NativeFormAnswer = serde_json::from_value(value.clone()).map_err(|_| {
        anyhow::anyhow!(
            "Unsupported answer shape; only scalar or string-selection field values have a typed adapter"
        )
    })?;
    ensure!(
        exact(&answer)? == exact(value)?,
        "Answer cannot be represented losslessly; add a typed adapter before saving"
    );
    Ok(answer)
}

pub(super) fn save_payload(
    tx: &Transaction<'_>,
    command: &str,
    origin: &str,
    position: i64,
    external_id: &str,
    kind: QuestionKind,
    session: &str,
    raw: &serde_json::Value,
) -> Result<i64> {
    let what = || {
        format!(
            "Command {command}, question {external_id} ({})",
            kind_name(kind)
        )
    };
    let payload = NativeQuestionPayload::from_wire(raw)
        .map_err(|error| anyhow::anyhow!("{}: {error}", what()))?;
    if let Some(id) = &payload.id {
        ensure!(
            id == external_id,
            "{}: native question id {id:?} conflicts with its recorded external identity; reconcile the original question before retrying",
            what()
        );
    }
    if let Some(owner) = &payload.session_id {
        ensure!(
            owner == session,
            "{}: native session {owner:?} conflicts with its recorded session {session:?}; reconcile the original question before retrying",
            what()
        );
    }
    let state = payload.state.as_ref();
    let status = state.map(|state| match state {
        NativeFormState::Pending => "pending",
        NativeFormState::Answered { .. } => "answered",
        NativeFormState::Cancelled { .. } => "cancelled",
    });
    let state_message = match state {
        Some(NativeFormState::Cancelled { message }) => message.as_deref(),
        _ => None,
    };
    let metadata = payload.metadata.as_ref();
    let handoff = metadata.and_then(|metadata| metadata.factory_handoff.as_ref());
    let direct = metadata.and_then(|metadata| metadata.direct_intent.as_ref());
    let tool = metadata.and_then(|metadata| metadata.tool.as_ref());
    let source = payload.source.as_ref();
    tx.execute(
        "INSERT INTO question_payloads(command_id,origin,origin_position,
            native_id_present,native_session_present,title,description,fields_present,
            legacy_questions_present,state_present,state_status,state_message,state_answer_present,
            metadata_present,factory_handoff_present,handoff_requested_intent_id,direct_intent_present,
            direct_intent_title,direct_intent_prompt,direct_intent_enqueue,permission_action,
            resources_present,save_present,source_present,source_type,source_id,source_message_id,
            message,clarification_ticket_id,clarification_source_command,clarification_stage,
            metadata_kind,metadata_tool_present,metadata_tool_id,metadata_tool_message_id)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,
            ?21,?22,?23,?24,?25,?26,?27,?28,?29,?30,?31,?32,?33,?34,?35)",
        params![
            command,
            origin,
            position,
            payload.id.as_ref().map(|_| 1i64),
            payload.session_id.as_ref().map(|_| 1i64),
            payload.title,
            payload.description,
            payload.fields.as_ref().map(|_| 1i64),
            payload.questions.as_ref().map(|_| 1i64),
            payload.state.as_ref().map(|_| 1i64),
            status,
            state_message,
            matches!(state, Some(NativeFormState::Answered { .. })).then_some(1i64),
            metadata.map(|_| 1i64),
            handoff.map(|_| 1i64),
            handoff.and_then(|handoff| handoff.intent_id.as_deref()),
            direct.map(|_| 1i64),
            direct.map(|intent| intent.title.as_str()),
            direct.map(|intent| intent.prompt.as_str()),
            direct.map(|intent| i64::from(intent.enqueue)),
            payload.action.as_deref(),
            payload.resources.as_ref().map(|_| 1i64),
            payload.save.as_ref().map(|_| 1i64),
            source.map(|_| 1i64),
            source.map(|_| "tool"),
            source.map(|source| source.id.as_str()),
            source.map(|source| source.message_id.as_str()),
            payload.message.as_deref(),
            payload.ticket_id.as_deref(),
            payload.source_command_id.as_deref(),
            payload.stage.as_deref(),
            metadata.and_then(|metadata| metadata.kind.as_deref()),
            tool.map(|_| 1i64),
            tool.map(|tool| tool.id.as_str()),
            tool.map(|tool| tool.message_id.as_str()),
        ],
    )?;
    let payload_id = tx.last_insert_rowid();
    if let Some(fields) = &payload.fields {
        save_fields(tx, payload_id, fields).with_context(what)?;
    }
    if let Some(questions) = &payload.questions {
        save_legacy_questions(tx, payload_id, questions).with_context(what)?;
    }
    if let Some(NativeFormState::Answered { answer }) = state {
        save_native_answer(tx, payload_id, answer).with_context(what)?;
    }
    if let Some(resources) = &payload.resources {
        for (resource_position, resource) in resources.iter().enumerate() {
            tx.execute(
                "INSERT INTO question_permission_resources(payload_id,resource_position,resource)
                 VALUES(?1,?2,?3)",
                params![payload_id, resource_position as i64, resource],
            )?;
        }
    }
    if let Some(patterns) = &payload.save {
        for (pattern_position, pattern) in patterns.iter().enumerate() {
            tx.execute(
                "INSERT INTO question_permission_save_patterns(payload_id,pattern_position,pattern)
                 VALUES(?1,?2,?3)",
                params![payload_id, pattern_position as i64, pattern],
            )?;
        }
    }
    Ok(payload_id)
}

pub(super) fn save_fields(
    tx: &Transaction<'_>,
    payload_id: i64,
    fields: &[NativeFormField],
) -> Result<()> {
    for (field_position, field) in fields.iter().enumerate() {
        let field_position = field_position as i64;
        let (default, default_selections) = match &field.default {
            None => (Scalar::default(), Vec::new()),
            Some(value) => {
                let (scalar, selections) = native_value(value)?;
                (scalar, selections)
            }
        };
        let minimum = field
            .minimum
            .as_ref()
            .map(native_number)
            .transpose()?
            .unwrap_or_default();
        let maximum = field
            .maximum
            .as_ref()
            .map(native_number)
            .transpose()?
            .unwrap_or_default();
        tx.execute(
            "INSERT INTO question_form_fields(payload_id,field_position,field_key,field_type,title,
                description,required,hidden,conditions_present,string_format,min_length,max_length,
                pattern,placeholder,default_value_kind,default_value_text,default_value_boolean,
                default_value_signed,default_value_unsigned,default_value_real,options_present,
                custom,minimum_kind,minimum_text,minimum_boolean,minimum_signed,minimum_unsigned,
                minimum_real,maximum_kind,maximum_text,maximum_boolean,maximum_signed,
                maximum_unsigned,maximum_real,min_items,max_items,url,
                default_value_negative_zero,minimum_negative_zero,maximum_negative_zero)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,
                ?21,?22,?23,?24,?25,?26,?27,?28,?29,?30,?31,?32,?33,?34,?35,?36,?37,?38,?39,?40)",
            params![
                payload_id,
                field_position,
                field.key,
                field_kind(&field.kind),
                field.title,
                field.description,
                field.required.map(i64::from),
                field.hidden.map(i64::from),
                field.when.as_ref().map(|_| 1i64),
                field.format,
                field.min_length.map(|value| value.to_string()),
                field.max_length.map(|value| value.to_string()),
                field.pattern,
                field.placeholder,
                default.kind(),
                default.text,
                default.boolean,
                default.signed,
                default.unsigned,
                default.real,
                field.options.as_ref().map(|_| 1i64),
                field.custom.map(i64::from),
                minimum.kind(),
                minimum.text,
                minimum.boolean,
                minimum.signed,
                minimum.unsigned,
                minimum.real,
                maximum.kind(),
                maximum.text,
                maximum.boolean,
                maximum.signed,
                maximum.unsigned,
                maximum.real,
                field.min_items.map(|value| value.to_string()),
                field.max_items.map(|value| value.to_string()),
                field.url,
                default.negative_zero,
                minimum.negative_zero,
                maximum.negative_zero,
            ],
        )?;
        if let Some(options) = &field.options {
            for (option_position, option) in options.iter().enumerate() {
                tx.execute(
                    "INSERT INTO question_form_options(payload_id,field_position,option_position,
                        option_value,label,description) VALUES(?1,?2,?3,?4,?5,?6)",
                    params![
                        payload_id,
                        field_position,
                        option_position as i64,
                        option.value,
                        option.label,
                        option.description
                    ],
                )?;
            }
        }
        if let Some(conditions) = &field.when {
            for (condition_position, condition) in conditions.iter().enumerate() {
                let (scalar, selections) = native_value(&condition.value)?;
                ensure!(
                    selections.is_empty() && scalar.kind != "selections",
                    "Native form conditions require scalar values"
                );
                tx.execute(
                    "INSERT INTO question_form_conditions(payload_id,field_position,
                        condition_position,dependency_key,comparison,expected_value_kind,
                        expected_value_text,expected_value_boolean,expected_value_signed,
                        expected_value_unsigned,expected_value_real,expected_value_negative_zero)
                     VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
                    params![
                        payload_id,
                        field_position,
                        condition_position as i64,
                        condition.key,
                        comparison_name(&condition.op),
                        scalar.kind,
                        scalar.text,
                        scalar.boolean,
                        scalar.signed,
                        scalar.unsigned,
                        scalar.real,
                        scalar.negative_zero
                    ],
                )?;
            }
        }
        for (selection_position, selection) in default_selections.iter().enumerate() {
            tx.execute(
                "INSERT INTO question_form_default_selections(payload_id,field_position,
                    selection_position,selection) VALUES(?1,?2,?3,?4)",
                params![
                    payload_id,
                    field_position,
                    selection_position as i64,
                    selection
                ],
            )?;
        }
    }
    Ok(())
}

pub(super) fn save_legacy_questions(
    tx: &Transaction<'_>,
    payload_id: i64,
    questions: &[NativeLegacyQuestion],
) -> Result<()> {
    for (question_position, question) in questions.iter().enumerate() {
        let question_position = question_position as i64;
        tx.execute(
            "INSERT INTO question_legacy_items(payload_id,question_position,header,question_text,
                multiple,custom,options_present) VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![
                payload_id,
                question_position,
                question.header,
                question.question,
                question.multiple.map(i64::from),
                question.custom.map(i64::from),
                question.options.as_ref().map(|_| 1i64)
            ],
        )?;
        if let Some(options) = &question.options {
            for (option_position, option) in options.iter().enumerate() {
                tx.execute(
                    "INSERT INTO question_legacy_options(payload_id,question_position,
                        option_position,label,description) VALUES(?1,?2,?3,?4,?5)",
                    params![
                        payload_id,
                        question_position,
                        option_position as i64,
                        option.label,
                        option.description
                    ],
                )?;
            }
        }
    }
    Ok(())
}

pub(super) fn save_native_answer(
    tx: &Transaction<'_>,
    payload_id: i64,
    answer: &NativeFormAnswer,
) -> Result<()> {
    for (field_key, value) in answer {
        let (scalar, selections) = native_value(value)?;
        tx.execute(
            "INSERT INTO question_native_answers(payload_id,field_key,answer_value_kind,
                answer_value_text,answer_value_boolean,answer_value_signed,
                answer_value_unsigned,answer_value_real,answer_value_negative_zero) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![
                payload_id,
                field_key,
                scalar.kind,
                scalar.text,
                scalar.boolean,
                scalar.signed,
                scalar.unsigned,
                scalar.real,
                scalar.negative_zero
            ],
        )?;
        for (selection_position, selection) in selections.iter().enumerate() {
            tx.execute(
                "INSERT INTO question_native_answer_selections(payload_id,field_key,
                    selection_position,selection) VALUES(?1,?2,?3,?4)",
                params![payload_id, field_key, selection_position as i64, selection],
            )?;
        }
    }
    Ok(())
}

pub(super) fn save_reply_answer(
    tx: &Transaction<'_>,
    command: &str,
    request: &str,
    answer: &NativeFormAnswer,
) -> Result<()> {
    for (field_key, value) in answer {
        let (scalar, selections) = native_value(value)?;
        tx.execute(
            "INSERT INTO question_reply_answer_values(command_id,request_id,field_key,
                answer_value_kind,answer_value_text,answer_value_boolean,answer_value_signed,
                answer_value_unsigned,answer_value_real,answer_value_negative_zero) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![
                command,
                request,
                field_key,
                scalar.kind,
                scalar.text,
                scalar.boolean,
                scalar.signed,
                scalar.unsigned,
                scalar.real,
                scalar.negative_zero
            ],
        )?;
        for (selection_position, selection) in selections.iter().enumerate() {
            tx.execute(
                "INSERT INTO question_reply_answer_selections(command_id,request_id,field_key,
                    selection_position,selection) VALUES(?1,?2,?3,?4,?5)",
                params![
                    command,
                    request,
                    field_key,
                    selection_position as i64,
                    selection
                ],
            )?;
        }
    }
    Ok(())
}
