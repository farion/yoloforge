use super::*;

pub(in super::super) fn load(
    db: &Connection,
    id: CommandId,
) -> Result<(
    Option<Vec<ExternalQuestion>>,
    BTreeMap<RequestId, crate::questions::Receipt>,
)> {
    let command = id.to_string();
    let payloads = load_payloads(db, &command)?;
    let snapshot = load_snapshot(db, &command, &payloads)?;
    let replies = load_replies(db, &command, &payloads)?;
    Ok((snapshot.map(|snapshot| snapshot.questions), replies))
}

/// Hydrate every payload of one command with exactly one query per relation.
/// The number of statements is independent of the number of questions.
pub(super) fn load_payloads(
    db: &Connection,
    command: &str,
) -> Result<BTreeMap<i64, HydratedPayload>> {
    let mut payloads = BTreeMap::new();
    {
        let mut stmt = db.prepare("SELECT payload_id,native_id_present,native_session_present,title,description,
                fields_present,legacy_questions_present,state_present,state_status,state_message,
                metadata_present,factory_handoff_present,handoff_requested_intent_id,
                direct_intent_present,direct_intent_title,direct_intent_prompt,direct_intent_enqueue,
                permission_action,resources_present,save_present,source_present,source_type,
                source_id,source_message_id,message,clarification_ticket_id,
                clarification_source_command,clarification_stage,
                metadata_kind,metadata_tool_present,metadata_tool_id,metadata_tool_message_id
             FROM question_payloads WHERE command_id=?1 ORDER BY payload_id",
        )?;
        let mut rows = stmt.query([command])?;
        while let Some(row) = rows.next()? {
            let payload_id: i64 = row.get("payload_id")?;
            let state = if marker(row, "state_present")? {
                Some(
                    match row.get::<_, Option<String>>("state_status")?.as_deref() {
                        Some("pending") => NativeFormState::Pending,
                        Some("answered") => NativeFormState::Answered {
                            answer: NativeFormAnswer::new(),
                        },
                        Some("cancelled") => NativeFormState::Cancelled {
                            message: row.get("state_message")?,
                        },
                        Some(other) => bail!("Unsupported native question state {other:?}"),
                        None => bail!("Native question state marker without a status"),
                    },
                )
            } else {
                None
            };
            let metadata = if marker(row, "metadata_present")? {
                Some(NativeQuestionMetadata {
                    kind: row.get("metadata_kind")?,
                    tool: if marker(row, "metadata_tool_present")? {
                        Some(NativeQuestionTool {
                            id: row.get("metadata_tool_id")?,
                            message_id: row.get("metadata_tool_message_id")?,
                        })
                    } else {
                        None
                    },
                    factory_handoff: marker(row, "factory_handoff_present")?
                        .then(|| {
                            Ok::<_, anyhow::Error>(NativeHandoffMetadata {
                                intent_id: row.get("handoff_requested_intent_id")?,
                            })
                        })
                        .transpose()?,
                    direct_intent: marker(row, "direct_intent_present")?
                        .then(|| {
                            Ok::<_, anyhow::Error>(NativeDirectIntent {
                                title: row
                                    .get::<_, Option<String>>("direct_intent_title")?
                                    .context("Direct intent title is missing")?,
                                prompt: row
                                    .get::<_, Option<String>>("direct_intent_prompt")?
                                    .context("Direct intent prompt is missing")?,
                                enqueue: row
                                    .get::<_, Option<i64>>("direct_intent_enqueue")?
                                    .context("Direct intent enqueue is missing")?
                                    != 0,
                            })
                        })
                        .transpose()?,
                })
            } else {
                None
            };
            let source = if marker(row, "source_present")? {
                Some(NativePermissionSource {
                    kind: match row.get::<_, Option<String>>("source_type")?.as_deref() {
                        Some("tool") => NativePermissionSourceKind::Tool,
                        other => bail!("Unsupported permission source {other:?}"),
                    },
                    id: row
                        .get::<_, Option<String>>("source_id")?
                        .context("Permission source id is missing")?,
                    message_id: row
                        .get::<_, Option<String>>("source_message_id")?
                        .context("Permission source message is missing")?,
                })
            } else {
                None
            };
            ensure!(
                payloads
                    .insert(
                        payload_id,
                        HydratedPayload {
                            id_present: marker(row, "native_id_present")?,
                            session_present: marker(row, "native_session_present")?,
                            title: row.get("title")?,
                            description: row.get("description")?,
                            fields: marker(row, "fields_present")?.then(Vec::new),
                            questions: marker(row, "legacy_questions_present")?.then(Vec::new),
                            state,
                            metadata,
                            action: row.get("permission_action")?,
                            resources: marker(row, "resources_present")?.then(Vec::new),
                            save: marker(row, "save_present")?.then(Vec::new),
                            source,
                            message: row.get("message")?,
                            ticket_id: row.get("clarification_ticket_id")?,
                            source_command_id: row.get("clarification_source_command")?,
                            stage: row.get("clarification_stage")?,
                        },
                    )
                    .is_none(),
                "Duplicate native question payload; restore the original journal"
            );
        }
    }
    if payloads.is_empty() {
        return Ok(payloads);
    }

    let mut options: BTreeMap<(i64, i64), Vec<NativeFormOption>> = BTreeMap::new();
    {
        let mut stmt = db.prepare(
            "SELECT payload_id,field_position,option_position,option_value,label,description
             FROM question_form_options
             WHERE payload_id IN (SELECT payload_id FROM question_payloads WHERE command_id=?1)
             ORDER BY payload_id,field_position,option_position",
        )?;
        let mut rows = stmt.query([command])?;
        while let Some(row) = rows.next()? {
            let key = (row.get::<_, i64>(0)?, row.get::<_, i64>(1)?);
            let position: i64 = row.get(2)?;
            let values = options.entry(key).or_default();
            ensure!(
                position == values.len() as i64,
                "Form option positions have a gap; restore the original journal"
            );
            values.push(NativeFormOption {
                value: row.get(3)?,
                label: row.get(4)?,
                description: row.get(5)?,
            });
        }
    }

    let mut conditions: BTreeMap<(i64, i64), Vec<NativeFormCondition>> = BTreeMap::new();
    {
        let mut stmt = db.prepare("SELECT payload_id,field_position,condition_position,dependency_key,comparison,
                expected_value_kind,expected_value_text,expected_value_boolean,
                expected_value_signed,expected_value_unsigned,expected_value_real,expected_value_negative_zero
             FROM question_form_conditions
             WHERE payload_id IN (SELECT payload_id FROM question_payloads WHERE command_id=?1)
             ORDER BY payload_id,field_position,condition_position",
        )?;
        let mut rows = stmt.query([command])?;
        while let Some(row) = rows.next()? {
            let key = (row.get::<_, i64>(0)?, row.get::<_, i64>(1)?);
            let position: i64 = row.get(2)?;
            let values = conditions.entry(key).or_default();
            ensure!(
                position == values.len() as i64,
                "Form condition positions have a gap; restore the original journal"
            );
            values.push(NativeFormCondition {
                key: row.get(3)?,
                op: parse_comparison(&row.get::<_, String>(4)?)?,
                value: decode_native_value(
                    &row.get::<_, String>(5)?,
                    row.get(6)?,
                    row.get(7)?,
                    row.get(8)?,
                    row.get(9)?,
                    restored_real(row, "expected_value")?,
                    Vec::new(),
                )?,
            });
        }
    }

    let mut defaults: BTreeMap<(i64, i64), Vec<String>> = BTreeMap::new();
    {
        let mut stmt = db.prepare(
            "SELECT payload_id,field_position,selection_position,selection
             FROM question_form_default_selections
             WHERE payload_id IN (SELECT payload_id FROM question_payloads WHERE command_id=?1)
             ORDER BY payload_id,field_position,selection_position",
        )?;
        let mut rows = stmt.query([command])?;
        while let Some(row) = rows.next()? {
            let key = (row.get::<_, i64>(0)?, row.get::<_, i64>(1)?);
            let position: i64 = row.get(2)?;
            let values = defaults.entry(key).or_default();
            ensure!(
                position == values.len() as i64,
                "Default selection positions have a gap; restore the original journal"
            );
            values.push(row.get(3)?);
        }
    }

    let mut legacy_options: BTreeMap<(i64, i64), Vec<NativeLegacyOption>> = BTreeMap::new();
    {
        let mut stmt = db.prepare(
            "SELECT payload_id,question_position,option_position,label,description
             FROM question_legacy_options
             WHERE payload_id IN (SELECT payload_id FROM question_payloads WHERE command_id=?1)
             ORDER BY payload_id,question_position,option_position",
        )?;
        let mut rows = stmt.query([command])?;
        while let Some(row) = rows.next()? {
            let key = (row.get::<_, i64>(0)?, row.get::<_, i64>(1)?);
            let position: i64 = row.get(2)?;
            let values = legacy_options.entry(key).or_default();
            ensure!(
                position == values.len() as i64,
                "Legacy option positions have a gap; restore the original journal"
            );
            values.push(NativeLegacyOption {
                label: row.get(3)?,
                description: row.get(4)?,
            });
        }
    }

    let mut answer_selections: BTreeMap<(i64, String), Vec<String>> = BTreeMap::new();
    {
        let mut stmt = db.prepare(
            "SELECT payload_id,field_key,selection_position,selection
             FROM question_native_answer_selections
             WHERE payload_id IN (SELECT payload_id FROM question_payloads WHERE command_id=?1)
             ORDER BY payload_id,field_key,selection_position",
        )?;
        let mut rows = stmt.query([command])?;
        while let Some(row) = rows.next()? {
            let key = (row.get::<_, i64>(0)?, row.get::<_, String>(1)?);
            let position: i64 = row.get(2)?;
            let values = answer_selections.entry(key).or_default();
            ensure!(
                position == values.len() as i64,
                "Native answer selection positions have a gap; restore the original journal"
            );
            values.push(row.get(3)?);
        }
    }

    {
        let mut stmt = db.prepare(
            "SELECT payload_id,resource FROM question_permission_resources
             WHERE payload_id IN (SELECT payload_id FROM question_payloads WHERE command_id=?1)
             ORDER BY payload_id,resource_position",
        )?;
        let mut rows = stmt.query([command])?;
        while let Some(row) = rows.next()? {
            let payload_id: i64 = row.get(0)?;
            payloads
                .get_mut(&payload_id)
                .context("Permission resource references a missing payload")?
                .resources
                .as_mut()
                .context("Permission resources exist without their presence marker")?
                .push(row.get(1)?);
        }
    }
    {
        let mut stmt = db.prepare(
            "SELECT payload_id,pattern FROM question_permission_save_patterns
             WHERE payload_id IN (SELECT payload_id FROM question_payloads WHERE command_id=?1)
             ORDER BY payload_id,pattern_position",
        )?;
        let mut rows = stmt.query([command])?;
        while let Some(row) = rows.next()? {
            let payload_id: i64 = row.get(0)?;
            payloads
                .get_mut(&payload_id)
                .context("Permission save pattern references a missing payload")?
                .save
                .as_mut()
                .context("Permission save patterns exist without their presence marker")?
                .push(row.get(1)?);
        }
    }

    {
        let mut stmt = db.prepare(
            "SELECT payload_id,field_position,field_key,field_type,title,description,required,
                hidden,conditions_present,string_format,min_length,max_length,pattern,
                placeholder,default_value_kind,default_value_text,default_value_boolean,
                default_value_signed,default_value_unsigned,default_value_real,options_present,
                custom,minimum_kind,minimum_text,minimum_boolean,minimum_signed,
                minimum_unsigned,minimum_real,maximum_kind,maximum_text,maximum_boolean,
                maximum_signed,maximum_unsigned,maximum_real,min_items,max_items,url,
                default_value_negative_zero,minimum_negative_zero,maximum_negative_zero
             FROM question_form_fields
             WHERE payload_id IN (SELECT payload_id FROM question_payloads WHERE command_id=?1)
             ORDER BY payload_id,field_position",
        )?;
        let mut rows = stmt.query([command])?;
        while let Some(row) = rows.next()? {
            let payload_id: i64 = row.get("payload_id")?;
            let field_position: i64 = row.get("field_position")?;
            let payload = payloads
                .get_mut(&payload_id)
                .context("Form field references a missing payload")?;
            let fields = payload
                .fields
                .as_mut()
                .context("Form fields exist without their presence marker")?;
            ensure!(
                field_position == fields.len() as i64,
                "Form field positions have a gap; restore the original journal"
            );
            let default = match row.get::<_, Option<String>>("default_value_kind")? {
                None => None,
                Some(kind) => {
                    let selections = if kind == "selections" {
                        defaults
                            .remove(&(payload_id, field_position))
                            .unwrap_or_default()
                    } else {
                        Vec::new()
                    };
                    Some(decode_native_value(
                        &kind,
                        row.get("default_value_text")?,
                        row.get("default_value_boolean")?,
                        row.get("default_value_signed")?,
                        row.get("default_value_unsigned")?,
                        restored_real(row, "default_value")?,
                        selections,
                    )?)
                }
            };
            let minimum = match row.get::<_, Option<String>>("minimum_kind")? {
                None => None,
                Some(kind) => Some(decode_native_number(
                    &kind,
                    row.get("minimum_text")?,
                    row.get("minimum_boolean")?,
                    row.get("minimum_signed")?,
                    row.get("minimum_unsigned")?,
                    restored_real(row, "minimum")?,
                )?),
            };
            let maximum = match row.get::<_, Option<String>>("maximum_kind")? {
                None => None,
                Some(kind) => Some(decode_native_number(
                    &kind,
                    row.get("maximum_text")?,
                    row.get("maximum_boolean")?,
                    row.get("maximum_signed")?,
                    row.get("maximum_unsigned")?,
                    restored_real(row, "maximum")?,
                )?),
            };
            let conditions_present = row.get::<_, Option<i64>>("conditions_present")?.is_some();
            let options_present = row.get::<_, Option<i64>>("options_present")?.is_some();
            fields.push(NativeFormField {
                key: row.get("field_key")?,
                kind: parse_field_kind(&row.get::<_, String>("field_type")?)?,
                title: row.get("title")?,
                description: row.get("description")?,
                required: row
                    .get::<_, Option<i64>>("required")?
                    .map(|value| value != 0),
                hidden: row.get::<_, Option<i64>>("hidden")?.map(|value| value != 0),
                when: if conditions_present {
                    Some(
                        conditions
                            .remove(&(payload_id, field_position))
                            .unwrap_or_default(),
                    )
                } else {
                    None
                },
                format: row.get("string_format")?,
                min_length: parse_u64(row.get("min_length")?)?,
                max_length: parse_u64(row.get("max_length")?)?,
                pattern: row.get("pattern")?,
                placeholder: row.get("placeholder")?,
                default,
                options: if options_present {
                    Some(
                        options
                            .remove(&(payload_id, field_position))
                            .unwrap_or_default(),
                    )
                } else {
                    None
                },
                custom: row.get::<_, Option<i64>>("custom")?.map(|value| value != 0),
                minimum,
                maximum,
                min_items: parse_u64(row.get("min_items")?)?,
                max_items: parse_u64(row.get("max_items")?)?,
                url: row.get("url")?,
            });
        }
    }

    {
        let mut stmt = db.prepare(
            "SELECT payload_id,question_position,header,question_text,multiple,custom,
                options_present
             FROM question_legacy_items
             WHERE payload_id IN (SELECT payload_id FROM question_payloads WHERE command_id=?1)
             ORDER BY payload_id,question_position",
        )?;
        let mut rows = stmt.query([command])?;
        while let Some(row) = rows.next()? {
            let payload_id: i64 = row.get(0)?;
            let question_position: i64 = row.get(1)?;
            let payload = payloads
                .get_mut(&payload_id)
                .context("Legacy question references a missing payload")?;
            let questions = payload
                .questions
                .as_mut()
                .context("Legacy questions exist without their presence marker")?;
            ensure!(
                question_position == questions.len() as i64,
                "Legacy question positions have a gap; restore the original journal"
            );
            let options = if row.get::<_, Option<i64>>(6)?.is_some() {
                Some(
                    legacy_options
                        .remove(&(payload_id, question_position))
                        .unwrap_or_default(),
                )
            } else {
                None
            };
            questions.push(NativeLegacyQuestion {
                header: row.get(2)?,
                question: row.get(3)?,
                multiple: row.get::<_, Option<i64>>(4)?.map(|value| value != 0),
                custom: row.get::<_, Option<i64>>(5)?.map(|value| value != 0),
                options,
            });
        }
    }

    {
        let mut answers: BTreeMap<i64, NativeFormAnswer> = BTreeMap::new();
        let mut stmt = db.prepare("SELECT payload_id,field_key,answer_value_kind,answer_value_text,
                answer_value_boolean,answer_value_signed,answer_value_unsigned,answer_value_real,answer_value_negative_zero
             FROM question_native_answers
             WHERE payload_id IN (SELECT payload_id FROM question_payloads WHERE command_id=?1)
             ORDER BY payload_id,field_key",
        )?;
        let mut rows = stmt.query([command])?;
        while let Some(row) = rows.next()? {
            let payload_id: i64 = row.get(0)?;
            let key: String = row.get(1)?;
            let chosen = answer_selections
                .remove(&(payload_id, key.clone()))
                .unwrap_or_default();
            let value = decode_native_value(
                &row.get::<_, String>(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
                row.get(6)?,
                restored_real(row, "answer_value")?,
                chosen,
            )?;
            ensure!(
                answers
                    .entry(payload_id)
                    .or_default()
                    .insert(key, value)
                    .is_none(),
                "Duplicate native answer field; restore the original journal"
            );
        }
        for (payload_id, answer) in answers {
            match payloads
                .get_mut(&payload_id)
                .context("Native answer references a missing payload")?
                .state
                .as_mut()
            {
                Some(NativeFormState::Answered { answer: slot }) => *slot = answer,
                _ => bail!(
                    "Native answer exists without an answered question state; restore the original journal"
                ),
            }
        }
    }

    ensure!(
        options.is_empty(),
        "Form options reference a missing field; restore the original journal"
    );
    ensure!(
        conditions.is_empty(),
        "Form conditions reference a missing field; restore the original journal"
    );
    ensure!(
        defaults.is_empty(),
        "Default selections reference a missing form field; restore the original journal"
    );
    ensure!(
        legacy_options.is_empty(),
        "Legacy options reference a missing question; restore the original journal"
    );
    ensure!(
        answer_selections.is_empty(),
        "Native answer selections reference a missing field; restore the original journal"
    );
    Ok(payloads)
}

pub(super) fn load_snapshot(
    db: &Connection,
    command: &str,
    payloads: &BTreeMap<i64, HydratedPayload>,
) -> Result<Option<StoredSnapshot>> {
    let session: Option<String> = db
        .query_row(
            "SELECT session_id FROM question_snapshots WHERE command_id=?1",
            [command],
            |row| row.get(0),
        )
        .optional()?;
    let Some(session) = session else {
        return Ok(None);
    };
    let mut stmt = db.prepare(
        "SELECT position,external_id,kind,payload_id FROM question_snapshot_items
         WHERE command_id=?1 ORDER BY position",
    )?;
    let mut rows = stmt.query([command])?;
    let mut questions = Vec::new();
    while let Some(row) = rows.next()? {
        let position: i64 = row.get(0)?;
        ensure!(
            position == questions.len() as i64,
            "Command {command}: question snapshot positions have a gap; restore the original journal"
        );
        let external_id: String = row.get(1)?;
        let kind = parse_kind(&row.get::<_, String>(2)?)
            .with_context(|| format!("Command {command}, question {external_id}"))?;
        let payload = payloads
            .get(&row.get::<_, i64>(3)?)
            .with_context(|| {
                format!("Command {command}, question {external_id}: hydrated payload is missing")
            })?
            .render(&external_id, &session)
            .with_context(|| format!("Command {command}, question {external_id}"))?;
        questions.push(ExternalQuestion {
            external_id,
            kind,
            payload,
        });
    }
    Ok(Some(StoredSnapshot { session, questions }))
}

pub(super) fn load_replies(
    db: &Connection,
    command: &str,
    payloads: &BTreeMap<i64, HydratedPayload>,
) -> Result<BTreeMap<RequestId, crate::questions::Receipt>> {
    let mut stored = Vec::new();
    {
        let mut stmt = db.prepare(
            "SELECT request_id,payload_id,delivery_request,state,reported,answered_at_ms,
                reply_started_at_ms,continuation_prompt,question_id,question_command_id,session_id,
                orchestration_note,revision,question_state,answer_present,answer_request,
                external_id,kind
             FROM question_replies WHERE command_id=?1 ORDER BY request_id",
        )?;
        let mut rows = stmt.query([command])?;
        while let Some(row) = rows.next()? {
            stored.push(StoredReply {
                request_id: row.get(0)?,
                payload_id: row.get(1)?,
                delivery_request: row.get(2)?,
                state: row.get(3)?,
                reported: row.get(4)?,
                answered_at_ms: row.get(5)?,
                reply_started_at_ms: row.get(6)?,
                continuation_prompt: row.get(7)?,
                question_id: row.get(8)?,
                question_command_id: row.get(9)?,
                session_id: row.get(10)?,
                orchestration_note: row.get(11)?,
                revision: row.get(12)?,
                question_state: row.get(13)?,
                answer_present: row.get(14)?,
                answer_request: row.get(15)?,
                external_id: row.get(16)?,
                kind: row.get(17)?,
            });
        }
    }
    if stored.is_empty() {
        return Ok(BTreeMap::new());
    }
    let mut answers = load_reply_answers(db, command)?;
    let mut replies = BTreeMap::new();
    for stored in stored {
        let request: RequestId = stored.request_id.parse().with_context(|| {
            format!(
                "Command {command}: unsupported reply identity {:?}",
                stored.request_id
            )
        })?;
        let receipt = decode_reply(payloads, &mut answers, stored)
            .with_context(|| format!("Command {command}, reply {request}"))?;
        ensure!(
            replies.insert(request, receipt).is_none(),
            "Command {command}: duplicate reply {request}; restore the original journal"
        );
    }
    ensure!(
        answers.is_empty(),
        "Command {command}: reply answer rows reference a missing receipt; restore the original journal"
    );
    Ok(replies)
}

pub(super) fn load_reply_answers(
    db: &Connection,
    command: &str,
) -> Result<BTreeMap<String, NativeFormAnswer>> {
    let mut selections: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
    {
        let mut stmt = db.prepare(
            "SELECT request_id,field_key,selection_position,selection
             FROM question_reply_answer_selections WHERE command_id=?1
             ORDER BY request_id,field_key,selection_position",
        )?;
        let mut rows = stmt.query([command])?;
        while let Some(row) = rows.next()? {
            let key = (row.get::<_, String>(0)?, row.get::<_, String>(1)?);
            let position: i64 = row.get(2)?;
            let values = selections.entry(key).or_default();
            ensure!(
                position == values.len() as i64,
                "Reply answer selection positions have a gap; restore the original journal"
            );
            values.push(row.get(3)?);
        }
    }
    let mut answers: BTreeMap<String, NativeFormAnswer> = BTreeMap::new();
    {
        let mut stmt = db.prepare("SELECT request_id,field_key,answer_value_kind,answer_value_text,
                answer_value_boolean,answer_value_signed,answer_value_unsigned,answer_value_real,answer_value_negative_zero
             FROM question_reply_answer_values WHERE command_id=?1
             ORDER BY request_id,field_key",
        )?;
        let mut rows = stmt.query([command])?;
        while let Some(row) = rows.next()? {
            let request: String = row.get(0)?;
            let key: String = row.get(1)?;
            let chosen = selections
                .remove(&(request.clone(), key.clone()))
                .unwrap_or_default();
            let value = decode_native_value(
                &row.get::<_, String>(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
                row.get(6)?,
                restored_real(row, "answer_value")?,
                chosen,
            )?;
            ensure!(
                answers
                    .entry(request)
                    .or_default()
                    .insert(key, value)
                    .is_none(),
                "Duplicate reply answer field; restore the original journal"
            );
        }
    }
    ensure!(
        selections.is_empty(),
        "Reply answer selections reference a missing field; restore the original journal"
    );
    Ok(answers)
}

pub(super) fn decode_reply(
    payloads: &BTreeMap<i64, HydratedPayload>,
    answers: &mut BTreeMap<String, NativeFormAnswer>,
    stored: StoredReply,
) -> Result<crate::questions::Receipt> {
    let kind = parse_kind(&stored.kind)?;
    let payload = payloads
        .get(&stored.payload_id)
        .context("hydrated payload is missing")?
        .render(&stored.external_id, &stored.session_id)?;
    let answer = if stored.answer_present == 1 {
        Some(serde_json::to_value(
            answers.remove(&stored.request_id).unwrap_or_default(),
        )?)
    } else {
        None
    };
    let fields = ReceiptFields {
        question: Question {
            observed_unix_ms: None,
            orchestration_note: stored.orchestration_note,
            id: stored.question_id.parse()?,
            command_id: stored.question_command_id.parse()?,
            session_id: stored.session_id,
            update_seq: Revision(required_u64(stored.revision)?),
            external: ExternalQuestion {
                external_id: stored.external_id,
                kind,
                payload,
            },
            state: parse_state(&stored.question_state)?,
            answer,
            answer_request: stored.answer_request.map(|raw| raw.parse()).transpose()?,
        },
        delivery_request: stored.delivery_request.parse()?,
        state: stored.state.as_deref().map(parse_state).transpose()?,
        reported: stored.reported != 0,
        answered_at_ms: parse_u64(stored.answered_at_ms)?,
        reply_started_at_ms: parse_u64(stored.reply_started_at_ms)?,
        continuation_prompt: stored.continuation_prompt,
    };
    fields.receipt()
}
