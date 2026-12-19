//! Opt-in, bounded discussions. Only authenticated bridge completions advance a round.
use super::*;
use bridge::{Job, PARTICIPANTS, mentioned};
use serde::Deserialize;

pub const MAX_JOB: usize = 16_384;
pub const MAX_REPLY: usize = 2048;

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Roundtable,
    Review,
    Debate,
    Consensus,
}

#[derive(Clone, Copy)]
pub struct DiscussionPolicy {
    pub max_rounds: u8,
    pub max_duration_secs: u32,
    pub max_total_bytes: usize,
}

impl Default for DiscussionPolicy {
    fn default() -> Self {
        Self {
            max_rounds: 3,
            max_duration_secs: 300,
            max_total_bytes: 96 * 1024,
        }
    }
}

#[derive(Serialize)]
pub struct Discussion {
    pub root: i64,
    pub mode: String,
    pub round: u8,
    pub rounds: u8,
    pub turns: u8,
    pub remaining_secs: i64,
    pub budget: i64,
    pub reserved: i64,
    pub stopped: Option<String>,
    pub challenges: Vec<Entry>,
}

impl Board {
    /// Owner only. One invitation per named bridge per round, with a fixed roster.
    pub fn discuss(
        &mut self,
        mode: Mode,
        body: &str,
        reply: Option<i64>,
        policy: DiscussionPolicy,
    ) -> Result<i64> {
        if !(1..=3).contains(&policy.max_rounds)
            || !(1..=300).contains(&policy.max_duration_secs)
            || !(MAX_REPLY..=96 * 1024).contains(&policy.max_total_bytes)
        {
            return Err(Error::Invalid("invalid discussion limits"));
        }
        let (mode, cap) = match mode {
            Mode::Roundtable => ("roundtable", 1),
            Mode::Review => ("review", 2),
            Mode::Debate => ("debate", 3),
            Mode::Consensus => ("consensus", 3),
        };
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        expire(&tx)?;
        if tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM discussions WHERE stopped IS NULL AND chat=?)",
            [self.1],
            |r| r.get(0),
        )? {
            return Err(Error::Invalid("stop the active discussion first"));
        }
        let id = insert(&tx, self.1, "owner", "question", body, reply)?;
        tx.execute(
            "INSERT INTO discussions(root,mode,rounds,deadline,budget,chat)
             VALUES(?,?,?,unixepoch()+?,?,?)",
            params![
                id,
                mode,
                cap.min(policy.max_rounds),
                policy.max_duration_secs,
                policy.max_total_bytes as i64,
                self.1,
            ],
        )?;
        tx.execute("INSERT INTO discussion_rounds VALUES(?1,?1,1)", [id])?;
        let mut count = 0;
        for name in PARTICIPANTS {
            if mentioned(body, name) {
                if !chat::invited(&tx, self.1, name)? {
                    return Err(Error::Invalid("invite this bot first"));
                }
                if tx.execute(
                    "INSERT INTO mentions(name,message) SELECT name,? FROM bridges WHERE name=?",
                    params![id, name],
                )? != 1
                {
                    return Err(Error::Invalid("enable each named bridge first"));
                }
                count += 1;
            }
        }
        if count == 0 || (cap > 1 && count < 2) {
            return Err(Error::Invalid(
                "mention enabled participants (both @Claude and @Codex for multiple rounds)",
            ));
        }
        tx.commit()?;
        Ok(id)
    }

    pub fn stop_discussion(&mut self, root: i64) -> Result<()> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if !tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM discussions WHERE root=? AND chat=?)",
            params![root, self.1],
            |r| r.get::<_, bool>(0),
        )? {
            return Err(Error::Invalid("unknown discussion"));
        }
        stop(&tx, root, "stopped by owner")?;
        tx.commit()?;
        Ok(())
    }

    pub fn discussion(&mut self) -> Result<Option<Discussion>> {
        let tx = self.0.transaction()?;
        expire(&tx)?;
        let mut status = tx.query_row(
            "SELECT root, mode, (SELECT max(number) FROM discussion_rounds r WHERE r.root=d.root),
                    rounds, turns, max(0,deadline-unixepoch()), budget, reserved, stopped
             FROM discussions d WHERE chat=? ORDER BY root DESC LIMIT 1",
            [self.1],
            |r| Ok(Discussion {
                root: r.get(0)?,
                mode: r.get(1)?,
                round: r.get(2)?,
                rounds: r.get(3)?,
                turns: r.get(4)?,
                remaining_secs: r.get(5)?,
                budget: r.get(6)?,
                reserved: r.get(7)?,
                stopped: r.get(8)?,
                challenges: vec![],
            }),
        ).optional()?;
        if let Some(ref mut s) = status {
            let mut query = tx.prepare(
                "SELECT e.* FROM contributions c JOIN discussion_rounds r USING(message)
                 JOIN entries e ON e.id=c.id
                 WHERE r.root=? AND c.category='challenge' ORDER BY e.id",
            )?;
            s.challenges = query
                .query_map([s.root], entry)?
                .collect::<rusqlite::Result<_>>()?;
        }
        tx.commit()?;
        Ok(status)
    }
}

fn stop(tx: &Connection, root: i64, reason: &str) -> Result<()> {
    tx.execute(
        "UPDATE discussions SET stopped=? WHERE root=? AND stopped IS NULL",
        params![reason, root],
    )?;
    tx.execute(
        "DELETE FROM mentions WHERE answer IS NULL
         AND message IN (SELECT message FROM discussion_rounds WHERE root=?)",
        [root],
    )?;
    Ok(())
}

pub(crate) fn expire(tx: &Connection) -> Result<()> {
    let mut stmt =
        tx.prepare("SELECT root FROM discussions WHERE stopped IS NULL AND deadline<=unixepoch()")?;
    let roots = stmt
        .query_map([], |r| r.get::<_, i64>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for root in roots {
        stop(tx, root, "time limit")?
    }
    Ok(())
}

pub(crate) fn disconnect(tx: &Connection, name: &str, chat: Option<i64>) -> Result<()> {
    let mut stmt = tx.prepare(
        "SELECT d.root FROM discussions d JOIN mentions m ON m.message=d.root
        WHERE m.name=?1 AND d.stopped IS NULL AND (?2 IS NULL OR d.chat=?2)",
    )?;
    let roots = stmt
        .query_map(params![name, chat], |r| r.get::<_, i64>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for root in roots {
        stop(tx, root, "participant disconnected")?
    }
    Ok(())
}

pub(crate) fn decide(tx: &Connection, target: i64) -> Result<()> {
    let root = tx
        .query_row(
            "SELECT root FROM discussion_rounds WHERE message=?1
         OR message IN (SELECT message FROM contributions WHERE id=?1)",
            [target],
            |r| r.get::<_, i64>(0),
        )
        .optional()?;
    if let Some(root) = root {
        stop(tx, root, "owner decision")?;
        tx.execute(
            "UPDATE discussions SET stopped='owner decision' WHERE root=?",
            [root],
        )?;
    }
    Ok(())
}

pub(crate) fn prepare(tx: &Connection, job: &mut Job) -> Result<bool> {
    let id = job.question.id;
    let discussion = tx
        .query_row(
            "SELECT d.root,mode,number,rounds FROM discussion_rounds JOIN discussions d USING(root)
         WHERE message=?",
            [id],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, u8>(2)?,
                    r.get::<_, u8>(3)?,
                ))
            },
        )
        .optional()?;
    if let Some((root, mode, n, total)) = &discussion {
        if *root != id {
            (job.question.body, job.question.reply_to) = tx.query_row(
                "SELECT body, reply_to FROM entries WHERE id=?",
                [root],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
        }
        let aim = match mode.as_str() {
            "review" => "Review the proposal and identify concrete risks or improvements.",
            "debate" => "Test competing positions with new evidence. Avoid repeating arguments.",
            "consensus" => "Identify common ground and state any remaining objection honestly.",
            _ => "Offer one independent assessment.",
        };
        job.instructions = Some(format!(
            "{mode} round {n}/{total}. {aim} Start with exactly one tag [proposal], [challenge], [evidence], [revision], [support] or [abstain]. Use [abstain] when nothing new remains. Maximum {MAX_REPLY} UTF-8 bytes."
        ));
    }
    // Reserve room for the original question first. Never split an entry or a UTF-8 character.
    let mut size = serde_json::to_vec(&job)?.len();
    if size <= MAX_JOB {
        // A busy room must not displace the other agent's previous turn.
        let mut query = tx.prepare(
            "WITH prior AS (
               SELECT c.id, c.category, r.number FROM discussion_rounds r
               JOIN contributions c USING(message) WHERE r.root=?3 AND c.id<?1
             ), candidates AS (
               SELECT id, 0 AS priority FROM entries WHERE id=?2
               UNION ALL SELECT id, 1 FROM prior WHERE number=?4-1
               UNION ALL SELECT max(id), 2 FROM entries
                 WHERE chat=?5 AND kind IN ('decision','brief') AND id<?1 GROUP BY kind
               UNION ALL SELECT id, 3 FROM prior WHERE category='challenge'
               UNION ALL SELECT id, 4 FROM (SELECT id FROM entries WHERE chat=?5 AND id<?1 ORDER BY id DESC LIMIT 6)
             )
             SELECT e.* FROM entries e JOIN candidates c ON e.id=c.id
             WHERE e.chat=?5 GROUP BY e.id ORDER BY min(c.priority),e.id DESC",
        )?;
        for row in query.query_map(
            params![
                id,
                job.question.reply_to,
                discussion.as_ref().map(|d| d.0),
                discussion.as_ref().map(|d| d.2),
                job.chat_id
            ],
            entry,
        )? {
            let row = row?;
            if discussion.as_ref().is_some_and(|d| d.0 == row.id) {
                continue;
            }
            let cost =
                serde_json::to_vec(&row)?.len() + usize::from(!job.quoted_context.is_empty());
            if size + cost <= MAX_JOB {
                size += cost;
                job.quoted_context.push(row)
            }
        }
        job.quoted_context.sort_by_key(|e| e.id);
    }
    if let Some((root, ..)) = discussion {
        let cost = size + MAX_REPLY;
        if size > MAX_JOB
            || tx.execute(
                "UPDATE discussions SET turns=turns+1,reserved=reserved+?1
             WHERE root=?2 AND stopped IS NULL AND reserved+?1<=budget AND turns<rounds*2",
                params![cost as i64, root],
            )? != 1
        {
            stop(tx, root, "byte or turn limit")?;
            return Ok(false);
        }
    } else if size > MAX_JOB {
        tx.execute(
            "DELETE FROM mentions WHERE message=? AND lease=?",
            params![id, job.lease],
        )?;
        return Ok(false);
    }
    Ok(true)
}

pub(crate) fn complete(tx: &Connection, message: i64, id: i64, body: &str) -> Result<()> {
    let Some((root, n, total)) = tx
        .query_row(
            "SELECT root,number,rounds FROM discussion_rounds JOIN discussions USING(root)
         WHERE message=?",
            [message],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, u8>(1)?, r.get::<_, u8>(2)?)),
        )
        .optional()?
    else {
        return Ok(());
    };
    if body.len() > MAX_REPLY {
        return Err(Error::Invalid("discussion reply exceeds budget"));
    }
    let category = match body.trim_start().split_once(']') {
        Some(("[proposal", _)) => "proposal",
        Some(("[challenge", _)) => "challenge",
        Some(("[revision", _)) => "revision",
        Some(("[evidence", _)) => "evidence",
        Some(("[support", _)) => "support",
        Some(("[abstain", _)) => "abstain",
        _ => "unclassified",
    };
    tx.execute(
        "INSERT INTO contributions VALUES(?,?,?)",
        params![id, message, category],
    )?;
    if tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM mentions WHERE message=? AND answer IS NULL)",
        [message],
        |r| r.get(0),
    )? {
        return Ok(());
    }
    let (unknown, abstain, active): (bool, bool, bool) = tx.query_row(
        "SELECT max(category='unclassified'), max(category='abstain'),
                max(category IN ('proposal','challenge','revision','evidence'))
         FROM contributions WHERE message=?",
        [message],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    if unknown || abstain || !active || n >= total {
        return stop(
            tx,
            root,
            if unknown {
                "unclassified reply"
            } else if abstain {
                "abstained"
            } else if !active {
                "no new arguments"
            } else {
                "round limit"
            },
        );
    }
    let chat = tx.query_row("SELECT chat FROM discussions WHERE root=?", [root], |r| {
        r.get(0)
    })?;
    let next = insert(
        tx,
        chat,
        "Roundtable",
        "question",
        &format!(
            "Round {} of {total} · Review the previous contributions to #{}.",
            n + 1,
            root
        ),
        Some(root),
    )?;
    tx.execute(
        "INSERT INTO discussion_rounds VALUES(?,?,?)",
        params![next, root, n + 1],
    )?;
    tx.execute(
        "INSERT INTO mentions(name,message) SELECT name,? FROM mentions WHERE message=?",
        params![next, root],
    )?;
    Ok(())
}
