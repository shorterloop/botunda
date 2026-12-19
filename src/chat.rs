//! Chat IDs live inside a single owner's board. There is no global active chat.
use super::*;

#[derive(Serialize)]
pub struct Chat {
    pub id: i64,
    pub title: String,
    /// Existing boards start unrestricted until the owner edits their roster.
    pub bots: Option<Vec<String>>,
}

pub(crate) fn migrate(db: &mut Connection) -> Result<()> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS chats(
        id INTEGER PRIMARY KEY, title TEXT NOT NULL, bots TEXT
    );
    INSERT OR IGNORE INTO chats VALUES(1,'Original chat',NULL);",
    )?;
    for table in ["entries", "discussions"] {
        if !tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info(?) WHERE name='chat')",
            [table],
            |r| r.get::<_, bool>(0),
        )? {
            tx.execute_batch(&format!(
                "ALTER TABLE {table} ADD COLUMN chat INTEGER NOT NULL DEFAULT 1;"
            ))?;
        }
    }
    tx.execute_batch("CREATE TABLE IF NOT EXISTS listeners(
            name TEXT REFERENCES bridges(name) ON DELETE CASCADE,
            chat INTEGER NOT NULL, seen INTEGER NOT NULL, PRIMARY KEY(name,chat));
        CREATE INDEX IF NOT EXISTS chat_entries ON entries(chat,id);
        DROP INDEX IF EXISTS one_discussion;
        CREATE UNIQUE INDEX IF NOT EXISTS active_per_chat ON discussions(chat) WHERE stopped IS NULL;")?;
    tx.commit()?;
    Ok(())
}

pub(crate) fn invited(db: &Connection, chat: i64, name: &str) -> Result<bool> {
    Ok(db.query_row(
        "SELECT bots IS NULL OR EXISTS(
        SELECT 1 FROM json_each(bots) WHERE value=?2
    ) FROM chats WHERE id=?1",
        params![chat, name],
        |r| r.get(0),
    )?)
}

fn roster(names: &[String]) -> Result<String> {
    if names.len() > 64 {
        return Err(Error::Invalid("too many participants"));
    }
    for (i, name) in names.iter().enumerate() {
        validate(name, 128)?;
        if names[..i].contains(name) {
            return Err(Error::Invalid("duplicate participant"));
        }
    }
    Ok(serde_json::to_string(names)?)
}

pub(crate) fn reader_key(chat: i64, name: &str) -> String {
    if chat == 1 {
        name.to_owned()
    } else {
        format!("\0{chat}:{name}")
    }
}

impl Board {
    pub fn chats(&self) -> Result<Vec<Chat>> {
        let mut stmt = self
            .0
            .prepare("SELECT id,title,bots FROM chats ORDER BY id DESC")?;
        let mut rows = stmt.query([])?;
        let mut chats = Vec::new();
        while let Some(row) = rows.next()? {
            let raw: Option<String> = row.get(2)?;
            chats.push(Chat {
                id: row.get(0)?,
                title: row.get(1)?,
                bots: raw.as_deref().map(serde_json::from_str).transpose()?,
            });
        }
        Ok(chats)
    }

    pub fn create_chat(&mut self, title: &str, bots: &[String]) -> Result<i64> {
        validate(title.trim(), 120)?;
        self.0.execute(
            "INSERT INTO chats(title,bots) VALUES(?,?)",
            params![title.trim(), roster(bots)?],
        )?;
        Ok(self.0.last_insert_rowid())
    }

    pub fn set_bots(&mut self, chat: i64, bots: &[String]) -> Result<()> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if tx.execute(
            "UPDATE chats SET bots=? WHERE id=?",
            params![roster(bots)?, chat],
        )? != 1
        {
            return Err(Error::Invalid("unknown chat"));
        }
        for name in bridge::PARTICIPANTS {
            if !invited(&tx, chat, name)? {
                governor::disconnect(&tx, name, Some(chat))?;
                tx.execute(
                    "DELETE FROM mentions WHERE name=? AND answer IS NULL AND message IN
                    (SELECT id FROM entries WHERE chat=?)",
                    params![name, chat],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// The caller holds an exclusive borrow for the entire synchronous operation.
    pub fn in_chat<T>(
        &mut self,
        chat: i64,
        run: impl FnOnce(&mut Board) -> Result<T>,
    ) -> Result<T> {
        if !self.0.query_row(
            "SELECT EXISTS(SELECT 1 FROM chats WHERE id=?)",
            [chat],
            |r| r.get::<_, bool>(0),
        )? {
            return Err(Error::Invalid("unknown chat"));
        }
        let previous = std::mem::replace(&mut self.1, chat);
        let result = run(self);
        self.1 = previous;
        result
    }

    pub fn require_invite(&self, name: &str) -> Result<()> {
        if invited(&self.0, self.1, name)? {
            Ok(())
        } else {
            Err(Error::Invalid("not invited to this chat"))
        }
    }
}
