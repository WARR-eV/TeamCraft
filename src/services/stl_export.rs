//! A single part as an STL file (#608): binary STL in millimetres of a stored
//! file, made in the isolated preview process and cached
//! ([`crate::preview::Previews::stl`]). Whoever may see the 3D preview of the
//! file may export it.
//!
//! STEP parts are tessellated anew with the chord deviation of the request.
//! Files that bring their own triangles (meshes, native CAD files) are
//! exported as their 3D preview shows them; a deviation does not apply.
//! Assemblies, point clouds and simulation results are refused.
//!
//! The size: the length unit set for the file (mass properties) wins, then
//! the unit a STEP file names, then the usual unit of the format
//! ([`LengthUnit::default_for`]).

use std::path::PathBuf;

use uuid::Uuid;

use crate::{
    auth::Actor,
    error::{AppError, AppResult},
    massprops::LengthUnit,
    models::FileRecord,
    preview::{PreviewFormat, StlSource},
    services::files,
    AppState,
};

/// Smallest and largest chord deviation in millimetres.
const DEVIATION_MM: std::ops::RangeInclusive<f64> = 0.001..=10.0;

/// The deviation of a request that names none, in micrometres.
const DEFAULT_DEVIATION_UM: u32 = 10;

/// An STL file ready to be sent.
#[derive(Debug)]
pub struct StlExport {
    /// The exported file (its current version).
    pub file: FileRecord,
    /// The name of the STL file.
    pub filename: String,
    /// Where it lies in the preview cache.
    pub path: PathBuf,
}

/// The current version of a file as STL; `deviation`: the chord deviation in
/// millimetres as the request gives it. A hidden file is not found.
pub async fn for_file(
    st: &AppState,
    actor: &Actor,
    file_id: Uuid,
    deviation: Option<&str>,
) -> AppResult<StlExport> {
    let file = files::get(&st.db, actor, file_id).await?;
    let deviation_um = deviation_um(deviation)?;
    let refused = |reason: &str| AppError::BadRequest(format!("{}: {reason}", file.filename));
    let format = PreviewFormat::of_file(&file.format, &file.filename)
        .ok_or_else(|| refused("the file has no 3D preview, so there is nothing to export."))?;
    let source = format.stl_source().ok_or_else(|| {
        refused(if format.may_be_assembly() {
            "only single parts are exported as STL, not assemblies."
        } else {
            "point clouds and simulation results are not exported as STL."
        })
    })?;
    let stored = sqlx::query_scalar::<_, Option<String>>(
        "SELECT length_unit FROM file_mass_settings WHERE file_id = $1",
    )
    .bind(file.id)
    .fetch_optional(&st.db)
    .await?
    .flatten();
    let unit = match (stored.as_deref().and_then(LengthUnit::parse), source) {
        (Some(unit), _) => Some(unit),
        // read from the file
        (None, StlSource::Tessellated) => None,
        (None, StlSource::Preview) => Some(LengthUnit::default_for(format.as_str())),
    };
    let unit_mm = unit.map(|u| u.metres() * 1000.0);
    let path = st
        .previews
        .stl(&st.vault, &file.sha256, format, deviation_um, unit_mm)
        .await?;
    Ok(StlExport {
        filename: stl_name(&file.filename),
        file,
        path,
    })
}

/// The chord deviation of a request in micrometres.
fn deviation_um(raw: Option<&str>) -> AppResult<u32> {
    let Some(raw) = raw else {
        return Ok(DEFAULT_DEVIATION_UM);
    };
    match raw.trim().parse::<f64>() {
        Ok(mm) if DEVIATION_MM.contains(&mm) => Ok((mm * 1000.0).round() as u32),
        _ => Err(AppError::BadRequest(
            "The deviation must be a number of millimetres from 0.001 to 10.".into(),
        )),
    }
}

/// The name of the STL file: the file's name with the ending `.stl`.
fn stl_name(filename: &str) -> String {
    format!("{}.stl", stem(filename))
}

/// A file name without its ending; the version number Creo appends goes as
/// well (`bracket.prt.3`).
pub(crate) fn stem(filename: &str) -> &str {
    let name = match filename.rsplit_once('.') {
        Some((name, version))
            if name.contains('.')
                && !version.is_empty()
                && version.bytes().all(|b| b.is_ascii_digit()) =>
        {
            name
        }
        _ => filename,
    };
    match name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem,
        _ => name,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deviations_are_bounded() {
        assert_eq!(deviation_um(None).unwrap(), 10);
        for (raw, um) in [("0.001", 1), ("0.01", 10), (" 0.25 ", 250), ("10", 10_000)] {
            assert_eq!(deviation_um(Some(raw)).unwrap(), um, "{raw}");
        }
        for raw in [
            "", "fine", "0", "0.0009", "-0.1", "10.1", "NaN", "inf", "0,1",
        ] {
            assert!(
                matches!(deviation_um(Some(raw)), Err(AppError::BadRequest(_))),
                "{raw}"
            );
        }
    }

    #[test]
    fn the_stl_file_has_the_name_of_the_part() {
        for (name, want) in [
            ("bracket.step", "bracket.stl"),
            ("engine.v2.stp", "engine.v2.stl"),
            ("bracket.prt.3", "bracket.stl"),
            ("Hülse.ipt", "Hülse.stl"),
            ("mesh.STL", "mesh.stl"),
            ("part", "part.stl"),
            (".step", ".step.stl"),
        ] {
            assert_eq!(stl_name(name), want);
        }
    }
}
