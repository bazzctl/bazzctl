use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use console::style;
use indicatif::{ProgressBar, ProgressStyle};
use tracing::info;

use crate::config;

/// GitHub release base URL for the pre-built Bazzite qcow2 parts.
const RELEASE_BASE_URL: &str =
    "https://github.com/bazzctl/bazzctl-image/releases/latest/download";

/// Expected split part suffixes (split -b 1900m produces aa, ab, ac, etc.)
const PART_SUFFIXES: &[&str] = &["aa", "ab", "ac", "ad"];

pub fn is_cached() -> Result<bool> {
    let path = config::base_image_path()?;
    Ok(path.exists())
}

/// Get the Content-Length of a URL via a HEAD request. Returns None if unavailable.
fn get_content_length(url: &str) -> Option<u64> {
    let output = std::process::Command::new("curl")
        .args(["-sIL", "--fail", url])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let headers = String::from_utf8_lossy(&output.stdout);
    // Take the last Content-Length header (after redirects)
    headers
        .lines()
        .rev()
        .find_map(|line| {
            let line = line.trim();
            let lower = line.to_ascii_lowercase();
            if lower.starts_with("content-length:") {
                line[15..].trim().parse::<u64>().ok()
            } else {
                None
            }
        })
}

/// Download a URL to a file, showing an indicatif progress bar.
/// Falls back to a spinner if Content-Length is unavailable.
async fn download_with_progress(url: &str, dest: &Path, label: &str) -> Result<bool> {
    let content_length = get_content_length(url);

    let pb = if let Some(total) = content_length {
        let pb = ProgressBar::new(total);
        pb.set_style(
            ProgressStyle::default_bar()
                .template("  {msg} [{bar:30.cyan/dim}] {bytes}/{total_bytes} ({eta})")
                .unwrap()
                .progress_chars("=> "),
        );
        pb
    } else {
        let pb = ProgressBar::new_spinner();
        pb.set_style(
            ProgressStyle::default_spinner()
                .template("  {spinner:.cyan} {msg} {bytes}")
                .unwrap(),
        );
        pb
    };
    pb.set_message(label.to_string());

    // Launch curl silently (no progress output) in the background
    let mut child = tokio::process::Command::new("curl")
        .args([
            "-L", "-o", &dest.to_string_lossy(),
            "-s", "--fail",
            url,
        ])
        .spawn()
        .context("failed to run curl")?;

    // Poll the output file size to update the progress bar
    loop {
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;

        let file_size = std::fs::metadata(dest).map(|m| m.len()).unwrap_or(0);
        pb.set_position(file_size);

        if let Some(status) = child.try_wait()? {
            // Final size update
            let final_size = std::fs::metadata(dest).map(|m| m.len()).unwrap_or(0);
            pb.set_position(final_size);
            pb.finish_and_clear();
            return Ok(status.success());
        }
    }
}

/// Download the pre-built Bazzite base image from GitHub Releases.
///
/// The image is split into <2GB parts (GitHub Releases limit).
/// Parts are downloaded and reassembled into a single qcow2.
///
/// If `force` is true, re-download even if cached.
pub async fn ensure_base_image(force: bool) -> Result<PathBuf> {
    let cache_path = config::base_image_path()?;

    if !force && cache_path.exists() {
        info!("base image cached at {}", cache_path.display());
        return Ok(cache_path);
    }

    let images_dir = config::images_dir()?;
    config::ensure_dir(&images_dir)?;

    println!(
        "{} Downloading Bazzite base image...",
        style("↓").cyan()
    );

    // Download parts until one returns 404
    let mut part_paths = Vec::new();
    for (i, suffix) in PART_SUFFIXES.iter().enumerate() {
        let url = format!("{RELEASE_BASE_URL}/disk.qcow2.part{suffix}");
        let part_path = images_dir.join(format!("disk.qcow2.part{suffix}"));
        let label = format!("Part {}/{}", i + 1, PART_SUFFIXES.len());

        info!(url = %url, "downloading Bazzite image");

        let success = download_with_progress(&url, &part_path, &label).await?;

        if !success {
            // No more parts (404 or other failure)
            let _ = std::fs::remove_file(&part_path);
            break;
        }

        part_paths.push(part_path);
    }

    if part_paths.is_empty() {
        anyhow::bail!(
            "failed to download Bazzite base image from {RELEASE_BASE_URL}\n\
             No release found. Run `bazzctl build` after the CI build completes."
        );
    }

    println!(
        "{} Downloaded {} part(s), reassembling...",
        style("→").cyan(),
        part_paths.len()
    );

    // Reassemble parts into single qcow2
    let mut output_file = std::fs::File::create(&cache_path)
        .context("failed to create output file")?;
    for part in &part_paths {
        let data = std::fs::read(part)
            .with_context(|| format!("failed to read {}", part.display()))?;
        std::io::Write::write_all(&mut output_file, &data)
            .context("failed to write reassembled image")?;
        let _ = std::fs::remove_file(part);
    }
    drop(output_file);

    println!(
        "{} Bazzite base image ready at {}",
        style("✓").green(),
        cache_path.display()
    );
    info!(path = %cache_path.display(), "base image cached");

    Ok(cache_path)
}
