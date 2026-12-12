//! Resolve tools even if WinGet changed PATH after WebView startup.
use crate::dependencies::{command, Dependency};
use std::{
    env,
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    time::Duration,
};
use tauri::{AppHandle, Emitter};
use windows_sys::Win32::System::Environment::ExpandEnvironmentStringsW;
use winreg::{
    enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE},
    RegKey,
};

const PACKAGES: &[(&str, &[&str])] = &[
    ("yt-dlp.yt-dlp", &["yt-dlp"]),
    ("Gyan.FFmpeg", &["ffmpeg", "ffprobe"]),
    ("DenoLand.Deno", &["deno"]),
];

fn expand(path: &str) -> OsString {
    let input: Vec<u16> = path.encode_utf16().chain([0]).collect();
    let mut output = vec![0u16; 32768];
    // SAFETY: input is NUL-terminated, output holds the specified number of WCHARs.
    let length = unsafe {
        ExpandEnvironmentStringsW(input.as_ptr(), output.as_mut_ptr(), output.len() as u32)
    } as usize;
    if length == 0 || length > output.len() {
        return path.into();
    }
    OsString::from_wide(&output[..length - 1])
}

pub fn candidates(name: &str, mut folders: Vec<PathBuf>) -> Vec<PathBuf> {
    for (root, key) in [
        (
            HKEY_LOCAL_MACHINE,
            r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
        ),
        (HKEY_CURRENT_USER, "Environment"),
    ] {
        if let Ok(path) = RegKey::predef(root)
            .open_subkey(key)
            .and_then(|env| env.get_value::<String, _>("Path"))
        {
            folders.extend(env::split_paths(&expand(&path)));
        }
    }
    if let Some(data) = env::var_os("ProgramData") {
        folders.push(PathBuf::from(data).join("chocolatey/bin"));
    }
    let mut roots = Vec::new();
    if let Some(local) = dirs::data_local_dir() {
        folders.push(local.join("Programs/yt-dlp"));
        roots.push(local.join("Microsoft/WinGet"));
    }
    for key in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(dir) = env::var_os(key) {
            roots.push(PathBuf::from(dir).join("WinGet"));
        }
    }
    folders.extend(roots.iter().map(|root| root.join("Links")));
    let exe = format!("{name}.exe");
    let mut files = Vec::new();
    for dir in folders.into_iter().filter(|dir| dir.is_absolute()) {
        let file = dir.join(&exe);
        if !files.contains(&file) && file.is_file() {
            files.push(file);
        }
    }
    // Some portable packages have no alias or use a nested version/bin folder.
    if let Some((id, _)) = PACKAGES.iter().find(|(_, tools)| tools.contains(&name)) {
        let prefix = format!("{}_", id.to_ascii_lowercase());
        for root in roots {
            let Ok(packages) = root.join("Packages").read_dir() else {
                continue;
            };
            for package in packages.flatten() {
                if package
                    .file_name()
                    .to_string_lossy()
                    .to_ascii_lowercase()
                    .starts_with(&prefix)
                    && package.file_type().is_ok_and(|t| t.is_dir())
                {
                    package_files(&package.path(), &exe, 5, &mut files);
                }
            }
        }
    }
    files
}

fn package_files(dir: &Path, exe: &str, depth: u8, files: &mut Vec<PathBuf>) {
    let file = dir.join(exe);
    if file.is_file() && !files.contains(&file) {
        files.push(file);
    }
    if depth == 0 {
        return;
    }
    if let Ok(entries) = dir.read_dir() {
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                package_files(&entry.path(), exe, depth - 1, files);
            }
        }
    }
}

pub fn missing_packages(deps: &[Dependency]) -> Vec<&'static str> {
    PACKAGES
        .iter()
        .filter(|(_, tools)| {
            deps.iter()
                .any(|d| d.required && d.version.is_none() && tools.contains(&d.name.as_str()))
        })
        .map(|(id, _)| *id)
        .collect()
}

// Only the fixed package IDs above are accepted. No shell or link data is involved.
pub async fn install(app: &AppHandle, deps: &[Dependency]) -> Result<(), String> {
    let unavailable = "WinGet is unavailable. Install or update App Installer in Microsoft Store, then try again.";
    let winget = dirs::data_local_dir()
        .ok_or(unavailable)?
        .join("Microsoft/WindowsApps/winget.exe");
    let mut failures = Vec::new();
    for id in missing_packages(deps) {
        let _ = app.emit("tool-install-progress", format!("Installing {id}…"));
        let mut cmd = command(&winget);
        cmd.args([
            "install",
            "--exact",
            "--id",
            id,
            "--source",
            "winget",
            "--silent",
            "--disable-interactivity",
            "--accept-source-agreements",
            "--accept-package-agreements",
        ])
        .kill_on_drop(true);
        match tokio::time::timeout(Duration::from_secs(900), cmd.output()).await {
            Ok(Ok(output)) if output.status.success() => {}
            Ok(Ok(output)) => failures.push(format!(
                "{id} (0x{:08X})",
                output.status.code().unwrap_or(-1)
            )),
            Ok(Err(_)) => return Err(unavailable.into()),
            Err(_) => failures.push(format!("{id} (timed out)")),
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "WinGet couldn’t install {}. Try the PowerShell commands for details.",
            failures.join(", ")
        ))
    }
}
