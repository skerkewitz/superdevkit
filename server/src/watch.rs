//! Changes on disk, for the open pages: a person in the studio and an agent in the files work on the
//! same files, so what the agent writes appears in the studio. The watcher's events are gathered for a
//! moment (a save is often several events) and sent as one list of relative paths.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use notify::{Config, EventKind, PollWatcher, RecommendedWatcher, RecursiveMode, Watcher};
use tokio::sync::{broadcast, mpsc};

use crate::ServerEvent;
use crate::api::TEMP_SUFFIX;
use crate::paths::{Project, is_hidden};

/// How long events are gathered before they are sent.
const GATHER: Duration = Duration::from_millis(150);

/// Starts watching the project folder; the paths that changed go to `events` as `change`. The watcher works as long
/// as the value returned lives. `poll` asks the files every second instead of being told by the system,
/// for folders where the system tells nothing (under WSL, a folder of Windows' in /mnt).
pub fn start(project: Arc<Project>, events: broadcast::Sender<ServerEvent>, poll: bool) -> notify::Result<Box<dyn Watcher + Send>> {
    let (sender, mut received) = mpsc::unbounded_channel::<Vec<String>>();
    let root = project.root().to_path_buf();
    let handler = {
        let project = project.clone();
        move |event: notify::Result<notify::Event>| {
            let Ok(event) = event else { return };
            // reading is no change (Linux reports a file opened and closed for reading; an open tab reads its
            // file again on every change, so these would go on forever)
            if matches!(event.kind, EventKind::Access(_)) {
                return;
            }
            let paths: Vec<String> = event
                .paths
                .iter()
                .filter(|p| !is_hidden(p, project.root()))
                .filter(|p| !p.to_string_lossy().ends_with(TEMP_SUFFIX))
                .filter_map(|p| project.relative(p))
                .collect();
            if !paths.is_empty() {
                let _ = sender.send(paths);
            }
        }
    };
    let mut watcher: Box<dyn Watcher + Send> = if poll {
        Box::new(PollWatcher::new(handler, Config::default().with_poll_interval(Duration::from_secs(1)))?)
    } else {
        Box::new(RecommendedWatcher::new(handler, Config::default())?)
    };
    watcher.watch(&root, RecursiveMode::Recursive)?;

    tokio::spawn(async move {
        while let Some(first) = received.recv().await {
            let mut gathered: BTreeSet<String> = first.into_iter().collect();
            tokio::time::sleep(GATHER).await;
            while let Ok(more) = received.try_recv() {
                gathered.extend(more);
            }
            // (no page open: nobody to tell)
            let paths: Vec<String> = gathered.into_iter().collect();
            let _ = events.send(ServerEvent::new("change", &paths));
        }
    });
    Ok(watcher)
}
