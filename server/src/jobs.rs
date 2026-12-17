//! Building and running the game: the kit's own command (`superdevkit build TARGET .`, `superdevkit run
//! TARGET .`) in the project folder, one job at a time. What it prints goes to the open pages line by line
//! (events `job-start`, `job-line`, `job-end`), with the project folder's absolute path taken out, so a
//! page sees `src/game.c:12:5` and never a path of this machine. The command is a process of its own until
//! the kit's command is Rust and the studio can call it as a library.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::sync::{broadcast, mpsc};

use crate::ServerEvent;

/// What a job may be.
pub const COMMANDS: &[&str] = &["build", "run"];
pub const TARGETS: &[&str] = &["snes", "linux", "win64", "web"];

/// How many lines of a job's output are kept for a page that opens later.
const KEPT_LINES: usize = 5000;

/// What a page asks for.
#[derive(Deserialize, Debug)]
pub struct JobRequest {
    pub command: String,
    pub target: String,
    /// `--debug`: -O0, and on the web the debug view (F1)
    #[serde(default)]
    pub debug: bool,
    /// a build the compiler explorer asked for when a file was saved: the pages do not open their output for it
    #[serde(default)]
    pub quiet: bool,
}

/// A job, as the pages see it.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct JobInfo {
    pub id: u64,
    pub command: String,
    pub target: String,
    pub running: bool,
    /// the exit code; None while it runs, or when it was ended by a signal
    pub exit: Option<i32>,
    /// whether it was stopped from the studio
    pub stopped: bool,
    /// asked for by the compiler explorer, not by a person (JobRequest's quiet)
    pub quiet: bool,
    pub lines: Vec<String>,
}

/// The jobs of a project: the current or last one, and the command that runs them.
pub struct Jobs {
    /// the kit's command; None if none was found
    command: Option<PathBuf>,
    root: PathBuf,
    events: broadcast::Sender<ServerEvent>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    next_id: u64,
    job: Option<JobInfo>,
    /// the running job's process, to stop it
    pid: Option<u32>,
}

/// Why a job does not start.
#[derive(Debug, PartialEq)]
pub enum JobError {
    /// not a command or target of the kit's
    Invalid(String),
    /// one is running
    Busy,
    /// no `superdevkit` command, or it does not start
    NoCommand(String),
}

impl Jobs {
    pub fn new(command: Option<PathBuf>, root: &Path, events: broadcast::Sender<ServerEvent>) -> Jobs {
        Jobs { command, root: root.to_path_buf(), events, state: Mutex::new(State::default()) }
    }

    /// Whether the kit's command was found.
    pub fn has_command(&self) -> bool {
        self.command.is_some()
    }

    /// The folder of the installation the kit's command is in (its bin/'s parent).
    pub fn installation(&self) -> Option<PathBuf> {
        let command = self.command.as_ref()?;
        Some(command.parent()?.parent()?.to_path_buf())
    }

    /// The current or last job.
    pub fn current(&self) -> Option<JobInfo> {
        self.state.lock().expect("jobs").job.clone()
    }

    /// Starts a job; its output and its end arrive as events.
    pub fn start(self: &Arc<Self>, request: &JobRequest) -> Result<JobInfo, JobError> {
        if !COMMANDS.contains(&request.command.as_str()) {
            return Err(JobError::Invalid(format!("no command {:?} (build or run)", request.command)));
        }
        if !TARGETS.contains(&request.target.as_str()) {
            return Err(JobError::Invalid(format!("no target {:?} (snes, linux, win64 or web)", request.target)));
        }
        if request.command == "run" && request.target == "web" {
            // (the kit's `run web` serves the page and opens a browser of its own; the studio shows /game/)
            return Err(JobError::Invalid("the studio runs the web build itself: build web, then open /game/".into()));
        }
        let Some(command) = &self.command else {
            return Err(JobError::NoCommand(
                "no superdevkit command: ./gradlew installDist in the kit's repository, or --superdevkit PATH".into(),
            ));
        };
        let mut state = self.state.lock().expect("jobs");
        if state.job.as_ref().is_some_and(|j| j.running) {
            return Err(JobError::Busy);
        }

        let mut arguments = vec![request.command.clone(), request.target.clone()];
        if request.debug {
            arguments.push("--debug".into());
        }
        arguments.push(".".into());
        let mut process = tokio::process::Command::new(command);
        process
            .args(&arguments)
            .current_dir(&self.root)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(unix)]
        process.process_group(0); // its own group, so that stopping it stops the game it started too
        let mut child = process.spawn().map_err(|e| JobError::NoCommand(format!("{}: {e}", command.display())))?;

        state.next_id += 1;
        let job = JobInfo {
            id: state.next_id,
            command: request.command.clone(),
            target: request.target.clone(),
            running: true,
            exit: None,
            stopped: false,
            quiet: request.quiet,
            lines: vec![format!("$ superdevkit {}", arguments.join(" "))],
        };
        state.job = Some(job.clone());
        state.pid = child.id();
        drop(state);
        let _ = self.events.send(ServerEvent::new("job-start", &job));

        let (lines, mut received) = mpsc::unbounded_channel::<String>();
        let stdout = child.stdout.take().expect("piped");
        let stderr = child.stderr.take().expect("piped");
        let readers = [tokio::spawn(read_lines(stdout, lines.clone())), tokio::spawn(read_lines(stderr, lines))];

        let jobs = Arc::clone(self);
        let id = job.id;
        tokio::spawn(async move {
            let root = jobs.root.display().to_string();
            while let Some(line) = received.recv().await {
                jobs.add_line(id, without_root(&line, &root));
            }
            for reader in readers {
                let _ = reader.await;
            }
            let exit = child.wait().await.ok().and_then(|status| status.code());
            jobs.finish(id, exit);
        });
        Ok(job)
    }

    fn add_line(&self, id: u64, line: String) {
        let mut state = self.state.lock().expect("jobs");
        let Some(job) = state.job.as_mut().filter(|j| j.id == id) else { return };
        if job.lines.len() == KEPT_LINES {
            job.lines.remove(0);
        }
        job.lines.push(line.clone());
        drop(state);
        let _ = self.events.send(ServerEvent::new("job-line", &serde_json::json!({ "id": id, "line": line })));
    }

    fn finish(&self, id: u64, exit: Option<i32>) {
        let mut state = self.state.lock().expect("jobs");
        let Some(job) = state.job.as_mut().filter(|j| j.id == id) else { return };
        job.running = false;
        job.exit = exit;
        let ended = serde_json::json!({ "id": id, "exit": exit, "stopped": job.stopped });
        state.pid = None;
        drop(state);
        let _ = self.events.send(ServerEvent::new("job-end", &ended));
    }

    /// Stops the running job and what it started (the game's window, Mesen); false if none runs.
    pub fn stop(&self) -> bool {
        let mut state = self.state.lock().expect("jobs");
        let Some(pid) = state.pid else { return false };
        if let Some(job) = state.job.as_mut() {
            job.stopped = true;
        }
        drop(state);
        // (a command of the system, so that the server needs no unsafe code for a signal)
        #[cfg(unix)]
        let stop = std::process::Command::new("kill").args(["-TERM", &format!("-{pid}")]).status();
        #[cfg(windows)]
        let stop = std::process::Command::new("taskkill").args(["/T", "/F", "/PID", &pid.to_string()]).status();
        if let Err(e) = stop {
            eprintln!("superdevkit-studio: could not stop the job ({e})");
        }
        true
    }
}

/// A line with the project folder's path taken out: `<root>/src/game.c` becomes `src/game.c`, `<root>`
/// alone `.`; a longer name that only starts like it (`<root>2`) stays.
pub fn without_root(line: &str, root: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(at) = rest.find(root) {
        let after = &rest[at + root.len()..];
        out.push_str(&rest[..at]);
        match after.chars().next() {
            Some('/' | '\\') => rest = &after[1..],
            Some(c) if c.is_alphanumeric() || "._-".contains(c) => {
                out.push_str(root);
                rest = after;
            }
            _ => {
                out.push('.');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

async fn read_lines(from: impl AsyncRead + Unpin, to: mpsc::UnboundedSender<String>) {
    let mut lines = BufReader::new(from).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        if to.send(line).is_err() {
            break;
        }
    }
}

/// The kit's command: the one named, else the one beside this server's program (`beside`, the bin/ of a
/// superdevkit home, where a release has both), else the one `./gradlew installDist` put into the kit's
/// repository this server was built from, else `superdevkit` on the PATH; None without any.
pub fn find_command(named: Option<PathBuf>, beside: Option<&Path>, repository: &Path) -> Option<PathBuf> {
    if named.is_some() {
        return named;
    }
    let file = if cfg!(windows) { "superdevkit.bat" } else { "superdevkit" };
    if let Some(home) = beside.map(|dir| dir.join(file)).filter(|p| p.is_file()) {
        return Some(home);
    }
    let installed = repository.join("build/install/superdevkit/bin").join(file);
    if installed.is_file() {
        return Some(installed.canonicalize().unwrap_or(installed));
    }
    std::env::var_os("PATH")
        .into_iter()
        .flat_map(|path| std::env::split_paths(&path).collect::<Vec<_>>())
        .map(|dir| dir.join(file))
        .find(|candidate| candidate.is_file())
}

/// The desktop target of this machine: win64 on Windows, linux elsewhere (also under WSL).
pub fn desktop_target() -> &'static str {
    if cfg!(windows) { "win64" } else { "linux" }
}

#[cfg(test)]
mod tests {
    use super::{find_command, without_root};

    #[test]
    fn the_command_beside_the_server_comes_before_the_repositorys() {
        let home = tempfile::tempdir().unwrap();
        let repository = tempfile::tempdir().unwrap();
        let file = if cfg!(windows) { "superdevkit.bat" } else { "superdevkit" };
        let installed = repository.path().join("build/install/superdevkit/bin");
        std::fs::create_dir_all(&installed).unwrap();
        std::fs::write(installed.join(file), "").unwrap();
        let bin = home.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        // none beside it yet: the repository's
        let found = find_command(None, Some(&bin), repository.path()).unwrap();
        assert!(found.ends_with(format!("build/install/superdevkit/bin/{file}")), "{}", found.display());
        std::fs::write(bin.join(file), "").unwrap();
        assert_eq!(find_command(None, Some(&bin), repository.path()), Some(bin.join(file)));
        let named = std::path::PathBuf::from("my-superdevkit");
        assert_eq!(find_command(Some(named.clone()), Some(&bin), repository.path()), Some(named));
    }

    #[test]
    fn the_root_is_taken_out_of_a_line() {
        let root = "/work/game";
        assert_eq!(without_root("/work/game/src/main.c:3:1: error", root), "src/main.c:3:1: error");
        assert_eq!(without_root("in /work/game: done", root), "in .: done");
        assert_eq!(without_root("/work/game", root), ".");
        assert_eq!(without_root("/work/game2/x.c", root), "/work/game2/x.c");
        assert_eq!(without_root("a /work/game/a.c b /work/game/b.c", root), "a a.c b b.c");
    }
}
