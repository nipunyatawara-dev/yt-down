use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum VideoContainer {
    #[default]
    Mp4,
    Mkv,
}

impl VideoContainer {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::Mkv => "mkv",
        }
    }
}

// Earlier queue files always downloaded video as MKV.
fn legacy_container() -> VideoContainer {
    VideoContainer::Mkv
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum VideoCodec {
    #[default]
    Auto,
    Av1,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Quality {
    pub id: String,
    pub label: String,
    pub height: u64,
    pub fps: u64,
    pub size: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Subtitle {
    pub id: String,
    pub language: String,
    pub name: String,
    pub automatic: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Video {
    pub id: String,
    pub url: String,
    pub title: String,
    pub channel: String,
    pub duration: f64,
    pub thumbnail: String,
    #[serde(default)]
    pub video_codec: VideoCodec,
    pub qualities: Vec<Quality>,
    pub subtitles: Vec<Subtitle>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Queued,
    Downloading,
    Processing,
    Completed,
    Failed,
    Canceled,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub id: String,
    pub video: Video,
    pub format: String,
    pub quality_label: String,
    #[serde(default = "legacy_container")]
    pub container: VideoContainer,
    pub subtitle: Option<Subtitle>,
    pub folder: String,
    pub status: Status,
    pub progress: f64,
    #[serde(default)]
    pub received: u64,
    #[serde(default)]
    pub estimated: bool,
    pub speed: String,
    pub eta: String,
    pub error: Option<String>,
    pub output: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Queue {
    pub jobs: Vec<Job>,
    pub paused: bool,
    #[serde(default)]
    pub staged: bool,
    #[serde(default = "notifications_default")]
    pub notifications: bool,
    #[serde(default)]
    pub batch: Batch,
    pub folder: String,
    pub setup_complete: bool,
    #[serde(default)]
    pub video_container: VideoContainer,
    #[serde(default)]
    pub video_codec: VideoCodec,
}

fn notifications_default() -> bool {
    !cfg!(windows)
}

#[derive(Default, Clone, Debug, Serialize, Deserialize)]
pub struct Batch {
    pub saved: usize,
    pub failed: usize,
}

impl Default for Queue {
    fn default() -> Self {
        let folder = dirs::download_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_default()
            .join("YT Down");
        Self {
            jobs: vec![],
            paused: false,
            staged: false,
            notifications: notifications_default(),
            batch: Batch::default(),
            folder: folder.to_string_lossy().into(),
            setup_complete: false,
            video_container: VideoContainer::default(),
            video_codec: VideoCodec::default(),
        }
    }
}

impl Job {
    // The chosen format and subtitle are stored directly on the job. The
    // other options can include hundreds of translations and are never reused.
    pub fn discard_choices(&mut self) {
        self.video.qualities = Vec::new();
        self.video.subtitles = Vec::new();
    }
}

impl Queue {
    pub fn has_work(&self) -> bool {
        self.jobs.iter().any(|j| {
            matches!(
                j.status,
                Status::Queued | Status::Downloading | Status::Processing
            )
        })
    }

    pub fn reset_pause_if_idle(&mut self) {
        if !self.has_work() {
            self.paused = false;
            self.staged = false;
            self.batch = Batch::default();
        }
    }

    pub fn recover(&mut self) {
        for job in &mut self.jobs {
            job.discard_choices();
            if matches!(job.status, Status::Downloading | Status::Processing) {
                job.status = Status::Queued;
                job.speed.clear();
                job.eta.clear();
                self.paused = true;
            }
        }
        self.reset_pause_if_idle();
    }
}
