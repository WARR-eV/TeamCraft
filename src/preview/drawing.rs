//! Cached 2D drawing previews ([`crate::drawing`]): converted like the 3D
//! previews in their own process (`teamcraft preview-drawing`, sandbox,
//! memory and time limit), kept as `previews/ab/<sha256>.2d.v<N>.json`,
//! failures as `.err`.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use super::{confine_job, describe_failure, forward_sandbox_warnings, Previews, MIB};
use crate::{
    drawing,
    error::{AppError, AppResult},
    vault::Vault,
};

const TIME_LIMIT: Duration = Duration::from_secs(60);

/// The work of `teamcraft preview-drawing`: reads `input` and writes the
/// drawing as JSON to `output`.
pub fn run_drawing_job(
    format: &str,
    input: &Path,
    output: &Path,
    max_input_bytes: u64,
) -> anyhow::Result<()> {
    super::check_size(input, max_input_bytes)?;
    let found = drawing::read(format, &std::fs::read(input)?)?;
    std::fs::write(output, serde_json::to_vec(&found)?)?;
    Ok(())
}

/// The `preview-drawing` subcommand: confines the process, then
/// [`run_drawing_job`]. The error is what the user reads.
pub fn drawing_child(
    format: &str,
    input: &Path,
    output: &Path,
    max_input_bytes: u64,
) -> anyhow::Result<()> {
    let confined = confine_job(input, &[output], max_input_bytes)?;
    crate::sandbox::warn_unconfined(confined);
    run_drawing_job(format, input, output, max_input_bytes)
}

async fn run_child(
    exe: &Path,
    format: &str,
    input: &Path,
    output: &Path,
    max_input_bytes: u64,
    memory_bytes: u64,
) -> Result<(), String> {
    let child = tokio::process::Command::new(exe)
        .arg("preview-drawing")
        .arg("--format")
        .arg(format)
        .arg("--input")
        .arg(input)
        .arg("--output")
        .arg(output)
        .arg("--max-input-bytes")
        .arg(max_input_bytes.to_string())
        .arg("--max-memory-bytes")
        .arg(memory_bytes.to_string())
        .env_clear()
        .env("RUST_LOG", "error")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("The preview converter could not be started: {e}"))?;
    match tokio::time::timeout(TIME_LIMIT, child.wait_with_output()).await {
        Err(_) => Err("The drawing is too complex to preview – download it instead.".into()),
        Ok(Err(e)) => Err(format!("The preview converter failed: {e}")),
        Ok(Ok(out)) if out.status.success() => {
            forward_sandbox_warnings("preview-drawing", &out.stderr);
            Ok(())
        }
        Ok(Ok(out)) => {
            #[cfg(unix)]
            let aborted = std::os::unix::process::ExitStatusExt::signal(&out.status) == Some(6);
            #[cfg(not(unix))]
            let aborted = false;
            let stderr = String::from_utf8_lossy(&out.stderr);
            Err(describe_failure(aborted, &stderr, memory_bytes))
        }
    }
}

impl Previews {
    /// The cached drawing (JSON of [`drawing::Drawing`]) of a blob, converting
    /// it first if necessary.
    pub async fn drawing(&self, vault: &Vault, sha256: &str, format: &str) -> AppResult<PathBuf> {
        let (mesh, _) = self.paths(sha256)?;
        let path = mesh.with_file_name(format!("{sha256}.2d.v{}.json", drawing::VERSION));
        let err_path = path.with_extension("err");
        let input = vault.object_path(sha256)?;
        let limit = drawing::MAX_BYTES.min(self.limits.max_mesh_bytes);
        let Ok(size) = tokio::fs::metadata(&input).await.map(|m| m.len()) else {
            return Err(AppError::not_found(
                "The file content is missing in the vault.",
            ));
        };
        if size > limit {
            return Err(AppError::BadRequest(format!(
                "This drawing is too large for a preview ({} MB, at most {} MB) – download \
                 the file.",
                size.div_ceil(MIB),
                limit / MIB
            )));
        }
        if let Some(found) = super::cached(&path, &err_path).await? {
            return Ok(found);
        }
        self.exclusive(format!("{sha256}.drawing"), async {
            if let Some(found) = super::cached(&path, &err_path).await? {
                return Ok(found);
            }
            let dir = path.parent().unwrap_or(&self.dir);
            tokio::fs::create_dir_all(dir).await.map_err(|e| {
                AppError::Other(anyhow::anyhow!("cannot create {}: {e}", dir.display()))
            })?;
            let _slot = self.slot().await?;
            let tmp = dir.join(format!("{sha256}.{}.tmp", uuid::Uuid::new_v4().simple()));
            let outcome = match &self.worker {
                Some(exe) => {
                    run_child(
                        exe,
                        format,
                        &input,
                        &tmp,
                        limit,
                        self.limits.max_memory_bytes,
                    )
                    .await
                }
                None => {
                    let (format, input, tmp) = (format.to_string(), input.clone(), tmp.clone());
                    let task = tokio::task::spawn_blocking(move || {
                        run_drawing_job(&format, &input, &tmp, limit).map_err(|e| e.to_string())
                    });
                    match tokio::time::timeout(TIME_LIMIT, task).await {
                        Err(_) => Err("The drawing is too complex to preview.".to_string()),
                        Ok(Err(e)) => Err(format!("The preview converter failed: {e}")),
                        Ok(Ok(result)) => result,
                    }
                }
            };
            match outcome {
                Ok(()) => {
                    tokio::fs::rename(&tmp, &path).await.map_err(|e| {
                        AppError::Other(anyhow::anyhow!("cannot store the preview: {e}"))
                    })?;
                    Ok(path.clone())
                }
                Err(message) => {
                    let _ = tokio::fs::remove_file(&tmp).await;
                    let _ = tokio::fs::write(&err_path, &message).await;
                    tracing::info!(sha256, format, %message, "no drawing preview");
                    Err(AppError::BadRequest(message))
                }
            }
        })
        .await
    }
}
