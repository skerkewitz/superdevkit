//! `superdevkit-studio [--port N] [--web DIR] [--no-open] [--poll] [--no-host-check] [--superdevkit CMD] [PROJECT]`: starts the studio on the
//! project folder PROJECT (the current one without), prints its address and opens it in the browser.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use superdevkit_studio::{Config, Studio};

const USAGE: &str = "usage: superdevkit-studio [--port N] [--web DIR] [--no-open] [--poll] [--no-host-check]
                          [--superdevkit CMD] [PROJECT]

Starts superdevkit studio on PROJECT, a folder with superdevkit.toml (the current one without), on
127.0.0.1, and opens it in the browser. The studio sees that folder and what is below it, nothing above.

  --port N    the port (any free one without)
  --web DIR   the studio's built pages (without: studio/ of the superdevkit home this program is in,
              else studio/dist of the repository it was built from)
  --no-open   print the address only; BROWSER=<command> opens it with another program
  --poll      ask the files for changes every second (a folder of Windows' under WSL)
  --no-host-check
              take requests for any Host and from any Origin, for a browser that reaches the
              port through a tunnel or proxy (Orca's desktop app); the token still guards the API
  --superdevkit CMD
              the kit's command that builds and runs the game (without: the one beside this
              program, else the repository's build/install/superdevkit/bin/superdevkit, else
              superdevkit on the PATH)";

#[tokio::main]
async fn main() -> ExitCode {
    let config = match parse(std::env::args().skip(1).collect()) {
        Ok(Some(config)) => config,
        Ok(None) => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            eprintln!("superdevkit-studio: {e}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let (open, config) = config;
    match &config.superdevkit {
        Some(command) => println!("superdevkit studio: builds with {}", command.display()),
        None => eprintln!("superdevkit-studio: no superdevkit command found (--superdevkit CMD): the studio cannot build"),
    }
    let studio = match Studio::bind(config).await {
        Ok(studio) => studio,
        Err(e) => {
            eprintln!("superdevkit-studio: {e}");
            return ExitCode::FAILURE;
        }
    };
    println!("superdevkit studio: {}  (Ctrl+C ends it)", studio.url);
    if open {
        open_browser(&studio.url);
    }
    if let Err(e) = studio.serve().await {
        eprintln!("superdevkit-studio: {e}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

/// The arguments: whether to open the browser, and the rest; None for --help.
fn parse(args: Vec<String>) -> Result<Option<(bool, Config)>, String> {
    let mut config = Config { project: PathBuf::from("."), web: None, port: 0, poll: false, check_host: true, superdevkit: None };
    let mut open = true;
    let mut project = None;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "--port" => {
                let n = args.next().ok_or("--port needs a number")?;
                config.port = n.parse().map_err(|_| format!("--port {n}: not a port"))?;
            }
            "--web" => config.web = Some(PathBuf::from(args.next().ok_or("--web needs a folder")?)),
            "--no-open" => open = false,
            "--poll" => config.poll = true,
            "--no-host-check" => config.check_host = false,
            "--superdevkit" => config.superdevkit = Some(PathBuf::from(args.next().ok_or("--superdevkit needs a command")?)),
            _ if arg.starts_with('-') => return Err(format!("unknown option {arg}")),
            _ if project.is_none() => project = Some(PathBuf::from(arg)),
            _ => return Err(format!("one project folder only, not also {arg}")),
        }
    }
    if let Some(project) = project {
        config.project = project;
    }
    let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    // the folder of this program: bin/ of a superdevkit home, or Cargo's target/ in the repository
    let beside = std::env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_path_buf));
    config.superdevkit = superdevkit_studio::jobs::find_command(config.superdevkit, beside.as_deref(), &repository);
    if config.web.is_none() {
        config.web = find_web(beside.as_deref(), &repository);
    }
    Ok(Some((open, config)))
}

/// The studio's built pages: studio/ of the superdevkit home whose bin/ holds this program (a release, or
/// `./gradlew installDist`), else studio/dist of the repository it was built from; None if neither has them.
fn find_web(beside: Option<&Path>, repository: &Path) -> Option<PathBuf> {
    let home = beside.and_then(Path::parent).map(|home| home.join("studio"));
    home.into_iter()
        .chain([repository.join("studio/dist")])
        .find(|dir| dir.join("index.html").is_file())
}

/// Opens the address: with BROWSER if set (`BROWSER=true` opens nothing), else the system's browser;
/// from WSL, Windows' browser.
fn open_browser(url: &str) {
    let command: Vec<String> = if let Ok(browser) = std::env::var("BROWSER") {
        vec![browser, url.into()]
    } else if cfg!(windows) {
        ["cmd", "/c", "start", "", url].map(String::from).into()
    } else if is_wsl() {
        ["cmd.exe", "/c", "start", "", url].map(String::from).into()
    } else if cfg!(target_os = "macos") {
        vec!["open".into(), url.into()]
    } else {
        vec!["xdg-open".into(), url.into()]
    };
    let mut process = std::process::Command::new(&command[0]);
    process.args(&command[1..]);
    if is_wsl() && command[0] == "cmd.exe" && Path::new("/mnt/c").is_dir() {
        process.current_dir("/mnt/c"); // cmd.exe warns in a folder of WSL's
    }
    if let Err(e) = process.spawn() {
        eprintln!("superdevkit-studio: could not open a browser ({}: {e}); open the address yourself", command[0]);
    }
}

fn is_wsl() -> bool {
    std::fs::read_to_string("/proc/version").is_ok_and(|v| v.to_lowercase().contains("microsoft"))
}

#[cfg(test)]
mod tests {
    use super::find_web;

    #[test]
    fn the_pages_of_the_home_come_before_the_repositorys() {
        let home = tempfile::tempdir().unwrap();
        let repository = tempfile::tempdir().unwrap();
        let bin = home.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        assert_eq!(find_web(Some(&bin), repository.path()), None);
        let built = repository.path().join("studio/dist");
        std::fs::create_dir_all(&built).unwrap();
        std::fs::write(built.join("index.html"), "").unwrap();
        assert_eq!(find_web(Some(&bin), repository.path()), Some(built));
        let pages = home.path().join("studio");
        std::fs::create_dir_all(&pages).unwrap();
        std::fs::write(pages.join("index.html"), "").unwrap();
        assert_eq!(find_web(Some(&bin), repository.path()), Some(pages));
    }
}
