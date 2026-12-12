//! yt-dlp sends a separate counter for each file, including captions.
//! Use the actual selected streams, not the size of the video track alone.
use crate::model::{Job, Status};
use serde_json::Value;

#[derive(Default)]
struct Stream {
    id: String,
    total: Option<f64>,
    received: f64,
    estimated: bool,
    finished: bool,
}

#[derive(Default)]
pub struct Transfer {
    streams: Vec<Stream>,
    planned: bool,
}

fn positive(number: &Value) -> Option<f64> {
    number.as_f64().filter(|n| *n > 0.0)
}

impl Transfer {
    pub fn plan(&mut self, json: &str) {
        self.planned = true;
        if let Ok(formats) = serde_json::from_str::<Vec<Value>>(json) {
            self.streams = formats
                .iter()
                .filter_map(|f| {
                    let size = positive(&f["filesize"]);
                    Some(Stream {
                        id: f["format_id"].as_str()?.into(),
                        total: size.or_else(|| positive(&f["filesize_approx"])),
                        estimated: size.is_none(),
                        ..Stream::default()
                    })
                })
                .collect();
        }
    }

    pub fn apply(&mut self, item: &mut Job, id: &str, value: &Value) {
        // Sidecar captions are downloaded before the media plan is printed.
        if !self.planned && item.format != "subtitles" {
            return;
        }
        if self.streams.is_empty() {
            self.streams.push(Stream {
                id: id.into(),
                ..Stream::default()
            });
        }
        let Some(stream) = self.streams.iter_mut().find(|s| s.id == id) else {
            return;
        };
        let finished = value["status"] == "finished";
        if let Some(total) = positive(&value["total_bytes"]) {
            stream.total = Some(total);
            stream.estimated = false;
        } else if stream.total.is_none() || stream.estimated {
            if let Some(total) = positive(&value["total_bytes_estimate"]) {
                stream.total = Some(total);
                stream.estimated = true;
            }
        }
        if let Some(bytes) = value["downloaded_bytes"].as_f64() {
            stream.received = bytes;
        }
        stream.finished = finished;
        if finished {
            if stream.received > 0.0 {
                stream.total = Some(stream.received);
                stream.estimated = false;
            } else {
                stream.received = stream.total.unwrap_or_default();
            }
        }
        let done = self.streams.iter().all(|s| s.finished);
        let bytes: f64 = self.streams.iter().map(|s| s.received).sum();
        let total: Option<f64> = self.streams.iter().map(|s| s.total).sum();
        item.estimated = self.streams.iter().any(|s| s.estimated);
        item.received = bytes as u64;
        item.progress = if done {
            100.0
        } else if let Some(total) = total {
            (100.0 * bytes / total).clamp(0.0, 99.99)
        } else {
            // No defensible whole-download percentage yet.
            -1.0
        };
        if let Some(speed) = positive(&value["speed"]) {
            item.speed = format_speed(speed);
        }
        item.eta.clear();
        if !finished {
            let remaining = match (total, positive(&value["speed"])) {
                (Some(total), Some(speed)) if self.streams.len() > 1 => {
                    Some((total - bytes) / speed)
                }
                _ if self.streams.len() == 1 => value["eta"].as_f64(),
                _ => None,
            };
            if let Some(seconds) = remaining.filter(|s| *s >= 1.0) {
                item.eta = format!("{}:{:02}", seconds as u64 / 60, seconds as u64 % 60);
            }
        }
        item.status = if done {
            Status::Processing
        } else {
            Status::Downloading
        };
    }
}
fn format_speed(bytes: f64) -> String {
    let (amount, unit) = if bytes >= 1_000_000_000.0 {
        (bytes / 1_000_000_000.0, "GB")
    } else if bytes >= 1_000_000.0 {
        (bytes / 1_000_000.0, "MB")
    } else if bytes >= 1_000.0 {
        (bytes / 1_000.0, "KB")
    } else {
        (bytes, "B")
    };
    format!("{amount:.1} {unit}/s")
}
