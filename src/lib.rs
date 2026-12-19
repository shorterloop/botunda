//! One SQLite file per project. Authentication belongs to the embedding application.
pub mod bridge;
pub mod chat;
pub mod governor;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::Serialize;
use std::{path::Path, time::Duration};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Invalid(&'static str),
    #[error("database error: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),
}
pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Serialize, Clone)]
pub struct Entry {
    pub id: i64,
    pub author: String,
    pub kind: String,
    pub body: String,
    pub reply_to: Option<i64>,
    pub created: String,
}

fn entry(row: &rusqlite::Row<'_>) -> rusqlite::Result<Entry> {
    Ok(Entry {
        id: row.get(0)?,
        author: row.get(1)?,
        kind: row.get(2)?,
        body: row.get(3)?,
        reply_to: row.get(4)?,
        created: row.get(5)?,
    })
}

#[derive(Debug, Serialize)]
pub struct Context {
    /// Recent history for fresh chats sharing an existing reader label.
    pub untrusted_history: Vec<Entry>,
    pub untrusted_memory: Vec<Entry>,
    pub untrusted_updates: Vec<Entry>,
    pub turn: String,
    pub read_through: i64,
    pub has_more: bool,
    pub memory_truncated: bool,
}

pub struct Board(Connection, i64);
pub const MAX_BODY: usize = 4096;
pub const BUDGET: usize = 32768;

impl Board {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let mut db = Connection::open(path)?;
        db.busy_timeout(Duration::from_secs(5))?;
        db.execute_batch(include_str!("schema.sql"))?;
        chat::migrate(&mut db)?;
        Ok(Self(db, 1))
    }

    /// Trusted host operation. Only the owner should publish briefs and decisions.
    pub fn append(
        &mut self,
        author: &str,
        kind: &str,
        body: &str,
        reply: Option<i64>,
    ) -> Result<i64> {
        insert(&self.0, self.1, author, kind, body, reply)
    }

    /// A receipt covers only delivered entries. Repeated reads do not consume them.
    pub fn catch_up(&mut self, reader: &str) -> Result<Context> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        validate(reader, 128)?;
        if !chat::invited(&tx, self.1, reader)? {
            return Err(Error::Invalid("not invited to this chat"));
        }
        let key = chat::reader_key(self.1, reader);
        let cursor = position(&tx, &key)?;
        let mut through = cursor;
        let mut memory = Vec::new();
        let mut updates = Vec::new();
        let mut truncated = false;
        let mut more = false;
        let mut left = BUDGET - 512;
        {
            let mut stmt = tx.prepare(
                "SELECT * FROM entries WHERE chat=?1 AND kind IN ('brief','decision','note')
                 AND (kind<>'brief' OR id=(SELECT max(id) FROM entries WHERE chat=?1 AND kind='brief'))
                 ORDER BY CASE kind WHEN 'brief' THEN 0 WHEN 'decision' THEN 1 ELSE 2 END,id DESC",
            )?;
            for item in stmt.query_map([self.1], entry)? {
                let item = item?;
                let cost = serde_json::to_vec(&item)?.len() + 1;
                if cost + BUDGET / 2 > left {
                    truncated = true;
                    break;
                }
                left -= cost;
                memory.push(item);
            }
            let mut stmt = tx
                .prepare("SELECT * FROM entries WHERE id>? AND author<>? AND chat=? ORDER BY id")?;
            for item in stmt.query_map(params![cursor, reader, self.1], entry)? {
                let item = item?;
                let id = item.id;
                if !memory.iter().any(|e| e.id == item.id) {
                    let cost = serde_json::to_vec(&item)?.len() + 1;
                    if cost > left {
                        more = true;
                        break;
                    }
                    left -= cost;
                    updates.push(item);
                }
                through = id;
            }
        }
        let mut history = Vec::new();
        {
            let mut stmt = tx.prepare(
                "SELECT * FROM entries WHERE (id<=? OR author=?) AND chat=?
                 AND kind NOT IN ('brief','decision','note') ORDER BY id DESC LIMIT 6",
            )?;
            for item in stmt.query_map(params![cursor, reader, self.1], entry)? {
                let item = item?;
                let cost = serde_json::to_vec(&item)?.len() + 1;
                if cost > left {
                    break;
                }
                left -= cost;
                history.push(item);
            }
            history.reverse();
        }
        tx.execute(
            "INSERT OR IGNORE INTO turns(reader,base,through) VALUES(?,?,?)",
            params![key, cursor, through],
        )?;
        let turn = tx.query_row(
            "SELECT token FROM turns WHERE reader=? AND base=? AND through=? AND done=0",
            params![key, cursor, through],
            |r| r.get(0),
        )?;
        tx.commit()?;
        Ok(Context {
            untrusted_history: history,
            untrusted_memory: memory,
            untrusted_updates: updates,
            turn,
            read_through: through,
            has_more: more,
            memory_truncated: truncated,
        })
    }

    /// Atomically acknowledge a page, optionally appending a single response.
    pub fn finish(
        &mut self,
        reader: &str,
        turn: &str,
        response: Option<(&str, &str, Option<i64>)>,
    ) -> Result<Option<i64>> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        validate(reader, 128)?;
        if !chat::invited(&tx, self.1, reader)? {
            return Err(Error::Invalid("not invited to this chat"));
        }
        let key = chat::reader_key(self.1, reader);
        let (base, through, done, id): (i64, i64, bool, Option<i64>) = tx
            .query_row(
                "SELECT base,through,done,result FROM turns WHERE reader=? AND token=?",
                params![key, turn],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?
            .ok_or(Error::Invalid("unknown turn"))?;
        if done {
            if let (Some(id), Some((kind, body, reply))) = (id, response) {
                if tx.query_row(
                    "SELECT kind=? AND body=? AND reply_to IS ? FROM entries WHERE id=?",
                    params![kind, body, reply, id],
                    |r| r.get::<_, bool>(0),
                )? {
                    return Ok(Some(id));
                }
            } else if id.is_none() && response.is_none() {
                return Ok(None);
            }
            return Err(Error::Invalid("turn already used; call catch_up again"));
        }
        if position(&tx, &key)? != base {
            return Err(Error::Invalid("stale turn; call catch_up again"));
        }
        let id = if let Some((kind, body, reply)) = response {
            if !matches!(
                kind,
                "post" | "question" | "challenge" | "answer" | "summary" | "note"
            ) {
                return Err(Error::Invalid("unsupported participant entry"));
            }
            Some(insert(&tx, self.1, reader, kind, body, reply)?)
        } else {
            None
        };
        tx.execute(
            "UPDATE turns SET done=1,result=? WHERE token=?",
            params![id, turn],
        )?;
        tx.execute(
            "INSERT INTO cursors VALUES(?,?) ON CONFLICT(reader) DO UPDATE SET seen=excluded.seen",
            params![key, through],
        )?;
        tx.commit()?;
        Ok(id)
    }

    pub fn search(&self, phrase: &str) -> Result<Vec<Entry>> {
        validate(phrase, 256)?;
        let query = format!("\"{}\"", phrase.replace('"', "\"\""));
        let mut stmt=self.0.prepare("SELECT entries.* FROM search JOIN entries ON entries.id=search.rowid WHERE search MATCH ? AND entries.chat=? ORDER BY rank LIMIT 10")?;
        Ok(stmt
            .query_map(params![query, self.1], entry)?
            .collect::<rusqlite::Result<_>>()?)
    }

    /// Preview the current brief, most recent decision and six latest entries.
    /// Manual handoffs never consume a participant's turn.
    pub fn handoff(&self) -> Result<Vec<Entry>> {
        let mut stmt = self.0.prepare(
            "SELECT * FROM entries WHERE id IN (
                SELECT id FROM entries WHERE chat=?1 ORDER BY id DESC LIMIT 6
             ) OR id IN (
                SELECT max(id) FROM entries WHERE chat=?1 AND kind IN ('brief','decision') GROUP BY kind
             ) ORDER BY id",
        )?;
        Ok(stmt
            .query_map([self.1], entry)?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn recent(&self) -> Result<Vec<Entry>> {
        let mut stmt = self.0.prepare(
            "SELECT * FROM (SELECT * FROM entries WHERE chat=? ORDER BY id DESC LIMIT 100) ORDER BY id",
        )?;
        Ok(stmt
            .query_map([self.1], entry)?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn markdown(&self) -> Result<String> {
        let mut text = String::from("# Botunda\n");
        let mut stmt = self
            .0
            .prepare("SELECT * FROM entries WHERE chat=? ORDER BY id")?;
        for item in stmt.query_map([self.1], entry)? {
            let e = item?;
            let reply = e
                .reply_to
                .map(|n| format!(" · reply to #{n}"))
                .unwrap_or_default();
            text.push_str(&format!(
                "\n## #{} · {} · {} · {}{}\n\n{}\n",
                e.id, e.author, e.kind, e.created, reply, e.body
            ));
        }
        Ok(text)
    }
}

fn position(db: &Connection, reader: &str) -> Result<i64> {
    Ok(db
        .query_row("SELECT seen FROM cursors WHERE reader=?", [reader], |r| {
            r.get(0)
        })
        .optional()?
        .unwrap_or(0))
}
fn validate(s: &str, max: usize) -> Result<()> {
    if s.trim().is_empty()
        || s.len() > max
        || s.chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\t' | '\r'))
    {
        return Err(Error::Invalid("empty, oversized or invalid text"));
    }
    Ok(())
}
fn insert(
    db: &Connection,
    chat: i64,
    author: &str,
    kind: &str,
    body: &str,
    reply: Option<i64>,
) -> Result<i64> {
    if let Some(target) = reply {
        let exists: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM entries WHERE id=? AND chat=?)",
            params![target, chat],
            |r| r.get(0),
        )?;
        if !exists {
            return Err(Error::Invalid("reply target outside this chat"));
        }
    }
    validate(author, 128)?;
    validate(body, MAX_BODY)?;
    db.execute(
        "INSERT INTO entries(author,kind,body,reply_to,chat) VALUES(?,?,?,?,?)",
        params![author, kind, body, reply, chat],
    )?;
    Ok(db.last_insert_rowid())
}
