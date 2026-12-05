use anyhow::{ensure,Result};
use factory_core::{NativeHarness,WorkspaceSpec};
use rusqlite::{params,Connection,Transaction};

pub(super) const DDL:&str=include_str!("harnesses.sql");

#[derive(Clone,Copy)]
pub(super) enum Owner {Workspace,Git}
impl Owner {
    fn tables(self)->(&'static str,&'static str,&'static str,&'static str) {
        match self {
            Self::Workspace=>("workspaces","stream_id","workspace_harness_instructions","stream_id"),
            Self::Git=>("target_git_executions","id","git_harness_instructions","execution_id"),
        }
    }
}

pub(super) fn save(tx:&Transaction<'_>,owner:Owner,key:&str,spec:&WorkspaceSpec)->Result<()> {
    let value=NativeHarness::parse(spec.setup.as_ref().and_then(|s|s.harness.as_ref()))
        .map_err(anyhow::Error::msg)?;
    let (parent,pk,children,fk)=owner.tables();
    tx.execute(&format!("UPDATE {parent} SET harness_instructions_present=?2,
        harness_mcp_present=?3,harness_servers_present=?4 WHERE {pk}=?1"),params![
        key,value.as_ref().is_some_and(|v|v.instructions.is_some()),
        value.as_ref().is_some_and(|v|v.mcp),value.as_ref().is_some_and(|v|v.servers)])?;
    tx.execute(&format!("DELETE FROM {children} WHERE {fk}=?1"),[key])?;
    if let Some(paths)=value.and_then(|v|v.instructions) {
        for (position,path) in paths.iter().enumerate() {
            tx.execute(&format!("INSERT INTO {children}({fk},position,path) VALUES(?1,?2,?3)"),
                params![key,position as i64,path])?;
        }
    }
    Ok(())
}

pub(super) fn hydrate(db:&Connection,owner:Owner,key:&str,spec:&mut WorkspaceSpec)->Result<()> {
    let (parent,pk,children,fk)=owner.tables();
    let flags:(bool,bool,bool)=db.query_row(&format!("SELECT harness_instructions_present,
        harness_mcp_present,harness_servers_present FROM {parent} WHERE {pk}=?1"),
        [key],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
    let enabled=spec.setup.as_ref().is_some_and(|s|s.harness.is_some());
    ensure!((enabled || flags==(false,false,false)) && (!flags.2 || flags.1),
        "Pinned harness presence flags conflict; restore the original plan");
    let mut value=NativeHarness {instructions:flags.0.then(Vec::new),mcp:flags.1,servers:flags.2};
    let mut statement=db.prepare(&format!("SELECT position,path FROM {children} WHERE {fk}=?1 ORDER BY position"))?;
    for row in statement.query_map([key],|r|Ok((r.get::<_,u64>(0)?,r.get::<_,String>(1)?)))? {
        let (position,path)=row?;
        let paths=value.instructions.as_mut().ok_or_else(||anyhow::anyhow!("Harness instructions exist without their presence marker"))?;
        ensure!(enabled && position==paths.len() as u64,"Pinned harness instruction order conflicts; restore the original plan");
        paths.push(path);
    }
    if enabled {spec.setup.as_mut().unwrap().harness=Some(value.to_wire());}
    Ok(())
}
