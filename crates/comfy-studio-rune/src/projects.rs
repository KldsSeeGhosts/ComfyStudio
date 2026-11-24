use crate::state::{StudioApp, WorkerMessage};
use comfy_core::types::Project;
use sha2::{Digest, Sha256};
use std::sync::mpsc;
use std::{fs, io, io::Write, path::Path};

pub struct Writer {
    tx: Option<mpsc::Sender<Request>>,
    worker: Option<std::thread::JoinHandle<()>>,
}
type ReadResult = Result<Vec<Project>, String>;
enum Request {
    Save(Vec<Project>),
    Load(String, tokio::sync::oneshot::Sender<ReadResult>),
}
impl Writer {
    /// A profile reload cannot overtake its previously queued saves.
    pub fn reload(&self, server: String) -> tokio::sync::oneshot::Receiver<ReadResult> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        if let Some(worker) = &self.tx {
            let _ = worker.send(Request::Load(server, tx));
        }
        rx
    }
}
impl Drop for Writer {
    fn drop(&mut self) {
        self.tx.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
pub fn writer(
    dir: std::path::PathBuf,
    report: mpsc::Sender<WorkerMessage>,
    wake: rune::Waker,
) -> Writer {
    let (tx, rx) = mpsc::channel::<Request>();
    let worker = std::thread::spawn(move || {
        let mut previous = std::collections::HashMap::new();
        while let Ok(first) = rx.recv() {
            let mut pending = std::collections::BTreeMap::new();
            let mut queue = |batch: Vec<Project>| {
                for p in batch {
                    pending.insert(filename(&p), p);
                }
            };
            let mut read = None;
            let until = std::time::Instant::now() + std::time::Duration::from_secs(1);
            let mut next = Some(first);
            while let Some(request) = next {
                match request {
                    Request::Save(batch) => queue(batch),
                    Request::Load(url, reply) => {
                        read = Some((url, reply));
                        break;
                    }
                }
                if std::time::Instant::now() >= until {
                    break;
                }
                next = rx
                    .recv_timeout(until.saturating_duration_since(std::time::Instant::now()))
                    .ok();
            }
            for (name, p) in pending {
                if previous.get(&name) == Some(&p) {
                    continue;
                }
                match save(&dir, &p) {
                    Ok(()) => {
                        previous.insert(name, p);
                    }
                    Err(e) => {
                        let _ = report.send(WorkerMessage::ErrorMessage(format!(
                            "Could not save project: {e}"
                        )));
                        wake();
                    }
                }
            }
            if let Some((url, reply)) = read {
                previous.clear();
                let _ = reply.send(load(&dir, &url).map_err(|e| e.to_string()));
            }
        }
    });
    Writer {
        tx: Some(tx),
        worker: Some(worker),
    }
}
impl StudioApp {
    pub fn projects_dir(&self) -> Option<std::path::PathBuf> {
        Some(
            self.settings_path_override
                .clone()
                .or_else(crate::settings::settings_path)?
                .parent()?
                .join("projects"),
        )
    }
    pub fn mark_projects_changed(&mut self) {
        if self.demo_mode || !self.persist_settings || !self.projects_loaded {
            return;
        }
        let Some(writer) = &self.project_writer else {
            return;
        };
        if self.projects.iter().any(|p| p.server != self.profile.url) {
            return;
        }
        let mut grouped = std::collections::HashMap::<&str, Vec<_>>::new();
        for take in &self.results {
            grouped
                .entry(take.project.as_deref().unwrap_or("default"))
                .or_default()
                .push(take.clone());
        }
        for p in &mut self.projects {
            let mut takes = grouped.remove(p.id.as_str()).unwrap_or_default();
            if takes.len() > 2000 {
                let mut remaining = 2000usize.saturating_sub(
                    takes
                        .iter()
                        .filter(|r| self.favorites.contains(&r.id))
                        .count(),
                );
                takes.retain(|r| {
                    self.favorites.contains(&r.id)
                        || if remaining > 0 {
                            remaining -= 1;
                            true
                        } else {
                            false
                        }
                });
            }
            p.takes = takes.into();
            p.compare.retain(|id| p.takes.iter().any(|r| r.id == *id));
            p.updated = p.updated.max(p.takes.first().map_or(0, |r| r.created));
        }
        if let Some(tx) = &writer.tx {
            let _ = tx.send(Request::Save(self.projects.clone()));
        }
    }
    pub fn switch_project(&mut self, id: &str) {
        if !self.projects.iter().any(|p| p.id == id) {
            return;
        }
        self.active_project = id.into();
        self.detach_source();
        crate::compare::close(self);
        self.project_open = false;
        let first = self.feed_results().next().map(|r| r.id.clone());
        self.selected_result_id = first;
        self.save_settings();
    }
    pub fn save_project_metadata(&self) {
        if !self.demo_mode
            && self.persist_settings
            && self.projects_loaded
            && let Some(project) = self.project().filter(|p| p.server == self.profile.url)
            && let Some(tx) = self.project_writer.as_ref().and_then(|w| w.tx.as_ref())
        {
            let _ = tx.send(Request::Save(vec![project.clone()]));
        }
    }
    pub fn new_project(&mut self) {
        let mut n = 1;
        let name = loop {
            let name = if n == 1 {
                "Untitled project".into()
            } else {
                format!("Untitled project {n}")
            };
            if !self.projects.iter().any(|p| p.name == name) {
                break name;
            }
            n += 1
        };
        let id = uuid::Uuid::new_v4().to_string();
        let mut p = main_project(self.project_server());
        p.id = id.clone();
        p.name = name.clone();
        p.created = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        p.updated = p.created;
        self.projects.push(p);
        self.switch_project(&id);
        self.project_rename = Some(id);
        self.project_edit.replace_text(&name);
        self.project_open = true;
        self.save_project_metadata();
    }
    pub fn rename_project(&mut self) {
        let name = self.project_edit.text.trim();
        if name.is_empty() {
            return;
        }
        if let Some(p) = self
            .projects
            .iter_mut()
            .find(|p| p.id != "default" && Some(&p.id) == self.project_rename.as_ref())
        {
            p.name = name.into()
        }
        self.project_rename = None;
        self.save_project_metadata();
    }
}

pub fn main_project(server: &str) -> Project {
    Project {
        version: 1,
        id: "default".into(),
        name: "Main".into(),
        server: server.into(),
        created: 0,
        updated: 0,
        takes: Default::default(),
        compare: vec![],
        removed: vec![],
    }
}
fn valid(p: &Project) -> bool {
    p.version == 1
        && (p.id == "default" || uuid::Uuid::parse_str(&p.id).is_ok())
        && p.takes.iter().all(|r| r.server == p.server)
}
fn filename(p: &Project) -> String {
    // Each profile has a logical "default" id, but the files share a directory.
    if p.id == "default" {
        format!("default-{:x}.json", Sha256::digest(p.server.as_bytes()))
    } else {
        format!("{}.json", p.id)
    }
}
pub fn load(dir: &Path, server: &str) -> io::Result<Vec<Project>> {
    let mut projects = vec![];
    let entries = match fs::read_dir(dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(vec![main_project(server)]),
        v => v?,
    };
    for entry in entries {
        let entry = entry?;
        if entry.path().extension().is_none_or(|x| x != "json") {
            continue;
        }
        // One damaged file must not hide every other project. It is renamed to
        // `.json.unreadable` (kept, never deleted) so the next save of the same
        // project can't write over it and it is not read again.
        let parsed = fs::File::open(entry.path())
            .map_err(|e| e.to_string())
            .and_then(|f| serde_json::from_reader::<_, Project>(f).map_err(|e| e.to_string()));
        let mut p = match parsed {
            Ok(p) => p,
            Err(e) => {
                set_aside(&entry.path(), &e);
                continue;
            }
        };
        if p.server != server {
            continue;
        }
        if !valid(&p) || entry.file_name().to_string_lossy() != filename(&p) {
            set_aside(&entry.path(), "invalid project file");
            continue;
        }
        p.compare.retain(|id| p.takes.iter().any(|r| r.id == *id));
        p.compare.truncate(4);
        projects.push(p);
    }
    if !projects.iter().any(|p| p.id == "default") {
        projects.push(main_project(server))
    }
    projects.sort_by_key(|p| std::cmp::Reverse(p.updated));
    Ok(projects)
}
fn set_aside(path: &Path, why: &str) {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".unreadable");
    let target = path.with_file_name(name);
    eprintln!("[projects] set aside {} ({why})", path.display());
    let _ = fs::rename(path, target);
}
pub fn save(dir: &Path, p: &Project) -> io::Result<()> {
    if !valid(p) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid project",
        ));
    }
    fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&mut tmp, p)?;
    tmp.flush()?;
    tmp.as_file().sync_all()?;
    tmp.persist(dir.join(filename(p)))?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_damaged_project_file_does_not_hide_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let mut p = main_project("http://localhost:8188");
        p.updated = 3;
        save(dir.path(), &p).unwrap();
        fs::write(dir.path().join("broken.json"), "{half a proj").unwrap();
        let loaded = load(dir.path(), &p.server).unwrap();
        assert_eq!(loaded, [p]);
        assert!(dir.path().join("broken.json.unreadable").exists());
        assert!(!dir.path().join("broken.json").exists());
    }
    #[test]
    fn read_and_shutdown_flush_pending_projects() {
        let dir = tempfile::tempdir().unwrap();
        let (report, _) = mpsc::channel();
        let writer = writer(dir.path().into(), report, std::sync::Arc::new(|| {}));
        let mut p = main_project("http://localhost:8188");
        p.updated = 1;
        writer
            .tx
            .as_ref()
            .unwrap()
            .send(Request::Save(vec![p.clone()]))
            .unwrap();
        assert_eq!(
            writer
                .reload(p.server.clone())
                .blocking_recv()
                .unwrap()
                .unwrap(),
            [p.clone()]
        );
        p.updated = 2;
        writer
            .tx
            .as_ref()
            .unwrap()
            .send(Request::Save(vec![p.clone()]))
            .unwrap();
        drop(writer);
        assert_eq!(load(dir.path(), &p.server).unwrap(), [p]);
    }
    #[test]
    fn independent_main_projects_and_atomic_replacement() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = main_project("https://a.test");
        for p in [&a, &main_project("https://b.test")] {
            save(dir.path(), p).unwrap()
        }
        a.updated = 42;
        save(dir.path(), &a).unwrap();
        assert_eq!(load(dir.path(), &a.server).unwrap(), [a]);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }
    #[test]
    fn merge_tray_and_removal_survive_restart() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = StudioApp::init();
        let history: Vec<_> = app.results.iter().map(|r| (**r).clone()).collect();
        let ids: Vec<_> = history.iter().take(5).map(|r| r.id.clone()).collect();
        for id in &ids {
            app.toggle_compare(id)
        }
        assert_eq!(app.tray(), &ids[..4]);
        app.remove_local_take(&ids[1]);
        assert!(app.apply_history_results(history.clone()).is_empty());
        let mut project = app.project().unwrap().clone();
        project.takes = app.results.clone().into();
        save(dir.path(), &project).unwrap();
        let mut restored = StudioApp::init();
        restored.projects = load(dir.path(), &project.server).unwrap();
        restored.results = restored.projects[0].takes.to_vec();
        restored.apply_history_results(history);
        assert!(!restored.results.iter().any(|r| r.id == ids[1]));
        assert_eq!(
            restored.tray(),
            [ids[0].clone(), ids[2].clone(), ids[3].clone()]
        );
        let mut other = (*restored.results[0]).clone();
        other.project = Some("unknown".into());
        other.id = "foreign".into();
        restored.apply_history_results(vec![other]);
        assert!(restored.feed_results().any(|r| r.id == "foreign"));
    }
}
