use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, params};
use std::{
    fs,
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        fs::MetadataExt,
    },
    path::{Path, PathBuf},
};
use tincanclub_protocol::{Id, Key, now};

#[derive(Clone)]
pub struct Item {
    pub id: Id,
    pub mine: bool,
    pub file: bool,
    pub text: String,
    pub length: u64,
    pub state: String,
    pub at: i64,
}

pub struct History(Connection);
impl History {
    pub fn open(dir: &Path) -> Result<Self> {
        let db = Connection::open(dir.join("history.sqlite"))?;
        db.execute_batch("PRAGMA synchronous=FULL;
          CREATE TABLE IF NOT EXISTS items(peer TEXT, mine INTEGER, id TEXT, file INTEGER, body TEXT, size INTEGER, state TEXT, at INTEGER, PRIMARY KEY(peer,mine,id));
          CREATE INDEX IF NOT EXISTS history_channel ON items(peer,at);
          CREATE TABLE IF NOT EXISTS partials(path BLOB PRIMARY KEY, device INTEGER, inode INTEGER);")?;
        let history = Self(db);
        history.interrupt()?;
        history.clean_partials()?;
        Ok(history)
    }
    pub fn interrupt(&self) -> Result<()> {
        self.0.execute_batch("UPDATE items SET state=CASE WHEN mine=1 AND state IN ('Pending','Waiting for receipt','Sending') THEN 'Unconfirmed' ELSE 'Cancelled' END
            WHERE state IN ('Pending','Waiting for receipt','Waiting','Offered','Hashing','Sending','Receiving','Verifying');")?;
        Ok(())
    }
    pub fn insert(&self, peer: Key, item: &Item) -> Result<bool> {
        let changed=self.0.execute("INSERT INTO items VALUES (?1,?2,?3,?4,?5,?6,?7,?8) ON CONFLICT(peer,mine,id) DO NOTHING",
            params![peer.encode(),item.mine,item.id.encode(),item.file,item.text,i64::try_from(item.length)?,item.state,item.at])?;
        Ok(changed == 1)
    }
    pub fn chat(&self, peer: Key, mine: bool, id: Id, text: &str) -> Result<()> {
        let item = Item {
            id,
            mine,
            file: false,
            text: text.into(),
            length: 0,
            state: if mine { "Pending" } else { "Received" }.into(),
            at: now() as i64,
        };
        if !self.insert(peer, &item)? {
            ensure!(
                self.0.query_row(
                    "SELECT file=0 AND body=?4 FROM items WHERE peer=?1 AND mine=?2 AND id=?3",
                    params![peer.encode(), mine, id.encode(), text],
                    |r| r.get::<_, bool>(0)
                )?,
                "conflicting message ID"
            );
        }
        Ok(())
    }
    pub fn file_size(&self, peer: Key, id: Id, size: u64) -> Result<()> {
        self.0.execute(
            "UPDATE items SET size=?3 WHERE peer=?1 AND mine=1 AND id=?2",
            params![peer.encode(), id.encode(), i64::try_from(size)?],
        )?;
        Ok(())
    }
    pub fn retry_text(&self, peer: Key, id: Id) -> Result<String> {
        Ok(self.0.query_row("SELECT body FROM items WHERE peer=?1 AND mine=1 AND id=?2 AND file=0 AND state='Unconfirmed'",params![peer.encode(),id.encode()],|r|r.get(0))?)
    }
    pub fn ack(&self, peer: Key, id: Id) -> Result<()> {
        self.0.execute(
            "UPDATE items SET state='Received' WHERE peer=?1 AND mine=1 AND id=?2 AND file=0",
            params![peer.encode(), id.encode()],
        )?;
        Ok(())
    }
    pub fn state(&self, peer: Key, mine: bool, id: Id, state: &str) -> Result<()> {
        self.0.execute(
            "UPDATE items SET state=?4 WHERE peer=?1 AND mine=?2 AND id=?3",
            params![peer.encode(), mine, id.encode(), state],
        )?;
        Ok(())
    }
    pub fn recent(&self, peer: Key, limit: usize) -> Result<Vec<Item>> {
        let mut q=self.0.prepare("SELECT id,mine,file,body,size,state,at FROM (SELECT rowid,* FROM items WHERE peer=?1 ORDER BY rowid DESC LIMIT ?2) ORDER BY rowid")?;
        let mut rows = q.query(params![peer.encode(), i64::try_from(limit)?])?;
        let mut items = Vec::new();
        while let Some(r) = rows.next()? {
            items.push(Item {
                id: Id::parse(&r.get::<_, String>(0)?)?,
                mine: r.get(1)?,
                file: r.get(2)?,
                text: r.get(3)?,
                length: r.get::<_, i64>(4)?.try_into()?,
                state: r.get(5)?,
                at: r.get(6)?,
            });
        }
        Ok(items)
    }
    pub fn delete(&self, peer: Key) -> Result<()> {
        self.0
            .execute("DELETE FROM items WHERE peer=?1", [peer.encode()])?;
        Ok(())
    }
    pub fn track_partial(&self, path: &Path, file: &fs::File) -> Result<()> {
        let m = file.metadata()?;
        self.0.execute(
            "INSERT INTO partials VALUES (?1,?2,?3)",
            params![path.as_os_str().as_bytes(), m.dev() as i64, m.ino() as i64],
        )?;
        Ok(())
    }
    pub fn untrack(&self, path: &Path) -> Result<()> {
        self.0.execute(
            "DELETE FROM partials WHERE path=?1",
            [path.as_os_str().as_bytes()],
        )?;
        Ok(())
    }
    fn clean_partials(&self) -> Result<()> {
        let mut q = self.0.prepare("SELECT path,device,inode FROM partials")?;
        let rows = q
            .query_map([], |r| {
                Ok((
                    r.get::<_, Vec<u8>>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (raw, dev, ino) in rows {
            let p = PathBuf::from(std::ffi::OsString::from_vec(raw));
            if p.is_absolute()
                && let Some(suffix) = p
                    .file_name()
                    .and_then(|v| v.to_str())
                    .and_then(|v| v.strip_prefix(".tincanclub-part-"))
                && suffix.len() == 16
                && suffix.bytes().all(|b| b.is_ascii_alphanumeric())
            {
                match fs::symlink_metadata(&p) {
                    Ok(m) if m.is_file() && m.dev() as i64 == dev && m.ino() as i64 == ino => {
                        fs::remove_file(&p).context("clean partial file")?
                    }
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                    _ => {}
                }
            }
            self.untrack(&p)?;
        }
        Ok(())
    }
}
