//! 3D preview of CAD files – pure Rust, no browser plug-ins or downloads.
//!
//! The server converts a file once into the compact mesh of [`crate::mesh`]
//! and caches it next to the vault (`previews/ab/<sha256>.v<N>.tcm`); the
//! browser (`shared/js/viewer.js`) and the desktop app only draw it. Meshes,
//! point clouds, STEP B-reps (tessellated with the `truck` kernel), IGES and
//! simulation results (VTK, VTU/VTP, CalculiX FRD with result fields, see
//! [`crate::simmesh`]) are supported, see [`PreviewFormat`].
//!
//! The conversion never blocks the web server: it runs in a separate
//! `teamcraft preview-mesh` process with a time limit (in tests, where there is
//! no such binary, on a blocking thread), at most [`PreviewLimits::parallel`] at a time,
//! and concurrent requests for the same file share one conversion. Failures
//! are cached as well, so a broken file is not converted again and again.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

use tokio::sync::{OwnedSemaphorePermit, Semaphore, SemaphorePermit};

use crate::{
    error::{AppError, AppResult},
    massprops, shape,
    vault::Vault,
};

mod drawing;
pub use drawing::{drawing_child, run_drawing_job};

/// Bump to invalidate every cached preview (reader fixes, new format).
/// Bump `shape::VERSION` with it: the shape signatures stored in the
/// database are computed from these meshes. 3: Inventor files with
/// Zstandard segments (#271), cached as failed before. 4: Creo parts in
/// millimetres (inch parts were 25.4 times too small), turned Creo parts.
/// 5: hollows inside STEP solids (`BREP_WITH_VOIDS`): the shell the file
/// turns over is turned, so its volume is taken off (it was added). 6: the
/// colour of Inventor parts. 7: Inventor parts are refined only where they
/// are curved. 8: faces of Inventor parts with their own colour. 9: curved
/// edges of Inventor parts in as many pieces as before 7. 10: parts whose
/// area or volume the lighter mesh would change are refined fully again.
/// 11: a colour that stands in for known textures of Inventor parts. 12: the
/// colour of Inventor parts was never found in real files. 13: where the faces
/// of Inventor parts begin. 14: the colours of the bodies of Inventor parts.
/// 15: not the colour a material gives.
pub const CACHE_VERSION: u32 = 15;

/// The most conversions `TEAMCRAFT_PREVIEW_PARALLEL` may run at the same time.
pub const MAX_PARALLEL: usize = 64;

/// The most conversions the automatic default runs at the same time: each
/// process may take up to `TEAMCRAFT_PREVIEW_MAX_MEMORY_MB`.
pub const MAX_AUTO_PARALLEL: usize = 8;

/// Conversions at the same time when `TEAMCRAFT_PREVIEW_PARALLEL` is not set
/// (#574): one per CPU core but one – the web server and the database keep a
/// core – at least 1, at most [`MAX_AUTO_PARALLEL`]. Every conversion is a
/// single-threaded process; the old fixed two left most cores of a larger
/// server idle while a big assembly was converted for the first time.
pub fn auto_parallel() -> usize {
    auto_parallel_for(
        std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(2),
    )
}

/// [`auto_parallel`] for a machine with `cores` CPU cores.
pub fn auto_parallel_for(cores: usize) -> usize {
    cores.saturating_sub(1).clamp(1, MAX_AUTO_PARALLEL)
}

/// Assembly plans at the same time: each keeps up to
/// `services::assemblies::MAX_KEPT` records of the files it reads.
pub const MAX_PLANS: usize = 4;

/// The [`MAX_PLANS`] slots for planning assembly previews. Plans in the
/// background (thumbnails) never take all of them, so that a viewer does not
/// wait behind a list of pictures.
struct PlanSlots {
    all: Arc<Semaphore>,
    background: Arc<Semaphore>,
}

/// A slot for one plan, free again when dropped.
pub struct PlanSlot {
    _background: Option<OwnedSemaphorePermit>,
    _slot: OwnedSemaphorePermit,
}

impl PlanSlots {
    fn new(slots: usize) -> Self {
        PlanSlots {
            all: Arc::new(Semaphore::new(slots)),
            background: Arc::new(Semaphore::new(slots.saturating_sub(1).max(1))),
        }
    }

    async fn take(&self, background: bool) -> AppResult<PlanSlot> {
        let closed = |e: tokio::sync::AcquireError| {
            AppError::Other(anyhow::anyhow!("preview queue closed: {e}"))
        };
        let _background = match background {
            true => Some(
                self.background
                    .clone()
                    .acquire_owned()
                    .await
                    .map_err(closed)?,
            ),
            false => None,
        };
        let _slot = self.all.clone().acquire_owned().await.map_err(closed)?;
        Ok(PlanSlot { _background, _slot })
    }
}

/// Thumbnails drawn and assembly previews composed at the same time
/// ([`Previews::render`]): each keeps one CPU busy and holds its meshes in
/// memory.
pub const MAX_RENDERS: usize = 2;

/// Size and memory limits of the preview (`TEAMCRAFT_PREVIEW_MAX_*`).
///
/// A file above the cap of its kind is never opened: no conversion is
/// started, the refusal is cached. Result files (VTK, VTU, VTP, FRD) are the
/// ones that get huge and are not meant to be parsed fully – a preview of
/// them is a courtesy, not a feature the server may die for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PreviewLimits {
    /// Simulation result files.
    pub max_result_bytes: u64,
    /// Meshes and point clouds.
    pub max_mesh_bytes: u64,
    /// STEP B-reps (tessellation needs a multiple of the file size).
    pub max_step_bytes: u64,
    /// Address space of the preview process (0 = unlimited; Linux/macOS).
    pub max_memory_bytes: u64,
    /// Conversions at the same time (`TEAMCRAFT_PREVIEW_PARALLEL`, default
    /// [`auto_parallel`]), 1 to [`MAX_PARALLEL`].
    pub parallel: usize,
}

const MIB: u64 = 1024 * 1024;

impl Default for PreviewLimits {
    fn default() -> Self {
        PreviewLimits {
            max_result_bytes: 64 * MIB,
            max_mesh_bytes: 256 * MIB,
            max_step_bytes: crate::mesh::MAX_STEP_BYTES as u64,
            max_memory_bytes: 1024 * MIB,
            parallel: auto_parallel(),
        }
    }
}

impl PreviewLimits {
    /// The largest input of a format.
    pub fn max_bytes(&self, format: PreviewFormat) -> u64 {
        if format.is_result() {
            self.max_result_bytes
        } else if format.is_brep() {
            self.max_step_bytes
        } else {
            self.max_mesh_bytes
        }
    }
}

/// Start of every refusal because of the file size (also what is cached).
const TOO_LARGE: &str = "This file is too large for a 3D preview";

/// Why a file of `size` bytes gets no preview.
fn too_large_message(size: u64, limit: u64) -> String {
    format!(
        "{TOO_LARGE} ({} MB, at most {} MB) – attach a rendered picture or a report, \
         or download the file.",
        size.div_ceil(MIB),
        limit / MIB
    )
}

/// Refuses a file above `limit` before it is opened.
fn check_size(input: &Path, limit: u64) -> anyhow::Result<()> {
    let size = std::fs::metadata(input)?.len();
    if size > limit {
        anyhow::bail!("{}", too_large_message(size, limit));
    }
    Ok(())
}

/// Limits the memory of this process (the preview and `text-extract`
/// child), so a file that needs more fails cleanly instead of taking the
/// server host down: the address space on Linux and macOS, the committed
/// memory of the process through a job object on Windows
/// (GHSA-7q9q-g6rr-pc58, F11). Returns whether a limit is in force.
pub fn limit_memory(bytes: u64) -> bool {
    if bytes == 0 {
        return false;
    }
    #[cfg(unix)]
    {
        rlimit::setrlimit(rlimit::Resource::AS, bytes, bytes).is_ok()
    }
    #[cfg(windows)]
    {
        limit_memory_windows(bytes)
    }
    #[cfg(not(any(unix, windows)))]
    {
        false
    }
}

/// Windows: the process puts itself into a new job object whose
/// per-process memory limit is `bytes` (`JOB_OBJECT_LIMIT_PROCESS_MEMORY`;
/// an allocation beyond it fails, and Rust's allocator aborts the child).
/// `KILL_ON_JOB_CLOSE` takes anything the child might start down with it.
/// Nested jobs work since Windows 8, so a server that itself runs in a job
/// (a service manager, a container) is no obstacle. The job handle is never
/// closed: it ends with the process.
#[cfg(windows)]
fn limit_memory_windows(bytes: u64) -> bool {
    use windows_sys::Win32::System::{
        JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
            SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_PROCESS_MEMORY,
        },
        Threading::GetCurrentProcess,
    };
    let Ok(limit) = usize::try_from(bytes) else {
        return false;
    };
    let size = std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32;
    // SAFETY: documented Win32 calls; `info` is a plain-data struct that
    // lives across the call, `size` is its size, the pointers passed as null
    // are optional (no security attributes, no name) and the handle of
    // `GetCurrentProcess` is a pseudo handle that needs no closing.
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return false;
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags =
            JOB_OBJECT_LIMIT_PROCESS_MEMORY | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        info.ProcessMemoryLimit = limit;
        let set = SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            std::ptr::addr_of!(info).cast(),
            size,
        );
        set != 0 && AssignProcessToJobObject(job, GetCurrentProcess()) != 0
    }
}

/// The message for a preview process that stopped without an error message
/// (`stderr` = what it printed last): memory exhausted or killed.
fn describe_failure(aborted: bool, stderr: &str, memory_limit: u64) -> String {
    let out_of_memory = aborted
        || stderr.contains("memory allocation")
        || stderr.contains("out of memory")
        || stderr.contains("capacity overflow");
    if out_of_memory && memory_limit > 0 {
        return format!(
            "The preview needs more memory than allowed ({} MB) – attach a rendered picture \
             or a report, or download the file.",
            memory_limit / MIB
        );
    }
    stderr
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("the converter stopped unexpectedly")
        .trim_start_matches("Error: ")
        .chars()
        .take(500)
        .collect()
}

/// 3D formats the preview understands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewFormat {
    Stl,
    Obj,
    Ply,
    Off,
    ThreeMf,
    Amf,
    Gltf,
    Glb,
    ThreeDs,
    Step,
    /// IGES 5.3: solids and surfaces, tessellated by the own reader.
    Iges,
    /// Siemens NX parts: the lightweight (JT) representation they store.
    NxPart,
    /// Standalone JT visualisation files: JT 10 with its scene graph (parts
    /// and assemblies), JT 9 as NX writes it.
    Jt,
    /// SOLIDWORKS parts: the display tessellation they store.
    SwPart,
    /// SOLIDWORKS assemblies: put together from the previews of their parts.
    SwAssembly,
    /// Rhino models: the meshes they store, SubD control nets refined.
    Rhino,
    /// Inventor parts: the display tessellation they store.
    InvPart,
    /// Inventor assemblies: put together from the previews of their parts.
    InvAssembly,
    /// CATIA V5 parts: the visualisation (CGR) data they store.
    CatiaPart,
    /// CATIA V5 products: put together from the previews of their parts.
    CatiaProduct,
    /// SketchUp models: their faces triangulated, components placed.
    SketchUp,
    /// PTC Creo parts: tessellated from the B-rep they store.
    CreoPart,
    /// PTC Creo assemblies: put together from the previews of their parts.
    CreoAssembly,
    /// Autodesk Fusion designs: the display scene they store.
    FusionDesign,
    /// KiCad boards: the substrate, the footprints' 3D models placed on it
    /// (`services::assemblies`).
    KicadPcb,
    /// VRML 2.0 models (`.wrl`).
    Vrml,
    Pts,
    Xyz,
    Las,
    /// E57 scans (ASTM E2807): every scan placed by its pose.
    E57,
    /// Simulation results (see `simmesh`): legacy VTK, VTU, VTP, CalculiX FRD.
    VtkLegacy,
    Vtu,
    Vtp,
    Frd,
}

impl PreviewFormat {
    pub const ALL: [PreviewFormat; 34] = [
        PreviewFormat::Stl,
        PreviewFormat::Obj,
        PreviewFormat::Ply,
        PreviewFormat::Off,
        PreviewFormat::ThreeMf,
        PreviewFormat::Amf,
        PreviewFormat::Gltf,
        PreviewFormat::Glb,
        PreviewFormat::ThreeDs,
        PreviewFormat::Step,
        PreviewFormat::Iges,
        PreviewFormat::NxPart,
        PreviewFormat::Jt,
        PreviewFormat::SwPart,
        PreviewFormat::SwAssembly,
        PreviewFormat::Rhino,
        PreviewFormat::InvPart,
        PreviewFormat::InvAssembly,
        PreviewFormat::CatiaPart,
        PreviewFormat::CatiaProduct,
        PreviewFormat::SketchUp,
        PreviewFormat::CreoPart,
        PreviewFormat::CreoAssembly,
        PreviewFormat::FusionDesign,
        PreviewFormat::KicadPcb,
        PreviewFormat::Vrml,
        PreviewFormat::Pts,
        PreviewFormat::Xyz,
        PreviewFormat::Las,
        PreviewFormat::E57,
        PreviewFormat::VtkLegacy,
        PreviewFormat::Vtu,
        PreviewFormat::Vtp,
        PreviewFormat::Frd,
    ];

    /// Detects the format from the file name (see `cadformat`).
    pub fn of(filename: &str) -> Option<PreviewFormat> {
        crate::cadformat::detect(filename.trim(), &[]).and_then(|f| Self::of_format(f.id))
    }

    /// The preview of a stored format id (`files.format`).
    pub fn of_format(format_id: &str) -> Option<PreviewFormat> {
        Self::ALL.into_iter().find(|p| p.as_str() == format_id)
    }

    /// The `cadformat` id of the format.
    pub fn as_str(self) -> &'static str {
        match self {
            PreviewFormat::Stl => "stl",
            PreviewFormat::Obj => "obj",
            PreviewFormat::Ply => "ply",
            PreviewFormat::Off => "off",
            PreviewFormat::ThreeMf => "3mf",
            PreviewFormat::Amf => "amf",
            PreviewFormat::Gltf => "gltf",
            PreviewFormat::Glb => "glb",
            PreviewFormat::ThreeDs => "3ds",
            PreviewFormat::Step => "step",
            PreviewFormat::Iges => "iges",
            PreviewFormat::NxPart => "nx-part",
            PreviewFormat::Jt => "jt",
            PreviewFormat::SwPart => "solidworks-part",
            PreviewFormat::SwAssembly => "solidworks-assembly",
            PreviewFormat::Rhino => "rhino",
            PreviewFormat::InvPart => "inventor-part",
            PreviewFormat::InvAssembly => "inventor-assembly",
            PreviewFormat::CatiaPart => "catia-part",
            PreviewFormat::CatiaProduct => "catia-product",
            PreviewFormat::SketchUp => "sketchup",
            PreviewFormat::CreoPart => "creo-part",
            PreviewFormat::CreoAssembly => "creo-assembly",
            PreviewFormat::FusionDesign => "fusion-design",
            PreviewFormat::KicadPcb => "kicad-pcb",
            PreviewFormat::Vrml => "vrml",
            PreviewFormat::Pts => "pts",
            PreviewFormat::Xyz => "xyz",
            PreviewFormat::Las => "las",
            PreviewFormat::E57 => "e57",
            PreviewFormat::VtkLegacy => "vtk-legacy",
            PreviewFormat::Vtu => "vtk-unstructured",
            PreviewFormat::Vtp => "vtk-polydata",
            PreviewFormat::Frd => "calculix-frd",
        }
    }

    /// Simulation results: the outer surface coloured by result fields.
    pub fn is_result(self) -> bool {
        matches!(
            self,
            PreviewFormat::VtkLegacy | PreviewFormat::Vtu | PreviewFormat::Vtp | PreviewFormat::Frd
        )
    }

    /// B-rep formats are tessellated (slower) – the rest is read as is.
    pub fn is_brep(self) -> bool {
        matches!(
            self,
            PreviewFormat::Step | PreviewFormat::Iges | PreviewFormat::CreoPart
        )
    }

    /// Assemblies whose preview is put together from their parts' previews
    /// (`services::assemblies`): NX files without a lightweight
    /// representation of their own, SOLIDWORKS and Inventor assemblies,
    /// CATIA products, Creo assemblies, KiCad boards.
    pub fn may_be_assembly(self) -> bool {
        matches!(
            self,
            PreviewFormat::NxPart
                | PreviewFormat::SwAssembly
                | PreviewFormat::InvAssembly
                | PreviewFormat::CatiaProduct
                | PreviewFormat::CreoAssembly
                | PreviewFormat::KicadPcb
        )
    }

    /// The format of a stored file: by its format id, or by its name while
    /// the file is not classified yet.
    pub fn of_file(format_id: &str, filename: &str) -> Option<PreviewFormat> {
        Self::of_format(format_id).or_else(|| Self::of(filename))
    }

    /// How a file of this format is exported as STL; `None` for assemblies
    /// (no part of their own), point clouds and simulation results.
    pub fn stl_source(self) -> Option<StlSource> {
        match self {
            PreviewFormat::Step => Some(StlSource::Tessellated),
            PreviewFormat::SwAssembly
            | PreviewFormat::InvAssembly
            | PreviewFormat::CatiaProduct
            | PreviewFormat::CreoAssembly
            | PreviewFormat::KicadPcb => None,
            _ if self.is_point_cloud() || self.is_result() => None,
            _ => Some(StlSource::Preview),
        }
    }

    /// Whether the server reads an exact solid beside the preview mesh
    /// (`mesh::inventor_step`).
    pub fn has_exact_solid(self) -> bool {
        self == PreviewFormat::InvPart
    }

    pub fn is_point_cloud(self) -> bool {
        matches!(
            self,
            PreviewFormat::Pts | PreviewFormat::Xyz | PreviewFormat::Las | PreviewFormat::E57
        )
    }

    /// Time limit of one conversion.
    pub fn time_limit(self) -> Duration {
        if self.is_brep() {
            Duration::from_secs(180)
        } else if self.is_result() {
            // large volume meshes: boundary extraction and decompression
            Duration::from_secs(120)
        } else {
            Duration::from_secs(60)
        }
    }
}

/// Where the triangles of an STL export come from ([`PreviewFormat::stl_source`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StlSource {
    /// Tessellated anew from the exact geometry, with a chosen deviation.
    Tessellated,
    /// The triangles of the 3D preview: those the file stores. A deviation
    /// does not apply to them.
    Preview,
}

/// How an STL file is made ([`run_stl_job`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StlSettings {
    /// Chord deviation in millimetres, for a STEP part; `None` writes the
    /// mesh as it is read.
    pub deviation_mm: Option<f64>,
    /// Millimetres per length unit of the file; `None`: as a STEP file says,
    /// otherwise millimetres.
    pub unit_mm: Option<f64>,
}

/// STL or STEP files kept per blob: every deviation and every product name is
/// a file of its own, and who exports chooses it.
const EXPORTS_KEPT: usize = 4;

/// What the preview process makes from the exact solid of an Inventor part
/// ([`run_exact_job`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExactJob {
    /// The part as a STEP file with this product name.
    Step { output: PathBuf, product: String },
    /// The exact surfaces under the preview mesh ([`crate::mesh::Surfaces`]
    /// as JSON).
    Surfaces { output: PathBuf },
}

impl ExactJob {
    /// The file the job writes.
    pub fn output(&self) -> &Path {
        match self {
            ExactJob::Step { output, .. } | ExactJob::Surfaces { output } => output,
        }
    }
}

/// Converts the file at `input` (tests and tools).
pub fn convert_file(format: PreviewFormat, input: &Path) -> anyhow::Result<Vec<u8>> {
    Ok(convert(format, input)?.encode())
}

/// Reads the file at `input` as a preview mesh.
pub fn convert(format: PreviewFormat, input: &Path) -> anyhow::Result<crate::mesh::Mesh> {
    convert_within(format, input, PreviewLimits::default().max_bytes(format))
}

/// Like [`convert`]; a file above `max_bytes` is refused before it is opened.
pub fn convert_within(
    format: PreviewFormat,
    input: &Path,
    max_bytes: u64,
) -> anyhow::Result<crate::mesh::Mesh> {
    check_size(input, max_bytes)?;
    let data = std::fs::read(input)?;
    crate::mesh::read(format.as_str(), &data)
}

/// Start of the `--format` of `teamcraft preview-mesh` for an Inventor part in
/// another model state than the one saved last; the storage of that state
/// follows.
const INVENTOR_STATE: &str = "inventor-part@";

/// `--format` of `teamcraft preview-mesh` for an already converted preview
/// mesh (only its shape signature is computed).
pub const CACHED_MESH: &str = "tcm";

/// Prepares the preview process for a file it must not trust: refuses an
/// input above the size limit, creates the files [`run_job`] will write and
/// gives up everything else ([`crate::sandbox::confine`]). A failed job
/// leaves the empty files behind – the sandbox cannot remove them; the server
/// does ([`Previews`]). Returns what [`crate::sandbox::confine`] put in
/// force, so the child can report a layer that failed to apply
/// ([`crate::sandbox::warn_unconfined`]).
pub fn confine_job(
    input: &Path,
    outputs: &[&Path],
    max_input_bytes: u64,
) -> anyhow::Result<crate::sandbox::Confined> {
    check_size(input, max_input_bytes)?;
    for path in outputs {
        std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)?;
    }
    Ok(crate::sandbox::confine(&[input], outputs))
}

/// One job of the preview process (`teamcraft preview-mesh`): converts
/// `input` into the preview mesh at `output` and/or writes the shape
/// signature (a [`shape::Outcome`] as JSON) to `signature`. With
/// [`CACHED_MESH`] as format, `input` is a cached preview mesh. A failed
/// signature does not fail the conversion – the outcome records why. The
/// mass properties (a [`massprops::Outcome`] as JSON) go to `mass` the same
/// way. Returns the mesh (the CLI prints its size).
pub fn run_job(
    format: &str,
    input: &Path,
    output: Option<&Path>,
    signature: Option<&Path>,
    mass: Option<&Path>,
    max_input_bytes: u64,
) -> anyhow::Result<crate::mesh::Mesh> {
    let mesh = if format == CACHED_MESH {
        check_size(input, max_input_bytes)?;
        let mesh = crate::mesh::Mesh::decode(&std::fs::read(input)?)?;
        mesh.check()?;
        mesh
    } else if let Some(document) = format.strip_prefix(INVENTOR_STATE) {
        check_size(input, max_input_bytes)?;
        crate::mesh::read_inventor_state(document, &std::fs::read(input)?)?
    } else {
        let format = PreviewFormat::of_format(format)
            .ok_or_else(|| anyhow::anyhow!("no 3D preview for the format '{format}'"))?;
        convert_within(format, input, max_input_bytes)?
    };
    if let Some(output) = output {
        std::fs::write(output, mesh.encode())?;
    }
    if let Some(path) = signature {
        std::fs::write(path, serde_json::to_vec(&signature_outcome(&mesh))?)?;
    }
    if let Some(path) = mass {
        std::fs::write(path, serde_json::to_vec(&mass_outcome(&mesh))?)?;
    }
    Ok(mesh)
}

/// One STL export of the preview process (`teamcraft preview-mesh --stl`):
/// writes the part at `input` to `output` as binary STL in millimetres. With
/// a deviation `input` is a STEP part, tessellated anew; without one it is
/// read like for the preview ([`CACHED_MESH`]: a cached preview mesh).
/// Returns the mesh (the CLI prints its size).
pub fn run_stl_job(
    format: &str,
    input: &Path,
    output: &Path,
    settings: StlSettings,
    max_input_bytes: u64,
) -> anyhow::Result<crate::mesh::Mesh> {
    use std::io::Write;
    let (mesh, unit_mm) = match settings.deviation_mm {
        Some(deviation_mm) => {
            if format != PreviewFormat::Step.as_str() {
                anyhow::bail!("a deviation applies to STEP files, not to the format '{format}'");
            }
            check_size(input, max_input_bytes)?;
            let data = std::fs::read(input)?;
            let (mesh, unit_mm) =
                crate::mesh::read_step_part(&data, deviation_mm, settings.unit_mm)?;
            mesh.check()?;
            (mesh, unit_mm)
        }
        None => (
            run_job(format, input, None, None, None, max_input_bytes)?,
            settings.unit_mm.unwrap_or(1.0),
        ),
    };
    if mesh.is_point_cloud() {
        anyhow::bail!("The file has no triangles for an STL file.");
    }
    let mut out = std::io::BufWriter::new(std::fs::File::create(output)?);
    crate::mesh::write_stl(&mesh, unit_mm, &mut out)?;
    out.flush()?;
    Ok(mesh)
}

/// One job on the exact solid of the Inventor part at `input` (`teamcraft
/// preview-mesh --step` and `--surfaces`). `format` names the part and its model state like
/// for [`run_job`]. The solid is compared with the preview mesh of the same
/// document; where they differ, the error says so.
pub fn run_exact_job(
    format: &str,
    input: &Path,
    job: &ExactJob,
    max_input_bytes: u64,
) -> anyhow::Result<()> {
    let document = if format == PreviewFormat::InvPart.as_str() {
        ""
    } else {
        format
            .strip_prefix(INVENTOR_STATE)
            .ok_or_else(|| anyhow::anyhow!("no exact solid is read from the format '{format}'"))?
    };
    check_size(input, max_input_bytes)?;
    let data = std::fs::read(input)?;
    match job {
        ExactJob::Step { output, product } => {
            std::fs::write(
                output,
                crate::mesh::inventor_step(document, &data, product)?,
            )?;
        }
        ExactJob::Surfaces { output } => {
            let surfaces = crate::mesh::inventor_surfaces(document, &data)?;
            std::fs::write(output, serde_json::to_vec(&surfaces)?)?;
        }
    }
    Ok(())
}

/// The mass properties of a preview mesh (per unit density, model units),
/// or why there are none.
fn mass_outcome(mesh: &crate::mesh::Mesh) -> massprops::Outcome {
    let computed =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| massprops::compute(mesh)));
    match computed {
        Ok(Ok(g)) => massprops::Outcome::Geometry(g),
        Ok(Err(e)) => massprops::Outcome::Error(e.to_string()),
        Err(_) => massprops::Outcome::Error("The mass properties could not be computed.".into()),
    }
}

/// The shape signature of a preview mesh, or why there is none.
fn signature_outcome(mesh: &crate::mesh::Mesh) -> shape::Outcome {
    // A partial STEP preview (faces the kernel could not tessellate are
    // missing) gets no signature: area, volume and the D2 distribution of
    // a model with holes would compare it wrongly – a part with half its
    // faces missing would look like a different, open part. The preview
    // itself is still shown; the part is left out of the similar part
    // search (also as a candidate) with this reason instead of a misleading
    // score. When a later kernel shows every face, `CACHE_VERSION` and
    // `shape::VERSION` are bumped and the signature is computed then.
    if let Some((shown, total)) = mesh.faces {
        return shape::Outcome::Error(format!(
            "The 3D preview shows only {shown} of {total} faces, so the shape cannot be compared."
        ));
    }
    // a bug in the signature must never cost the preview itself
    let computed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| shape::compute(mesh)));
    match computed {
        Ok(Ok(s)) => shape::Outcome::Signature(s),
        Ok(Err(e)) => shape::Outcome::Error(e.to_string()),
        Err(_) => shape::Outcome::Error("The shape signature could not be computed.".into()),
    }
}

/// The `teamcraft` binary that runs isolated jobs (`preview-mesh`,
/// `text-extract`); `None` in tests and other binaries, which run them
/// in-process. The desktop downloads *with local server* ship the same
/// binary as `teamcraft-server` ([`crate::localserver::SIDECAR_NAME`]): next
/// to the app's own `TeamCraft` executable, `teamcraft` would be the same
/// file name on Windows and macOS.
pub fn worker_exe() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .filter(|exe| is_worker_name(exe))
}

fn is_worker_name(exe: &Path) -> bool {
    exe.file_stem()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s == "teamcraft" || s == crate::localserver::SIDECAR_NAME)
}

/// One-at-a-time turns per key ([`Previews::render`]): who asks for a key
/// that is being worked on waits for that work instead of repeating it.
#[derive(Clone, Default)]
struct Turns(Arc<Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>>);

impl Turns {
    fn place(&self, key: &str) -> Place {
        let lock = self
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(key.to_string())
            .or_default()
            .clone();
        Place {
            turns: self.clone(),
            key: key.to_string(),
            lock: Some(lock),
        }
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).len()
    }
}

/// A place in the line of a key. The key is forgotten when the last place
/// in its line is given up – also by a request that went away while waiting.
struct Place {
    turns: Turns,
    key: String,
    lock: Option<Arc<tokio::sync::Mutex<()>>>,
}

impl Place {
    /// Waits until it is this place's turn.
    async fn turn(&self) -> Option<tokio::sync::OwnedMutexGuard<()>> {
        match &self.lock {
            Some(lock) => Some(lock.clone().lock_owned().await),
            None => None,
        }
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut line = self.turns.0.lock().unwrap_or_else(|e| e.into_inner());
        drop(self.lock.take());
        // only the map holds the lock now: nobody works on or waits for the key
        if line
            .get(&self.key)
            .is_some_and(|lock| Arc::strong_count(lock) == 1)
        {
            line.remove(&self.key);
        }
    }
}

/// What a render holds while it works, given back in this order: the slot,
/// the turn, then the place in the line (which may forget the key only
/// after the turn is over).
struct Rendering {
    _slot: OwnedSemaphorePermit,
    _turn: Option<tokio::sync::OwnedMutexGuard<()>>,
    _place: Place,
}

/// Cached, isolated conversions (one per server, part of `AppState`).
pub struct Previews {
    dir: PathBuf,
    /// The `teamcraft` binary for isolated conversions; `None` = in-process.
    worker: Option<PathBuf>,
    slots: Semaphore,
    /// Conversions waiting for one of the slots (for `GET /metrics`).
    waiting: AtomicUsize,
    limits: PreviewLimits,
    running: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    /// The slots of [`Previews::render`].
    renders: Arc<Semaphore>,
    /// Assembly plans at the same time.
    plans: PlanSlots,
    /// One render per cache entry at a time.
    turns: Turns,
    /// STL exports at the same time: half of the slots, so that the previews
    /// go on beside long exports.
    exports: Semaphore,
}

impl Previews {
    pub fn new(vault: &Vault, limits: PreviewLimits) -> Previews {
        // Only the real server binary understands `preview-mesh`; test
        // binaries convert in-process.
        let worker = worker_exe();
        // never no slot (every preview would wait for good), never more than
        // the variable allows
        let limits = PreviewLimits {
            parallel: limits.parallel.clamp(1, MAX_PARALLEL),
            ..limits
        };
        Previews {
            dir: vault.root().join("previews"),
            worker,
            slots: Semaphore::new(limits.parallel),
            waiting: AtomicUsize::new(0),
            limits,
            running: Mutex::new(HashMap::new()),
            renders: Arc::new(Semaphore::new(MAX_RENDERS)),
            plans: PlanSlots::new(MAX_PLANS),
            turns: Turns::default(),
            exports: Semaphore::new((limits.parallel / 2).max(1)),
        }
    }

    /// Runs CPU-bound `work` on a derived cache entry – drawing a thumbnail,
    /// composing an assembly preview – off the async runtime: at most
    /// [`MAX_RENDERS`] at a time and one at a time per `key` (the path of
    /// the entry). `work` must look in the cache before it does anything, so
    /// requests that waited for the same `key` answer from what the first
    /// one stored instead of doing it again. A request that only reads the
    /// cache does not come here and never waits for a slot.
    ///
    /// The slot and the turn stay taken until `work` returns, also when the
    /// request that started it is gone: a blocking thread cannot be stopped,
    /// and its work is still running.
    pub async fn render<T, F>(&self, key: &str, work: F) -> AppResult<T>
    where
        T: Send + 'static,
        F: FnOnce() -> T + Send + 'static,
    {
        let place = self.turns.place(key);
        let turn = place.turn().await;
        let slot = self
            .renders
            .clone()
            .acquire_owned()
            .await
            .map_err(|e| AppError::Other(anyhow::anyhow!("render queue closed: {e}")))?;
        let held = Rendering {
            _slot: slot,
            _turn: turn,
            _place: place,
        };
        tokio::task::spawn_blocking(move || {
            let _held = held;
            work()
        })
        .await
        .map_err(|e| AppError::Other(anyhow::anyhow!("render task failed: {e}")))
    }

    /// Waits for a slot for planning an assembly preview; a waiting request
    /// waits, it is not refused. `background`: nobody is looking at a viewer
    /// that waits for this plan.
    pub async fn plan_slot(&self, background: bool) -> AppResult<PlanSlot> {
        self.plans.take(background).await
    }

    /// The cache directory (`<vault>/previews`), also of the thumbnails.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Conversions that run at the same time ([`PreviewLimits::parallel`]).
    pub fn parallel(&self) -> usize {
        self.limits.parallel
    }

    /// The preview queue: conversions running now and conversions waiting
    /// for a free slot (at most [`Previews::parallel`] run at a time).
    pub fn queue(&self) -> (usize, usize) {
        let running = self
            .limits
            .parallel
            .saturating_sub(self.slots.available_permits());
        (running, self.waiting.load(Ordering::Relaxed))
    }

    /// Waits for a conversion slot; counted in [`Previews::queue`] while
    /// waiting, also when the waiting request is dropped.
    async fn slot(&self) -> AppResult<SemaphorePermit<'_>> {
        struct Waiting<'a>(&'a AtomicUsize);
        impl Drop for Waiting<'_> {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::Relaxed);
            }
        }
        self.waiting.fetch_add(1, Ordering::Relaxed);
        let _waiting = Waiting(&self.waiting);
        self.slots
            .acquire()
            .await
            .map_err(|e| AppError::Other(anyhow::anyhow!("preview queue closed: {e}")))
    }

    fn paths(&self, sha256: &str) -> AppResult<(PathBuf, PathBuf)> {
        if sha256.len() != 64 || !sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(AppError::BadRequest("Invalid content hash.".into()));
        }
        let base = self.dir.join(&sha256[..2]);
        Ok((
            base.join(format!("{sha256}.v{CACHE_VERSION}.tcm")),
            base.join(format!("{sha256}.v{CACHE_VERSION}.err")),
        ))
    }

    /// Where the composed preview of an assembly is cached: next to the
    /// blob's own preview, named by the components it was built from
    /// (`key`, hex), so a changed component gives a new file.
    pub fn assembly_path(&self, sha256: &str, key: &str) -> AppResult<PathBuf> {
        if key.is_empty() || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(AppError::BadRequest("Invalid assembly key.".into()));
        }
        let (mesh, _) = self.paths(sha256)?;
        Ok(mesh.with_file_name(format!("{sha256}.asm-{key}.v{CACHE_VERSION}.tcm")))
    }

    /// The cached shape signature (or the reason why there is none).
    fn signature_path(&self, sha256: &str) -> AppResult<PathBuf> {
        let (mesh, _) = self.paths(sha256)?;
        Ok(mesh.with_extension(format!("s{}.json", shape::VERSION)))
    }

    /// The cached mass properties (or the reason why there are none).
    fn mass_path(&self, sha256: &str) -> AppResult<PathBuf> {
        let (mesh, _) = self.paths(sha256)?;
        Ok(mesh.with_extension(format!("m{}.json", massprops::VERSION)))
    }

    /// The mass properties of a blob per unit density in model units (see
    /// `massprops`): from the cache, or computed from the cached preview
    /// mesh in the isolated preview process (converting the file first if
    /// needed). Failures are cached like failed previews.
    pub async fn mass_geometry(
        &self,
        vault: &Vault,
        sha256: &str,
        format: PreviewFormat,
    ) -> AppResult<massprops::Geometry> {
        if format.is_point_cloud() || format.is_result() {
            return Err(AppError::BadRequest(
                "Point clouds and result files have no volume.".into(),
            ));
        }
        let path = self.mass_path(sha256)?;
        if let Some(found) = read_mass(&path).await {
            return found;
        }
        let mesh_path = self.mesh(vault, sha256, format).await?;
        self.exclusive(format!("{sha256}.mass"), async {
            if let Some(found) = read_mass(&path).await {
                return found;
            }
            let _slot = self.slot().await?;
            let dir = path.parent().unwrap_or(&self.dir);
            let tmp = dir.join(format!(
                "{sha256}.{}.mass.tmp",
                uuid::Uuid::new_v4().simple()
            ));
            let job = Job {
                format: CACHED_MESH.into(),
                input: mesh_path.clone(),
                output: None,
                signature: None,
                mass: Some(tmp.clone()),
                stl: None,
                exact: None,
                time_limit: Duration::from_secs(60),
                max_input_bytes: u64::MAX,
                memory_bytes: self.limits.max_memory_bytes,
            };
            let outcome = match &self.worker {
                Some(exe) => run_worker(exe, &job).await,
                None => run_in_process(&job).await,
            };
            match outcome {
                Ok(()) => {
                    tokio::fs::rename(&tmp, &path).await.map_err(|e| {
                        AppError::Other(anyhow::anyhow!("cannot store the mass properties: {e}"))
                    })?;
                }
                Err(message) => {
                    let _ = tokio::fs::remove_file(&tmp).await;
                    let failed = serde_json::to_vec(&massprops::Outcome::Error(message.clone()))
                        .unwrap_or_default();
                    let _ = tokio::fs::write(&path, failed).await;
                    return Err(AppError::BadRequest(message));
                }
            }
            read_mass(&path).await.unwrap_or_else(|| {
                Err(AppError::Other(anyhow::anyhow!(
                    "the mass properties could not be read back"
                )))
            })
        })
        .await
    }

    /// The cached STL export of a blob and the reason why there is none.
    fn stl_paths(&self, sha256: &str, key: &str) -> AppResult<(PathBuf, PathBuf)> {
        let (mesh, _) = self.paths(sha256)?;
        let name =
            |ext: &str| mesh.with_file_name(format!("{sha256}.stl-{key}.v{CACHE_VERSION}.{ext}"));
        Ok((name("stl"), name("err")))
    }

    /// The STL file of a single part in millimetres (`services::stl_export`):
    /// from the cache, or made in the isolated preview process – a STEP part
    /// from the file with the chord deviation `deviation_um` (micrometres),
    /// the others from their preview mesh, to which no deviation applies.
    /// `unit_mm`: millimetres per unit of the file, `None` = as the STEP file
    /// says. Failures are cached like failed previews.
    pub async fn stl(
        &self,
        vault: &Vault,
        sha256: &str,
        format: PreviewFormat,
        deviation_um: u32,
        unit_mm: Option<f64>,
    ) -> AppResult<PathBuf> {
        let Some(source) = format.stl_source() else {
            return Err(AppError::BadRequest(
                "Only single parts with a 3D preview are exported as STL.".into(),
            ));
        };
        let tessellated = source == StlSource::Tessellated;
        let deviation_um = tessellated.then_some(deviation_um);
        let key = stl_key(deviation_um, unit_mm);
        let (path, err_path) = self.stl_paths(sha256, &key)?;
        // the file itself, or its preview mesh (converted first if needed)
        let input = if tessellated {
            self.check_size(vault, sha256, format, &err_path).await?;
            vault.object_path(sha256)?
        } else {
            self.mesh(vault, sha256, format).await?
        };
        let settings = StlSettings {
            deviation_mm: deviation_um.map(|um| f64::from(um) / 1000.0),
            unit_mm,
        };
        let export = Export {
            name: format!("stl-{key}"),
            path,
            err_path,
            what: "STL",
            failure: stl_failure,
        };
        self.export(vault, sha256, export, |tmp| Job {
            format: if tessellated {
                format.as_str().into()
            } else {
                CACHED_MESH.into()
            },
            input,
            output: None,
            signature: None,
            mass: None,
            stl: Some((tmp, settings)),
            exact: None,
            time_limit: format.time_limit(),
            max_input_bytes: if tessellated {
                self.limits.max_bytes(format)
            } else {
                u64::MAX
            },
            memory_bytes: self.limits.max_memory_bytes,
        })
        .await
    }

    /// What is cached from the exact solid of a blob under `name`
    /// (`<kind>-<key>`), and the reason why there is none.
    fn exact_paths(&self, sha256: &str, name: &str, ext: &str) -> AppResult<(PathBuf, PathBuf)> {
        let (mesh, _) = self.paths(sha256)?;
        let version = exact_version();
        let file = |ext: &str| mesh.with_file_name(format!("{sha256}.{name}.{version}.{ext}"));
        Ok((file(ext), file("err")))
    }

    /// The STEP file of an Inventor part (`services::step_export`): from the
    /// cache, or made from the exact solid in the isolated preview process.
    /// `product`: the name of the part in the file. Failures are cached like
    /// failed previews, under a name of their own: they say nothing about the
    /// preview.
    pub async fn step(
        &self,
        vault: &Vault,
        sha256: &str,
        format: PreviewFormat,
        product: &str,
    ) -> AppResult<PathBuf> {
        if !format.has_exact_solid() {
            return Err(AppError::BadRequest(
                "Only Inventor parts (.ipt) are exported as STEP.".into(),
            ));
        }
        let key: String = <sha2::Sha256 as sha2::Digest>::digest(product)
            .iter()
            .take(6)
            .map(|b| format!("{b:02x}"))
            .collect();
        let name = format!("step-{key}");
        let (path, err_path) = self.exact_paths(sha256, &name, "step")?;
        let export = Export {
            name,
            path,
            err_path,
            what: "STEP",
            failure: step_failure,
        };
        let product = product.to_string();
        self.exact(vault, sha256, format, "", export, |output| ExactJob::Step {
            output,
            product,
        })
        .await
    }

    /// The exact surfaces under the preview mesh of an Inventor part
    /// ([`crate::mesh::Surfaces`] as JSON), made and cached like
    /// [`Self::step`]. `document`: "" for the shape last saved, else the
    /// storage of a model state ([`Self::inventor_state_mesh`]).
    pub async fn surfaces(
        &self,
        vault: &Vault,
        sha256: &str,
        format: PreviewFormat,
        document: &str,
    ) -> AppResult<PathBuf> {
        if !format.has_exact_solid() {
            return Err(AppError::BadRequest(
                "Only Inventor parts (.ipt) have exact dimensions.".into(),
            ));
        }
        let name = match document {
            "" => "surfaces-all".to_string(),
            _ => format!("surfaces-{}", state_name(document)),
        };
        let (path, err_path) = self.exact_paths(sha256, &name, "json")?;
        let export = Export {
            name,
            path,
            err_path,
            what: "surfaces",
            failure: surfaces_failure,
        };
        self.exact(vault, sha256, format, document, export, |output| {
            ExactJob::Surfaces { output }
        })
        .await
    }

    /// An export made from the exact solid of a part, in the shape of
    /// `document` ([`Self::surfaces`]).
    async fn exact(
        &self,
        vault: &Vault,
        sha256: &str,
        format: PreviewFormat,
        document: &str,
        export: Export,
        job: impl FnOnce(PathBuf) -> ExactJob,
    ) -> AppResult<PathBuf> {
        self.check_isolated()?;
        self.check_size(vault, sha256, format, &export.err_path)
            .await?;
        let input = vault.object_path(sha256)?;
        let shape = match document {
            "" => format.as_str().into(),
            _ => format!("{INVENTOR_STATE}{document}").into(),
        };
        self.export(vault, sha256, export, |output| Job {
            format: shape,
            input,
            output: None,
            signature: None,
            mass: None,
            stl: None,
            exact: Some(job(output)),
            time_limit: format.time_limit(),
            max_input_bytes: self.limits.max_bytes(format),
            memory_bytes: self.limits.max_memory_bytes,
        })
        .await
    }

    /// The reader of the exact solid can panic or run away on a damaged file
    /// (`mesh::inventor_step`): without the isolated process it runs in
    /// developer builds and tests only.
    fn check_isolated(&self) -> AppResult<()> {
        if self.worker.is_some() || cfg!(debug_assertions) {
            return Ok(());
        }
        Err(AppError::BadRequest(
            "The exact solid is read in a process of its own only, and this server cannot start \
             one (its program is not called teamcraft)."
                .into(),
        ))
    }

    /// An export from the cache, or made by the job that `job` describes for
    /// a temporary output. The newest [`EXPORTS_KEPT`] of a blob and kind are
    /// kept.
    async fn export(
        &self,
        vault: &Vault,
        sha256: &str,
        export: Export,
        job: impl FnOnce(PathBuf) -> Job,
    ) -> AppResult<PathBuf> {
        let Export {
            name,
            path,
            err_path,
            what,
            failure,
        } = export;
        if let Some(found) = cached(&path, &err_path).await? {
            return Ok(found);
        }
        if !vault.exists(sha256).await {
            return Err(AppError::not_found(
                "The file content is missing in the vault.",
            ));
        }
        let dir = path.parent().unwrap_or(&self.dir).to_path_buf();
        tokio::fs::create_dir_all(&dir).await.map_err(|e| {
            AppError::Other(anyhow::anyhow!("cannot create {}: {e}", dir.display()))
        })?;
        self.exclusive(format!("{sha256}.{name}"), async {
            if let Some(found) = cached(&path, &err_path).await? {
                return Ok(found);
            }
            let _export = self
                .exports
                .acquire()
                .await
                .map_err(|e| AppError::Other(anyhow::anyhow!("export queue closed: {e}")))?;
            let _slot = self.slot().await?;
            let tmp = dir.join(format!(
                "{sha256}.{}.export.tmp",
                uuid::Uuid::new_v4().simple()
            ));
            let job = job(tmp.clone());
            let outcome = match &self.worker {
                Some(exe) => run_worker(exe, &job).await,
                None => run_in_process(&job).await,
            };
            match outcome {
                Ok(()) => {
                    tokio::fs::rename(&tmp, &path).await.map_err(|e| {
                        AppError::Other(anyhow::anyhow!("cannot store the {what} file: {e}"))
                    })?;
                    trim_exports(&dir, sha256, &path).await;
                    Ok(path.clone())
                }
                Err(message) => {
                    let _ = tokio::fs::remove_file(&tmp).await;
                    let message = failure(message);
                    let _ = tokio::fs::write(&err_path, &message).await;
                    trim_exports(&dir, sha256, &err_path).await;
                    Err(AppError::BadRequest(message))
                }
            }
        })
        .await
    }

    /// Whether the preview mesh of a blob is already cached.
    pub async fn has_mesh(&self, sha256: &str) -> bool {
        match self.paths(sha256) {
            Ok((mesh, _)) => tokio::fs::metadata(mesh).await.is_ok(),
            Err(_) => false,
        }
    }

    /// Whether the conversion of a blob is behind us: its preview mesh or
    /// the reason why there is none is cached.
    pub async fn is_converted(&self, sha256: &str) -> bool {
        match self.paths(sha256) {
            Ok((mesh, err)) => {
                tokio::fs::metadata(mesh).await.is_ok() || tokio::fs::metadata(err).await.is_ok()
            }
            Err(_) => false,
        }
    }

    /// One conversion or signature per key at a time, however many wait.
    async fn exclusive<T, F>(&self, key: String, job: F) -> T
    where
        F: std::future::Future<Output = T>,
    {
        let lock = {
            let mut running = self.running.lock().unwrap_or_else(|e| e.into_inner());
            running.entry(key.clone()).or_default().clone()
        };
        let guard = lock.lock().await;
        let result = job.await;
        drop(guard);
        let mut running = self.running.lock().unwrap_or_else(|e| e.into_inner());
        // only the last waiter removes the entry
        if running.get(&key).is_some_and(|l| Arc::strong_count(l) <= 2) {
            running.remove(&key);
        }
        result
    }

    /// The shape signature of a blob (see `shape`): from the cache, written
    /// by the conversion, or computed from the cached preview mesh in the
    /// isolated preview process. Failures are cached like failed previews.
    pub async fn signature(
        &self,
        vault: &Vault,
        sha256: &str,
        format: PreviewFormat,
    ) -> AppResult<shape::Signature> {
        if format.is_point_cloud() {
            return Err(AppError::BadRequest(
                "Point clouds have no shape signature.".into(),
            ));
        }
        let sig_path = self.signature_path(sha256)?;
        if let Some(found) = read_signature(&sig_path).await {
            return found;
        }
        let mesh_path = self.mesh(vault, sha256, format).await?;
        self.exclusive(format!("{sha256}.signature"), async {
            if let Some(found) = read_signature(&sig_path).await {
                return found;
            }
            let _slot = self.slot().await?;
            let dir = sig_path.parent().unwrap_or(&self.dir);
            let tmp = dir.join(format!(
                "{sha256}.{}.sig.tmp",
                uuid::Uuid::new_v4().simple()
            ));
            let job = Job {
                format: CACHED_MESH.into(),
                input: mesh_path.clone(),
                output: None,
                signature: Some(tmp.clone()),
                mass: None,
                stl: None,
                exact: None,
                time_limit: Duration::from_secs(60),
                max_input_bytes: u64::MAX,
                memory_bytes: self.limits.max_memory_bytes,
            };
            let outcome = match &self.worker {
                Some(exe) => run_worker(exe, &job).await,
                None => run_in_process(&job).await,
            };
            match outcome {
                Ok(()) => {
                    tokio::fs::rename(&tmp, &sig_path).await.map_err(|e| {
                        AppError::Other(anyhow::anyhow!("cannot store the shape signature: {e}"))
                    })?;
                }
                Err(message) => {
                    let _ = tokio::fs::remove_file(&tmp).await;
                    let failed = serde_json::to_vec(&shape::Outcome::Error(message.clone()))
                        .unwrap_or_default();
                    let _ = tokio::fs::write(&sig_path, failed).await;
                    return Err(AppError::BadRequest(message));
                }
            }
            read_signature(&sig_path).await.unwrap_or_else(|| {
                Err(AppError::Other(anyhow::anyhow!(
                    "the shape signature could not be read back"
                )))
            })
        })
        .await
    }

    /// The cached mesh of a blob, converting it first if necessary.
    pub async fn mesh(
        &self,
        vault: &Vault,
        sha256: &str,
        format: PreviewFormat,
    ) -> AppResult<PathBuf> {
        let (mesh_path, err_path) = self.paths(sha256)?;
        self.check_size(vault, sha256, format, &err_path).await?;
        if let Some(found) = cached(&mesh_path, &err_path).await? {
            return Ok(found);
        }
        // one conversion per blob, however many viewers wait for it
        let lock = {
            let mut running = self.running.lock().unwrap_or_else(|e| e.into_inner());
            running.entry(sha256.to_string()).or_default().clone()
        };
        let guard = lock.lock().await;
        let result = match cached(&mesh_path, &err_path).await {
            Ok(Some(found)) => Ok(found),
            Err(e) => Err(e),
            Ok(None) => self
                .convert(vault, sha256, format, &mesh_path, &err_path)
                .await
                .map(|_| mesh_path.clone()),
        };
        drop(guard);
        self.running
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(sha256);
        result
    }

    /// The preview mesh of an Inventor part in the model state whose storage
    /// is `document`; `None` when that shape cannot be read. Cached like the
    /// composed assemblies, under a name of its own; an empty file there
    /// remembers that there is none.
    pub async fn inventor_state_mesh(
        &self,
        vault: &Vault,
        sha256: &str,
        document: &str,
    ) -> AppResult<Option<PathBuf>> {
        let format = PreviewFormat::InvPart;
        let name = state_name(document);
        let path = self.assembly_path(sha256, &name)?;
        let (_, err_path) = self.paths(sha256)?;
        self.check_size(vault, sha256, format, &err_path).await?;
        self.exclusive(format!("{sha256}.{name}"), async {
            if let Ok(found) = tokio::fs::metadata(&path).await {
                return Ok((found.len() > 0).then(|| path.clone()));
            }
            let input = vault.object_path(sha256)?;
            let dir = path.parent().unwrap_or(&self.dir);
            tokio::fs::create_dir_all(dir).await.map_err(|e| {
                AppError::Other(anyhow::anyhow!("cannot create {}: {e}", dir.display()))
            })?;
            let _slot = self.slot().await?;
            let tmp = dir.join(format!("{sha256}.{}.tmp", uuid::Uuid::new_v4().simple()));
            let job = Job {
                format: format!("{INVENTOR_STATE}{document}").into(),
                input,
                output: Some(tmp.clone()),
                signature: None,
                mass: None,
                stl: None,
                exact: None,
                time_limit: format.time_limit(),
                max_input_bytes: self.limits.max_bytes(format),
                memory_bytes: self.limits.max_memory_bytes,
            };
            let outcome = match &self.worker {
                Some(exe) => run_worker(exe, &job).await,
                None => run_in_process(&job).await,
            };
            let made = outcome.is_ok();
            if let Err(message) = outcome {
                let _ = tokio::fs::remove_file(&tmp).await;
                tracing::info!(sha256, document, %message, "no preview of the model state");
                let _ = tokio::fs::write(&tmp, []).await;
            }
            tokio::fs::rename(&tmp, &path)
                .await
                .map_err(|e| AppError::Other(anyhow::anyhow!("cannot store the preview: {e}")))?;
            Ok(made.then(|| path.clone()))
        })
        .await
    }

    /// A file above the size cap of its kind is refused before anything opens
    /// it; the refusal is cached like a failed conversion. The cap is checked
    /// on every call (one `stat`), so raising it takes effect at once.
    async fn check_size(
        &self,
        vault: &Vault,
        sha256: &str,
        format: PreviewFormat,
        err_path: &Path,
    ) -> AppResult<()> {
        let Ok(size) = tokio::fs::metadata(vault.object_path(sha256)?)
            .await
            .map(|m| m.len())
        else {
            return Ok(());
        };
        let limit = self.limits.max_bytes(format);
        if size > limit {
            let message = too_large_message(size, limit);
            if let Some(dir) = err_path.parent() {
                let _ = tokio::fs::create_dir_all(dir).await;
            }
            let _ = tokio::fs::write(err_path, &message).await;
            return Err(AppError::BadRequest(message));
        }
        // a refusal from before the cap was raised
        if let Ok(old) = tokio::fs::read_to_string(err_path).await {
            if old.starts_with(TOO_LARGE) {
                let _ = tokio::fs::remove_file(err_path).await;
            }
        }
        Ok(())
    }

    /// Starts the conversion in the background (after an upload), so the
    /// first viewer does not have to wait.
    pub fn warm(self: &Arc<Self>, vault: &Vault, sha256: &str, format: PreviewFormat) {
        let previews = self.clone();
        let vault = vault.clone();
        let sha256 = sha256.to_string();
        tokio::spawn(async move {
            if let Err(e) = previews.mesh(&vault, &sha256, format).await {
                tracing::debug!(sha256, error = %e.public_message(), "preview not generated");
            }
        });
    }

    async fn convert(
        &self,
        vault: &Vault,
        sha256: &str,
        format: PreviewFormat,
        mesh_path: &Path,
        err_path: &Path,
    ) -> AppResult<()> {
        let input = vault.object_path(sha256)?;
        if !vault.exists(sha256).await {
            return Err(AppError::not_found(
                "The file content is missing in the vault.",
            ));
        }
        let dir = mesh_path.parent().unwrap_or(&self.dir).to_path_buf();
        tokio::fs::create_dir_all(&dir).await.map_err(|e| {
            AppError::Other(anyhow::anyhow!("cannot create {}: {e}", dir.display()))
        })?;
        let _slot = self.slot().await?;
        let tmp = dir.join(format!("{sha256}.{}.tmp", uuid::Uuid::new_v4().simple()));
        // the shape signature comes with the conversion, from the same mesh
        let sig_tmp = tmp.with_extension("sig.tmp");
        let job = Job {
            format: format.as_str().into(),
            input,
            output: Some(tmp.clone()),
            signature: (!format.is_point_cloud()).then(|| sig_tmp.clone()),
            mass: None,
            stl: None,
            exact: None,
            time_limit: format.time_limit(),
            max_input_bytes: self.limits.max_bytes(format),
            memory_bytes: self.limits.max_memory_bytes,
        };
        let started = std::time::Instant::now();
        let outcome = match &self.worker {
            Some(exe) => run_worker(exe, &job).await,
            None => run_in_process(&job).await,
        };
        match outcome {
            Ok(()) => {
                if job.signature.is_some() {
                    let sig_path = self.signature_path(sha256)?;
                    if tokio::fs::rename(&sig_tmp, &sig_path).await.is_err() {
                        let _ = tokio::fs::remove_file(&sig_tmp).await;
                    }
                }
                tokio::fs::rename(&tmp, mesh_path).await.map_err(|e| {
                    AppError::Other(anyhow::anyhow!("cannot store the preview: {e}"))
                })?;
                tracing::info!(
                    sha256,
                    format = format.as_str(),
                    ms = started.elapsed().as_millis() as u64,
                    "preview generated"
                );
                Ok(())
            }
            Err(message) => {
                let _ = tokio::fs::remove_file(&tmp).await;
                let _ = tokio::fs::remove_file(&sig_tmp).await;
                let _ = tokio::fs::write(err_path, &message).await;
                tracing::info!(sha256, format = format.as_str(), %message, "no preview");
                Err(AppError::BadRequest(message))
            }
        }
    }
}

/// An export in the cache ([`Previews::export`]).
struct Export {
    /// Kind and settings, as in the file name: `<kind>-<key>`.
    name: String,
    path: PathBuf,
    /// Where the reason goes when there is none.
    err_path: PathBuf,
    /// `STL` or `STEP`, for messages.
    what: &'static str,
    /// Puts a failure of the preview process in the words of the export.
    failure: fn(String) -> String,
}

/// The version in the names of what is made from the exact solid: that of
/// the cache and that of the reader.
fn exact_version() -> String {
    format!("v{CACHE_VERSION}x{}", crate::mesh::EXACT_VERSION)
}

/// The part of the name of a cached STL export that says how it was made.
fn stl_key(deviation_um: Option<u32>, unit_mm: Option<f64>) -> String {
    let deviation = deviation_um.map_or_else(|| "p".to_string(), |um| format!("d{um}"));
    let unit = unit_mm.map_or_else(String::new, |mm| {
        format!("u{}", (mm * 1000.0).round() as u64)
    });
    deviation + &unit
}

/// Whether the preview process ran into its time or memory limit.
fn beyond_limits(message: &str) -> bool {
    message.starts_with("The model is too complex to preview")
        || message.starts_with("The preview needs more memory")
}

/// A failure of the preview process in the words of a STEP export.
fn step_failure(message: String) -> String {
    if beyond_limits(&message) {
        return "The STEP file cannot be made within the time and memory limits of the server."
            .into();
    }
    message
}

/// The model state with the storage `document` in the names of cached files.
fn state_name(document: &str) -> String {
    <sha2::Sha256 as sha2::Digest>::digest(format!("state\0{document}"))
        .iter()
        .take(12)
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The same for the exact surfaces.
fn surfaces_failure(message: String) -> String {
    if beyond_limits(&message) {
        return "The exact dimensions cannot be read within the time and memory limits of the \
                server."
            .into();
    }
    message
}

/// A failure of the preview process in the words of an STL export.
fn stl_failure(message: String) -> String {
    if beyond_limits(&message) {
        return "The STL file cannot be made within the time and memory limits of the server – \
                a larger deviation needs less."
            .into();
    }
    message
}

/// Removes the oldest exports of a blob beyond [`EXPORTS_KEPT`], of the kind
/// (`stl-`, `step-`, `surfaces-`) of `made`, the newest one.
async fn trim_exports(dir: &Path, sha256: &str, made: &Path) {
    let name = made.file_name().and_then(|n| n.to_str());
    let Some((kind, _)) = name
        .and_then(|n| n.strip_prefix(sha256))
        .and_then(|n| n.split_once('-'))
    else {
        return;
    };
    let prefix = format!("{sha256}{kind}-");
    let Ok(mut entries) = tokio::fs::read_dir(dir).await else {
        return;
    };
    let mut others = Vec::new();
    while let Ok(Some(entry)) = entries.next_entry().await {
        let path = entry.path();
        let ours = entry
            .file_name()
            .to_str()
            .is_some_and(|n| n.starts_with(&prefix));
        if !ours || path == made {
            continue;
        }
        let modified = entry
            .metadata()
            .await
            .and_then(|m| m.modified())
            .unwrap_or(std::time::UNIX_EPOCH);
        others.push((modified, path));
    }
    others.sort();
    let excess = others.len().saturating_sub(EXPORTS_KEPT - 1);
    for (_, path) in others.into_iter().take(excess) {
        let _ = tokio::fs::remove_file(path).await;
    }
}

/// The cached mesh, or the cached reason why there is none.
async fn cached(mesh_path: &Path, err_path: &Path) -> AppResult<Option<PathBuf>> {
    if tokio::fs::metadata(mesh_path).await.is_ok() {
        return Ok(Some(mesh_path.to_path_buf()));
    }
    match tokio::fs::read_to_string(err_path).await {
        Ok(message) => Err(AppError::BadRequest(message)),
        Err(_) => Ok(None),
    }
}

/// The cached shape signature: `None` if not computed yet (or unreadable).
async fn read_signature(path: &Path) -> Option<AppResult<shape::Signature>> {
    let bytes = tokio::fs::read(path).await.ok()?;
    match serde_json::from_slice::<shape::Outcome>(&bytes).ok()? {
        shape::Outcome::Signature(s) if s.is_valid() => Some(Ok(s)),
        shape::Outcome::Signature(_) => None,
        shape::Outcome::Error(message) => Some(Err(AppError::BadRequest(message))),
    }
}

/// The cached mass properties: `None` if not computed yet (or unreadable).
async fn read_mass(path: &Path) -> Option<AppResult<massprops::Geometry>> {
    let bytes = tokio::fs::read(path).await.ok()?;
    match serde_json::from_slice::<massprops::Outcome>(&bytes).ok()? {
        massprops::Outcome::Geometry(g) if g.is_valid() => Some(Ok(g)),
        massprops::Outcome::Geometry(_) => None,
        massprops::Outcome::Error(message) => Some(Err(AppError::BadRequest(message))),
    }
}

/// One run of the preview process (see [`run_job`], with `stl`
/// [`run_stl_job`], with `exact` [`run_exact_job`]).
struct Job {
    format: std::borrow::Cow<'static, str>,
    input: PathBuf,
    output: Option<PathBuf>,
    signature: Option<PathBuf>,
    mass: Option<PathBuf>,
    /// An STL export instead: where to, and how.
    stl: Option<(PathBuf, StlSettings)>,
    /// A job on the exact solid of an Inventor part instead.
    exact: Option<ExactJob>,
    time_limit: Duration,
    /// Largest input the process opens (the process checks it again).
    max_input_bytes: u64,
    /// Address space of the process, 0 = unlimited.
    memory_bytes: u64,
}

/// `teamcraft preview-mesh` in a child process that is killed at the time limit.
async fn run_worker(exe: &Path, job: &Job) -> Result<(), String> {
    let mut command = tokio::process::Command::new(exe);
    command
        .arg("preview-mesh")
        .arg("--format")
        .arg(job.format.as_ref())
        .arg("--input")
        .arg(&job.input)
        .arg("--max-input-bytes")
        .arg(job.max_input_bytes.to_string())
        .arg("--max-memory-bytes")
        .arg(job.memory_bytes.to_string());
    if let Some(output) = &job.output {
        command.arg("--output").arg(output);
    }
    if let Some(signature) = &job.signature {
        command.arg("--signature").arg(signature);
    }
    if let Some(mass) = &job.mass {
        command.arg("--mass-properties").arg(mass);
    }
    if let Some((stl, settings)) = &job.stl {
        command.arg("--stl").arg(stl);
        if let Some(mm) = settings.deviation_mm {
            command.arg("--deviation").arg(mm.to_string());
        }
        if let Some(mm) = settings.unit_mm {
            command.arg("--unit-mm").arg(mm.to_string());
        }
    }
    match &job.exact {
        Some(ExactJob::Step { output, product }) => {
            command.arg("--step").arg(output);
            // one argument: the name may begin with a hyphen
            command.arg(format!("--product={product}"));
        }
        Some(ExactJob::Surfaces { output }) => {
            command.arg("--surfaces").arg(output);
        }
        None => {}
    }
    let child = command
        .env_clear()
        .env("RUST_LOG", "error")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("The preview converter could not be started: {e}"))?;
    match tokio::time::timeout(job.time_limit, child.wait_with_output()).await {
        Err(_) => Err(format!(
            "The model is too complex to preview (no result within {} s) – download it instead.",
            job.time_limit.as_secs()
        )),
        Ok(Err(e)) => Err(format!("The preview converter failed: {e}")),
        Ok(Ok(out)) if out.status.success() => {
            // a child that could not confine itself says so on stderr; the
            // server log must show it instead of failing open silently
            forward_sandbox_warnings("preview-mesh", &out.stderr);
            Ok(())
        }
        Ok(Ok(out)) => {
            #[cfg(unix)]
            let aborted = std::os::unix::process::ExitStatusExt::signal(&out.status) == Some(6);
            #[cfg(not(unix))]
            let aborted = false;
            let stderr = String::from_utf8_lossy(&out.stderr);
            Err(describe_failure(aborted, &stderr, job.memory_bytes))
        }
    }
}

/// Logs the sandbox warnings a child printed on stderr (lines starting with
/// `sandbox:`, see [`crate::sandbox::warn_unconfined`]) – a layer that failed
/// to apply must show in the server log instead of failing open silently.
pub(crate) fn forward_sandbox_warnings(child: &str, stderr: &[u8]) {
    for line in String::from_utf8_lossy(stderr)
        .lines()
        .filter(|l| l.starts_with("sandbox:"))
    {
        tracing::warn!(%child, "{line}");
    }
}

/// The job on a blocking thread (tests and unusual installations).
async fn run_in_process(job: &Job) -> Result<(), String> {
    let (format, input, output, signature, mass, stl, exact, max_input) = (
        job.format.clone(),
        job.input.clone(),
        job.output.clone(),
        job.signature.clone(),
        job.mass.clone(),
        job.stl.clone(),
        job.exact.clone(),
        job.max_input_bytes,
    );
    let task = tokio::task::spawn_blocking(move || -> Result<(), String> {
        if let Some(exact) = exact {
            return run_exact_job(&format, &input, &exact, max_input).map_err(|e| e.to_string());
        }
        if let Some((stl, settings)) = stl {
            return run_stl_job(&format, &input, &stl, settings, max_input)
                .map(drop)
                .map_err(|e| e.to_string());
        }
        run_job(
            &format,
            &input,
            output.as_deref(),
            signature.as_deref(),
            mass.as_deref(),
            max_input,
        )
        .map(drop)
        .map_err(|e| e.to_string())
    });
    match tokio::time::timeout(job.time_limit, task).await {
        Err(_) => Err(format!(
            "The model is too complex to preview (no result within {} s).",
            job.time_limit.as_secs()
        )),
        Ok(Err(e)) => Err(format!("The preview converter failed: {e}")),
        Ok(Ok(result)) => result,
    }
}

/// What a file in the preview cache (`previews/ab/…`) is, by its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CacheEntry<'a> {
    /// A cache file of the current versions, for the blob with this SHA-256.
    Current(&'a str),
    /// A cache file of an older cache, mesh or thumbnail version.
    Stale,
    /// A file being written (or left behind by an interrupted conversion).
    Temporary,
    /// Not a name the cache writes: left alone.
    Unknown,
}

/// `v<N>` or `v<N>x<M>` (see [`exact_version`]).
fn is_version(s: &str) -> bool {
    let number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    s.strip_prefix('v')
        .is_some_and(|s| match s.split_once('x') {
            Some((cache, reader)) => number(cache) && number(reader),
            None => number(s),
        })
}

/// Classifies a file name of the preview cache: the meshes and failures of
/// this module (`<sha256>.v<N>.tcm|err`), their shape signatures
/// (`<sha256>.v<N>.s<M>.json`), the STL and STEP exports
/// (`<sha256>.stl-<key>.v<N>.stl|err`, `<sha256>.step-<key>.v<N>x<M>.step|err`),
/// the exact surfaces (`<sha256>.surfaces-all.v<N>x<M>.json|err`, of a model
/// state with a hex key instead of `all`)
/// and the thumbnails of [`crate::thumbnail`]
/// (`<sha256>.thumb.v<N>.png|bmp|jpg|none`); every temporary name ends in
/// `.tmp`.
pub fn cache_entry(name: &str) -> CacheEntry<'_> {
    let Some((sha256, rest)) = name.split_at_checked(64) else {
        return CacheEntry::Unknown;
    };
    let Some(rest) = rest.strip_prefix('.') else {
        return CacheEntry::Unknown;
    };
    if !sha256
        .bytes()
        .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return CacheEntry::Unknown;
    }
    if rest.ends_with(".tmp") {
        return CacheEntry::Temporary;
    }
    // 2D drawing previews: `2d.v<N>.json|err`
    if let Some((n, ext)) = rest.strip_prefix("2d.v").and_then(|r| r.split_once('.')) {
        if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) && matches!(ext, "json" | "err") {
            return if n == crate::drawing::VERSION.to_string() {
                CacheEntry::Current(sha256)
            } else {
                CacheEntry::Stale
            };
        }
    }
    // composed assembly previews: `asm-<hex key>.v<N>.tcm`, and their picture
    // `asm-<hex key>.v<N>.t<M>.png`
    if let Some((key, tail)) = rest.strip_prefix("asm-").and_then(|r| r.split_once('.')) {
        if !key.is_empty() && key.bytes().all(|b| b.is_ascii_hexdigit()) {
            if tail.starts_with('v') && tail.ends_with(".png") {
                let now = format!("v{CACHE_VERSION}.t{}.png", crate::thumbnail::CACHE_VERSION);
                return if tail == now {
                    CacheEntry::Current(sha256)
                } else {
                    CacheEntry::Stale
                };
            }
            if let Some(n) = tail.strip_prefix('v').and_then(|t| t.strip_suffix(".tcm")) {
                if n == CACHE_VERSION.to_string() {
                    return CacheEntry::Current(sha256);
                }
                if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) {
                    return CacheEntry::Stale;
                }
            }
        }
    }
    // exports: `<kind>-<key>.<version>.<ending>|err`
    for (kind, ending, now) in [
        ("stl", "stl", format!("v{CACHE_VERSION}")),
        ("step", "step", exact_version()),
        ("surfaces", "json", exact_version()),
    ] {
        let Some((key, tail)) = rest
            .strip_prefix(kind)
            .and_then(|r| r.strip_prefix('-'))
            .and_then(|r| r.split_once('.'))
        else {
            continue;
        };
        if key.is_empty() || !key.bytes().all(|b| b.is_ascii_alphanumeric()) {
            continue;
        }
        let version = tail
            .rsplit_once('.')
            .filter(|(_, ext)| *ext == ending || *ext == "err")
            .map(|(version, _)| version);
        match version {
            Some(version) if version == now => return CacheEntry::Current(sha256),
            Some(version) if is_version(version) => return CacheEntry::Stale,
            _ => {}
        }
    }
    let mesh = format!("v{CACHE_VERSION}.");
    let thumb = format!("thumb.v{}.", crate::thumbnail::CACHE_VERSION);
    let current = match rest.strip_prefix(&mesh) {
        Some(kind) => {
            kind == "tcm"
                || kind == "err"
                || kind == format!("s{}.json", shape::VERSION)
                || kind == format!("m{}.json", massprops::VERSION)
        }
        None => rest
            .strip_prefix(&thumb)
            .is_some_and(|ext| matches!(ext, "png" | "bmp" | "jpg" | "none")),
    };
    if current {
        return CacheEntry::Current(sha256);
    }
    // an older version of one of the names above
    let version = |s: &str| {
        s.strip_prefix('v')
            .and_then(|s| s.split_once('.'))
            .is_some_and(|(n, _)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    };
    if version(rest) || rest.strip_prefix("thumb.").is_some_and(version) {
        CacheEntry::Stale
    } else {
        CacheEntry::Unknown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GHSA-7q9q-g6rr-pc58 (F11): on Windows the job object refuses memory
    /// beyond the limit. Only under nextest, which runs every test in its own
    /// process – under `cargo test` the limit would hold for the whole test
    /// binary.
    #[cfg(windows)]
    #[test]
    fn windows_job_object_limits_memory() {
        if std::env::var_os("NEXTEST").is_none() {
            return;
        }
        assert!(!limit_memory(0), "0 = unlimited");
        assert!(limit_memory(256 * 1024 * 1024));
        let mut big: Vec<u8> = Vec::new();
        assert!(
            big.try_reserve_exact(1024 * 1024 * 1024).is_err(),
            "1 GiB beyond a 256 MiB limit"
        );
        let mut small: Vec<u8> = Vec::new();
        assert!(small.try_reserve_exact(16 * 1024 * 1024).is_ok());
    }

    /// The binary isolates its conversions under both of its names – also
    /// as `teamcraft-server` in the desktop downloads with local server.
    #[test]
    fn worker_names() {
        for name in [
            "/usr/bin/teamcraft",
            "teamcraft.exe",
            "/Applications/TeamCraft.app/Contents/MacOS/teamcraft-server",
            "teamcraft-server.exe",
        ] {
            assert!(is_worker_name(Path::new(name)), "{name}");
        }
        for name in [
            "teamcraft-desktop",
            "TeamCraft",
            "local_server-5e3f",
            "deps/teamcraft-1a2b",
        ] {
            assert!(!is_worker_name(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn partial_previews_get_no_shape_signature() {
        let mut mesh = crate::mesh::Mesh {
            positions: vec![0.0, 0.0, 0.0, 4.0, 0.0, 0.0, 0.0, 3.0, 0.0],
            indices: vec![0, 1, 2],
            ..Default::default()
        };
        assert!(matches!(
            signature_outcome(&mesh),
            shape::Outcome::Signature(_)
        ));
        mesh.faces = Some((5, 6));
        match signature_outcome(&mesh) {
            shape::Outcome::Error(message) => assert!(message.contains("5 of 6 faces")),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn failures_of_the_conversion_process_are_explained() {
        let limit = 1024 * MIB;
        let m = describe_failure(true, "", limit);
        assert!(m.contains("more memory than allowed (1024 MB)"), "{m}");
        let m = describe_failure(false, "memory allocation of 99 bytes failed", limit);
        assert!(m.contains("more memory"), "{m}");
        // without a limit an abort is not blamed on it
        let m = describe_failure(true, "Error: broken file\n", 0);
        assert_eq!(m, "broken file");
        assert_eq!(
            describe_failure(false, "x\nError: no triangles\n\n", limit),
            "no triangles"
        );
        assert_eq!(
            describe_failure(false, "", limit),
            "the converter stopped unexpectedly"
        );
    }

    #[test]
    fn caps_by_kind() {
        let l = PreviewLimits::default();
        assert_eq!(l.max_bytes(PreviewFormat::Vtu), 64 * MIB);
        assert_eq!(l.max_bytes(PreviewFormat::Frd), 64 * MIB);
        assert_eq!(l.max_bytes(PreviewFormat::Stl), 256 * MIB);
        assert_eq!(l.max_bytes(PreviewFormat::Las), 256 * MIB);
        assert_eq!(l.max_bytes(PreviewFormat::Step), 256 * MIB);
        let dir = std::env::temp_dir().join(format!("tc-cap-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("big.vtu");
        std::fs::File::create(&file)
            .unwrap()
            .set_len(5 * MIB)
            .unwrap();
        let e = convert_within(PreviewFormat::Vtu, &file, MIB).unwrap_err();
        assert!(e.to_string().contains("too large for a 3D preview"), "{e}");
        assert!(e.to_string().contains("5 MB, at most 1 MB"), "{e}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn formats_by_extension() {
        assert_eq!(PreviewFormat::of("bracket.STL"), Some(PreviewFormat::Stl));
        assert_eq!(PreviewFormat::of("engine.step"), Some(PreviewFormat::Step));
        assert_eq!(
            PreviewFormat::of("engine.v2.stp"),
            Some(PreviewFormat::Step)
        );
        assert_eq!(PreviewFormat::of("engine.p21"), Some(PreviewFormat::Step));
        assert_eq!(PreviewFormat::of("print.3mf"), Some(PreviewFormat::ThreeMf));
        assert_eq!(PreviewFormat::of("scene.GLB"), Some(PreviewFormat::Glb));
        assert_eq!(PreviewFormat::of("scan.las"), Some(PreviewFormat::Las));
        assert_eq!(
            PreviewFormat::of("Bracket.SLDPRT"),
            Some(PreviewFormat::SwPart)
        );
        assert_eq!(
            PreviewFormat::of("Rover.sldasm"),
            Some(PreviewFormat::SwAssembly)
        );
        assert_eq!(
            PreviewFormat::of("Bracket.ipt"),
            Some(PreviewFormat::InvPart)
        );
        assert_eq!(
            PreviewFormat::of("Pump.IAM"),
            Some(PreviewFormat::InvAssembly)
        );
        assert_eq!(
            PreviewFormat::of("Frame.CATProduct"),
            Some(PreviewFormat::CatiaProduct)
        );
        assert!(PreviewFormat::CatiaProduct.may_be_assembly());
        assert_eq!(
            PreviewFormat::of("Frame.asm.12"),
            Some(PreviewFormat::CreoAssembly)
        );
        assert!(PreviewFormat::CreoAssembly.may_be_assembly());
        assert_eq!(PreviewFormat::of("Bracket.par"), None, "native CAD");
        assert_eq!(PreviewFormat::of("plate.iges"), Some(PreviewFormat::Iges));
        assert_eq!(PreviewFormat::of("plate.IGS"), Some(PreviewFormat::Iges));
        assert!(PreviewFormat::Iges.is_brep());
        assert_eq!(PreviewFormat::of("drawing.pdf"), None);
        assert_eq!(PreviewFormat::of("stl"), None);
        assert_eq!(PreviewFormat::of(".stl"), None);
        assert!(PreviewFormat::Step.is_brep() && !PreviewFormat::Stl.is_brep());
        assert!(PreviewFormat::Las.is_point_cloud());
        assert_eq!(PreviewFormat::of("scan.e57"), Some(PreviewFormat::E57));
        assert!(PreviewFormat::E57.is_point_cloud() && !PreviewFormat::E57.is_brep());
        assert_eq!(PreviewFormat::of("chair.3dm"), Some(PreviewFormat::Rhino));
        assert_eq!(PreviewFormat::of("beam.vtu"), Some(PreviewFormat::Vtu));
        assert_eq!(
            PreviewFormat::of("beam.VTK"),
            Some(PreviewFormat::VtkLegacy)
        );
        assert_eq!(PreviewFormat::of("skin.vtp"), Some(PreviewFormat::Vtp));
        assert_eq!(PreviewFormat::of("job.frd"), Some(PreviewFormat::Frd));
        assert_eq!(PreviewFormat::of("grid.vts"), None, "structured grids");
        assert!(PreviewFormat::Frd.is_result() && !PreviewFormat::Stl.is_result());
        for p in PreviewFormat::ALL {
            assert_eq!(PreviewFormat::of_format(p.as_str()), Some(p));
            assert!(
                crate::cadformat::by_id(p.as_str()).is_some(),
                "{} is a registered format",
                p.as_str()
            );
        }
    }

    #[tokio::test]
    async fn conversions_are_cached_including_failures() {
        let root = std::env::temp_dir().join(format!("teamcraft-preview-{}", uuid::Uuid::new_v4()));
        let vault = Vault::open(&root).await.unwrap();
        let previews = Previews::new(&vault, PreviewLimits::default());
        assert!(previews.worker.is_none(), "tests convert in-process");
        let ok = vault
            .store_bytes(b"solid t\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\nendsolid t\n")
            .await
            .unwrap();
        let path = previews
            .mesh(&vault, &ok.sha256, PreviewFormat::Stl)
            .await
            .unwrap();
        let mesh = crate::mesh::Mesh::decode(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(mesh.triangle_count(), 1);
        // second call: from the cache
        assert_eq!(
            previews
                .mesh(&vault, &ok.sha256, PreviewFormat::Stl)
                .await
                .unwrap(),
            path
        );
        let bad = vault.store_bytes(b"this is not a mesh").await.unwrap();
        let first = previews.mesh(&vault, &bad.sha256, PreviewFormat::Stl).await;
        assert!(matches!(first, Err(AppError::BadRequest(_))));
        let (_, err_path) = previews.paths(&bad.sha256).unwrap();
        assert!(err_path.exists(), "the failure is remembered");
        assert!(previews
            .mesh(&vault, &bad.sha256, PreviewFormat::Stl)
            .await
            .is_err());
        assert!(previews.paths("../../etc/passwd").is_err());

        // The conversion wrote the shape signature as well.
        let sig_path = previews.signature_path(&ok.sha256).unwrap();
        assert!(sig_path.exists(), "signature written with the preview");
        let sig = previews
            .signature(&vault, &ok.sha256, PreviewFormat::Stl)
            .await
            .unwrap();
        assert_eq!(sig.triangles, 1);
        assert!(!sig.closed);
        // Previews from before signatures: computed from the cached mesh.
        std::fs::remove_file(&sig_path).unwrap();
        assert!(previews.has_mesh(&ok.sha256).await);
        // converted: a mesh or a cached failure, not yet: neither
        assert!(previews.is_converted(&ok.sha256).await);
        assert!(previews.is_converted(&bad.sha256).await);
        assert!(!previews.is_converted(&"0".repeat(64)).await);
        let again = previews
            .signature(&vault, &ok.sha256, PreviewFormat::Stl)
            .await
            .unwrap();
        assert_eq!(again, sig);
        assert!(previews
            .signature(&vault, &bad.sha256, PreviewFormat::Stl)
            .await
            .is_err());
        assert!(previews
            .signature(&vault, &ok.sha256, PreviewFormat::Xyz)
            .await
            .is_err());
        // A broken cached mesh is an error, not a panic.
        let broken = root.join("broken.tcm");
        std::fs::write(&broken, b"TCMESH01\xff\xff\xff\xff").unwrap();
        assert!(run_job(
            CACHED_MESH,
            &broken,
            None,
            Some(&root.join("x.json")),
            None,
            u64::MAX
        )
        .is_err());
        std::fs::remove_dir_all(&root).ok();
    }

    #[tokio::test]
    async fn stl_exports_are_cached_per_deviation_and_trimmed() {
        let root = std::env::temp_dir().join(format!("teamcraft-preview-{}", uuid::Uuid::new_v4()));
        let vault = Vault::open(&root).await.unwrap();
        let previews = Previews::new(&vault, PreviewLimits::default());
        let cube = vault
            .store_bytes(include_bytes!("../tests/fixtures/cube.step"))
            .await
            .unwrap();
        let step = PreviewFormat::Step;
        let mut made = Vec::new();
        // one more than is kept
        for um in 10..=14 {
            let path = previews
                .stl(&vault, &cube.sha256, step, um, None)
                .await
                .unwrap();
            let bytes = std::fs::read(&path).unwrap();
            let mesh = crate::mesh::read("stl", &bytes).unwrap();
            assert_eq!(bytes.len(), 84 + 50 * mesh.triangle_count());
            assert!(
                (mesh.bounds()[3] - 10.0).abs() < 1e-3,
                "{:?}",
                mesh.bounds()
            );
            made.push(path);
            // the age decides which one goes
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(!made[0].exists(), "the oldest export is gone");
        assert!(made[1..].iter().all(|p| p.exists()));
        // the unit set for the file scales the export
        let inches = previews
            .stl(&vault, &cube.sha256, step, 14, Some(25.4))
            .await
            .unwrap();
        let mesh = crate::mesh::read("stl", &std::fs::read(&inches).unwrap()).unwrap();
        assert!(
            (mesh.bounds()[3] - 254.0).abs() < 1e-2,
            "{:?}",
            mesh.bounds()
        );

        // a mesh is exported as it is, whatever the deviation
        let mesh = vault
            .store_bytes(b"solid t\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\nendsolid t\n")
            .await
            .unwrap();
        let export = |um| previews.stl(&vault, &mesh.sha256, PreviewFormat::Stl, um, None);
        let first = export(10).await.unwrap();
        assert_eq!(first, export(500).await.unwrap());
        assert_eq!(std::fs::metadata(&first).unwrap().len(), 84 + 50);

        // no part of its own, no triangles, a damaged file (remembered)
        for format in [
            PreviewFormat::InvAssembly,
            PreviewFormat::Las,
            PreviewFormat::Frd,
        ] {
            assert!(format.stl_source().is_none());
            let refused = previews.stl(&vault, &cube.sha256, format, 10, None).await;
            assert!(matches!(refused, Err(AppError::BadRequest(_))));
        }
        let bad = vault.store_bytes(b"this is no STEP file").await.unwrap();
        let refused = previews.stl(&vault, &bad.sha256, step, 10, None).await;
        assert!(matches!(refused, Err(AppError::BadRequest(_))));
        let (_, err_path) = previews.stl_paths(&bad.sha256, "d10").unwrap();
        assert!(err_path.exists());
        std::fs::remove_dir_all(&root).ok();
    }

    #[tokio::test]
    async fn step_exports_are_cached_per_name_and_leave_the_preview_alone() {
        let root = std::env::temp_dir().join(format!("teamcraft-preview-{}", uuid::Uuid::new_v4()));
        let vault = Vault::open(&root).await.unwrap();
        let previews = Previews::new(&vault, PreviewLimits::default());
        let ring = include_bytes!(
            "../tests/fixtures/cad/nist/ftc-11/inventor-2021/INV_nist_ftc_11_asme1_2021.ipt"
        );
        let part = vault.store_bytes(ring).await.unwrap();
        let ipt = PreviewFormat::InvPart;
        let export = |name| previews.step(&vault, &part.sha256, ipt, name);
        let first = export("-ring").await.unwrap();
        let text = std::fs::read_to_string(&first).unwrap();
        assert!(text.contains("PRODUCT('-ring'"), "{}", &text[..400]);
        assert_eq!(first, export("-ring").await.unwrap(), "from the cache");
        let second = export("disc").await.unwrap();
        assert_ne!(first, second);
        for name in ["a", "b", "c"] {
            tokio::time::sleep(Duration::from_millis(20)).await;
            export(name).await.unwrap();
        }
        assert!(!first.exists(), "the oldest export is gone");

        // a file without a solid: remembered, but not as a failed preview
        let bad = vault.store_bytes(b"this is no part").await.unwrap();
        let refused = previews.step(&vault, &bad.sha256, ipt, "a").await;
        assert!(matches!(refused, Err(AppError::BadRequest(_))));
        let dir = previews.paths(&bad.sha256).unwrap().1;
        assert!(!dir.exists(), "no failure of the preview");
        let kept = std::fs::read_dir(dir.parent().unwrap()).unwrap().count();
        assert_eq!(kept, 1, "the reason, no temporary file");

        for other in [PreviewFormat::Step, PreviewFormat::InvAssembly] {
            let refused = previews.step(&vault, &part.sha256, other, "a").await;
            assert!(matches!(refused, Err(AppError::BadRequest(_))));
        }
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn step_failures_speak_of_the_export() {
        let time = "The model is too complex to preview (no result within 60 s).".to_string();
        assert!(step_failure(time).starts_with("The STEP file cannot be made"));
        let memory = describe_failure(true, "", 64 * MIB);
        assert!(step_failure(memory).starts_with("The STEP file cannot be made"));
        assert_eq!(step_failure("No solid.".into()), "No solid.");
        let time = "The model is too complex to preview (no result within 60 s).".to_string();
        assert!(surfaces_failure(time).starts_with("The exact dimensions cannot be read"));
        assert_eq!(surfaces_failure("No solid.".into()), "No solid.");
    }

    #[tokio::test]
    async fn exact_surfaces_belong_to_the_mesh_of_the_preview() {
        let root = std::env::temp_dir().join(format!("teamcraft-preview-{}", uuid::Uuid::new_v4()));
        let vault = Vault::open(&root).await.unwrap();
        let previews = Previews::new(&vault, PreviewLimits::default());
        let ring = include_bytes!(
            "../tests/fixtures/cad/nist/ftc-11/inventor-2021/INV_nist_ftc_11_asme1_2021.ipt"
        );
        let part = vault.store_bytes(ring).await.unwrap();
        let ipt = PreviewFormat::InvPart;
        let path = previews
            .surfaces(&vault, &part.sha256, ipt, "")
            .await
            .unwrap();
        let name = path.file_name().unwrap().to_str().unwrap();
        assert_eq!(cache_entry(name), CacheEntry::Current(&part.sha256));
        let bytes = std::fs::read(&path).unwrap();
        let found: crate::mesh::Surfaces = serde_json::from_slice(&bytes).unwrap();
        let mesh = previews.mesh(&vault, &part.sha256, ipt).await.unwrap();
        let mesh = std::fs::read(mesh).unwrap();
        let indices = u32::from_le_bytes(mesh[12..16].try_into().unwrap());
        assert_eq!(found.triangles * 3, indices as usize);
        let shown = crate::mesh::Mesh::decode(&mesh).unwrap();
        assert_eq!(found.mesh, shown.fingerprint());
        assert_eq!((found.shown, found.faces.len()), (8, 8));

        // a model state has a file of its own, which the cache knows as well;
        // this part has none, and says so without touching the other file
        let name = format!("surfaces-{}", state_name("/MemberDocs/x1"));
        let (of_state, err) = previews.exact_paths(&part.sha256, &name, "json").unwrap();
        for path in [of_state, err.clone()] {
            let name = path.file_name().unwrap().to_str().unwrap();
            assert_eq!(cache_entry(name), CacheEntry::Current(&part.sha256));
        }
        let state = previews
            .surfaces(&vault, &part.sha256, ipt, "/MemberDocs/x1")
            .await;
        assert!(matches!(state, Err(AppError::BadRequest(_))), "{state:?}");
        assert!(path.exists() && err.exists());

        // remembered beside the preview, not as its failure
        let bad = vault.store_bytes(b"this is no part").await.unwrap();
        let refused = previews.surfaces(&vault, &bad.sha256, ipt, "").await;
        assert!(matches!(refused, Err(AppError::BadRequest(_))));
        assert!(!previews.paths(&bad.sha256).unwrap().1.exists());
        for other in [PreviewFormat::Step, PreviewFormat::InvAssembly] {
            let refused = previews.surfaces(&vault, &part.sha256, other, "").await;
            assert!(matches!(refused, Err(AppError::BadRequest(_))));
        }
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn stl_failures_speak_of_the_export() {
        let time = "The model is too complex to preview (no result within 180 s).".to_string();
        assert!(stl_failure(time).contains("larger deviation"));
        let memory = describe_failure(true, "", 64 * MIB);
        assert!(stl_failure(memory).contains("larger deviation"));
        assert_eq!(stl_failure("Not a STEP file.".into()), "Not a STEP file.");
    }

    #[test]
    fn conversions_follow_the_cores_but_one() {
        // #574: a 4-core server converts three parts at a time, not two
        assert_eq!(auto_parallel_for(4), 3);
        assert_eq!(auto_parallel_for(0), 1);
        assert_eq!(auto_parallel_for(1), 1);
        assert_eq!(auto_parallel_for(2), 1);
        assert_eq!(auto_parallel_for(64), MAX_AUTO_PARALLEL);
        assert!((1..=MAX_AUTO_PARALLEL).contains(&auto_parallel()));
        assert_eq!(PreviewLimits::default().parallel, auto_parallel());
    }

    #[tokio::test]
    async fn the_slots_follow_the_setting_within_bounds() {
        let root = std::env::temp_dir().join(format!("teamcraft-preview-{}", uuid::Uuid::new_v4()));
        let vault = Vault::open(&root).await.unwrap();
        for (set, want) in [(0, 1), (3, 3), (MAX_PARALLEL + 10, MAX_PARALLEL)] {
            let previews = Previews::new(
                &vault,
                PreviewLimits {
                    parallel: set,
                    ..PreviewLimits::default()
                },
            );
            assert_eq!(previews.parallel(), want, "{set}");
            assert_eq!(previews.slots.available_permits(), want, "{set}");
        }
        std::fs::remove_dir_all(&root).ok();
    }

    #[tokio::test]
    async fn pictures_leave_a_plan_slot_for_the_viewer() {
        let slots = PlanSlots::new(2);
        let short = std::time::Duration::from_millis(20);
        let picture = slots.take(true).await.unwrap();
        let second = tokio::time::timeout(short, slots.take(true)).await;
        assert!(second.is_err(), "a second picture waits");
        let viewer = tokio::time::timeout(short, slots.take(false)).await;
        assert!(viewer.is_ok());
        drop(picture);
        assert!(tokio::time::timeout(short, slots.take(true)).await.is_ok());
    }

    #[test]
    fn cache_names_are_classified() {
        let sha = "ab".repeat(32);
        let previews = Previews {
            dir: PathBuf::from("/vault/previews"),
            worker: None,
            slots: Semaphore::new(1),
            waiting: AtomicUsize::new(0),
            limits: PreviewLimits::default(),
            running: Mutex::new(HashMap::new()),
            renders: Arc::new(Semaphore::new(1)),
            plans: PlanSlots::new(1),
            turns: Turns::default(),
            exports: Semaphore::new(1),
        };
        let (mesh, err) = previews.paths(&sha).unwrap();
        let asm = previews.assembly_path(&sha, "0123abcd").unwrap();
        let sig = previews.signature_path(&sha).unwrap();
        let mass = previews.mass_path(&sha).unwrap();
        let (stl, stl_err) = previews
            .stl_paths(&sha, &stl_key(Some(10), Some(25.4)))
            .unwrap();
        let (step, step_err) = previews
            .exact_paths(&sha, "step-0123456789ab", "step")
            .unwrap();
        let (surfaces, no_surfaces) = previews.exact_paths(&sha, "surfaces-all", "json").unwrap();
        for path in [
            &mesh,
            &err,
            &sig,
            &asm,
            &mass,
            &stl,
            &stl_err,
            &step,
            &step_err,
            &surfaces,
            &no_surfaces,
        ] {
            let name = path.file_name().unwrap().to_str().unwrap();
            assert_eq!(cache_entry(name), CacheEntry::Current(&sha), "{name}");
        }
        for ext in ["png", "bmp", "jpg", "none"] {
            let name = format!("{sha}.thumb.v{}.{ext}", crate::thumbnail::CACHE_VERSION);
            assert_eq!(cache_entry(&name), CacheEntry::Current(&sha), "{name}");
        }
        let thumb = crate::thumbnail::CACHE_VERSION;
        let picture = format!("{sha}.asm-0123abcd.v{CACHE_VERSION}.t{thumb}.png");
        assert_eq!(cache_entry(&picture), CacheEntry::Current(&sha));
        let old = CACHE_VERSION + 7;
        for name in [
            format!("{sha}.asm-0123abcd.v{CACHE_VERSION}.png"),
            format!("{sha}.asm-0123abcd.v{CACHE_VERSION}.t{}.png", thumb + 7),
            format!("{sha}.v{old}.tcm"),
            format!("{sha}.v{old}.err"),
            format!("{sha}.v{CACHE_VERSION}.s{}.json", shape::VERSION + 7),
            format!("{sha}.v{CACHE_VERSION}.m{}.json", massprops::VERSION + 7),
            format!("{sha}.thumb.v{old}.png"),
            format!("{sha}.asm-0123abcd.v{old}.tcm"),
            format!("{sha}.stl-d10u25400.v{old}.stl"),
            format!("{sha}.stl-p.v{old}.err"),
            format!("{sha}.step-0123456789ab.v{CACHE_VERSION}x99.step"),
            format!("{sha}.step-0123456789ab.v{old}x1.err"),
            format!("{sha}.surfaces-all.v{CACHE_VERSION}x99.json"),
        ] {
            assert_eq!(cache_entry(&name), CacheEntry::Stale, "{name}");
        }
        for name in [
            format!("{sha}.0123abcd.tmp"),
            format!("{sha}.0123abcd.sig.tmp"),
            format!("{sha}.0123abcd.export.tmp"),
            format!("{sha}.thumb.v{CACHE_VERSION}.png.4711.tmp"),
        ] {
            assert_eq!(cache_entry(&name), CacheEntry::Temporary, "{name}");
        }
        for name in [
            "README".to_string(),
            format!("{}.v2.tcm", "AB".repeat(32)),
            format!("{sha}v2.tcm"),
            format!("{sha}.notes.txt"),
            format!("{sha}.stl-../x.v{CACHE_VERSION}.stl"),
            format!("{sha}.stl-d10.stl"),
            format!("{sha}.stl-d10.v{CACHE_VERSION}.step"),
            format!("{sha}.step-01/23.v{CACHE_VERSION}x1.step"),
            format!("{sha}.step-0123.v{CACHE_VERSION}x.step"),
            format!("{}.v2.tcm", "ab".repeat(31)),
            "é".repeat(40),
        ] {
            assert_eq!(cache_entry(&name), CacheEntry::Unknown, "{name}");
        }
    }

    #[tokio::test]
    async fn the_queue_counts_running_and_waiting_conversions() {
        let root = std::env::temp_dir().join(format!("teamcraft-preview-{}", uuid::Uuid::new_v4()));
        let vault = Vault::open(&root).await.unwrap();
        let previews = Arc::new(Previews::new(&vault, PreviewLimits::default()));
        assert_eq!(previews.queue(), (0, 0));
        let held: Vec<_> = take_every_slot(&previews).await;
        assert_eq!(previews.queue(), (previews.parallel(), 0));
        let waiter = {
            let previews = previews.clone();
            tokio::spawn(async move {
                let _slot = previews.slot().await.unwrap();
            })
        };
        while previews.queue().1 == 0 {
            tokio::task::yield_now().await;
        }
        assert_eq!(previews.queue(), (previews.parallel(), 1));
        // a dropped waiter leaves the queue as well
        waiter.abort();
        let _ = waiter.await;
        assert_eq!(previews.queue(), (previews.parallel(), 0));
        drop(held);
        assert_eq!(previews.queue(), (0, 0));
        std::fs::remove_dir_all(&root).ok();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn renders_are_bounded_and_done_once_per_key() {
        let root = std::env::temp_dir().join(format!("teamcraft-preview-{}", uuid::Uuid::new_v4()));
        let vault = Vault::open(&root).await.unwrap();
        let previews = Arc::new(Previews::new(&vault, PreviewLimits::default()));
        let cache = Arc::new(Mutex::new(std::collections::HashSet::<String>::new()));
        let (running, peak) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let mut requests = Vec::new();
        // three requests for each of six entries, all at once
        for n in 0..18 {
            let (previews, cache) = (previews.clone(), cache.clone());
            let (running, peak) = (running.clone(), peak.clone());
            requests.push(tokio::spawn(async move {
                let key = format!("entry-{}", n % 6);
                let work_key = key.clone();
                previews
                    .render(&key, move || {
                        if cache.lock().unwrap().contains(&work_key) {
                            return false;
                        }
                        let now = running.fetch_add(1, Ordering::SeqCst) + 1;
                        peak.fetch_max(now, Ordering::SeqCst);
                        std::thread::sleep(Duration::from_millis(30));
                        cache.lock().unwrap().insert(work_key);
                        running.fetch_sub(1, Ordering::SeqCst);
                        true
                    })
                    .await
                    .unwrap()
            }));
        }
        let mut rendered = 0;
        for request in requests {
            rendered += usize::from(request.await.unwrap());
        }
        // one render per entry, the other requests found it in the cache
        assert_eq!(rendered, 6);
        let peak = peak.load(Ordering::SeqCst);
        assert!((1..=MAX_RENDERS).contains(&peak), "{peak} at once");
        assert_eq!(previews.renders.available_permits(), MAX_RENDERS);
        assert_eq!(previews.turns.len(), 0);
        std::fs::remove_dir_all(&root).ok();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_render_keeps_its_slot_and_turn_when_the_request_is_gone() {
        let root = std::env::temp_dir().join(format!("teamcraft-preview-{}", uuid::Uuid::new_v4()));
        let vault = Vault::open(&root).await.unwrap();
        let previews = Arc::new(Previews::new(&vault, PreviewLimits::default()));
        let (started_tx, started_rx) = std::sync::mpsc::channel::<()>();
        let (finish_tx, finish_rx) = std::sync::mpsc::channel::<()>();
        let request = {
            let previews = previews.clone();
            tokio::spawn(async move {
                previews
                    .render("entry", move || {
                        started_tx.send(()).unwrap();
                        finish_rx.recv().unwrap();
                    })
                    .await
            })
        };
        tokio::task::spawn_blocking(move || started_rx.recv().unwrap())
            .await
            .unwrap();
        // a second request for the entry waits in line …
        let waiter = {
            let previews = previews.clone();
            tokio::spawn(async move { previews.render("entry", || ()).await })
        };
        request.abort();
        let _ = request.await;
        tokio::time::sleep(Duration::from_millis(50)).await;
        // … and the work goes on without its request: slot and turn are taken
        assert_eq!(previews.renders.available_permits(), MAX_RENDERS - 1);
        assert_eq!(previews.turns.len(), 1);
        assert!(!waiter.is_finished());
        // a waiter that goes away leaves the line, the entry stays known
        waiter.abort();
        let _ = waiter.await;
        assert_eq!(previews.turns.len(), 1);
        finish_tx.send(()).unwrap();
        for _ in 0..200 {
            if previews.turns.len() == 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(previews.renders.available_permits(), MAX_RENDERS);
        assert_eq!(previews.turns.len(), 0);
        std::fs::remove_dir_all(&root).ok();
    }

    async fn take_every_slot(previews: &Previews) -> Vec<SemaphorePermit<'_>> {
        let mut held = Vec::new();
        for _ in 0..previews.parallel() {
            held.push(previews.slot().await.unwrap());
        }
        held
    }
}
