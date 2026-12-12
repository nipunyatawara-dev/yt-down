use serde::Serialize;
use std::{
    collections::HashMap,
    env,
    path::PathBuf,
    process::Stdio,
    sync::{LazyLock, Mutex},
};
use tokio::process::Command;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dependency {
    pub name: String,
    pub version: Option<String>,
    pub path: Option<String>,
    pub required: bool,
    pub purpose: String,
}

pub fn command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut cmd = Command::new(program);
    cmd.stdin(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW for GUI launches.
    cmd
}

static VERIFIED: LazyLock<Mutex<HashMap<String, PathBuf>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn find(name: &str) -> Option<PathBuf> {
    let cached = VERIFIED.lock().unwrap().get(name).cloned();
    cached
        .filter(|p| p.is_file())
        .or_else(|| candidates(name).into_iter().next())
}

fn candidates(name: &str) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = env::var_os("PATH")
        .map(|p| env::split_paths(&p).collect())
        .unwrap_or_default();
    #[cfg(not(windows))]
    folders.extend([
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
        PathBuf::from("/usr/bin"),
    ]);
    if let Some(home) = dirs::home_dir() {
        folders.extend([
            home.join(".local/bin"),
            home.join(".deno/bin"),
            home.join("scoop/shims"),
        ]);
    }
    #[cfg(windows)]
    return crate::windows_tools::candidates(name, folders);
    #[cfg(not(windows))]
    folders
        .into_iter()
        .map(|p| p.join(name))
        .filter(|p| p.is_file())
        .collect()
}

pub async fn scan() -> Vec<Dependency> {
    let (downloader, ffmpeg, ffprobe, deno) = tokio::join!(
        probe("yt-dlp", "--version", "Video information and downloads"),
        probe("ffmpeg", "-version", "Audio merging, MP3, and subtitles"),
        probe("ffprobe", "-version", "Media inspection for conversion"),
        probe("deno", "--version", "YouTube JavaScript challenges"),
    );
    let tools = vec![downloader, ffmpeg, ffprobe, deno];
    *VERIFIED.lock().unwrap() = tools
        .iter()
        .filter(|tool| tool.version.is_some())
        .filter_map(|tool| Some((tool.name.clone(), PathBuf::from(tool.path.as_ref()?))))
        .collect();
    tools
}

async fn probe(name: &'static str, flag: &str, purpose: &str) -> Dependency {
    let paths = tokio::task::spawn_blocking(move || candidates(name))
        .await
        .unwrap_or_default();
    let mut path = paths.first().cloned();
    let mut version = None;
    for candidate in paths {
        if let Ok(Ok(output)) = tokio::time::timeout(
            std::time::Duration::from_secs(if cfg!(windows) { 20 } else { 8 }),
            command(&candidate).arg(flag).kill_on_drop(true).output(),
        )
        .await
        {
            if output.status.success() {
                let data = if output.stdout.is_empty() {
                    &output.stderr
                } else {
                    &output.stdout
                };
                version = Some(
                    String::from_utf8_lossy(data)
                        .lines()
                        .find(|line| !line.trim().is_empty())
                        .unwrap_or("Installed")
                        .to_string(),
                );
                path = Some(candidate);
                break;
            }
        }
    }
    Dependency {
        name: name.into(),
        version,
        path: path.map(|p| p.to_string_lossy().into()),
        required: true,
        purpose: purpose.into(),
    }
}

pub fn downloader() -> Result<Command, String> {
    let path = find("yt-dlp").ok_or("yt-dlp is missing. Open Settings to check download tools.")?;
    let mut cmd = command(path);
    // Ignore machine-wide configuration so a shell user's settings cannot change app behavior.
    cmd.args([
        "--ignore-config",
        "--no-playlist",
        "--encoding",
        "utf-8",
        "--no-color",
    ]);
    if let Some(ffmpeg) = find("ffmpeg") {
        if let Some(parent) = ffmpeg.parent() {
            cmd.arg("--ffmpeg-location").arg(parent);
        }
    }
    if let Some(deno) = find("deno") {
        cmd.arg("--js-runtimes")
            .arg(format!("deno:{}", deno.display()));
    }
    Ok(cmd)
}
