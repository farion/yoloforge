use super::*;

/// Authorization metadata, not a partially populated execution payload.
pub(in crate::store) struct CommandAccess {
    pub stream_id: StreamId,
    pub root: CommandId,
    pub kind: CommandKind,
    pub state: CommandState,
}

impl CommandAccess {
    pub fn session_root(&self)->CommandId {self.root}
    pub fn session_id(&self)->String {agent_session_id(self.root)}
}

fn ownership_matches(command_runner:RunnerId,command_epoch:u64,owner_runner:Option<RunnerId>,
    owner_epoch:Option<u64>,runner:RunnerId,epoch:u64,current:bool)->bool {
    command_runner==runner && command_epoch==epoch
        && (!current || owner_runner==Some(runner) && owner_epoch==Some(epoch))
}

pub(in crate::store) fn command_access(db:&Connection,id:CommandId,runner:RunnerId,epoch:u64,current:bool)
    ->Result<CommandAccess> {
    authorized(db,id,runner,epoch,current,"false").map(|(access,_)|access)
}

pub(in crate::store) enum Inventory { Navigation, Questions, Deleting, Control, Termination, Interrupt, Selection }

// Empty inventories are common on reconnect. Check membership in the same
// statement as ownership and purge fences; no writer or extra snapshot needed.
pub(in crate::store) fn inventory_access(db:&Connection,id:CommandId,runner:RunnerId,epoch:u64,inventory:Inventory)
    ->Result<(CommandAccess,bool)> {
    let root="COALESCE(a.continuation_root,c.id)";
    let family=format!("SELECT {root} UNION ALL SELECT child.command_id FROM command_agents child WHERE child.continuation_root={root}");
    let probe=match inventory {
        Inventory::Interrupt=>"EXISTS(SELECT 1 FROM session_interrupts i WHERE i.command_id=c.id AND NOT i.settled)".into(),
        Inventory::Selection=>format!("EXISTS(SELECT 1 FROM session_selection_delivery d
            WHERE d.root_id={root} COLLATE \"default\" AND d.command_id=c.id AND NOT d.settled)"),
        Inventory::Control=>"EXISTS(SELECT 1 FROM controls ctrl WHERE ctrl.stream_id=c.stream_id)".into(),
        Inventory::Termination=>"EXISTS(SELECT 1 FROM runtime_terminations t WHERE t.command_id=c.id)".into(),
        Inventory::Navigation=>format!("EXISTS(SELECT 1 FROM archive_subagents x WHERE x.command_id IN ({family}))
            OR EXISTS(SELECT 1 FROM native_shells n WHERE n.root_command_id={root} COLLATE \"default\"
                AND (n.status='running' OR n.output_cursor<n.output_size))"),
        Inventory::Questions=>format!("EXISTS(SELECT 1 FROM questions q WHERE q.command_id IN ({family}))"),
        Inventory::Deleting=>format!("EXISTS(SELECT 1 FROM project_agent_session_deletions d WHERE d.root_id={root} COLLATE \"default\")"),
    };
    authorized(db,id,runner,epoch,true,&probe)
}

fn authorized(db:&Connection,id:CommandId,runner:RunnerId,epoch:u64,current:bool,probe:&str)
    ->Result<(CommandAccess,bool)> {
    if db.workflow {
        // The scheduler already owns tickets when it takes the stream lock.
        // Command events can transition those same tickets during admission.
        db.prepare("SELECT t.id FROM commands c
            JOIN stream_memberships m ON m.stream_id=c.stream_id
            JOIN tickets t ON t.id=m.ticket_id
            WHERE c.id=$1 ORDER BY t.id FOR NO KEY UPDATE OF t")?
            .query_map([id.to_string()],|_|Ok(()))?.collect::<pg::Result<Vec<_>>>()?;
        db.query_row("SELECT c.id FROM commands c JOIN streams s ON s.id=c.stream_id
            WHERE c.id=$1 FOR NO KEY UPDATE OF s,c",[id.to_string()],|_|Ok(()))
            .optional()?.ok_or(StoreError::NotFound)?;
    }
    let purging=super::super::input_purges::requested_sql("COALESCE(a.continuation_root,c.id)");
    let (access,command_runner,command_epoch,owner_runner,owner_epoch,purging,present)=db.query_row(
        &format!("SELECT c.stream_id,COALESCE(a.continuation_root,c.id),c.kind,c.state,
            c.runner_id,c.ownership_epoch::text,s.runner_id,s.ownership_epoch::text,{purging},({probe})
         FROM commands c LEFT JOIN command_agents a ON a.command_id=c.id
         LEFT JOIN streams s ON s.id=c.stream_id WHERE c.id=$1"),[id.to_string()],|r|Ok((
            CommandAccess {
                stream_id:r.get::<_,String>(0)?.parse().map_err(|_|pg::Error::Conversion)?,
                root:r.get::<_,String>(1)?.parse().map_err(|_|pg::Error::Conversion)?,
                kind:super::super::command_storage::read_kind(&r.get::<_,String>(2)?)?,
                state:super::super::command_storage::read_state(&r.get::<_,String>(3)?)?,
            },
            r.get::<_,String>(4)?.parse::<RunnerId>().map_err(|_|pg::Error::Conversion)?,
            r.get::<_,String>(5)?.parse::<u64>().map_err(|_|pg::Error::Conversion)?,
            r.get::<_,Option<String>>(6)?.map(|s|s.parse::<RunnerId>().map_err(|_|pg::Error::Conversion)).transpose()?,
            r.get::<_,Option<String>>(7)?.map(|s|s.parse::<u64>().map_err(|_|pg::Error::Conversion)).transpose()?,
            r.get::<_,bool>(8)?,r.get::<_,bool>(9)?,
        ))).optional()?.ok_or(StoreError::NotFound)?;
    if purging {return Err(StoreError::SessionPurging);}
    if !ownership_matches(command_runner,command_epoch,owner_runner,owner_epoch,runner,epoch,current) {
        return Err(StoreError::WorkOwnership("Command or stream ownership changed; wait for the current runner assignment and epoch"));
    }
    Ok((access,present))
}

#[cfg(test)]
#[path = "../../../tests/unit/store/work/access_tests.rs"]
mod tests;
