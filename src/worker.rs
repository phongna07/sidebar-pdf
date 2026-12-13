use crate::{
    model::{Mark, Session},
    pdf::{self, Engine, Raster},
};
use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension};
use std::{collections::VecDeque, fs, path::PathBuf, sync::mpsc, thread};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    pub path: PathBuf,
    pub page: usize,
    pub width: u32,
    pub rotation: u8,
}
pub enum Job {
    Show(Vec<Key>),
    Reload(PathBuf),
    Save(PathBuf, String, Vec<Mark>),
    Find(PathBuf, usize, String),
}
pub enum Event {
    Ready(Key, usize, String, Raster),
    Error(PathBuf, String),
    Saved(PathBuf, Result<String>),
    Found(PathBuf, String, Option<usize>),
    Fatal(String),
}
pub struct Worker {
    pub tx: mpsc::Sender<Job>,
}
impl Worker {
    pub fn start() -> (Self, async_channel::Receiver<Event>) {
        let (tx, rx) = mpsc::channel();
        let (out, events) = async_channel::unbounded();
        thread::spawn(move || {
            let engine = match Engine::init() {
                Ok(x) => x,
                Err(e) => {
                    let _ = out.send_blocking(Event::Fatal(format!("{e:#}")));
                    return;
                }
            };
            let mut docs = VecDeque::new();
            let mut queue = VecDeque::new();
            let mut find = None;
            loop {
                let job = if queue.is_empty() && find.is_none() {
                    match rx.recv() {
                        Ok(x) => Some(x),
                        Err(_) => break,
                    }
                } else {
                    rx.try_recv().ok()
                };
                if let Some(job) = job {
                    match job {
                        Job::Show(keys) => queue = keys.into(),
                        Job::Reload(path) => {
                            docs.retain(|(p, _)| p != &path);
                            queue.retain(|k| k.path != path);
                        }
                        Job::Save(path, base, marks) => {
                            let saved = pdf::save(&engine, &path, &base, &marks);
                            if saved.is_ok() {
                                docs.retain(|(p, _)| p != &path);
                                queue.retain(|k| k.path != path);
                            }
                            let _ = out.send_blocking(Event::Saved(path, saved));
                        }
                        Job::Find(p, n, q) => find = Some((p, n, q, 0usize)),
                    }
                    continue;
                }
                let key = queue.pop_front();
                let path = match (&key, &find) {
                    (Some(k), _) => k.path.clone(),
                    (None, Some((p, ..))) => p.clone(),
                    _ => continue,
                };
                let result = (|| -> Result<Option<Event>> {
                    if let Some(i) = docs.iter().position(|(p, _)| *p == path) {
                        let pair = docs.remove(i).unwrap();
                        docs.push_front(pair);
                    } else {
                        let data = fs::read(&path).context("Cannot open file")?;
                        docs.push_front((path.clone(), engine.load(data)?));
                        docs.truncate(3);
                    }
                    let doc = &docs[0].1;
                    if let Some(mut k) = key {
                        k.page = k.page.min(doc.count - 1);
                        let raster = doc.render(k.page, k.width, k.rotation)?;
                        return Ok(Some(Event::Ready(k, doc.count, doc.hash.clone(), raster)));
                    }
                    if let Some((p, n, q, step)) = find.take() {
                        let index = (n + step) % doc.count;
                        if doc.text(index)?.to_lowercase().contains(&q.to_lowercase()) {
                            return Ok(Some(Event::Found(p, q, Some(index))));
                        }
                        if step + 1 >= doc.count {
                            return Ok(Some(Event::Found(p, q, None)));
                        }
                        find = Some((p, n, q, step + 1));
                    }
                    Ok(None)
                })();
                let event = match result {
                    Ok(Some(e)) => e,
                    Ok(None) => continue,
                    Err(e) => {
                        queue.retain(|k| k.path != path);
                        find = None;
                        Event::Error(path, format!("{e:#}"))
                    }
                };
                if out.send_blocking(event).is_err() {
                    break;
                }
            }
        });
        (Self { tx }, events)
    }
}

enum Update {
    Write(Vec<u8>),
    Flush(mpsc::Sender<Result<()>>),
}
pub struct Store(
    mpsc::Sender<Update>,
    pub async_channel::Receiver<Vec<PathBuf>>,
);
impl Store {
    pub fn open() -> Result<Option<(Session, Self)>> {
        let dir = match std::env::var_os("SIDEBAR_PDF_HOME") {
            Some(dir) => PathBuf::from(dir),
            None => directories::ProjectDirs::from("", "Sidebar PDF", "Sidebar PDF")
                .context("Missing data directory")?
                .data_local_dir()
                .to_owned(),
        };
        Self::at(
            &dir,
            std::env::args_os().skip(1).map(PathBuf::from).collect(),
        )
    }
    fn at(dir: &std::path::Path, files: Vec<PathBuf>) -> Result<Option<(Session, Self)>> {
        fs::create_dir_all(dir)?;
        let owner = fs::File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(dir.join("session.lock"))?;
        let db = Connection::open(dir.join("workspace.db"))?;
        db.execute_batch("CREATE TABLE IF NOT EXISTS requests(paths BLOB NOT NULL);")?;
        // A second Open With must not start a second writer for this workspace.
        match owner.try_lock() {
            Ok(()) => {}
            Err(std::fs::TryLockError::WouldBlock) => {
                let paths = files
                    .into_iter()
                    .map(std::path::absolute)
                    .collect::<std::io::Result<Vec<_>>>()?;
                db.execute(
                    "INSERT INTO requests VALUES (?1)",
                    [serde_json::to_vec(&paths)?],
                )?;
                return Ok(None);
            }
            Err(e) => return Err(e.into()),
        }
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS workspace(id INTEGER PRIMARY KEY, snapshot BLOB NOT NULL);",
        )?;
        let data: Option<Vec<u8>> = db
            .query_row("SELECT snapshot FROM workspace WHERE id=1", [], |r| {
                r.get(0)
            })
            .optional()?;
        let state = data
            .map(|buf| serde_json::from_slice(&buf))
            .transpose()?
            .unwrap_or_default();
        let (tx, rx) = mpsc::channel();
        let (forward, open) = async_channel::unbounded();
        thread::spawn(move || {
            let _owner = owner;
            let mut last = Ok(());
            loop {
                let msg = match rx.recv_timeout(std::time::Duration::from_millis(400)) {
                    Ok(msg) => msg,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        if let Ok(Some((id, paths))) = db
                            .query_row(
                                "SELECT rowid,paths FROM requests ORDER BY rowid LIMIT 1",
                                [],
                                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?)),
                            )
                            .optional()
                        {
                            if let Ok(files) = serde_json::from_slice(&paths)
                                && forward.send_blocking(files).is_err()
                            {
                                break;
                            }
                            let _ = db.execute("DELETE FROM requests WHERE rowid=?1", [id]);
                        }
                        continue;
                    }
                };
                match msg {
                    Update::Write(bytes) => {
                        last = db
                            .execute("INSERT OR REPLACE INTO workspace VALUES(1,?1)", [bytes])
                            .map(|_| ())
                            .map_err(Into::into)
                    }
                    Update::Flush(done) => {
                        let _ = done.send(std::mem::replace(&mut last, Ok(())));
                    }
                }
            }
        });
        Ok(Some((state, Self(tx, open))))
    }
    pub fn put(&self, state: &Session) -> Result<()> {
        let data = serde_json::to_vec(state)?;
        self.0
            .send(Update::Write(data))
            .map_err(|_| anyhow::anyhow!("Workspace storage offline"))
    }
    pub fn flush(&self) -> Result<()> {
        let (tx, rx) = mpsc::channel();
        self.0
            .send(Update::Flush(tx))
            .map_err(|_| anyhow::anyhow!("Workspace storage offline"))?;
        rx.recv()?
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_session_and_second_launch() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let (mut state, store) = Store::at(temp.path(), vec![])?.unwrap();
        let path = temp.path().join("notes.pdf");
        let a = state.open(path.clone());
        state.beside(a);
        let b = state.active().unwrap();
        state.tab_mut(b).pos.page = 8;
        state.tab_mut(b).pos.offset = 0.33;
        store.put(&state)?;
        store.flush()?;
        assert!(Store::at(temp.path(), vec![path.clone()])?.is_none());
        let start = std::time::Instant::now();
        while store.1.is_empty() && start.elapsed().as_secs() < 3 {
            thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(store.1.try_recv()?, vec![path]);
        let db = Connection::open(temp.path().join("workspace.db"))?;
        let bytes: Vec<u8> = db.query_row("SELECT snapshot FROM workspace", [], |r| r.get(0))?;
        let loaded: Session = serde_json::from_slice(&bytes)?;
        assert_eq!(loaded.visible().collect::<Vec<_>>(), [b, a]);
        assert_eq!(loaded.tab(a).pos.page, 0);
        assert_eq!(loaded.tab(b).pos.offset, 0.33);
        Ok(())
    }
}
