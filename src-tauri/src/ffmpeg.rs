use crate::media::MediaMetadataCover;
use anyhow::{anyhow, Context, Result};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

fn tool_path(bin_dir: Option<&Path>, exe: &str) -> PathBuf {
    match bin_dir {
        Some(dir) => dir.join(exe),
        None => PathBuf::from(exe),
    }
}

pub fn probe_metadata(in_path: &Path, ffmpeg_bin_dir: Option<&Path>) -> Result<(Value, Option<Value>, Option<MediaMetadataCover>)> {
    let ffprobe = tool_path(ffmpeg_bin_dir, if cfg!(windows) { "ffprobe.exe" } else { "ffprobe" });

    let output = Command::new(ffprobe)
        .args([
            "-v",
            "quiet",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
            in_path
                .to_str()
                .ok_or_else(|| anyhow!("invalid path: {}", in_path.display()))?,
        ])
        .output()
        .with_context(|| format!("run ffprobe on {}", in_path.display()))?;

    if !output.status.success() {
        return Err(anyhow!(
            "ffprobe failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }

    let probe: Value = serde_json::from_slice(&output.stdout).context("parse ffprobe json")?;
    let format_info = probe.get("format").cloned().unwrap_or(Value::Object(Default::default()));

    let streams = probe.get("streams").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let video_stream = streams
        .iter()
        .find(|s| s.get("codec_type").and_then(|v| v.as_str()) == Some("video"))
        .cloned();

    let cover_stream = streams
        .iter()
        .find(|s| s.get("codec_type").and_then(|v| v.as_str()) == Some("attachment"))
        .cloned();

    let cover = if let Some(cs) = cover_stream {
        let cover_path = cs
            .get("filename")
            .or_else(|| cs.get("file_name"))
            .and_then(|v| v.as_str())
            .map(PathBuf::from);

        if let Some(p) = cover_path {
            if p.exists() {
                let bytes = std::fs::read(&p).with_context(|| format!("read cover file: {}", p.display()))?;
                let mt = cs
                    .get("mimetype")
                    .and_then(|v| v.as_str())
                    .unwrap_or("image/jpeg")
                    .to_string();
                Some(MediaMetadataCover { mt, d: bytes })
            } else {
                None
            }
        } else {
            None
        }
    } else {
        None
    };

    Ok((format_info, video_stream, cover))
}

pub fn clear_metadata(in_path: &Path, out_path: &Path, ffmpeg_bin_dir: Option<&Path>) -> Result<()> {
    let ffmpeg = tool_path(ffmpeg_bin_dir, if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" });

    let output = Command::new(ffmpeg)
        .args([
            "-y",
            "-i",
            in_path
                .to_str()
                .ok_or_else(|| anyhow!("invalid path: {}", in_path.display()))?,
            "-c",
            "copy",
            "-movflags",
            "faststart",
            "-map_metadata",
            "-1",
            out_path
                .to_str()
                .ok_or_else(|| anyhow!("invalid path: {}", out_path.display()))?,
        ])
        .output()
        .with_context(|| format!("run ffmpeg clear metadata for {}", in_path.display()))?;

    if !output.status.success() {
        return Err(anyhow!(
            "ffmpeg clear metadata failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }

    Ok(())
}
