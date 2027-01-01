use super::*;
use std::cell::RefCell;

#[derive(Debug, PartialEq)]
enum Query {
    Members,
    Command,
    Metadata,
}

struct Queries {
    workflow: bool,
    locks: Result<Option<()>>,
    members: Result<()>,
    row: RefCell<Option<AccessRow>>,
    calls: RefCell<Vec<(Query, CommandId, String)>>,
}

fn normalized(sql: &str) -> String {
    sql.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl Queries {
    fn new(runner: RunnerId, present: bool) -> Self {
        Self {
            workflow: false,
            locks: Ok(Some(())),
            members: Ok(()),
            row: RefCell::new(Some(AccessRow {
                access: CommandAccess {
                    stream_id: StreamId::new(),
                    root: CommandId::new(),
                    kind: CommandKind::RunAgent,
                    state: CommandState::Accepted,
                },
                command_runner: runner,
                command_epoch: 7,
                owner_runner: Some(runner),
                owner_epoch: Some(7),
                purging: false,
                present,
            })),
            calls: Default::default(),
        }
    }

    fn record(&self, query: Query, sql: &str, id: CommandId) {
        self.calls.borrow_mut().push((query, id, normalized(sql)));
    }
}

impl AccessQueries for Queries {
    fn workflow(&self) -> bool {
        self.workflow
    }

    fn lock_members(&self, sql: &str, id: CommandId) -> Result<()> {
        self.record(Query::Members, sql, id);
        self.members.clone()
    }

    fn lock_command(&self, sql: &str, id: CommandId) -> Result<Option<()>> {
        self.record(Query::Command, sql, id);
        self.locks.clone()
    }

    fn metadata(&self, sql: &str, id: CommandId) -> Result<Option<AccessRow>> {
        self.record(Query::Metadata, sql, id);
        Ok(self.row.take())
    }
}

// The projection is positional. Keep its exact width, including purge and
// inventory, to reject execution inputs and extra joins on the polling path.
fn expected_metadata(probe: &str) -> String {
    normalized(&format!(
        "SELECT c.stream_id,COALESCE(a.continuation_root,c.id),c.kind,c.state,
        c.runner_id,c.ownership_epoch::text,s.runner_id,s.ownership_epoch::text,EXISTS(SELECT 1 FROM (
            SELECT id FROM commands WHERE id=COALESCE(a.continuation_root,c.id)
            UNION ALL SELECT command_id FROM command_agents WHERE continuation_root=COALESCE(a.continuation_root,c.id)
        ) family JOIN input_purge_commands p ON p.command_id=family.id
        JOIN input_purges i ON i.ticket_id=p.ticket_id WHERE i.prepared=1),({probe})
        FROM commands c LEFT JOIN command_agents a ON a.command_id=c.id
        LEFT JOIN streams s ON s.id=c.stream_id WHERE c.id=$1"
    ))
}

fn inventories() -> [(Inventory, &'static str); 7] {
    [
        (Inventory::Navigation, r#"EXISTS(SELECT 1 FROM archive_subagents x WHERE x.command_id IN (SELECT COALESCE(a.continuation_root,c.id) UNION ALL SELECT child.command_id FROM command_agents child WHERE child.continuation_root=COALESCE(a.continuation_root,c.id)))
            OR EXISTS(SELECT 1 FROM native_shells n WHERE n.root_command_id=COALESCE(a.continuation_root,c.id) COLLATE "default"
            AND (n.status='running' OR n.output_cursor<n.output_size))"#),
        (Inventory::Questions, "EXISTS(SELECT 1 FROM questions q WHERE q.command_id IN (SELECT COALESCE(a.continuation_root,c.id) UNION ALL SELECT child.command_id FROM command_agents child WHERE child.continuation_root=COALESCE(a.continuation_root,c.id)))"),
        (Inventory::Deleting, r#"EXISTS(SELECT 1 FROM project_agent_session_deletions d WHERE d.root_id=COALESCE(a.continuation_root,c.id) COLLATE "default")"#),
        (Inventory::Control, "EXISTS(SELECT 1 FROM controls ctrl WHERE ctrl.stream_id=c.stream_id)"),
        (Inventory::Termination, "EXISTS(SELECT 1 FROM runtime_terminations t WHERE t.command_id=c.id)"),
        (Inventory::Interrupt, "EXISTS(SELECT 1 FROM session_interrupts i WHERE i.command_id=c.id AND NOT i.settled)"),
        (Inventory::Selection, r#"EXISTS(SELECT 1 FROM session_selection_delivery d WHERE d.root_id=COALESCE(a.continuation_root,c.id) COLLATE "default" AND d.command_id=c.id AND NOT d.settled)"#),
    ]
}

#[test]
fn stateless_inventory_checks_family_and_ownership_in_one_lock_free_metadata_query() {
    let runner = RunnerId::new();
    let id = CommandId::new();
    for present in [false, true] {
        for (inventory, probe) in inventories() {
            let db = Queries::new(runner, present);
            let (root, stream_id) = {
                let row = db.row.borrow();
                let access = &row.as_ref().unwrap().access;
                (access.root, access.stream_id)
            };
            let (access, found) =
                authorized(&db, id, runner, 7, Scope::Inventory(inventory)).unwrap();
            assert_eq!(found, present);
            assert_eq!(access.session_root(), root);
            assert_eq!(access.session_id(), agent_session_id(root));
            assert_eq!(access.stream_id, stream_id);
            assert_eq!(access.kind, CommandKind::RunAgent);
            assert_eq!(access.state, CommandState::Accepted);
            assert_eq!(
                db.calls.into_inner(),
                [(Query::Metadata, id, expected_metadata(probe))]
            );
        }
    }
}

#[test]
fn stateless_command_admission_locks_member_tickets_before_the_stream_and_reads_identity_last() {
    let id = CommandId::new();
    let runner = RunnerId::new();
    let mut db = Queries::new(runner, false);
    db.workflow = true;
    authorized(&db, id, runner, 7, Scope::Command { current: true }).unwrap();
    assert_eq!(
        db.calls.into_inner(),
        [
            (
                Query::Members,
                id,
                normalized(
                    "SELECT t.id FROM tickets t WHERE t.id IN (
            SELECT m.ticket_id FROM commands c
            JOIN stream_memberships m ON m.stream_id=c.stream_id WHERE c.id=ANY($1::text[])
            UNION ALL SELECT ticket_id FROM validations WHERE reviewer_id=ANY($1::text[])
            UNION ALL SELECT ticket_id FROM intent_input_commands WHERE command_id=ANY($1::text[])
            ) ORDER BY t.id FOR NO KEY UPDATE OF t"
                )
            ),
            (
                Query::Command,
                id,
                normalized(
                    "SELECT c.id FROM commands c JOIN streams s ON s.id=c.stream_id
            WHERE c.id=$1 FOR NO KEY UPDATE OF s,c"
                )
            ),
            (Query::Metadata, id, expected_metadata("false")),
        ]
    );
}

#[test]
fn stateless_admission_rechecks_ownership_and_purge_after_a_successful_poll() {
    let id = CommandId::new();
    let runner = RunnerId::new();
    for purging in [false, true] {
        for (inventory, _) in inventories() {
            let db = Queries::new(runner, true);
            let (access, present) =
                authorized(&db, id, runner, 7, Scope::Inventory(inventory)).unwrap();
            assert!(present);
            let mut writer = Queries::new(runner, false);
            writer.workflow = true;
            {
                let mut row = writer.row.borrow_mut();
                let row = row.as_mut().unwrap();
                row.access = access;
                row.owner_epoch = Some(8);
                row.purging = purging;
            }
            let result = authorized(&writer, id, runner, 7, Scope::Command { current: true });
            if purging {
                assert!(matches!(result, Err(StoreError::SessionPurging)));
            } else {
                assert!(matches!(result, Err(StoreError::WorkOwnership(_))));
            }
            assert_eq!(writer.calls.borrow().len(), 3);
            assert_eq!(
                writer.calls.borrow()[2],
                (Query::Metadata, id, expected_metadata("false"))
            );
        }
    }
}

#[test]
fn stateless_admission_never_reads_or_grants_access_after_failed_locks() {
    let runner = RunnerId::new();
    for (members, locks, count) in [
        (Err(StoreError::Internal), Ok(Some(())), 1),
        (Ok(()), Err(StoreError::Internal), 2),
        (Ok(()), Ok(None), 2),
    ] {
        let mut db = Queries::new(runner, true);
        db.workflow = true;
        db.members = members;
        db.locks = locks;
        let result = authorized(
            &db,
            CommandId::new(),
            runner,
            7,
            Scope::Command { current: true },
        );
        if matches!(db.locks, Ok(None)) {
            assert!(matches!(result, Err(StoreError::NotFound)));
        } else {
            assert!(matches!(result, Err(StoreError::Internal)));
        }
        assert_eq!(db.calls.borrow().len(), count);
        assert!(db.row.borrow().is_some());
    }
}

fn scopes() -> impl Iterator<Item = Scope> {
    inventories()
        .into_iter()
        .map(|(inventory, _)| Scope::Inventory(inventory))
        .chain([
            Scope::Command { current: true },
            Scope::Command { current: false },
        ])
}

#[test]
fn stateless_purge_and_missing_identity_override_even_empty_inventory_and_archive_access() {
    let runner = RunnerId::new();
    for present in [false, true] {
        for missing in [false, true] {
            for scope in scopes() {
                let db = Queries::new(runner, present);
                if missing {
                    db.row.take();
                } else {
                    db.row.borrow_mut().as_mut().unwrap().purging = true;
                }
                let result = authorized(&db, CommandId::new(), runner, 7, scope);
                if missing {
                    assert!(matches!(result, Err(StoreError::NotFound)));
                } else {
                    assert!(matches!(result, Err(StoreError::SessionPurging)));
                }
                assert_eq!(db.calls.borrow().len(), 1);
            }
        }
    }
}

#[test]
fn stateless_current_access_rejects_each_stale_or_missing_assignment_independently() {
    let runner = RunnerId::new();
    let other = RunnerId::new();
    for present in [false, true] {
        for (assigned, epoch, owner, lease, archive_allowed) in [
            (other, 7, Some(runner), Some(7), false),
            (runner, 6, Some(runner), Some(7), false),
            (runner, 7, Some(other), Some(7), true),
            (runner, 7, Some(runner), Some(6), true),
            (runner, 7, None, Some(7), true),
            (runner, 7, Some(runner), None, true),
            (runner, 7, None, None, true),
        ] {
            for scope in scopes() {
                let db = Queries::new(runner, present);
                {
                    let mut row = db.row.borrow_mut();
                    let row = row.as_mut().unwrap();
                    row.command_runner = assigned;
                    row.command_epoch = epoch;
                    row.owner_runner = owner;
                    row.owner_epoch = lease;
                }
                let archive = matches!(scope, Scope::Command { current: false });
                let result = authorized(&db, CommandId::new(), runner, 7, scope);
                if archive && archive_allowed {
                    assert!(result.is_ok());
                } else {
                    assert!(matches!(result, Err(StoreError::WorkOwnership(_))));
                }
                assert_eq!(db.calls.borrow().len(), 1);
            }
        }
    }
}
