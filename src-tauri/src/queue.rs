use crate::{
    dependencies, media,
    model::{Job, Queue, Status, Video},
    progress::Transfer,
};
use std::{
    path::PathBuf,
    process::Stdio,
    sync::{Arc, Mutex},
};
use tauri::{AppHandle, Emitter};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    sync::Notify,
};

#[derive(Clone, serde::Serialize)]
struct Progress<'a> {
    id: &'a str,
    progress: f64,
    received: u64,
    estimated: bool,
    speed: &'a str,
    eta: &'a str,
}

pub struct Engine {
    pub dependencies: Mutex<Option<Vec<dependencies::Dependency>>>,
    pub first_launch: bool,
    pub queue: Mutex<Queue>,
    pub metadata: Mutex<Option<Video>>,
    pub lookup: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
    pub wake: Notify,
    pub closing: std::sync::atomic::AtomicBool,
    pub stopped: Notify,
    pub cancel: Mutex<Option<String>>,
    pub path: PathBuf,
    pub dialog_open: std::sync::atomic::AtomicBool,
}

impl Engine {
    pub fn load(path: PathBuf) -> Result<Arc<Self>, String> {
        let mut queue: Queue = match std::fs::read(&path) {
            Ok(data) => serde_json::from_slice(&data)
                .map_err(|e| format!("Could not read the saved queue: {e}"))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Queue::default(),
            Err(e) => return Err(format!("Could not open the saved queue: {e}")),
        };
        queue.recover();
        Ok(Arc::new(Self {
            first_launch: !queue.setup_complete,
            dependencies: Mutex::new(None),
            queue: Mutex::new(queue),
            metadata: Mutex::new(None),
            lookup: Mutex::new(None),
            wake: Notify::new(),
            closing: false.into(),
            stopped: Notify::new(),
            cancel: Mutex::new(None),
            path,
            dialog_open: false.into(),
        }))
    }

    pub fn save(&self, queue: &Queue) -> Result<(), String> {
        let parent = self.path.parent().ok_or("Invalid settings path.")?;
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        let temp = self.path.with_extension("tmp");
        let data = serde_json::to_vec_pretty(queue).map_err(|e| e.to_string())?;
        use std::io::Write;
        let mut file = std::fs::File::create(&temp).map_err(|e| e.to_string())?;
        file.write_all(&data)
            .and_then(|_| file.sync_all())
            .map_err(|e| e.to_string())?;
        std::fs::rename(temp, &self.path).map_err(|e| e.to_string())
    }

    pub fn publish(&self, app: &AppHandle) {
        if let Ok(queue) = self.queue.lock() {
            let _ = app.emit("queue-changed", &*queue);
        }
    }

    fn update(&self, app: &AppHandle, id: &str, save: bool, f: impl FnOnce(&mut Job)) {
        if let Ok(mut queue) = self.queue.lock() {
            if let Some(job) = queue.jobs.iter_mut().find(|j| j.id == id) {
                let previous = job.status.clone();
                f(job);
                // Keep transitions and persisted changes on the full snapshot
                // path. Ordinary ticks only update the active progress bar.
                if !save && previous == job.status {
                    let _ = app.emit(
                        "job-progress",
                        Progress {
                            id: &job.id,
                            progress: job.progress,
                            received: job.received,
                            estimated: job.estimated,
                            speed: &job.speed,
                            eta: &job.eta,
                        },
                    );
                    return;
                }
            }
            if save {
                queue.reset_pause_if_idle();
                if let Err(error) = self.save(&queue) {
                    let _ = app.emit("app-error", error);
                }
            }
            let _ = app.emit("queue-changed", &*queue);
        }
    }

    pub async fn run(self: Arc<Self>, app: AppHandle) {
        loop {
            let next = {
                let mut queue = self.queue.lock().unwrap();
                if queue.paused || self.closing.load(std::sync::atomic::Ordering::Acquire) {
                    None
                } else {
                    let job = queue.jobs.iter_mut().find(|j| j.status == Status::Queued);
                    let result = job.map(|job| {
                        job.status = Status::Downloading;
                        job.error = None;
                        job.progress = 0.0;
                        job.received = 0;
                        job.estimated = false;
                        job.speed.clear();
                        job.eta.clear();
                        job.clone()
                    });
                    if result.is_some() {
                        if let Err(error) = self.save(&queue) {
                            let _ = app.emit("app-error", error);
                        }
                        let _ = app.emit("queue-changed", &*queue);
                    }
                    result
                }
            };
            if let Some(job) = next {
                let result = self.download(&app, &job).await;
                let notice = {
                    let mut queue = self.queue.lock().unwrap();
                    let closing = self.closing.load(std::sync::atomic::Ordering::Acquire);
                    // Active jobs cannot be removed by Clear Finished.
                    let item = queue
                        .jobs
                        .iter_mut()
                        .find(|item| item.id == job.id)
                        .unwrap();
                    item.speed.clear();
                    item.eta.clear();
                    item.status = match result {
                        Ok(()) => {
                            item.progress = 100.0;
                            Status::Completed
                        }
                        Err(_) if closing => Status::Queued,
                        Err(error) if error == "Canceled" => Status::Canceled,
                        Err(error) => {
                            item.error = Some(error);
                            Status::Failed
                        }
                    };
                    let outcome = item.status.clone();
                    let notice = crate::notifications::finished(&mut queue, &job, outcome);
                    queue.reset_pause_if_idle();
                    if let Err(error) = self.save(&queue) {
                        let _ = app.emit("app-error", error);
                    }
                    *self.cancel.lock().unwrap() = None;
                    let _ = app.emit("queue-changed", &*queue);
                    if closing {
                        self.stopped.notify_one();
                        None
                    } else {
                        notice
                    }
                };
                if let Some((title, body)) = notice {
                    crate::notifications::send(&app, title, body);
                }
            } else {
                self.wake.notified().await;
            }
        }
    }

    async fn download(&self, app: &AppHandle, job: &Job) -> Result<(), String> {
        std::fs::create_dir_all(&job.folder)
            .map_err(|e| format!("Cannot write to the download folder: {e}"))?;
        let mut cmd = dependencies::downloader()?;
        cmd.args(media::download_args(job))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(unix)]
        cmd.process_group(0);
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Could not start yt-dlp: {e}"))?;
        let mut stdout = BufReader::new(
            child
                .stdout
                .take()
                .ok_or("Could not read download progress.")?,
        )
        .lines();
        let mut stderr = BufReader::new(
            child
                .stderr
                .take()
                .ok_or("Could not read download errors.")?,
        )
        .lines();
        let mut transfer = Transfer::default();
        let mut out_done = false;
        let mut err_done = false;
        let mut errors = std::collections::VecDeque::new();
        let mut tick = tokio::time::interval(std::time::Duration::from_millis(150));
        loop {
            tokio::select! {
                line = stdout.next_line(), if !out_done => match line {
                    Ok(Some(line)) => self.progress_line(app, job, &mut transfer, &line),
                    Ok(None) => out_done = true,
                    Err(error) => { errors.push_back(error.to_string()); out_done = true; }
                },
                line = stderr.next_line(), if !err_done => match line {
                    Ok(Some(line)) => { if errors.len() >= 30 { errors.pop_front(); } errors.push_back(line); },
                    Ok(None) => err_done = true,
                    Err(error) => { errors.push_back(error.to_string()); err_done = true; }
                },
                _ = tick.tick() => {
                    if self.cancel.lock().unwrap().as_deref() == Some(&job.id) {
                        terminate_tree(&mut child).await;
                        return Err("Canceled".into());
                    }
                    if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                        // Drain the final filepath/progress lines after process exit.
                        while let Ok(Some(line)) = stdout.next_line().await { self.progress_line(app, job, &mut transfer, &line); }
                        while let Ok(Some(line)) = stderr.next_line().await { if errors.len() >= 30 { errors.pop_front(); } errors.push_back(line); }
                        if status.success() { return Ok(()); }
                        return Err(media::readable_error(&errors.into_iter().collect::<Vec<_>>().join("\n")));
                    }
                }
            }
        }
    }

    fn progress_line(&self, app: &AppHandle, job: &Job, transfer: &mut Transfer, line: &str) {
        if let Some(plan) = line.strip_prefix("__PLAN__") {
            transfer.plan(plan);
        } else if let Some((id, json)) = line
            .strip_prefix("__PROGRESS__")
            .and_then(|s| s.split_once('\t'))
        {
            if let Ok(value) = serde_json::from_str(json) {
                self.update(app, &job.id, false, |item| transfer.apply(item, id, &value));
            }
        } else if let Some(path) = line.strip_prefix("__FILE__") {
            self.update(app, &job.id, true, |item| item.output = Some(path.into()));
        }
    }
}

async fn terminate_tree(child: &mut tokio::process::Child) {
    if let Some(pid) = child.id() {
        #[cfg(unix)]
        unsafe {
            libc::kill(-(pid as i32), libc::SIGKILL);
        }
        #[cfg(windows)]
        {
            let _ = dependencies::command("taskkill")
                .args(["/PID", &pid.to_string(), "/T", "/F"])
                .output()
                .await;
        }
    }
    let _ = child.kill().await;
    let _ = child.wait().await;
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn queue_survives_restart_and_pauses_interrupted_work() {
        let mut q = Queue::default();
        let v = Video {
            id: "test".into(),
            url: "url".into(),
            title: "title".into(),
            channel: "channel".into(),
            duration: 1.0,
            thumbnail: "".into(),
            video_codec: crate::model::VideoCodec::Auto,
            qualities: vec![],
            subtitles: vec![],
        };
        q.jobs.push(Job {
            id: "1".into(),
            video: v,
            format: "mp3".into(),
            quality_label: "MP3".into(),
            container: crate::model::VideoContainer::Mp4,
            subtitle: None,
            folder: "test".into(),
            status: Status::Processing,
            progress: 70.0,
            received: 0,
            estimated: false,
            speed: "fast".into(),
            eta: "1".into(),
            error: None,
            output: None,
        });
        let mut restored: Queue =
            serde_json::from_str(&serde_json::to_string(&q).unwrap()).unwrap();
        restored.recover();
        assert!(restored.paused);
        assert_eq!(restored.jobs[0].status, Status::Queued);
        assert!(restored.jobs[0].speed.is_empty());
        restored.reset_pause_if_idle();
        assert!(restored.paused);
        restored.jobs[0].status = Status::Downloading;
        restored.reset_pause_if_idle();
        assert!(restored.paused);
        restored.jobs[0].status = Status::Completed;
        restored.reset_pause_if_idle();
        assert!(!restored.paused);
    }
}
