use crate::model::{Job, Queue, Status};
use tauri::AppHandle;

pub fn send(app: &AppHandle, title: &'static str, message: String) {
    #[cfg(target_os = "macos")]
    crate::macos::notify(title, message);
    #[cfg(not(target_os = "macos"))]
    {
        use tauri_plugin_notification::NotificationExt;
        if let Err(error) = app
            .notification()
            .builder()
            .title(title)
            .body(message)
            .show()
        {
            eprintln!("Notification failed: {error}");
        }
    }
    #[cfg(target_os = "macos")]
    let _ = app;
}

// Called with the queue locked after recording the item's outcome. Counters
// survive a pause or restart, independently of the visible history.
pub fn finished(queue: &mut Queue, job: &Job, outcome: Status) -> Option<(&'static str, String)> {
    let saved = outcome == Status::Completed;
    match outcome {
        Status::Completed => queue.batch.saved += 1,
        Status::Failed => queue.batch.failed += 1,
        _ => return None,
    }
    if !queue.notifications {
        return None;
    }
    let long = job.video.duration >= 15.0 * 60.0;
    let title = job.video.title.clone();
    if queue.has_work() {
        return (long && saved).then_some(("Download finished", title));
    }
    let batch = &queue.batch;
    if batch.saved + batch.failed == 1 {
        return Some((
            if saved {
                "Download finished"
            } else {
                "Download failed"
            },
            title,
        ));
    }
    let mut summary = format!("{} saved", batch.saved);
    if batch.failed > 0 {
        summary.push_str(&format!(" · {} failed", batch.failed));
    }
    if long && saved {
        summary.push_str(&format!(" · {title}"));
    }
    Some(("Queue finished", summary))
}
