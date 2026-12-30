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
    let (access,command_runner,command_epoch,owner_runner,owner_epoch,purging)=db.query_row(
        &format!("SELECT c.stream_id,COALESCE(a.continuation_root,c.id),c.kind,c.state,
            c.runner_id,c.ownership_epoch::text,s.runner_id,s.ownership_epoch::text,{purging}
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
            r.get::<_,bool>(8)?,
        ))).optional()?.ok_or(StoreError::NotFound)?;
    if purging {return Err(StoreError::SessionPurging);}
    if !ownership_matches(command_runner,command_epoch,owner_runner,owner_epoch,runner,epoch,current) {
        return Err(StoreError::WorkOwnership("Command or stream ownership changed; wait for the current runner assignment and epoch"));
    }
    Ok(access)
}

#[cfg(test)]
#[path = "../../../tests/unit/store/work/access_tests.rs"]
mod tests;
