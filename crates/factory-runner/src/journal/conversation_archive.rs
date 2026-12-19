//! Immutable local archive source. Uses the same typed relational native
//! adapter as the delivery outbox, not JSON files or another session status.
use super::{archive_outbox, Journal, Record};
use anyhow::{Context, Result};
use factory_core::{ArchiveBatch, CommandId};
use rusqlite::{params, Connection, OpenFlags};

pub(crate) struct Session {
    pub parent: Option<String>,
    pub title: String,
    pub archive: crate::archive::Cursor,
}

impl Journal {
    fn conversation_archive_path(&self, id: CommandId) -> std::path::PathBuf {
        self.path.with_extension("archives").join(format!("{id}.sqlite3"))
    }

    pub(crate) fn has_conversation_archive(&self, id: CommandId) -> bool {
        self.conversation_archive_path(id).is_file()
    }

    pub(crate) fn remove_conversation_archive(&self, id: CommandId) -> Result<()> {
        let path = self.conversation_archive_path(id);
        let directory = path.parent().context("Archive directory missing")?;
        let entries = match std::fs::read_dir(directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error.into()),
        };
        let prefix = format!("{id}.");
        for entry in entries {
            let entry = entry?;
            if entry.file_name().to_str().is_some_and(|name| name.starts_with(&prefix)) {
                std::fs::remove_file(entry.path())?;
            }
        }
        factory_platform::sync_dir(directory)?;
        Ok(())
    }

    pub(crate) fn save_conversation_archive(&self, record: &Record, sessions: &[Session]) -> Result<()> {
        let destination = self.conversation_archive_path(record.command.id);
        let directory = destination.parent().context("Archive directory missing")?;
        std::fs::create_dir_all(directory)?;
        // Keep interrupted captures inside the command's authenticated purge
        // scope too; anonymous temp files would survive a process crash.
        let temporary = tempfile::Builder::new().prefix(&format!("{}.", record.command.id)).tempfile_in(directory)?;
        let mut db = Connection::open(temporary.path())?;
        db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL;
            CREATE TABLE commands(id TEXT PRIMARY KEY NOT NULL);
            CREATE TABLE sessions(
                position INTEGER PRIMARY KEY,
                storage_id TEXT UNIQUE NOT NULL REFERENCES commands(id),
                session_id TEXT UNIQUE NOT NULL,
                parent_session_id TEXT REFERENCES sessions(session_id),
                title TEXT NOT NULL);")?;
        db.execute_batch(archive_outbox::DDL)?;
        let tx = db.transaction()?;
        for (position, session) in sessions.iter().enumerate() {
            let mut stored = record.clone();
            stored.command.id = if position == 0 { record.command.id } else { CommandId::new() };
            stored.archive = session.archive.clone();
            let batch = stored.archive.pending.as_ref().context("Local archive batch missing")?;
            tx.execute("INSERT INTO commands(id) VALUES(?1)", [stored.command.id.to_string()])?;
            tx.execute("INSERT INTO sessions VALUES(?1,?2,?3,?4,?5)",
                params![position as i64, stored.command.id.to_string(), batch.session_id, session.parent, session.title])?;
            archive_outbox::save(&tx, &stored)?;
        }
        tx.commit()?;
        db.close().map_err(|(_, error)| error)?;
        temporary.as_file().sync_all()?;
        temporary.persist_noclobber(&destination).map_err(|error| error.error)?;
        factory_platform::sync_dir(directory)?;
        Ok(())
    }

    pub(crate) fn conversation_archive(&self, id: CommandId) -> Result<Vec<Session>> {
        let db = Connection::open_with_flags(self.conversation_archive_path(id), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let mut statement = db.prepare("SELECT storage_id,parent_session_id,title FROM sessions ORDER BY position")?;
        let rows = statement.query_map([], |row| Ok((
            row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?, row.get::<_, String>(2)?,
        )))?.collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter().map(|(storage, parent, title)| Ok(Session {
            parent, title, archive: archive_outbox::load(&db, storage.parse()?)?,
        })).collect()
    }
}

pub(crate) fn batch(session: &Session) -> Result<&ArchiveBatch> {
    session.archive.pending.as_ref().context("Local archive batch missing")
}

#[cfg(test)]
mod tests {
    use super::*;
    use factory_core::RunnerId;

    #[test]
    fn purge_removes_only_the_selected_commands_committed_and_interrupted_captures() {
        let directory = tempfile::tempdir().unwrap();
        let journal = Journal::open(&directory.path().join("journal"), "http://localhost", RunnerId::new()).unwrap();
        let id = CommandId::new();
        let path = journal.conversation_archive_path(id);
        let captures = path.parent().unwrap();
        std::fs::create_dir_all(captures).unwrap();
        std::fs::write(&path, "committed").unwrap();
        let partial = captures.join(format!("{id}.interrupted"));
        let rollback = captures.join(format!("{id}.interrupted-journal"));
        let other = journal.conversation_archive_path(CommandId::new());
        for file in [&partial, &rollback, &other] { std::fs::write(file, "retained").unwrap(); }
        journal.remove_conversation_archive(id).unwrap();
        assert!(!path.exists());
        assert!(!partial.exists());
        assert!(!rollback.exists());
        assert_eq!(std::fs::read_to_string(other).unwrap(), "retained");
        journal.remove_conversation_archive(id).unwrap();
    }
}
