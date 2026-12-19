//! A bridge can claim owner mentions for one identity, never historical instructions.
use super::*;

pub const PARTICIPANTS: [&str; 2] = ["Codex", "Claude"];

#[derive(Serialize)]
pub struct Job {
    pub chat_id: i64,
    pub lease: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
    pub question: Entry,
    pub quoted_context: Vec<Entry>,
}

#[derive(Serialize)]
pub struct Status {
    pub name: String,
    pub managed: bool,
    pub online: bool,
    pub pending: i64,
    pub working: bool,
}

pub(crate) fn mentioned(body: &str, name: &str) -> bool {
    body.split(|c: char| !c.is_alphanumeric() && !matches!(c, '_' | '-' | '@'))
        .any(|word| {
            word.strip_prefix('@')
                .is_some_and(|s| s.eq_ignore_ascii_case(name))
        })
}

impl Board {
    /// Owner-only operation. Rotating a key cancels pending and in-flight work.
    pub fn set_bridge(&mut self, name: &str, digest: Option<&str>) -> Result<()> {
        if !PARTICIPANTS.contains(&name) {
            return Err(Error::Invalid("unknown bridge"));
        }
        let tx = self.0.transaction()?;
        governor::disconnect(&tx, name, None)?;
        tx.execute("DELETE FROM bridges WHERE name=?", [name])?;
        if let Some(key) = digest {
            tx.execute(
                "INSERT INTO bridges(name,digest) VALUES(?,?)",
                params![name, key],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn bridge_matches(&self, name: &str, digest: &str) -> Result<bool> {
        Ok(self.0.query_row(
            "SELECT EXISTS(SELECT 1 FROM bridges WHERE name=? AND digest=?)",
            params![name, digest],
            |r| r.get(0),
        )?)
    }

    pub fn dispatches_remaining(&self) -> Result<i64> {
        Ok(self.0.query_row(
            "SELECT max(0,6-count(*)) FROM dispatches WHERE sent>unixepoch()-3600",
            [],
            |r| r.get(0),
        )?)
    }

    pub fn bridges(&self) -> Result<Vec<Status>> {
        let mut q = self.0.prepare(
            "SELECT b.name,EXISTS(SELECT 1 FROM listeners l WHERE l.name=b.name
      AND l.chat IN (0,?1) AND l.seen>=unixepoch()-30),count(m.message),
      coalesce(max(m.expires>unixepoch()),0),substr(b.digest,1,8)='managed:' FROM bridges b LEFT JOIN mentions m
      ON b.name=m.name AND m.message IN (SELECT id FROM entries WHERE chat=?1) AND m.answer IS NULL AND ((m.lease IS NULL AND m.queued>unixepoch()-600) OR m.expires>unixepoch())
      GROUP BY b.name ORDER BY b.name",
        )?;
        Ok(q.query_map([self.1], |r| {
            Ok(Status {
                name: r.get(0)?,
                online: r.get(1)?,
                pending: r.get(2)?,
                working: r.get(3)?,
                managed: r.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?)
    }

    pub fn owner_message(&mut self, kind: &str, body: &str, reply: Option<i64>) -> Result<i64> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let id = insert(&tx, self.1, "owner", kind, body, reply)?;
        if kind == "decision"
            && let Some(target) = reply
        {
            governor::decide(&tx, target)?;
        }
        if matches!(kind, "post" | "question") {
            for name in PARTICIPANTS {
                if mentioned(body, name) && chat::invited(&tx, self.1, name)? {
                    tx.execute("INSERT INTO mentions(name,message) SELECT name,? FROM bridges WHERE name=?",params![id,name])?;
                }
            }
        }
        tx.commit()?;
        Ok(id)
    }

    pub fn claim(&mut self, name: &str, digest: &str) -> Result<Option<Job>> {
        self.claim_for(name, digest, None)
    }

    /// Stateful clients must bind to one chat. Stateless workers may serve any invited chat.
    pub fn claim_for(
        &mut self,
        name: &str,
        digest: &str,
        chat: Option<i64>,
    ) -> Result<Option<Job>> {
        if chat.is_some_and(|id| id < 1) {
            return Err(Error::Invalid("invalid chat"));
        }
        let managed = digest.starts_with("managed:");
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if tx.execute(
            "UPDATE bridges SET seen=unixepoch() WHERE name=? AND digest=?",
            params![name, digest],
        )? != 1
        {
            return Err(Error::Invalid("unauthorized"));
        }
        tx.execute(
            "INSERT INTO listeners(name,chat,seen) SELECT ?1,?2,unixepoch()
            WHERE ?2=0 OR EXISTS(SELECT 1 FROM chats WHERE id=?2)
            ON CONFLICT(name,chat) DO UPDATE SET seen=excluded.seen",
            params![name, chat.unwrap_or(0)],
        )?;
        governor::expire(&tx)?;
        // Persist the dispatch budget across restarts and key rotation.
        if managed
            && tx.query_row(
                "SELECT count(*) >= 6 FROM dispatches WHERE sent > unixepoch()-3600",
                [],
                |r| r.get::<_, bool>(0),
            )?
        {
            tx.commit()?;
            return Ok(None);
        }
        // One active lease per assistant, shared by every process polling with this key.
        let msg = tx
            .query_row(
                "SELECT message FROM mentions WHERE name=?1 AND answer IS NULL
      AND (?2 IS NULL OR message IN (SELECT id FROM entries WHERE chat=?2))
      AND lease IS NULL AND queued>unixepoch()-600 AND NOT EXISTS
      (SELECT 1 FROM mentions WHERE name=?1 AND answer IS NULL AND expires>unixepoch())
      ORDER BY message LIMIT 1",
                params![name, chat],
                |r| r.get::<_, i64>(0),
            )
            .optional()?;
        let Some(id) = msg else {
            tx.commit()?;
            return Ok(None);
        };
        let lease = tx.query_row(
            "UPDATE mentions SET lease=lower(hex(randomblob(16))),expires=unixepoch()+?
       WHERE name=? AND message=? RETURNING lease",
            params![if managed { 900 } else { 300 }, name, id],
            |r| r.get(0),
        )?;
        let question = tx.query_row(
            "SELECT * FROM entries WHERE id=?1 AND (author='owner' OR EXISTS(SELECT 1 FROM discussion_rounds WHERE message=?1))",
            [id],entry)?;
        let chat_id = tx.query_row("SELECT chat FROM entries WHERE id=?", [id], |r| r.get(0))?;
        let mut job = Job {
            chat_id,
            lease,
            question,
            quoted_context: vec![],
            instructions: None,
        };
        let dispatch = governor::prepare(&tx, &mut job)?;
        if managed && dispatch {
            tx.execute("DELETE FROM dispatches WHERE sent<=unixepoch()-3600", [])?;
            tx.execute("INSERT INTO dispatches DEFAULT VALUES", [])?;
        }
        tx.commit()?;
        Ok(dispatch.then_some(job))
    }

    pub fn answer(&mut self, name: &str, digest: &str, lease: &str, body: &str) -> Result<i64> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (msg, answer, active): (i64, Option<i64>, bool) = tx
            .query_row(
                "SELECT message,answer,expires>unixepoch() AND NOT EXISTS (
                 SELECT 1 FROM discussion_rounds r JOIN discussions d USING(root)
                 WHERE r.message=mentions.message AND (d.stopped IS NOT NULL OR d.deadline<=unixepoch())
                 ) FROM mentions JOIN bridges USING(name)
      WHERE name=? AND digest=? AND lease=?",
                params![name, digest, lease],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?
            .ok_or(Error::Invalid("invalid lease"))?;
        if let Some(id) = answer {
            if tx.query_row(
                "SELECT body=? FROM entries WHERE id=?",
                params![body, id],
                |r| r.get::<_, bool>(0),
            )? {
                return Ok(id);
            }
            return Err(Error::Invalid("already answered"));
        }
        if !active {
            return Err(Error::Invalid("expired lease"));
        }
        let chat = tx.query_row("SELECT chat FROM entries WHERE id=?", [msg], |r| r.get(0))?;
        let id = insert(&tx, chat, name, "answer", body, Some(msg))?;
        tx.execute(
            "UPDATE mentions SET answer=? WHERE name=? AND message=?",
            params![id, name, msg],
        )?;
        governor::complete(&tx, msg, id, body)?;
        tx.commit()?;
        Ok(id)
    }
}
