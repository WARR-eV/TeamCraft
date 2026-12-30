//! The parsers of uploaded files that the server needs an answer from at once:
//! search text, the STEP export name, design properties, stored preview
//! images, BOM files and assembly structures (#659, F27).
//!
//! With the regular binary name each job runs in the hidden `teamcraft
//! parse-file` child: the sandbox of the other parser children
//! ([`crate::sandbox::confine`]: only the input file may be read, nothing is
//! written), a memory limit and a time limit; the answer comes back as JSON on
//! standard output. Tests and other binary names run the same [`run_job`] on a
//! blocking thread, through the same JSON.

use std::{
    collections::HashMap,
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex},
    time::Duration,
};

use serde::{de::DeserializeOwned, Deserialize, Serialize};
use tokio::sync::Semaphore;

/// Jobs at the same time.
const PARALLEL: usize = 4;

static SLOTS: LazyLock<Semaphore> = LazyLock::new(|| Semaphore::new(PARALLEL));

const GIB: u64 = 1024 * 1024 * 1024;

/// Bytes of assembly answers remembered at most, and of one answer.
const REMEMBERED_BYTES: usize = 64 * 1024 * 1024;
const REMEMBERED_ONE: usize = 8 * 1024 * 1024;

/// What one child does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "job", rename_all = "kebab-case")]
pub enum Job {
    /// The search text of a stored file that is no PDF or HTML file.
    TextIndex { filename: String },
    /// The export name in the header of a stored STEP file.
    ExportName { own_name: String },
    /// The design properties of a stored SolidCraft design.
    DesignProperties,
    /// The preview image stored in a CAD file.
    Thumbnail,
    /// What a SOLIDWORKS, CATIA, Creo or NX file holds for an assembly.
    ComponentKind { format: String },
    /// The document id of a CATIA file.
    CatiaDocument,
    /// An Inventor assembly, read for all its views and states.
    InventorAssembly,
    /// The design views of an Inventor assembly.
    DesignViews,
    /// The model states of an Inventor assembly.
    ModelStates,
    /// Where the files of an Inventor assembly are placed.
    FileUses,
    /// What an Inventor part says about its model states.
    PartStates,
    /// Where the 3D models of a KiCad board go, and what it does not show.
    KicadBoard,
    /// A STEP assembly as BOM (standard input).
    BomStep,
    /// A SolidCraft design as BOM (standard input).
    BomDesign,
    /// The cells of a CSV file (standard input).
    CsvGrid { filename: String },
}

impl Job {
    /// Address space of the child.
    pub fn memory_bytes(&self) -> u64 {
        match self {
            // STEP assemblies of up to 200 MiB
            Job::BomStep => 4 * GIB,
            _ => 2 * GIB,
        }
    }

    fn time_limit(&self) -> Duration {
        match self {
            Job::BomStep => Duration::from_secs(300),
            _ => Duration::from_secs(60),
        }
    }

    /// Answers asked for again on every preview of an assembly: the content of
    /// a vault file never changes.
    fn remembered(&self) -> bool {
        matches!(
            self,
            Job::ComponentKind { .. }
                | Job::CatiaDocument
                | Job::InventorAssembly
                | Job::DesignViews
                | Job::ModelStates
                | Job::KicadBoard
        )
    }
}

/// Why a job gave no answer.
#[derive(Debug)]
pub enum Failure {
    /// The server could not run it (not the file's fault).
    Unavailable(String),
    /// The file could not be read: an error, a crash or a limit of the child.
    Unreadable(String),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failure::Unavailable(m) | Failure::Unreadable(m) => f.write_str(m),
        }
    }
}

fn json<T: Serialize>(value: &T) -> anyhow::Result<Vec<u8>> {
    Ok(serde_json::to_vec(value)?)
}

/// One job, in this process: the work of the `parse-file` child. `path` is the
/// stored file; the jobs on uploaded bytes read `input` instead.
pub fn run_job(job: &Job, path: Option<&Path>, mut input: impl Read) -> anyhow::Result<Vec<u8>> {
    let file = || path.ok_or_else(|| anyhow::anyhow!("this job needs --input"));
    let mut bytes = Vec::new();
    if matches!(job, Job::BomStep | Job::BomDesign | Job::CsvGrid { .. }) {
        input.read_to_end(&mut bytes)?;
    }
    match job {
        Job::TextIndex { filename } => json(&crate::textindex::extract_path(file()?, filename)?),
        Job::ExportName { own_name } => json(&crate::cadrefs::export_name_in(file()?, own_name)?),
        Job::DesignProperties => {
            let mut design = std::fs::File::open(file()?)?;
            json(
                &crate::scdesign::document(&mut design)
                    .and_then(|document| crate::scdesign::properties(&document)),
            )
        }
        Job::Thumbnail => json(&crate::thumbnail::extract(file()?)?),
        Job::ComponentKind { format } => json(&crate::services::assemblies::component_kind(
            file()?,
            format,
        )?),
        Job::CatiaDocument => json(&crate::catprod::document_of(file()?)?),
        Job::InventorAssembly => json(&crate::invplace::Stored::open(file()?)?),
        Job::DesignViews => json(&crate::invplace::design_views(file()?)?),
        Job::ModelStates => json(&crate::invplace::model_states(file()?)?),
        Job::FileUses => json(&crate::invplace::file_uses(file()?)?),
        Job::PartStates => json(&crate::invstates::part_states(file()?)?),
        Job::KicadBoard => json(&crate::mesh::kicad_placements(file()?)?),
        Job::BomStep => json(&crate::stepbom::read(&bytes)),
        Job::BomDesign => json(&crate::scbom::read(&bytes)),
        Job::CsvGrid { filename } => json(&crate::bomtable::read_grid(filename, &bytes)),
    }
}

/// Runs a job on a stored file.
pub(crate) async fn read_file<T: DeserializeOwned>(job: Job, path: &Path) -> Result<T, Failure> {
    static KNOWN: LazyLock<Mutex<Remembered>> = LazyLock::new(Default::default);
    let known = || KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    let worker = crate::preview::worker_exe();
    // only with the child: in this process (tests) every call reads the file
    let key = if worker.is_some() && job.remembered() {
        Some((path.to_path_buf(), encode(&job)?))
    } else {
        None
    };
    if let Some(answer) = key.as_ref().and_then(|k| known().answers.get(k).cloned()) {
        return decode(&answer);
    }
    let answer = run(worker, job, Some(path), None).await?;
    let value = decode(&answer)?;
    if let Some(key) = key {
        known().keep(key, answer);
    }
    Ok(value)
}

/// Runs a job on bytes held in memory.
pub(crate) async fn read_bytes<T: DeserializeOwned>(
    job: Job,
    bytes: Vec<u8>,
) -> Result<T, Failure> {
    let answer = run(crate::preview::worker_exe(), job, None, Some(bytes)).await?;
    decode(&answer)
}

#[derive(Default)]
struct Remembered {
    answers: HashMap<(PathBuf, String), Arc<Vec<u8>>>,
    bytes: usize,
}

impl Remembered {
    fn keep(&mut self, key: (PathBuf, String), answer: Vec<u8>) {
        let size = answer.len();
        if size > REMEMBERED_ONE {
            return;
        }
        if self.bytes.saturating_add(size) > REMEMBERED_BYTES || self.answers.len() >= 10_000 {
            self.answers.clear();
            self.bytes = 0;
        }
        if self.answers.insert(key, Arc::new(answer)).is_none() {
            self.bytes += size;
        }
    }
}

fn encode(job: &Job) -> Result<String, Failure> {
    serde_json::to_string(job).map_err(|e| Failure::Unavailable(e.to_string()))
}

fn decode<T: DeserializeOwned>(answer: &[u8]) -> Result<T, Failure> {
    serde_json::from_slice(answer)
        .map_err(|e| Failure::Unreadable(format!("the file reader answered unreadably: {e}")))
}

async fn run(
    worker: Option<PathBuf>,
    job: Job,
    path: Option<&Path>,
    bytes: Option<Vec<u8>>,
) -> Result<Vec<u8>, Failure> {
    let _slot = SLOTS
        .acquire()
        .await
        .map_err(|e| Failure::Unavailable(e.to_string()))?;
    match worker {
        Some(exe) => run_child(&exe, &job, path, bytes).await,
        None => {
            let path = path.map(Path::to_path_buf);
            tokio::task::spawn_blocking(move || {
                let input = std::io::Cursor::new(bytes.unwrap_or_default());
                run_job(&job, path.as_deref(), input)
            })
            .await
            .map_err(|e| Failure::Unreadable(format!("the file reader stopped: {e}")))?
            .map_err(|e| Failure::Unreadable(e.to_string()))
        }
    }
}

async fn run_child(
    exe: &Path,
    job: &Job,
    path: Option<&Path>,
    bytes: Option<Vec<u8>>,
) -> Result<Vec<u8>, Failure> {
    let mut command = tokio::process::Command::new(exe);
    command
        .arg("parse-file")
        .arg("--job")
        .arg(encode(job)?)
        .arg("--max-memory-bytes")
        .arg(job.memory_bytes().to_string());
    if let Some(path) = path {
        command.arg("--input").arg(path);
    }
    let mut child = command
        .env_clear()
        .env("RUST_LOG", "error")
        .stdin(if bytes.is_some() {
            std::process::Stdio::piped()
        } else {
            std::process::Stdio::null()
        })
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| Failure::Unavailable(format!("the file reader could not be started: {e}")))?;
    if let (Some(bytes), Some(mut pipe)) = (bytes, child.stdin.take()) {
        // a child that stops early closes the pipe: its exit status and
        // message tell what happened
        tokio::spawn(async move {
            use tokio::io::AsyncWriteExt as _;
            let _ = pipe.write_all(&bytes).await;
        });
    }
    let limit = job.time_limit();
    let out = tokio::time::timeout(limit, child.wait_with_output())
        .await
        .map_err(|_| Failure::Unreadable(format!("no result within {} s", limit.as_secs())))?
        .map_err(|e| Failure::Unavailable(format!("the file reader failed: {e}")))?;
    crate::preview::forward_sandbox_warnings("parse-file", &out.stderr);
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let message: String = stderr
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("the file reader stopped unexpectedly")
            .trim_start_matches("Error: ")
            .chars()
            .take(500)
            .collect();
        tracing::debug!(%message, "no answer from the parse-file child");
        return Err(Failure::Unreadable(message));
    }
    Ok(out.stdout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jobs_cross_the_command_line() {
        for job in [
            Job::TextIndex {
                filename: "a \"b\".txt".into(),
            },
            Job::ComponentKind {
                format: "nx-assembly".into(),
            },
            Job::InventorAssembly,
        ] {
            let text = serde_json::to_string(&job).unwrap();
            assert_eq!(serde_json::from_str::<Job>(&text).unwrap(), job);
        }
    }

    #[tokio::test]
    async fn uploaded_bytes_give_the_answer_of_the_parser() {
        let csv = b"part number;qty\nA-1;2\n".to_vec();
        let grid: Result<Vec<Vec<String>>, String> = read_bytes(
            Job::CsvGrid {
                filename: "bom.csv".into(),
            },
            csv.clone(),
        )
        .await
        .unwrap();
        assert_eq!(grid, crate::bomtable::read_grid("bom.csv", &csv));
        let broken: Result<crate::bomtable::BomTable, String> =
            read_bytes(Job::BomStep, b"not a STEP file".to_vec())
                .await
                .unwrap();
        assert_eq!(broken, crate::stepbom::read(b"not a STEP file"));
    }

    #[tokio::test]
    async fn a_missing_file_is_unreadable() {
        let missing = std::env::temp_dir().join(format!("tc-none-{}", uuid::Uuid::new_v4()));
        let answer = read_file::<Option<String>>(Job::CatiaDocument, &missing).await;
        assert!(matches!(answer, Err(Failure::Unreadable(_))), "{answer:?}");
    }
}
