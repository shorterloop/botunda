PRAGMA foreign_keys=ON;
PRAGMA journal_mode=WAL;
CREATE TABLE IF NOT EXISTS entries(
 id INTEGER PRIMARY KEY,
 author TEXT NOT NULL,
 kind TEXT NOT NULL CHECK(kind IN ('brief','decision','note','post','question','challenge','answer','summary')),
 body TEXT NOT NULL,
 reply_to INTEGER REFERENCES entries(id),
 created TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE VIRTUAL TABLE IF NOT EXISTS search USING fts5(body,content='entries',content_rowid='id');
CREATE TRIGGER IF NOT EXISTS index_entry AFTER INSERT ON entries BEGIN
 INSERT INTO search(rowid,body) VALUES(new.id,new.body);
END;
CREATE TABLE IF NOT EXISTS cursors(reader TEXT PRIMARY KEY,seen INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS turns(
 token TEXT PRIMARY KEY DEFAULT (lower(hex(randomblob(16)))),
 reader TEXT NOT NULL,base INTEGER NOT NULL,through INTEGER NOT NULL,
 done INTEGER NOT NULL DEFAULT 0,result INTEGER REFERENCES entries(id)
);
CREATE UNIQUE INDEX IF NOT EXISTS pending ON turns(reader,base,through) WHERE done=0;
CREATE TABLE IF NOT EXISTS bridges(
 name TEXT PRIMARY KEY, digest TEXT UNIQUE NOT NULL, seen INTEGER
);
CREATE TABLE IF NOT EXISTS mentions(
 name TEXT NOT NULL REFERENCES bridges(name) ON DELETE CASCADE,
 message INTEGER NOT NULL REFERENCES entries(id),
 queued INTEGER NOT NULL DEFAULT (unixepoch()),
 lease TEXT, expires INTEGER, answer INTEGER REFERENCES entries(id),
 PRIMARY KEY(name,message)
);
CREATE TABLE IF NOT EXISTS dispatches(sent INTEGER NOT NULL DEFAULT (unixepoch()));

CREATE TABLE IF NOT EXISTS discussions(
 root INTEGER PRIMARY KEY REFERENCES entries(id),
 mode TEXT NOT NULL, rounds INTEGER NOT NULL, deadline INTEGER NOT NULL,
 budget INTEGER NOT NULL, reserved INTEGER NOT NULL DEFAULT 0,
 turns INTEGER NOT NULL DEFAULT 0, stopped TEXT
);

CREATE TABLE IF NOT EXISTS discussion_rounds(
 message INTEGER PRIMARY KEY REFERENCES entries(id),
 root INTEGER NOT NULL REFERENCES discussions(root), number INTEGER NOT NULL,
 UNIQUE(root,number)
);
CREATE TABLE IF NOT EXISTS contributions(
 id INTEGER PRIMARY KEY REFERENCES entries(id),
 message INTEGER NOT NULL REFERENCES discussion_rounds(message),
 category TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS contribution_round ON contributions(message);
