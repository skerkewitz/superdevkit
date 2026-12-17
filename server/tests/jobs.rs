//! Building and running: the jobs, with a stand-in for the kit's command (a shell script) that prints its
//! arguments and the folder it runs in, and ends as it is told.

#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use superdevkit_studio::jobs::{JobError, JobInfo, JobRequest, Jobs};
use superdevkit_studio::{Project, ServerEvent};
use tokio::sync::broadcast;

/// Writing a stand-in and starting or stopping a process take turns. The tests run side by side, and a
/// process started while another test's stand-in is open for writing holds it open until it runs its own
/// program: starting that stand-in then fails with "Text file busy".
static TURNS: Mutex<()> = Mutex::new(());

fn start(jobs: &Arc<Jobs>, request: &JobRequest) -> Result<JobInfo, JobError> {
    let _turn = TURNS.lock().unwrap_or_else(|e| e.into_inner());
    jobs.start(request)
}

fn stop(jobs: &Jobs) -> bool {
    let _turn = TURNS.lock().unwrap_or_else(|e| e.into_inner());
    jobs.stop()
}

/// A project, and a stand-in for `superdevkit` that runs `script` (sh) with the arguments in "$@".
fn setup(script: &str) -> (tempfile::TempDir, PathBuf, Arc<Jobs>, broadcast::Receiver<ServerEvent>) {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("game");
    std::fs::create_dir(&project).unwrap();
    std::fs::write(project.join("superdevkit.toml"), "name = \"game\"\n").unwrap();
    let command = dir.path().join("superdevkit");
    {
        let _turn = TURNS.lock().unwrap_or_else(|e| e.into_inner());
        std::fs::write(&command, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&command, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let root = Project::open(&project).unwrap().root().to_path_buf();
    let (events, received) = broadcast::channel(256);
    let jobs = Arc::new(Jobs::new(Some(command), &root, events));
    (dir, root, jobs, received)
}

fn request(command: &str, target: &str) -> JobRequest {
    JobRequest { command: command.into(), target: target.into(), debug: false, quiet: false }
}

/// The events until the job's end, as (name, data).
async fn until_end(events: &mut broadcast::Receiver<ServerEvent>) -> Vec<(String, serde_json::Value)> {
    let mut seen = Vec::new();
    loop {
        let event = tokio::time::timeout(Duration::from_secs(10), events.recv()).await.expect("the job ends").unwrap();
        let end = event.name == "job-end";
        seen.push((event.name.to_string(), serde_json::from_str(&event.data).unwrap()));
        if end {
            return seen;
        }
    }
}

fn lines(events: &[(String, serde_json::Value)]) -> Vec<String> {
    events.iter().filter(|(n, _)| n == "job-line").map(|(_, d)| d["line"].as_str().unwrap().to_string()).collect()
}

#[tokio::test]
async fn a_build_runs_the_kit_command_in_the_project_folder() {
    let (_dir, root, jobs, mut events) = setup(r#"echo "args: $*"; echo "in: $(pwd -P)"; echo "$(pwd -P)/src/game.c:3:1: error: oops" >&2; exit 0"#);
    let job = start(&jobs, &request("build", "web")).unwrap();
    assert!(job.running);
    assert_eq!(job.lines[0], "$ superdevkit build web .");
    let seen = until_end(&mut events).await;
    assert_eq!(seen[0].0, "job-start");
    let output = lines(&seen);
    assert!(output.contains(&"args: build web .".to_string()), "{output:?}");
    // the project folder's path is taken out: the page sees paths in the project only
    assert!(output.contains(&"src/game.c:3:1: error: oops".to_string()), "{output:?}");
    assert!(output.contains(&"in: .".to_string()), "{output:?}");
    assert!(output.iter().all(|l| !l.contains(root.to_str().unwrap())), "{output:?}");
    assert_eq!(seen.last().unwrap().1["exit"], 0);
    let done = jobs.current().unwrap();
    assert!(!done.running);
    assert_eq!(done.exit, Some(0));
    assert_eq!(done.lines.len(), 4, "the command line and three lines: {:?}", done.lines);
}

#[tokio::test]
async fn a_failed_build_reports_its_exit_code_and_debug_passes_on() {
    let (_dir, _root, jobs, mut events) = setup(r#"echo "args: $*"; exit 3"#);
    start(&jobs, &JobRequest { command: "build".into(), target: "snes".into(), debug: true, quiet: false }).unwrap();
    let seen = until_end(&mut events).await;
    assert_eq!(lines(&seen), ["args: build snes --debug ."]);
    assert_eq!(seen.last().unwrap().1["exit"], 3);
}

#[tokio::test]
async fn one_job_at_a_time_and_stop_ends_it_with_what_it_started() {
    // the job starts a child of its own, as the kit's run starts the game's window
    let (dir, _root, jobs, mut events) = setup(r#"sleep 60 & echo $! > "$0.child"; echo started; wait"#);
    start(&jobs, &request("run", "linux")).unwrap();
    assert_eq!(start(&jobs, &request("build", "web")).unwrap_err(), JobError::Busy);
    // wait until it has started its child
    let child_file = dir.path().join("superdevkit.child");
    for _ in 0..100 {
        if child_file.exists() && !std::fs::read_to_string(&child_file).unwrap().trim().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let child: u32 = std::fs::read_to_string(&child_file).unwrap().trim().parse().unwrap();
    assert!(stop(&jobs));
    let seen = until_end(&mut events).await;
    assert_eq!(seen.last().unwrap().1["stopped"], true);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!Path::new(&format!("/proc/{child}")).exists() || zombie(child), "the job's child was stopped too");
    assert!(!stop(&jobs), "nothing runs any more");
    start(&jobs, &request("build", "web")).unwrap();
}

/// Whether a process has ended but was not collected yet.
fn zombie(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|s| s.contains(") Z "))
}

#[tokio::test]
async fn what_the_kit_cannot_do_is_refused() {
    let (_dir, _root, jobs, _events) = setup("exit 0");
    assert!(matches!(start(&jobs, &request("clean", "snes")), Err(JobError::Invalid(_))));
    assert!(matches!(start(&jobs, &request("build", "gameboy")), Err(JobError::Invalid(_))));
    assert!(matches!(start(&jobs, &request("build", "snes; rm -rf /")), Err(JobError::Invalid(_))));
    // the studio shows the web build itself
    assert!(matches!(start(&jobs, &request("run", "web")), Err(JobError::Invalid(_))));
    let none = Arc::new(Jobs::new(None, Path::new("."), broadcast::channel(4).0));
    assert!(matches!(start(&none, &request("build", "web")), Err(JobError::NoCommand(_))));
}
