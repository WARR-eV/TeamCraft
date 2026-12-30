//! Revision page: attributes, lifecycle actions, files.

use std::collections::HashSet;

use axum::{
    body::Body,
    extract::{multipart::MultipartError, Multipart, Path, Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::Response,
    Form,
};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio_util::io::ReaderStream;
use uuid::Uuid;

use super::messages::{checkin_bom_summary, tr};
use super::{finish, items::BackForm, render, WebCtx};
use crate::ids::RevisionId;
use crate::{
    auth::{Actor, WebUser},
    cadformat::{self, FormatKind},
    domain::{
        self, BasisRole, DeviationKind, Disposition, ItemType, LifecycleState, ReferenceKind,
        COMMON_UNITS,
    },
    error::{AppError, AppResult},
    filecache::Composed,
    httprange,
    mesh::{read_part_key, Instanced, PartKey},
    models::{AttributeDef, FileRecord, Revision},
    preview::PreviewFormat,
    services::{
        access_log::{self, AccessCtx},
        as_built, attributes, audit, bom, bom_references, changes,
        file_check::ClashGuard,
        files, impacts, interchange, items, moves, notifications, ownership, projects, references,
        requests, result_proposals, revisions, similar, simulations, uploads,
    },
    thumbnail, util, AppState,
};

/// Logs a file download when the file's group keeps a read log.
pub(crate) async fn log_file(
    st: &AppState,
    log: &AccessCtx,
    me: &Actor,
    file_id: Uuid,
    filename: &str,
) -> AppResult<()> {
    let project_id = access_log::project_of_file(&st.db, file_id).await?;
    access_log::record(
        &st.db,
        log,
        me,
        access_log::Subject {
            kind: access_log::Kind::Download,
            project_id,
            object_type: "file",
            object_id: Some(file_id),
            label: filename,
            detail: "",
        },
    )
    .await
}

/// A stored attribute value as text for display and form fields
/// (`true` → `yes`, `12.0` → `12`).
fn attribute_text(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Bool(true) => "yes".into(),
        serde_json::Value::Bool(false) => "no".into(),
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Number(n) => match n.as_f64() {
            Some(f) if f.fract() == 0.0 && f.abs() < 1e15 => format!("{}", f as i64),
            _ => n.to_string(),
        },
        serde_json::Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// A stored attribute value for the revision page (`Yes`/`No`).
fn attribute_display(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Bool(true) => "Yes".into(),
        serde_json::Value::Bool(false) => "No".into(),
        other => attribute_text(other),
    }
}

/// The custom attribute values of a revision for its page: every stored
/// value with the label and unit of its definition, in definition order.
fn attribute_rows(defs: &[AttributeDef], values: &serde_json::Value) -> Vec<serde_json::Value> {
    let Some(values) = values.as_object() else {
        return Vec::new();
    };
    let mut rows: Vec<serde_json::Value> = defs
        .iter()
        .filter_map(|d| {
            values.get(&d.key).map(|v| {
                json!({ "key": d.key, "label": d.label, "unit": d.unit,
                        "value": attribute_display(v), "number": v.is_number(), "active": d.active })
            })
        })
        .collect();
    // values of keys without a definition (should not happen) stay visible
    for (k, v) in values {
        if !defs.iter().any(|d| &d.key == k) {
            rows.push(json!({ "key": k, "label": k, "unit": "", "value": attribute_display(v), "number": v.is_number(), "active": false }));
        }
    }
    rows
}

/// Form fields `attr.<key>`: the active attributes of the item type, with
/// the stored (or submitted) value.
async fn attribute_fields(
    st: &AppState,
    rev: &Revision,
    submitted: Option<&std::collections::HashMap<String, String>>,
) -> AppResult<Vec<serde_json::Value>> {
    let defs = attributes::for_item_type(&st.db, &rev.item_type).await?;
    Ok(defs
        .iter()
        .map(|d| {
            let value = submitted
                .and_then(|s| s.get(&format!("attr.{}", d.key)).cloned())
                .unwrap_or_else(|| {
                    rev.attributes
                        .get(&d.key)
                        .map(attribute_text)
                        .unwrap_or_default()
                });
            json!({ "key": d.key, "label": d.label, "unit": d.unit, "data_type": d.data_type,
                    "choices": d.choices, "value": value })
        })
        .collect())
}

/// The 3D preview of a file: by its stored format, or by its name while
/// the format is not classified yet.
fn preview_of(file: &FileRecord) -> Option<PreviewFormat> {
    PreviewFormat::of_file(&file.format, &file.filename)
}

/// The file whose picture heads the revision page (#412): a native file with
/// a preview image (stored in the file or rendered from its 3D preview) –
/// the assembly before the part before a model file before the drawing, the
/// same order as the desktop app's main CAD file; the first by name on a tie.
/// The rule lives in `services::thumbnails` (also used by the lists, #420).
fn main_thumbnail(files: &[FileRecord]) -> Option<&FileRecord> {
    crate::services::thumbnails::pick_main_file(files)
}

/// Uses listed in the "Where used" card; a standard part can have tens of
/// thousands (the REST API and MCP have the full reports).
const WHERE_USED_SHOWN: usize = 200;

pub async fn show(
    State(st): State<AppState>,
    ctx: WebCtx,
    log: AccessCtx,
    Path(id): Path<Uuid>,
) -> AppResult<Response> {
    let me = &ctx.me;
    let rev = revisions::get(&st.db, me, RevisionId(id)).await?;
    access_log::record_revision(&st.db, &log, me, &rev, access_log::Kind::View).await?;
    let item = items::get(&st.db, me, rev.typed_item_id()).await?;
    // independent queries run concurrently
    let (
        all_revisions,
        file_versions,
        file_list,
        lines,
        where_used,
        outgoing,
        incoming,
        file_refs,
        file_referrers,
        item_impacts,
        watching,
        (rev_changes, hidden_changes),
        projects,
        open_requests,
    ) = tokio::try_join!(
        items::revisions(&st.db, me, item.id),
        files::versions_of_revision(&st.db, id),
        files::list(&st.db, me, id),
        bom::lines(&st.db, me, id),
        items::where_used(&st.db, me, item.id, WHERE_USED_SHOWN as i64 + 1),
        // reference tracking and change propagation
        references::outgoing(&st.db, me, id),
        references::incoming(&st.db, me, item.id),
        references::files_of_revision(&st.db, me, id),
        references::file_referrers(&st.db, me, id),
        impacts::for_item(&st.db, me, item.id),
        notifications::is_watching(&st.db, ctx.me.user_id(), "item", item.id),
        changes::for_revision(&st.db, me, id),
        // target groups for moving the item (only groups the user may edit)
        projects::editable_by(&st.db, &ctx.me),
        // change requests (ECR) on the item that are not finished
        requests::open_for_item(&st.db, me, item.id),
    )?;
    let (hidden_parents, hidden_incoming) = tokio::try_join!(
        items::hidden_parents(&st.db, me, item.id),
        references::incoming_hidden(&st.db, me, item.id),
    )?;
    let favorite =
        crate::services::personal::is_favorite(&st.db, ctx.me.user_id(), item.typed_id()).await?;
    // alternates and supersession of the item, superseded children of the BOM
    let child_ids: Vec<Uuid> = lines
        .iter()
        .filter(|l| !l.restricted)
        .map(|l| l.child_item_id)
        .collect();
    let (alternates, alternate_for, successor, predecessors, superseded) = tokio::try_join!(
        interchange::alternates(&st.db, me, item.id),
        interchange::alternate_for(&st.db, me, item.id),
        interchange::successor(&st.db, me, item.id),
        interchange::predecessors(&st.db, me, item.id),
        interchange::superseded_among(&st.db, me, &child_ids),
    )?;
    let superseded: serde_json::Map<String, serde_json::Value> = superseded
        .into_iter()
        .map(|(id, number)| (id.to_string(), json!(number)))
        .collect();
    let interchange = json!({
        "alternates": alternates,
        "alternate_for": alternate_for,
        "successor": successor,
        "predecessors": predecessors,
        "superseded": superseded,
        "can_edit": me.can_edit() && me.can_edit_project(item.project_id),
    });
    // Similar parts by the shape of its 3D model: one indexed query; a
    // missing signature is computed in the background – waited for briefly
    // only when the conversion is done (a quick job from the cached mesh,
    // or its cached failure), never for a conversion, so the page is not
    // held up.
    let wait = match similar::pick_file(&file_list, None) {
        Ok(Some((f, _))) if st.previews.is_converted(&f.sha256).await => {
            std::time::Duration::from_millis(1500)
        }
        _ => std::time::Duration::ZERO,
    };
    let similar_parts = match similar::for_files(
        &st,
        &ctx.me,
        &rev,
        &file_list,
        None,
        similar::Options {
            limit: 6,
            ignore_scale: false,
        },
        wait,
    )
    .await
    {
        Ok(report) => Some(report),
        Err(e) => {
            tracing::warn!(revision = %rev.id, error = %e, "similar part search failed");
            None
        }
    };
    // the picture next to the title block (#412), linked to its 3D view
    let main_thumbnail = main_thumbnail(&file_list).map(|f| {
        json!({
            "id": f.id,
            "filename": f.filename,
            "sha256": f.sha256,
            "preview": preview_of(f).is_some() || crate::drawing::supports(&f.format),
            "drawing": crate::drawing::supports(&f.format),
        })
    });
    // Native CAD files can only be viewed in 3D through a neutral export.
    let native_without_preview = !file_list.iter().any(|f| preview_of(f).is_some())
        && file_list.iter().any(|f| {
            f.format_info.is_some_and(|i| {
                matches!(
                    i.kind,
                    FormatKind::Part | FormatKind::Assembly | FormatKind::Model
                )
            })
        });
    // Result files the browser can show in 3D (VTK, VTU, VTP, FRD); a few
    // on the Results card (time series have dozens), all in the file list.
    let result_views: Vec<serde_json::Value> = file_list
        .iter()
        .filter(|f| preview_of(f).is_some_and(PreviewFormat::is_result))
        .take(3)
        .map(|f| json!({ "id": f.id, "filename": f.filename, "version": f.version }))
        .collect();
    // Rendered pictures of a simulation (PNG, JPEG, WebP, size-capped).
    let gallery: Vec<serde_json::Value> = file_list
        .iter()
        .filter(|f| simulations::is_gallery_image(&f.filename, f.size_bytes))
        .take(simulations::GALLERY_MAX_IMAGES)
        .map(|f| json!({ "id": f.id, "filename": f.filename, "version": f.version, "sha256": f.sha256 }))
        .collect();
    // The versions this page shows: uploads from its forms are based on them,
    // so a file that changed meanwhile is refused instead of overwritten.
    let file_bases = serde_json::Value::Object(
        file_list
            .iter()
            .map(|f| (f.filename.clone(), json!(f.version)))
            .collect(),
    )
    .to_string();
    // Design properties (SolidCraft) that differ from this revision (#367).
    let property_mismatches = files::property_mismatches(&rev, &file_list);
    // "Fill with AI…": report files to choose from, and whether the button
    // is offered (assistant configured, editor of the group, group has not
    // switched the assistant off).
    let report_files: Vec<String> = file_list
        .iter()
        .filter(|f| crate::services::assistant::is_report_file(&f.filename))
        .map(|f| f.filename.clone())
        .collect();
    let can_fill_with_ai = crate::services::assistant::enabled(&st)
        && me.can_edit()
        && me.can_edit_project(rev.project_id)
        && match rev.project_id {
            Some(p) => !crate::services::project_policy::denied_groups(
                &st.db,
                &[crate::services::project_policy::Interface::Assistant],
            )
            .await?
            .contains(&p),
            None => true,
        };
    // a KiCad project is viewed as the board of the same name
    let boards: std::collections::HashMap<String, Uuid> = file_list
        .iter()
        .filter(|f| f.format == "kicad-pcb")
        .filter_map(|f| Some((f.filename.rsplit_once('.')?.0.to_lowercase(), f.id)))
        .collect();
    let has_board = file_list.iter().any(|f| is_board_layer(&f.format));
    // Every file together with its version history (newest first).
    let attachments: Vec<serde_json::Value> = file_list
        .into_iter()
        .map(|f| {
            let versions: Vec<_> = file_versions.iter().filter(|v| v.file_id == f.id).collect();
            let preview = preview_of(&f).is_some();
            let mut value = json!(f);
            value["versions"] = json!(versions);
            value["preview"] = json!(preview);
            value["drawing"] = json!(crate::drawing::supports(&f.format));
            value["used_by"] = json!(used_by_warning(&f.filename, &file_referrers));
            if f.format == "kicad-project" {
                let board = f
                    .filename
                    .rsplit_once('.')
                    .map(|(stem, _)| stem.to_lowercase());
                value["board_preview"] = json!(board.and_then(|stem| boards.get(&stem)));
            }
            value
        })
        .collect();
    let mut entity_ids: Vec<Uuid> = all_revisions.iter().map(|r| r.id).collect();
    entity_ids.push(item.id);
    let history = audit::for_entities(&st.db, me, &entity_ids, 50).await?;
    let mut where_used = where_used;
    let where_used_more = where_used.len() > WHERE_USED_SHOWN;
    where_used.truncate(WHERE_USED_SHOWN);

    let state = revisions::state_of(&rev);
    // editable = checked out by me; can_work = could check out / add to a change
    let editable = revisions::ensure_editable(&rev, me).is_ok();
    let can_work = revisions::ensure_checkout_possible(&rev, me).is_ok();
    let item_has_open_revision = all_revisions
        .iter()
        .any(|r| revisions::state_of(r).is_open());
    let open_change = rev_changes
        .iter()
        .find(|c| changes::status_of(c).is_open())
        .cloned();
    let drafts = if can_work && open_change.is_none() {
        changes::drafts(&st.db, me)
            .await?
            .into_iter()
            .filter(|c| c.created_by == me.id || me.is_admin())
            .collect()
    } else {
        Vec::new()
    };
    let in_project = revisions::ensure_project_access(&rev, me).is_ok();
    let owner_manageable = match item.project_id {
        Some(p) => projects::is_manager(&st.db, me, p).await?,
        None => me.is_admin(),
    };
    let owner_candidates = if owner_manageable {
        ownership::owner_candidates(&st.db, item.project_id).await?
    } else {
        Vec::new()
    };
    let release = revisions::release_rule(&st.db, me, &rev).await?;
    let archive_info = crate::services::archive::info(&st.db, me, item.id).await?;
    let can = json!({
        "edit": editable,
        "checkout": can_work && rev.checked_out_by.is_none(),
        "checkin": rev.checked_out_by == Some(me.id),
        "cancel_checkout": release == revisions::Release::Yes,
        "release_with_reason": release == revisions::Release::WithReason,
        "revise": in_project && !item_has_open_revision,
        "obsolete": in_project && state == LifecycleState::Released,
        "delete": ((item.created_by == me.id && in_project) || me.is_admin())
            && all_revisions.len() == 1
            && state == LifecycleState::InWork
            && where_used.is_empty()
            && hidden_parents == 0
            && rev_changes.is_empty()
            && hidden_changes == 0,
        "master": in_project,
        "owner": owner_manageable,
        "add_to_change": can_work && open_change.is_none(),
        "acknowledge": me.can_edit() && me.can_edit_project(item.project_id),
    });
    // CAD files of this revision that lead to other items (assemblies, NX
    // models, STEP assemblies with external parts): offers "Create BOM from
    // CAD references"
    let cad_structure = file_refs.iter().any(|f| {
        matches!(
            f.format_kind,
            Some(FormatKind::Assembly | FormatKind::Model | FormatKind::Exchange)
        ) && f
            .references
            .iter()
            .any(|r| r.matches.iter().any(|m| !m.same_revision))
    });
    // the check-in box (#407): also a structure file by the rule of the
    // check-in step (e.g. an assembly whose parts are not in TeamCraft yet)
    let bom_structure =
        rev.checked_out_by == Some(me.id) && bom_references::has_structure(&st.db, rev.id).await?;
    let cad_differences = if lines.is_empty() {
        None
    } else {
        bom_references::differences(&st, me, id).await?
    };
    let files_hint = domain::files_hint(
        state,
        rev.checked_out_by,
        me.id,
        editable,
        can_work,
        in_project && !item_has_open_revision,
    );
    let suggestions = if editable {
        let children: Vec<String> = lines.iter().map(|l| l.child_number.clone()).collect();
        references::suggestions(&file_refs, &children, &outgoing)
    } else {
        references::Suggestions::default()
    };
    let (open_impacts, resolved_impacts): (Vec<_>, Vec<_>) = item_impacts
        .into_iter()
        .partition(|i| i.resolved_at.is_none());
    let reference_kinds: Vec<_> = ReferenceKind::ALL
        .iter()
        .map(|k| json!({ "value": k.as_str(), "label": k.label() }))
        .collect();
    let latest_id = all_revisions.first().map(|r| r.id);
    // Simulations: basis links and result values of a simulation revision;
    // for every other item the simulations based on it.
    let is_simulation = rev.item_type == ItemType::Simulation.as_str();
    let simulation = if is_simulation {
        let (bases, results, proposals) = tokio::try_join!(
            simulations::bases(&st.db, me, id),
            simulations::results(&st.db, me, id),
            result_proposals::list(&st.db, me, id, Some("pending"))
        )?;
        let out_of_date = bases.iter().filter(|b| b.out_of_date.is_some()).count();
        let roles: Vec<_> = BasisRole::ALL
            .iter()
            .map(|r| json!({ "value": r.as_str(), "label": r.label() }))
            .collect();
        json!({
            "summary": simulations::summarize(&results),
            "bases": bases,
            "results": results,
            "out_of_date": out_of_date,
            "roles": roles,
            "views": result_views,
            "images": gallery,
            "proposals": proposals,
            "can_decide": me.can_edit() && me.can_edit_project(rev.project_id),
            "can_fill_with_ai": can_fill_with_ai,
            "report_files": report_files,
        })
    } else {
        serde_json::Value::Null
    };
    let (based_simulations, hidden_simulations) = if is_simulation {
        (Vec::new(), 0)
    } else {
        simulations::based_on_item(&st.db, me, item.id).await?
    };
    // As-built: the build record and deviations of an as-built revision;
    // for a design (part, assembly, software) the units built to it.
    let as_built = if rev.item_type == ItemType::AsBuilt.as_str() {
        let (record, deviations, concessions) = tokio::try_join!(
            as_built::record(&st.db, me, id),
            as_built::deviations(&st.db, me, id),
            as_built::concession_review(&st.db, me, &rev)
        )?;
        json!({
            "record": record,
            "summary": as_built::summarize(&deviations),
            "deviations": deviations,
            "concessions": concessions,
            "kinds": DeviationKind::ALL
                .iter()
                .map(|k| json!({ "value": k.as_str(), "label": k.label() }))
                .collect::<Vec<_>>(),
            "dispositions": Disposition::ALL
                .iter()
                .map(|d| json!({ "value": d.as_str(), "label": d.label() }))
                .collect::<Vec<_>>(),
        })
    } else {
        serde_json::Value::Null
    };
    let can_be_built_to = ItemType::parse(&rev.item_type).is_some_and(ItemType::can_be_built_to);
    let (built_units, hidden_units) = if can_be_built_to {
        as_built::built_units(&st.db, me, item.id).await?
    } else {
        (Vec::new(), 0)
    };
    let rev_attributes = rev.attributes.clone();
    render(
        &st,
        &ctx,
        "revisions/show.html",
        json!({
            "rev": rev,
            "item": item,
            "release_reason": {
                "min": revisions::RELEASE_REASON_MIN,
                "max": revisions::RELEASE_REASON_MAX,
            },
            "revisions": all_revisions,
            "is_latest": latest_id == Some(rev.id),
            "latest_id": latest_id,
            "file_groups": super::file_groups(&me.preferred_cad, &attachments),
            "files": attachments,
            "file_bases": file_bases,
            "property_mismatches": property_mismatches,
            "native_without_preview": native_without_preview,
            "main_thumbnail": main_thumbnail,
            "has_board": has_board,
            "similar": similar_parts,
            "lines": lines,
            "cad_structure": cad_structure,
            "cad_differences": cad_differences,
            "bom_structure": bom_structure,
            "where_used": where_used,
            "interchange": interchange,
            "hidden": {
                "parents": hidden_parents,
                "incoming": hidden_incoming,
                "changes": hidden_changes,
                "simulations": hidden_simulations,
                "units": hidden_units,
            },
            "references": {
                "outgoing": outgoing,
                "incoming": incoming,
                "files": file_refs,
                "file_referrers": file_referrers,
                "suggestions": suggestions,
                "kinds": reference_kinds,
            },
            "impact_groups": impacts::group_by_dependent(open_impacts),
            "files_hint": {
                "kind": files_hint.as_str(),
                "can_revise": matches!(files_hint, domain::FilesHint::Frozen { can_revise: true }),
                "type_hint": domain::files_type_hint(&rev.item_type),
            },
            "simulation": simulation,
            "based_simulations": based_simulations,
            "as_built": as_built,
            "built_units": built_units,
            "can_be_built_to": can_be_built_to,
            "watching": watching,
            "favorite": favorite,
            "resolved_impacts": resolved_impacts,
            "changes": rev_changes,
            "open_requests": open_requests,
            "open_change": open_change,
            "drafts": drafts,
            "history": history,
            "archive": archive_info,
            "owner_candidates": owner_candidates,
            "projects": projects,
            "units": COMMON_UNITS,
            "where_used_more": where_used_more,
            "attribute_rows": attribute_rows(&attributes::list(&st.db, false).await?, &rev_attributes),
            "classifications": domain::Classification::ALL
                .iter()
                .map(|c| json!({ "value": c.as_str(), "label": c.label() }))
                .collect::<Vec<_>>(),
            "can": can,
            "max_upload_mb": st.config.max_upload_bytes / (1024 * 1024),
            "lifecycle": json!({
                "states": LifecycleState::ALL,
                "next": domain::rules_from(state),
                "rules": domain::LIFECYCLE_RULES,
            }),
        }),
    )
}

pub async fn edit_form(
    State(st): State<AppState>,
    ctx: WebCtx,
    Path(id): Path<Uuid>,
) -> AppResult<Response> {
    let rev = revisions::get(&st.db, &ctx.me, RevisionId(id)).await?;
    revisions::ensure_editable(&rev, &ctx.me)?;
    let fields = attribute_fields(&st, &rev, None).await?;
    render(
        &st,
        &ctx,
        "revisions/edit.html",
        json!({ "rev": rev, "error": null, "attribute_fields": fields,
                "materials": super::mass::material_options(&st).await? }),
    )
}

#[derive(Deserialize)]
pub struct RevisionForm {
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    material: String,
    #[serde(default)]
    mass_kg: String,
    #[serde(default)]
    unit_cost: String,
    /// Custom attribute fields `attr.<key>`.
    #[serde(flatten)]
    extra: std::collections::HashMap<String, String>,
}

impl RevisionForm {
    fn attribute_changes(&self) -> Vec<(String, String)> {
        self.extra
            .iter()
            .filter_map(|(k, v)| {
                k.strip_prefix("attr.")
                    .map(|key| (key.to_string(), v.clone()))
            })
            .collect()
    }
}

pub async fn update(
    State(st): State<AppState>,
    ctx: WebCtx,
    Path(id): Path<Uuid>,
    Form(form): Form<RevisionForm>,
) -> AppResult<Response> {
    let parsed = (|| -> AppResult<revisions::RevisionUpdate> {
        Ok(revisions::RevisionUpdate {
            name: form.name.clone(),
            description: form.description.clone(),
            material: form.material.clone(),
            mass_kg: domain::parse_decimal("Mass", Some(&form.mass_kg))?,
            unit_cost: domain::parse_decimal("Unit cost", Some(&form.unit_cost))?,
            attributes: form.attribute_changes(),
        })
    })();
    let result = match parsed {
        Ok(upd) => revisions::update(&st.db, &ctx.me, id, upd).await,
        Err(e) => Err(e),
    };
    match result {
        Ok(rev) => Ok(super::redirect_flash(
            &st,
            &format!("/revisions/{id}"),
            super::Flash::success(tr(
                ctx.lang,
                "flash.saved",
                &[("name", &revisions::label(&rev))],
            )),
        )),
        Err(e) if super::is_user_error(&e) => {
            // Re-render the form with the submitted values.
            let mut rev = revisions::get(&st.db, &ctx.me, RevisionId(id)).await?;
            rev.name = form.name;
            rev.description = form.description;
            rev.material = form.material;
            let fields = attribute_fields(&st, &rev, Some(&form.extra)).await?;
            let mut page = render(
                &st,
                &ctx,
                "revisions/edit.html",
                json!({ "rev": rev, "error": e.public_message(), "mass_raw": form.mass_kg,
                        "cost_raw": form.unit_cost, "attribute_fields": fields,
                        "materials": super::mass::material_options(&st).await? }),
            )?;
            *page.status_mut() = e.status();
            Ok(page)
        }
        Err(e) => Err(e),
    }
}

/// Where a lock action returns to: `?back=` (the vault explorer) or the revision page.
fn back_of(id: Uuid, query: &BackForm) -> String {
    match query.back.as_deref() {
        Some(back) => util::safe_redirect_target(Some(back)),
        None => format!("/revisions/{id}"),
    }
}

pub async fn checkout(
    State(st): State<AppState>,
    ctx: WebCtx,
    Path(id): Path<Uuid>,
    Query(query): Query<BackForm>,
) -> AppResult<Response> {
    let back = back_of(id, &query);
    let result = revisions::checkout(&st.db, &ctx.me, id).await;
    finish(&st, result, &back, |rev| {
        (
            back.clone(),
            tr(
                ctx.lang,
                "flash.revision.checked_out",
                &[("revision", &revisions::label(&rev))],
            ),
        )
    })
}

/// Check-in form (multipart): optional new file versions + comment; the files
/// are stored and the lock is released in one transaction.
pub async fn checkin(
    State(st): State<AppState>,
    ctx: WebCtx,
    Path(id): Path<Uuid>,
    Query(query): Query<BackForm>,
    mut multipart: Multipart,
) -> AppResult<Response> {
    let back = back_of(id, &query);
    let result = async {
        let rev = revisions::get(&st.db, &ctx.me, RevisionId(id)).await?;
        if rev.checked_out_by != Some(ctx.me.id) {
            return Err(AppError::Conflict(format!(
                "You have not checked out {}.",
                revisions::label(&rev)
            )));
        }
        let mut received = receive_uploads(&st, &mut multipart).await?;
        // Large files sent before in chunks by app.js (field `uploads`).
        let sessions =
            take_session_uploads(&st, &ctx.me, uploads::Scope::Revision(id), &mut received).await?;
        let options = files::CheckInOptions::from_field(
            received
                .fields
                .get("bom_from_references")
                .map(String::as_str),
        );
        let result = files::check_in_with(
            &st.db,
            &ctx.me,
            id,
            &received.uploads,
            &received.comment,
            options,
        )
        .await;
        if result.is_ok() {
            uploads::forget(&st.db, &st.vault, &sessions).await;
            warm_previews(&st, &received.uploads);
        }
        result
    }
    .await;
    finish(&st, result, &back, |(rev, stored, bom)| {
        let changed: Vec<String> = stored
            .iter()
            .filter(|s| s.changed)
            .map(|s| format!("{} v{}", s.filename, s.version))
            .collect();
        let message = if changed.is_empty() {
            tr(
                ctx.lang,
                "flash.revision.checked_in",
                &[("revision", &revisions::label(&rev))],
            )
        } else {
            tr(
                ctx.lang,
                "flash.revision.checked_in_with",
                &[
                    ("revision", &revisions::label(&rev)),
                    ("files", &changed.join(", ")),
                ],
            )
        };
        // what the BOM step changed (#407); nothing changed: no line
        let message = match bom.as_ref().and_then(|b| checkin_bom_summary(ctx.lang, b)) {
            Some(summary) => format!("{message} · {summary}"),
            None => message,
        };
        (back.clone(), message)
    })
}

#[derive(Deserialize)]
pub struct ReleaseForm {
    #[serde(default)]
    reason: Option<String>,
}

/// Releases the lock without changes (admins and managers: release someone
/// else's lock; a manager names a reason for an active member's lock).
pub async fn cancel_checkout(
    State(st): State<AppState>,
    ctx: WebCtx,
    Path(id): Path<Uuid>,
    Query(query): Query<BackForm>,
    Form(form): Form<ReleaseForm>,
) -> AppResult<Response> {
    let back = back_of(id, &query);
    let reason = form.reason;
    let result = revisions::cancel_checkout(&st.db, &ctx.me, id, reason.as_deref()).await;
    finish(&st, result, &back, |rev| {
        (
            back.clone(),
            tr(
                ctx.lang,
                "flash.revision.released_checkout",
                &[("revision", &revisions::label(&rev))],
            ),
        )
    })
}

pub async fn revise(
    State(st): State<AppState>,
    ctx: WebCtx,
    Path(id): Path<Uuid>,
) -> AppResult<Response> {
    let back = format!("/revisions/{id}");
    let result = revisions::revise(&st.db, &ctx.me, id).await;
    finish(&st, result, &back, |rev| {
        (
            format!("/revisions/{}", rev.id),
            tr(
                ctx.lang,
                "flash.revision.created",
                &[("revision", &revisions::label(&rev))],
            ),
        )
    })
}

pub async fn obsolete(
    State(st): State<AppState>,
    ctx: WebCtx,
    Path(id): Path<Uuid>,
) -> AppResult<Response> {
    let back = format!("/revisions/{id}");
    let result = revisions::obsolete(&st.db, &ctx.me, id).await;
    finish(&st, result, &back, |rev| {
        (
            back.clone(),
            tr(
                ctx.lang,
                "flash.revision.obsolete",
                &[("revision", &revisions::label(&rev))],
            ),
        )
    })
}

pub(crate) fn multipart_error(e: MultipartError) -> AppError {
    if e.status() == StatusCode::PAYLOAD_TOO_LARGE {
        AppError::PayloadTooLarge("The upload exceeds the configured size limit.".into())
    } else {
        AppError::BadRequest(format!("Upload failed: {}", e.body_text()))
    }
}

/// Files and the comment field of a multipart upload.
#[derive(Default)]
pub(crate) struct Received {
    pub uploads: Vec<files::Upload>,
    pub comment: String,
    /// Every other text field of the form.
    pub fields: std::collections::HashMap<String, String>,
}

/// Streams every `file` field of a multipart request into the vault and
/// collects the `comment` and all other text fields. Nothing is registered in
/// the database yet.
/// Shared with the REST API.
pub(crate) async fn receive_uploads(
    st: &AppState,
    multipart: &mut Multipart,
) -> AppResult<Received> {
    let mut received = Received::default();
    while let Some(mut field) = multipart.next_field().await.map_err(multipart_error)? {
        match field.name() {
            Some("comment") => {
                received.comment = field.text().await.map_err(multipart_error)?;
            }
            Some("file") => {
                let filename = field.file_name().map(str::to_string).unwrap_or_default();
                if filename.trim().is_empty() {
                    continue; // empty <input type=file>
                }
                let content_type = files::clean_content_type(field.content_type());
                let mut upload = st.vault.begin_upload(st.config.max_upload_bytes).await?;
                while let Some(chunk) = field.chunk().await.map_err(multipart_error)? {
                    upload.write(&chunk).await?;
                }
                let blob = upload.finish().await?;
                received
                    .uploads
                    .push(files::Upload::classify(&st.vault, blob, filename, &content_type).await);
            }
            Some(other) => {
                let name = other.to_string();
                let value = field.text().await.map_err(multipart_error)?;
                received.fields.insert(name, value);
            }
            None => {}
        }
    }
    // Optimistic concurrency: the versions the uploads are based on.
    if let Some(raw) = received.fields.get("bases") {
        let bases = files::parse_bases(raw)?;
        files::apply_bases(&mut received.uploads, &bases);
    }
    // Where the files sit in the project group (the desktop working folder).
    let (folder, folders) = files::parse_folders(
        received.fields.get("folder").map(String::as_str),
        received.fields.get("folders").map(String::as_str),
    )?;
    files::apply_folders(&mut received.uploads, folder.as_deref(), &folders);
    // The duplicate guard of new files (#359), off unless the client asks.
    let guard = clash_guard(&received);
    for upload in &mut received.uploads {
        upload.guard = guard;
    }
    Ok(received)
}

/// The duplicate guard of a multipart upload or check-in: the text fields
/// `refuse_clash` and `refuse_same_name` (`services::file_check`).
fn clash_guard(received: &Received) -> ClashGuard {
    ClashGuard::from_fields(
        received.fields.get("refuse_clash").map(String::as_str),
        received.fields.get("refuse_same_name").map(String::as_str),
    )
}

/// Upload into a revision that is checked out by the actor (new files or new
/// versions). Shared with the REST API.
pub(crate) async fn upload_files(
    st: &AppState,
    actor: &Actor,
    revision_id: Uuid,
    multipart: &mut Multipart,
) -> AppResult<Vec<files::Stored>> {
    files::ensure_can_attach(&st.db, actor, revision_id).await?;
    let mut received = receive_uploads(st, multipart).await?;
    let sessions = take_session_uploads(
        st,
        actor,
        uploads::Scope::Revision(revision_id),
        &mut received,
    )
    .await?;
    let stored = files::attach(
        &st.db,
        actor,
        revision_id,
        &received.uploads,
        &received.comment,
    )
    .await?;
    uploads::forget(&st.db, &st.vault, &sessions).await;
    warm_previews(st, &received.uploads);
    Ok(stored)
}

/// Adds the chunked uploads listed in the `uploads` field (ids of complete
/// `/api/v1/uploads` sessions of the actor) to the received files, so large
/// files join a multipart upload or check-in – stored in the same
/// transaction. A session's own base and folder win over the `bases`,
/// `folders` and `folder` fields; its duplicate guard and the one of the
/// `refuse_clash` / `refuse_same_name` fields both apply. Returns the session
/// ids, to be forgotten once the versions are stored.
pub(crate) async fn take_session_uploads(
    st: &AppState,
    actor: &Actor,
    scope: uploads::Scope,
    received: &mut Received,
) -> AppResult<Vec<Uuid>> {
    let Some(raw) = received.fields.get("uploads") else {
        return Ok(Vec::new());
    };
    let ids = uploads::parse_ids(raw)?;
    let bases = match received.fields.get("bases") {
        Some(raw) => files::parse_bases(raw)?,
        None => Default::default(),
    };
    let (folder, folders) = files::parse_folders(
        received.fields.get("folder").map(String::as_str),
        received.fields.get("folders").map(String::as_str),
    )?;
    let guard = clash_guard(received);
    for id in &ids {
        let mut upload = uploads::complete_in(&st.db, &st.vault, actor, *id, scope).await?;
        let key = files::stored_name(&upload.filename).to_lowercase();
        if upload.base.is_none() {
            upload.base = bases.get(&key).cloned();
        }
        if upload.folder.is_none() {
            upload.folder = folders.get(&key).cloned().or_else(|| folder.clone());
        }
        upload.guard = upload.guard.or(guard);
        received.uploads.push(upload);
    }
    Ok(ids)
}

/// Starts the 3D preview conversion of freshly stored files in the
/// background, so the first viewer gets the model at once – together with
/// the shape signature for the similar part search.
pub(crate) fn warm_previews(st: &AppState, uploads: &[files::Upload]) {
    for upload in uploads {
        match PreviewFormat::of(&upload.filename) {
            Some(format) if format.is_point_cloud() => {
                st.previews.warm(&st.vault, &upload.blob.sha256, format)
            }
            Some(format) => {
                similar::spawn_ensure(st, &upload.blob.sha256, format);
            }
            None => {}
        }
    }
}

pub async fn upload(
    State(st): State<AppState>,
    ctx: WebCtx,
    Path(id): Path<Uuid>,
    mut multipart: Multipart,
) -> AppResult<Response> {
    let back = format!("/revisions/{id}#files");
    let result = upload_files(&st, &ctx.me, id, &mut multipart).await;
    finish(&st, result, &back, |stored| {
        let names: Vec<String> = stored
            .iter()
            .map(|s| {
                if s.changed {
                    format!("{} v{}", s.filename, s.version)
                } else {
                    tr(ctx.lang, "flash.file.unchanged", &[("name", &s.filename)])
                }
            })
            .collect();
        (
            back.clone(),
            tr(
                ctx.lang,
                "flash.file.uploaded",
                &[("files", &names.join(", "))],
            ),
        )
    })
}

/// Who downloads what: the audit record of a download whose content does not
/// match its checksum names them.
pub(crate) struct DownloadOf<'a> {
    pub actor: &'a Actor,
    pub entity_type: &'static str,
    pub entity_id: Uuid,
}

/// The body of a whole-blob download, hashed while it streams (threat model
/// F8, [`crate::vault::VerifiedBlob`]): on a mismatch the body ends short,
/// the error is logged and an audit record `vault.checksum_mismatch` is
/// written. Range answers check the blob before they start
/// ([`blob_response_ranged`]).
pub(crate) async fn verified_body(
    st: &AppState,
    sha256: &str,
    size: i64,
    filename: &str,
    of: DownloadOf<'_>,
) -> AppResult<Body> {
    let pool = st.db.clone();
    let actor = of.actor.clone();
    let (entity_type, entity_id) = (of.entity_type, of.entity_id);
    let (expected, filename) = (sha256.to_string(), filename.to_string());
    let blob = st
        .vault
        .open_verified(sha256, u64::try_from(size).unwrap_or(0))
        .await?
        .on_mismatch(Box::new(move |actual, bytes| {
            tokio::spawn(async move {
                let recorded = async {
                    let mut conn = pool.acquire().await?;
                    audit::record(
                        &mut conn,
                        Some(&actor),
                        "vault.checksum_mismatch",
                        entity_type,
                        Some(entity_id),
                        format!(
                            "Download of {filename} aborted: the stored content does not match \
                             its checksum (run `teamcraft vault check --verify-hashes`)"
                        ),
                        serde_json::json!({ "sha256": expected, "actual": actual, "bytes": bytes }),
                    )
                    .await
                };
                if let Err(e) = recorded.await {
                    tracing::error!(error = %e, "recording the checksum mismatch failed");
                }
            });
        }));
    Ok(Body::from_stream(ReaderStream::new(blob)))
}

/// Streams a blob from the vault as a download, checking its hash.
pub(crate) async fn blob_response(
    st: &AppState,
    sha256: &str,
    filename: &str,
    content_type: &str,
    size: i64,
    of: DownloadOf<'_>,
) -> AppResult<Response> {
    let body = verified_body(st, sha256, size, filename, of).await?;
    Response::builder()
        .header(
            header::CONTENT_TYPE,
            cadformat::served_content_type(content_type),
        )
        .header(header::CONTENT_LENGTH, size)
        .header(
            header::CONTENT_DISPOSITION,
            util::content_disposition(filename),
        )
        .header(header::CACHE_CONTROL, "private, no-cache")
        .header("x-content-sha256", sha256)
        .body(body)
        .map_err(|e| {
            AppError::Other(anyhow::anyhow!(
                "building the download response failed: {e}"
            ))
        })
}

/// [`blob_response`] that answers `Range` / `If-Range` (a client resuming
/// a download half-way, see `httprange`): `206` with the asked bytes, `416`
/// past the end, otherwise the whole file. Every answer names
/// `Accept-Ranges: bytes` and the ETag `"<sha256>"`. The whole file is
/// hash-checked while it streams. Before a range is sent, the blob is checked
/// once ([`crate::vault::Vault::verify_once`]); a changed one is refused and
/// recorded like a mismatch of a whole download.
pub(crate) async fn blob_response_ranged(
    st: &AppState,
    sha256: &str,
    filename: &str,
    content_type: &str,
    size: i64,
    headers: &HeaderMap,
    of: DownloadOf<'_>,
) -> AppResult<Response> {
    use tokio::io::{AsyncReadExt, AsyncSeekExt};
    let etag = httprange::etag_of(sha256);
    let total = u64::try_from(size).unwrap_or(0);
    let value = |name: header::HeaderName| headers.get(name).and_then(|v| v.to_str().ok());
    let decision = httprange::decide(value(header::RANGE), value(header::IF_RANGE), &etag, total);
    let built = match decision {
        httprange::RangeDecision::Full => {
            let mut response = blob_response(st, sha256, filename, content_type, size, of).await?;
            let h = response.headers_mut();
            h.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
            if let Ok(v) = HeaderValue::from_str(&etag) {
                h.insert(header::ETAG, v);
            }
            return Ok(response);
        }
        httprange::RangeDecision::Unsatisfiable => Response::builder()
            .status(StatusCode::RANGE_NOT_SATISFIABLE)
            .header(header::ACCEPT_RANGES, "bytes")
            .header(header::ETAG, &etag)
            .header(header::CONTENT_RANGE, format!("bytes */{total}"))
            .body(Body::empty()),
        httprange::RangeDecision::Partial { start, end } => {
            if !st.vault.verify_once(sha256).await? {
                let mut conn = st.db.acquire().await?;
                audit::record(
                    &mut conn,
                    Some(of.actor),
                    "vault.checksum_mismatch",
                    of.entity_type,
                    Some(of.entity_id),
                    format!(
                        "Download of {filename} refused: the stored content does not match its \
                         checksum (run `teamcraft vault check --verify-hashes`)"
                    ),
                    serde_json::json!({ "sha256": sha256 }),
                )
                .await?;
                return Err(AppError::Other(anyhow::anyhow!(
                    "the stored content of {filename} does not match its checksum {sha256}"
                )));
            }
            let mut file = st.vault.open_blob(sha256).await?;
            file.seek(std::io::SeekFrom::Start(start))
                .await
                .map_err(AppError::Io)?;
            let len = end - start + 1;
            Response::builder()
                .status(StatusCode::PARTIAL_CONTENT)
                .header(
                    header::CONTENT_TYPE,
                    cadformat::served_content_type(content_type),
                )
                .header(header::CONTENT_LENGTH, len)
                .header(
                    header::CONTENT_RANGE,
                    format!("bytes {start}-{end}/{total}"),
                )
                .header(
                    header::CONTENT_DISPOSITION,
                    util::content_disposition(filename),
                )
                .header(header::ACCEPT_RANGES, "bytes")
                .header(header::ETAG, &etag)
                .header(header::CACHE_CONTROL, "private, no-cache")
                .header("x-content-sha256", sha256)
                .body(Body::from_stream(ReaderStream::new(file.take(len))))
        }
    };
    built.map_err(|e| {
        AppError::Other(anyhow::anyhow!(
            "building the download response failed: {e}"
        ))
    })
}

/// Current version of a file (resumable with `Range`). Shared with the REST API.
pub(crate) async fn file_response(
    st: &AppState,
    me: &Actor,
    log: &AccessCtx,
    file_id: Uuid,
    headers: &HeaderMap,
) -> AppResult<Response> {
    let f = files::get(&st.db, me, file_id).await?;
    log_file(st, log, me, f.id, &f.filename).await?;
    blob_response_ranged(
        st,
        &f.sha256,
        &f.filename,
        &f.content_type,
        f.size_bytes,
        headers,
        DownloadOf {
            actor: me,
            entity_type: "file",
            entity_id: f.id,
        },
    )
    .await
}

/// A specific version of a file (`name.v2.ext`, resumable with `Range`).
/// Shared with the REST API.
pub(crate) async fn version_response(
    st: &AppState,
    me: &Actor,
    log: &AccessCtx,
    version_id: Uuid,
    headers: &HeaderMap,
) -> AppResult<Response> {
    let (v, filename) = files::get_version(&st.db, me, version_id).await?;
    log_file(st, log, me, v.file_id, &filename).await?;
    let versioned = match filename.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => format!("{stem}.v{}.{ext}", v.version),
        _ => format!("{filename}.v{}", v.version),
    };
    blob_response_ranged(
        st,
        &v.sha256,
        &versioned,
        &v.content_type,
        v.size_bytes,
        headers,
        DownloadOf {
            actor: me,
            entity_type: "file_version",
            entity_id: v.id,
        },
    )
    .await
}

pub async fn download(
    State(st): State<AppState>,
    WebUser(me): WebUser,
    log: AccessCtx,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> AppResult<Response> {
    file_response(&st, &me, &log, id, &headers).await
}

/// The thumbnail of a format that is rendered from its 3D preview (NX
/// parts and assemblies). A part's image is cached by its content and drawn
/// from its cached preview mesh (converted first, in the isolated preview
/// process); an assembly's image sits next to its composed preview, whose
/// name depends on the components used. `None` when the format is not
/// rendered or there is no 3D preview (a drawing, an assembly without any
/// part in TeamCraft) – the image stored in the file is used then.
async fn rendered_thumbnail(
    st: &AppState,
    me: &Actor,
    file: &FileRecord,
    cache: &std::path::Path,
) -> AppResult<Option<thumbnail::Thumbnail>> {
    if crate::drawing::supports(&file.format) {
        return drawing_thumbnail(st, file, cache).await;
    }
    let Some(preview) = crate::preview::PreviewFormat::of_format(&file.format) else {
        return Ok(None);
    };
    if !thumbnail::rendered(&file.format) {
        return Ok(None);
    }
    let sha256 = file.sha256.clone();
    let blocking_failed =
        |e: tokio::task::JoinError| AppError::Other(anyhow::anyhow!("thumbnail task failed: {e}"));
    let store_failed =
        |e: std::io::Error| AppError::Other(anyhow::anyhow!("cannot store the thumbnail: {e}"));
    // An image in the cache is answered at once. Only a missing one is drawn,
    // through `Previews::render`: a few at a time, and once per image however
    // many requests ask for it (a folder of new parts asks for all of them).
    // a KiCad board is always composed: the board alone would lack its models
    let mesh = if preview == crate::preview::PreviewFormat::KicadPcb {
        Err(AppError::not_found(""))
    } else {
        st.previews.mesh(&st.vault, &sha256, preview).await
    };
    if !preview.may_be_assembly() && mesh.is_err() {
        // only assemblies are put together from their parts
        return Ok(None);
    }
    if let Ok(mesh_path) = mesh {
        let cache = cache.to_path_buf();
        let known = {
            let (cache, sha256) = (cache.clone(), sha256.clone());
            tokio::task::spawn_blocking(move || thumbnail::lookup(&cache, &sha256))
                .await
                .map_err(blocking_failed)?
                .map_err(store_failed)?
        };
        if let Some(Some(known)) = known {
            return Ok(Some(known));
        }
        let key = format!("thumbnail of {sha256}");
        return st
            .previews
            .render(
                &key,
                move || -> std::io::Result<Option<thumbnail::Thumbnail>> {
                    if let Some(Some(known)) = thumbnail::lookup(&cache, &sha256)? {
                        return Ok(Some(known));
                    }
                    let Some(image) = thumbnail::render_mesh(&std::fs::read(mesh_path)?) else {
                        return Ok(None);
                    };
                    thumbnail::store(&cache, &sha256, Some(&image))?;
                    Ok(Some(image))
                },
            )
            .await?
            .map_err(store_failed);
    }
    let Some(mesh_path) = crate::services::assemblies::mesh(
        st,
        me,
        file.revision_id,
        &sha256,
        &file.format,
        None,
        None,
        true,
        true,
    )
    .await?
    else {
        return Ok(None);
    };
    // the picture's own version, so that a new way of drawing replaces it
    let png = mesh_path.with_extension(format!("t{}.png", thumbnail::CACHE_VERSION));
    let stored = |bytes| thumbnail::Thumbnail {
        content_type: "image/png",
        bytes,
    };
    if let Ok(bytes) = tokio::fs::read(&png).await {
        return Ok(Some(stored(bytes)));
    }
    st.previews
        .render(&png.to_string_lossy(), {
            let png = png.clone();
            move || -> std::io::Result<Option<thumbnail::Thumbnail>> {
                if let Ok(bytes) = std::fs::read(&png) {
                    return Ok(Some(stored(bytes)));
                }
                let Some(image) = thumbnail::render_mesh(&std::fs::read(&mesh_path)?) else {
                    return Ok(None);
                };
                let tmp = png.with_extension(format!("{}.tmp", Uuid::new_v4().simple()));
                std::fs::write(&tmp, &image.bytes)?;
                std::fs::rename(&tmp, &png)?;
                Ok(Some(image))
            }
        })
        .await?
        .map_err(store_failed)
}

/// The thumbnail of a 2D drawing, drawn from its cached preview. `None` when
/// the drawing has no preview.
async fn drawing_thumbnail(
    st: &AppState,
    file: &FileRecord,
    cache: &std::path::Path,
) -> AppResult<Option<thumbnail::Thumbnail>> {
    let path = match st
        .previews
        .drawing(&st.vault, &file.sha256, &file.format)
        .await
    {
        Ok(path) => path,
        Err(AppError::BadRequest(_)) => return Ok(None),
        Err(e) => return Err(e),
    };
    let (cache, sha256) = (cache.to_path_buf(), file.sha256.clone());
    st.previews
        .render(
            &format!("thumbnail of {sha256}"),
            move || -> anyhow::Result<Option<thumbnail::Thumbnail>> {
                if let Some(Some(known)) = thumbnail::lookup(&cache, &sha256)? {
                    return Ok(Some(known));
                }
                let found: crate::drawing::Drawing = serde_json::from_slice(&std::fs::read(path)?)?;
                let image = crate::drawing::png(&found, thumbnail::RENDERED_SIZE).map(|bytes| {
                    thumbnail::Thumbnail {
                        content_type: "image/png",
                        bytes,
                    }
                });
                if let Some(image) = &image {
                    thumbnail::store(&cache, &sha256, Some(image))?;
                }
                Ok(image)
            },
        )
        .await?
        .map_err(AppError::Other)
}

/// The preview image of a CAD file, read once and cached next to the 3D
/// previews: stored inside the file (Inventor, Solid Edge, SolidWorks, NX
/// assemblies and drawings) or rendered from the 3D preview (NX parts,
/// SOLIDWORKS parts and assemblies).
/// Shared with the REST API.
/// An `If-None-Match` with the image's ETag (`"<sha256>-thumb<N>"`) answers
/// 304 without reading or rendering the image again – except for formats
/// whose picture may be composed from component parts (assemblies).
pub(crate) async fn thumbnail_response(
    st: &AppState,
    me: &Actor,
    file_id: Uuid,
    request: &HeaderMap,
) -> AppResult<Response> {
    let f = files::get(&st.db, me, file_id).await?;
    if !thumbnail::supports(&f.format) {
        return Err(AppError::not_found(
            "Files of this type have no embedded preview image.",
        ));
    }
    let etag = format!("\"{}-thumb{}\"", f.sha256, thumbnail::CACHE_VERSION);
    // An assembly's picture may be put together from its parts' previews
    // (`services::assemblies`): it changes with a component while the
    // assembly file – and so its ETag – stays the same. Only a picture that
    // depends on the file alone answers 304.
    let composed = thumbnail::rendered(&f.format)
        && crate::preview::PreviewFormat::of_format(&f.format).is_some_and(|p| p.may_be_assembly());
    let not_modified = !composed
        && request
            .get(header::IF_NONE_MATCH)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.split(',').any(|t| t.trim() == etag));
    if not_modified {
        return Response::builder()
            .status(StatusCode::NOT_MODIFIED)
            .header(header::CACHE_CONTROL, "private, no-cache")
            .header(header::ETAG, etag)
            .body(Body::empty())
            .map_err(|e| {
                AppError::Other(anyhow::anyhow!(
                    "building the thumbnail response failed: {e}"
                ))
            });
    }
    let blob = st.vault.object_path(&f.sha256)?;
    let cache = st.vault.root().join("previews");
    let found = match rendered_thumbnail(st, me, &f, &cache).await? {
        Some(rendered) => Some(rendered),
        None => thumbnail::cached_isolated(&cache, &f.sha256, &blob).await?,
    };
    let Some(image) = found else {
        return Err(AppError::not_found(format!(
            "{} has no embedded preview image.",
            f.filename
        )));
    };
    let mut response = Response::builder()
        .header(header::CONTENT_TYPE, image.content_type)
        .header(header::CACHE_CONTROL, "private, no-cache")
        .header(header::ETAG, etag)
        .body(Body::from(image.bytes))
        .map_err(|e| {
            AppError::Other(anyhow::anyhow!(
                "building the thumbnail response failed: {e}"
            ))
        })?;
    if composed {
        response.extensions_mut().insert(Composed);
    }
    Ok(response)
}

pub async fn thumbnail(
    State(st): State<AppState>,
    WebUser(me): WebUser,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> AppResult<Response> {
    thumbnail_response(&st, &me, id, &headers).await
}

/// The main thumbnail of a revision (#420): the picture of its main CAD
/// file (see `services::thumbnails`), 404 when no file has one. Reading the
/// revision checks the actor's rights (a hidden project group answers 404).
/// Shared with the REST API.
pub(crate) async fn revision_thumbnail_response(
    st: &AppState,
    me: &Actor,
    revision_id: Uuid,
    request: &HeaderMap,
) -> AppResult<Response> {
    let rev = revisions::get(&st.db, me, RevisionId(revision_id)).await?;
    let file_list = files::list(&st.db, me, rev.id).await?;
    let Some(main) = main_thumbnail(&file_list) else {
        return Err(AppError::not_found("This revision has no preview image."));
    };
    thumbnail_response(st, me, main.id, request).await
}

pub async fn revision_thumbnail(
    State(st): State<AppState>,
    WebUser(me): WebUser,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> AppResult<Response> {
    revision_thumbnail_response(&st, &me, id, &headers).await
}

pub async fn download_version(
    State(st): State<AppState>,
    WebUser(me): WebUser,
    log: AccessCtx,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> AppResult<Response> {
    version_response(&st, &me, &log, id, &headers).await
}

/// 3D preview page of the current version of a file.
pub async fn preview(
    State(st): State<AppState>,
    ctx: WebCtx,
    Path(id): Path<Uuid>,
    Query(query): Query<MeshQuery>,
) -> AppResult<Response> {
    let file = files::get(&st.db, &ctx.me, id).await?;
    let current = file.version;
    preview_page(&st, &ctx, file, current, query).await
}

/// The where-used warning of a file before it is removed: the readable CAD
/// files of other items that reference it ("ASM-000001/B frame.iam", at most
/// three named, then "and n more"); empty when nothing references it.
fn used_by_warning(
    filename: &str,
    referrers: &[crate::services::references::FileReferrer],
) -> String {
    let users: Vec<String> = referrers
        .iter()
        .filter(|r| r.referenced.eq_ignore_ascii_case(filename))
        .map(|r| format!("{}/{} {}", r.item_number, r.revision_code, r.filename))
        .collect();
    match users.len() {
        0 => String::new(),
        n => {
            let named = users[..n.min(3)].join(", ");
            let more = if n > 3 {
                format!(" and {} more", n - 3)
            } else {
                String::new()
            };
            format!(
                " It is still referenced by {n} file{} of other items: {named}{more} – their references break.",
                if n == 1 { "" } else { "s" }
            )
        }
    }
}

#[derive(Deserialize)]
pub struct NoteBody {
    x: f64,
    y: f64,
    z: f64,
    body: String,
}

/// `GET /file-versions/{id}/annotations`: the 3D notes (JSON, viewer.js).
pub async fn annotations(
    State(st): State<AppState>,
    crate::auth::WebUser(me): crate::auth::WebUser,
    Path(id): Path<Uuid>,
) -> AppResult<axum::Json<Value>> {
    let notes = crate::services::annotations::list(&st.db, &me, id).await?;
    Ok(axum::Json(json!(notes)))
}

/// `POST /file-versions/{id}/annotations`: pins a note (JSON, viewer.js).
pub async fn add_annotation(
    State(st): State<AppState>,
    crate::auth::WebUser(me): crate::auth::WebUser,
    Path(id): Path<Uuid>,
    crate::api::ApiJson(body): crate::api::ApiJson<NoteBody>,
) -> AppResult<axum::Json<Value>> {
    let note = crate::services::annotations::add(
        &st.db,
        &me,
        id,
        crate::services::annotations::NewAnnotation {
            x: body.x,
            y: body.y,
            z: body.z,
            body: body.body,
        },
    )
    .await?;
    Ok(axum::Json(json!(note)))
}

/// `POST /annotations/{id}/delete`: removes a note (JSON, viewer.js).
pub async fn remove_annotation(
    State(st): State<AppState>,
    crate::auth::WebUser(me): crate::auth::WebUser,
    Path(id): Path<Uuid>,
) -> AppResult<axum::Json<Value>> {
    crate::services::annotations::remove(&st.db, &me, id).await?;
    Ok(axum::Json(json!({ "deleted": true })))
}

/// 3D preview page of a specific (older) version of a file.
pub async fn preview_version(
    State(st): State<AppState>,
    ctx: WebCtx,
    Path(id): Path<Uuid>,
    Query(query): Query<MeshQuery>,
) -> AppResult<Response> {
    let (version, _) = files::get_version(&st.db, &ctx.me, id).await?;
    let file = files::get(&st.db, &ctx.me, version.file_id).await?;
    preview_page(&st, &ctx, file, version.version, query).await
}

fn no_preview() -> AppError {
    AppError::BadRequest(
        "There is no 3D preview for this file type – meshes (STL, OBJ, PLY, 3MF, glTF, …), \
         point clouds, STEP and simulation results (VTK, VTU, VTP, CalculiX FRD) are \
         supported; attach a STEP export of native CAD files."
            .into(),
    )
}

async fn preview_page(
    st: &AppState,
    ctx: &WebCtx,
    file: FileRecord,
    version: i32,
    query: MeshQuery,
) -> AppResult<Response> {
    if crate::drawing::supports(&file.format) {
        return drawing_page(st, ctx, file, version).await;
    }
    let view = query.view;
    let format = preview_of(&file).ok_or_else(no_preview)?;
    let (versions, rev) = tokio::try_join!(
        files::versions(&st.db, &ctx.me, file.id),
        revisions::get(&st.db, &ctx.me, RevisionId(file.revision_id))
    )?;
    let shown = versions
        .iter()
        .find(|v| v.version == version)
        .cloned()
        .ok_or_else(|| AppError::not_found("File version not found."))?;
    // earlier/later models of the same file for the graphical comparison
    // (meshes only: point clouds and result fields are not overlaid)
    let compare = if format.is_point_cloud() || format.is_result() {
        Vec::new()
    } else {
        files::compare_candidates(&st.db, &ctx.me, file.id, &shown.sha256).await?
    };
    // the design views of an Inventor assembly (a switch over the canvas
    // when there are two or more); the chosen one when the file has it
    let views = crate::services::assemblies::design_views(st, &shown.sha256, &file.format)
        .await?
        .filter(|v| v.views.len() > 1);
    let chosen = views.as_ref().map(|v| {
        view.as_deref()
            .filter(|name| v.get(name).is_some())
            .unwrap_or(v.default_view())
            .to_string()
    });
    let view_param = match (&views, &chosen) {
        (Some(v), Some(c)) if c != v.default_view() => Some(c.clone()),
        _ => None,
    };
    // its model states, likewise; which one was active cannot always be told
    let states = crate::services::assemblies::model_states(st, &shown.sha256, &file.format)
        .await?
        .filter(|s| s.states.len() > 1);
    let chosen_state = states.as_ref().and_then(|s| {
        query
            .model_state
            .as_deref()
            .filter(|name| s.has(name))
            .or(s.active())
            .map(str::to_string)
    });
    let state_param = chosen_state.clone().filter(|c| {
        states
            .as_ref()
            .is_some_and(|s| s.active() != Some(c.as_str()))
    });
    // an Inventor part that may show another model state than [Primary]
    let state_note = if format.has_exact_solid() {
        crate::services::step_export::state_note(st, &shown.sha256).await?
    } else {
        None
    };
    // start the conversion while the browser loads the page (with the
    // shape signature, unless it is a point cloud)
    if format.is_point_cloud() {
        st.previews.warm(&st.vault, &shown.sha256, format);
    } else {
        similar::spawn_ensure(st, &shown.sha256, format);
    }
    let space_mouse = crate::services::users::space_mouse(&st.db, &ctx.me).await?;
    // what a KiCad board preview does not show
    let board_notes = if format == crate::preview::PreviewFormat::KicadPcb {
        crate::services::assemblies::board_notes(st, &ctx.me, file.revision_id, &shown.sha256)
            .await?
    } else {
        Vec::new()
    };
    render(
        st,
        ctx,
        "files/preview.html",
        json!({
            "file": file,
            "shown": shown,
            "is_current": shown.version == file.version,
            "versions": versions,
            "compare": compare,
            "rev": rev,
            "format": format.as_str(),
            "is_brep": format.is_brep(),
            "is_points": format.is_point_cloud(),
            "is_result": format.is_result(),
            "exact_solid": format.has_exact_solid(),
            // Measure asks for the dimensions of the part that was clicked
            "exact_parts": format == crate::preview::PreviewFormat::InvAssembly,
            "state_note": state_note,
            "board_notes": board_notes,
            "design_views": views.as_ref().map(|v| v.views.iter().map(|d| json!({
                "name": d.name,
                "hidden": d.hidden_components(),
            })).collect::<Vec<_>>()),
            "active_view": views.as_ref().and_then(|v| v.active.clone()),
            "chosen_view": chosen,
            "view_param": view_param,
            "model_states": states.as_ref().map(|s| s.states.iter().map(|m| &m.name).collect::<Vec<_>>()),
            "active_state": states.as_ref().and_then(|s| s.active()),
            "chosen_state": chosen_state,
            "state_param": state_param,
            "space_mouse": space_mouse.to_json(),
        }),
    )
}

/// The 2D preview page of a drawing (`shared/js/drawing.js`).
async fn drawing_page(
    st: &AppState,
    ctx: &WebCtx,
    file: FileRecord,
    version: i32,
) -> AppResult<Response> {
    let (versions, rev) = tokio::try_join!(
        files::versions(&st.db, &ctx.me, file.id),
        revisions::get(&st.db, &ctx.me, RevisionId(file.revision_id))
    )?;
    let shown = versions
        .iter()
        .find(|v| v.version == version)
        .cloned()
        .ok_or_else(|| AppError::not_found("File version not found."))?;
    render(
        st,
        ctx,
        "files/drawing.html",
        json!({
            "file": file,
            "rev": rev,
            "shown": shown,
            "is_current": shown.version == file.version,
            "versions": versions,
        }),
    )
}

/// The 2D preview of a drawing as JSON ([`crate::drawing::Drawing`]). Shared
/// with the REST API; the caller has checked that the file may be read.
pub(crate) async fn drawing_response(
    st: &AppState,
    file: &FileRecord,
    sha256: &str,
    request: &HeaderMap,
) -> AppResult<Response> {
    if !crate::drawing::supports(&file.format) {
        return Err(AppError::BadRequest(
            "There is no 2D preview for this file type – DXF drawings, Gerber and drill files \
             are supported."
                .into(),
        ));
    }
    let etag = format!("\"{sha256}-2d{}\"", crate::drawing::VERSION);
    let not_modified = request
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.split(',').any(|t| t.trim() == etag));
    let builder = Response::builder()
        .header(header::CACHE_CONTROL, "private, no-cache")
        .header(header::ETAG, etag);
    let built = if not_modified {
        builder.status(StatusCode::NOT_MODIFIED).body(Body::empty())
    } else {
        let path = st.previews.drawing(&st.vault, sha256, &file.format).await?;
        let json = tokio::fs::read(&path)
            .await
            .map_err(|e| AppError::Other(anyhow::anyhow!("cannot read the preview: {e}")))?;
        builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(json))
    };
    built.map_err(|e| AppError::Other(anyhow::anyhow!("building the response failed: {e}")))
}

pub async fn drawing(
    State(st): State<AppState>,
    WebUser(me): WebUser,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> AppResult<Response> {
    let file = files::get(&st.db, &me, id).await?;
    drawing_response(&st, &file, &file.sha256, &headers).await
}

pub async fn drawing_version(
    State(st): State<AppState>,
    WebUser(me): WebUser,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> AppResult<Response> {
    let (version, _) = files::get_version(&st.db, &me, id).await?;
    let file = files::get(&st.db, &me, version.file_id).await?;
    drawing_response(&st, &file, &version.sha256, &headers).await
}

/// Gerber and drill files of a revision that the board view stacks at most,
/// and the bytes of their cached previews together.
const MAX_BOARD_FILES: usize = 64;
const MAX_BOARD_BYTES: u64 = 64 * 1024 * 1024;

/// Whether a file is a layer of a board.
fn is_board_layer(format: &str) -> bool {
    matches!(format, "gerber" | "excellon")
}

/// The stacked view of the Gerber and drill files of a revision as JSON
/// ([`crate::drawing::Drawing`], one layer per file). Shared with the REST
/// API; checks that the reader may see the revision.
pub(crate) async fn board_response(
    st: &AppState,
    me: &Actor,
    revision: Uuid,
) -> AppResult<Response> {
    let mut layers: Vec<FileRecord> = files::list(&st.db, me, revision)
        .await?
        .into_iter()
        .filter(|f| is_board_layer(&f.format))
        .collect();
    if layers.is_empty() {
        return Err(AppError::not_found(
            "This revision has no Gerber or drill files.",
        ));
    }
    let mut notes = Vec::new();
    if layers.len() > MAX_BOARD_FILES {
        notes.push(format!(
            "Only the first {MAX_BOARD_FILES} of {} board files are shown.",
            layers.len()
        ));
        layers.truncate(MAX_BOARD_FILES);
    }
    let mut cached = Vec::new();
    let mut total = 0u64;
    for file in layers {
        let path = match st
            .previews
            .drawing(&st.vault, &file.sha256, &file.format)
            .await
        {
            Ok(path) => path,
            Err(AppError::BadRequest(why)) => {
                notes.push(format!("{}: {why}", file.filename));
                continue;
            }
            Err(e) => return Err(e),
        };
        total += tokio::fs::metadata(&path).await.map_or(0, |m| m.len());
        if total > MAX_BOARD_BYTES {
            return Err(AppError::BadRequest(
                "The board files of this revision are too large to stack – open them one by one."
                    .into(),
            ));
        }
        cached.push((file.filename, path));
    }
    let json = st
        .previews
        .render(
            &format!("board of revision {revision}"),
            move || -> anyhow::Result<Vec<u8>> {
                let mut drawings = Vec::with_capacity(cached.len());
                for (name, path) in cached {
                    let drawing = serde_json::from_slice(&std::fs::read(path)?)?;
                    drawings.push((name, drawing));
                }
                let mut board = crate::drawing::stack(drawings);
                board.notes.extend(notes);
                Ok(serde_json::to_vec(&board)?)
            },
        )
        .await?
        .map_err(AppError::Other)?;
    Response::builder()
        .header(header::CACHE_CONTROL, "private, no-cache")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(json))
        .map_err(|e| AppError::Other(anyhow::anyhow!("building the response failed: {e}")))
}

pub async fn board_data(
    State(st): State<AppState>,
    WebUser(me): WebUser,
    Path(id): Path<Uuid>,
) -> AppResult<Response> {
    board_response(&st, &me, id).await
}

/// The page of the board view (`shared/js/drawing.js`).
pub async fn board(
    State(st): State<AppState>,
    ctx: WebCtx,
    Path(id): Path<Uuid>,
) -> AppResult<Response> {
    let rev = revisions::get(&st.db, &ctx.me, RevisionId(id)).await?;
    render(&st, &ctx, "files/board.html", json!({ "rev": rev }))
}

/// The preview mesh of a blob (`shared/js/viewer.js` format). The content is
/// addressed by its hash, so browsers may cache it for good. Shared with the
/// REST API.
///
/// `gzip` (the client sent `Accept-Encoding: gzip`, [`accepts_gzip`]): the
/// mesh is compressed while it is sent (#574) – an assembly preview of a few
/// hundred parts is over 100 MB, mostly coordinates that compress well. The
/// browser and the desktop app take it apart on their own.
///
/// `view`: an Inventor design view other than the active one (`?view=`,
/// [`MeshQuery`]); refused for every other file.
///
/// A viewer that names parts it kept (`X-Teamcraft-Have`,
/// [`Instanced::without_parts`]) gets an assembly without their meshes. The
/// assembly is planned for this request and user all the same.
pub(crate) async fn mesh_response(
    st: &AppState,
    me: &Actor,
    file: &FileRecord,
    sha256: &str,
    headers: &HeaderMap,
    query: &MeshQuery,
) -> AppResult<Response> {
    let view = query.view.as_deref();
    let state = query.model_state.as_deref();
    let format = preview_of(file).ok_or_else(no_preview)?;
    // another design view or model state of an Inventor assembly: composed
    let board = format == crate::preview::PreviewFormat::KicadPcb;
    let direct = match (view, state) {
        // a KiCad board is composed with its models
        (None, None) if board => Err(AppError::not_found("")),
        (None, None) => st.previews.mesh(&st.vault, sha256, format).await,
        _ => Err(AppError::BadRequest(
            "Design views and model states are read from Inventor assemblies only.".into(),
        )),
    };
    // put together from other files, possibly of other groups (`filecache`)
    let composed = direct.is_err();
    let path = match direct {
        Ok(path) => path,
        // an NX or SOLIDWORKS assembly: put together from its parts' previews
        Err(e) if format.may_be_assembly() => match crate::services::assemblies::mesh(
            st,
            me,
            file.revision_id,
            sha256,
            format.as_str(),
            view,
            state,
            query.instances,
            false,
        )
        .await?
        {
            Some(path) => path,
            // nothing to place: the board reader says why
            None if board => st.previews.mesh(&st.vault, sha256, format).await?,
            None => return Err(e),
        },
        Err(e) => return Err(e),
    };
    // an assembly the viewer has parts of: placements and the other parts
    let have = if query.instances {
        parts_the_client_has(headers)
    } else {
        HashSet::new()
    };
    // only so many such answers at once: any other gets the whole mesh
    let permit = match have.is_empty() {
        true => None,
        false => PARTIAL_ANSWERS.try_acquire().ok(),
    };
    let partial = match permit {
        None => None,
        Some(permit) => {
            let path = path.clone();
            tokio::task::spawn_blocking(move || {
                let file = std::fs::File::open(path).ok()?;
                let len = file.metadata().ok()?.len();
                Instanced::without_parts(file, len, &have)
                    .map(|partial| (partial.len(), Held(partial, permit)))
            })
            .await
            .map_err(|e| AppError::Other(anyhow::anyhow!("reading the preview failed: {e}")))?
        }
    };
    let builder = Response::builder()
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(header::CACHE_CONTROL, "private, no-cache")
        .header(header::VARY, "accept-encoding, x-teamcraft-have")
        .header("x-content-sha256", sha256);
    let gzip = accepts_gzip(headers);
    let builder = match gzip {
        true => builder.header(header::CONTENT_ENCODING, "gzip"),
        false => builder,
    };
    let built = if let Some((len, partial)) = partial {
        match gzip {
            true => builder.body(gzip_body(partial)),
            false => builder
                .header(header::CONTENT_LENGTH, len)
                .body(blocking_body(partial)),
        }
    } else {
        let handle = tokio::fs::File::open(&path)
            .await
            .map_err(|e| AppError::Other(anyhow::anyhow!("cannot open the preview: {e}")))?;
        match gzip {
            true => builder.body(gzip_body(handle.into_std().await)),
            false => {
                let size = handle.metadata().await.map(|m| m.len()).map_err(|e| {
                    AppError::Other(anyhow::anyhow!("cannot read the preview: {e}"))
                })?;
                builder
                    .header(header::CONTENT_LENGTH, size)
                    .body(Body::from_stream(ReaderStream::new(handle)))
            }
        }
    };
    let mut response = built
        .map_err(|e| AppError::Other(anyhow::anyhow!("building the mesh response failed: {e}")))?;
    if composed {
        response.extensions_mut().insert(Composed);
    }
    Ok(response)
}

/// Part keys taken from a request at most.
const MAX_PARTS_HAD: usize = 4_000;

/// The parts of assemblies the client says it kept (`X-Teamcraft-Have`,
/// keys of 16 hex digits, comma separated, in one header or several). Only
/// makes the answer smaller: what is placed comes from the plan made for
/// this request and its user. Anything else in the header is ignored.
fn parts_the_client_has(headers: &HeaderMap) -> HashSet<PartKey> {
    headers
        .get_all("x-teamcraft-have")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .take(MAX_PARTS_HAD)
        .filter_map(|key| read_part_key(key.trim()))
        .collect()
}

/// Whether the client takes a gzip-compressed answer: `gzip` (or `*`) in
/// `Accept-Encoding`, not refused with `q=0`.
pub(crate) fn accepts_gzip(headers: &HeaderMap) -> bool {
    headers
        .get_all(header::ACCEPT_ENCODING)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .any(|part| {
            let mut fields = part.split(';');
            let coding = fields.next().unwrap_or("").trim();
            let refused = fields.any(|p| {
                p.trim()
                    .strip_prefix("q=")
                    .and_then(|q| q.trim().parse::<f32>().ok())
                    .is_some_and(|q| q <= 0.0)
            });
            (coding.eq_ignore_ascii_case("gzip") || coding == "*") && !refused
        })
}

/// Answers without the parts the client has, sent at the same time.
static PARTIAL_ANSWERS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(8);

/// A reader that holds its place among [`PARTIAL_ANSWERS`] until it is done.
struct Held<R>(R, #[allow(dead_code)] tokio::sync::SemaphorePermit<'static>);

impl<R: std::io::Read> std::io::Read for Held<R> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        self.0.read(out)
    }
}

/// `file` gzip-compressed while it is sent: a blocking thread compresses
/// (fast level – the time goes into the network, not the CPU) into a small
/// pipe the response reads from. Memory stays at a few hundred KiB, also for
/// a mesh of 100 MB and more; a client that goes away stops the thread.
pub(super) fn gzip_body(file: impl std::io::Read + Send + 'static) -> Body {
    blocking_body(flate2::read::GzEncoder::new(
        std::io::BufReader::with_capacity(1024 * 1024, file),
        flate2::Compression::fast(),
    ))
}

/// What `source` yields, read on a blocking thread in pieces as they are sent.
fn blocking_body(mut source: impl std::io::Read + Send + 'static) -> Body {
    use tokio::io::AsyncWriteExt;
    let (reader, mut writer) = tokio::io::duplex(256 * 1024);
    let runtime = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || {
        let mut buf = vec![0u8; 128 * 1024];
        loop {
            match source.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    // the client went away: the reading half is gone
                    if runtime.block_on(writer.write_all(&buf[..n])).is_err() {
                        return;
                    }
                }
                Err(e) => {
                    // ends the body early: the client sees a cut-off answer, never a wrong mesh
                    tracing::warn!("sending a preview mesh failed: {e}");
                    return;
                }
            }
        }
        let _ = runtime.block_on(writer.shutdown());
    });
    Body::from_stream(ReaderStream::new(reader))
}

/// `?view=` and `?model_state=` of the preview mesh routes: the Inventor
/// design view and model state to show instead of the active ones.
#[derive(Debug, Default, Deserialize)]
pub struct MeshQuery {
    pub view: Option<String>,
    pub model_state: Option<String>,
    /// `?instances=1`: assemblies as `TCMESH02`, every part once with its
    /// placements. Without it (older desktop apps, API clients): `TCMESH01`.
    #[serde(default, deserialize_with = "flag")]
    pub instances: bool,
}

/// `1` or `true` switches a query parameter on.
fn flag<'de, D: serde::Deserializer<'de>>(value: D) -> Result<bool, D::Error> {
    let value = String::deserialize(value)?;
    Ok(value == "1" || value == "true")
}

/// Preview mesh of the current version of a file.
pub async fn mesh(
    State(st): State<AppState>,
    WebUser(me): WebUser,
    Path(id): Path<Uuid>,
    Query(query): Query<MeshQuery>,
    headers: HeaderMap,
) -> AppResult<Response> {
    let file = files::get(&st.db, &me, id).await?;
    let sha = file.sha256.clone();
    let mut response = mesh_response(&st, &me, &file, &sha, &headers, &query).await?;
    // "current version" changes with every check-in
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("private, no-cache"),
    );
    Ok(response)
}

/// Preview mesh of a specific file version.
pub async fn mesh_version(
    State(st): State<AppState>,
    WebUser(me): WebUser,
    Path(id): Path<Uuid>,
    Query(query): Query<MeshQuery>,
    headers: HeaderMap,
) -> AppResult<Response> {
    let (version, _) = files::get_version(&st.db, &me, id).await?;
    let file = files::get(&st.db, &me, version.file_id).await?;
    mesh_response(&st, &me, &file, &version.sha256, &headers, &query).await
}

#[derive(Deserialize)]
pub struct RestoreForm {
    version: i32,
    back: Option<String>,
}

/// Rollback of a file to an older version (stored as a new version).
pub async fn restore_version(
    State(st): State<AppState>,
    ctx: WebCtx,
    Path(id): Path<Uuid>,
    Form(form): Form<RestoreForm>,
) -> AppResult<Response> {
    let back = util::safe_redirect_target(form.back.as_deref());
    let result = files::restore_version(&st.db, &ctx.me, id, form.version).await;
    finish(&st, result, &back, |f| {
        (
            back.clone(),
            tr(
                ctx.lang,
                "flash.file.restored",
                &[("name", &f.filename), ("version", &f.version)],
            ),
        )
    })
}

#[derive(Deserialize)]
pub struct FolderForm {
    #[serde(default)]
    folder: String,
    back: Option<String>,
}

/// Moves a file to another folder of the project group (its place in the
/// desktop working folder) – *Move to…* of one file (`services::moves`):
/// only while **nobody** has the revision checked out. The files of one's
/// own check-out are moved in the working folder; the desktop app's
/// check-in moves them on the server too.
pub async fn set_file_folder(
    State(st): State<AppState>,
    ctx: WebCtx,
    Path(id): Path<Uuid>,
    Form(form): Form<FolderForm>,
) -> AppResult<Response> {
    let back = util::safe_redirect_target(form.back.as_deref());
    let wanted = [moves::Wanted {
        file: id,
        folder: form.folder,
    }];
    let result = moves::apply(&st.db, &ctx.me, &wanted)
        .await
        .and_then(|plan| {
            plan.lines
                .into_iter()
                .next()
                .ok_or_else(|| AppError::NotFound("File not found.".into()))
        });
    finish(&st, result, &back, |line| {
        (
            format!("/revisions/{}#files", line.revision_id),
            if line.to.is_empty() {
                tr(
                    ctx.lang,
                    "flash.file.moved_top",
                    &[("name", &line.filename)],
                )
            } else {
                tr(
                    ctx.lang,
                    "flash.file.moved",
                    &[("name", &line.filename), ("folder", &line.to)],
                )
            },
        )
    })
}

#[derive(Deserialize)]
pub struct RetentionForm {
    retention: String,
    back: Option<String>,
}

/// Keeps every version of a file or only the latest one (the housekeeping
/// removes older versions after a grace period) while the revision is
/// checked out.
pub async fn set_file_retention(
    State(st): State<AppState>,
    ctx: WebCtx,
    Path(id): Path<Uuid>,
    Form(form): Form<RetentionForm>,
) -> AppResult<Response> {
    let back = util::safe_redirect_target(form.back.as_deref());
    let result = match crate::domain::FileRetention::parse(&form.retention) {
        Some(retention) => files::set_retention(&st.db, &ctx.me, id, retention).await,
        None => Err(AppError::BadRequest(
            "The retention is all or latest.".into(),
        )),
    };
    finish(&st, result, &back, |file| {
        (
            format!("/revisions/{}#files", file.revision_id),
            if file.retention == "latest" {
                tr(
                    ctx.lang,
                    "flash.file.latest_only",
                    &[("name", &file.filename)],
                )
            } else {
                tr(ctx.lang, "flash.file.keep_all", &[("name", &file.filename)])
            },
        )
    })
}

pub async fn delete_file(
    State(st): State<AppState>,
    ctx: WebCtx,
    Path(id): Path<Uuid>,
    Form(form): Form<BackForm>,
) -> AppResult<Response> {
    let back = util::safe_redirect_target(form.back.as_deref());
    let result = files::delete(&st.db, &ctx.me, id).await;
    finish(&st, result, &back, |file| {
        (
            format!("/revisions/{}#files", file.revision_id),
            tr(ctx.lang, "flash.removed", &[("name", &file.filename)]),
        )
    })
}

#[cfg(test)]
mod tests {
    use crate::models::FileRecord;
    use crate::services::references::FileReferrer;
    use uuid::Uuid;

    fn file(filename: &str, format: &str) -> FileRecord {
        FileRecord {
            id: Uuid::new_v4(),
            revision_id: Uuid::nil(),
            filename: filename.into(),
            content_type: "application/octet-stream".into(),
            size_bytes: 1,
            sha256: "0".repeat(64),
            uploaded_by: Uuid::nil(),
            uploaded_by_name: "Mia".into(),
            uploaded_at: chrono::Utc::now(),
            version: 1,
            format: format.into(),
            folder: String::new(),
            retention: "all".into(),
            solver_summary: None,
            solver_line: None,
            properties: None,
            properties_line: None,
            format_info: crate::cadformat::info(format),
        }
    }

    #[test]
    fn the_page_picture_is_the_assembly_before_the_part_before_the_drawing() {
        let name = |files: &[FileRecord]| super::main_thumbnail(files).map(|f| f.filename.clone());
        // no file with a preview image: no picture (STEP, PDF, notes)
        let neutral = [file("bracket.stp", "step"), file("notes.txt", "")];
        assert_eq!(name(&neutral), None);
        let mut files = vec![
            file("Bracket.idw", "inventor-drawing"),
            file("bracket.stp", "step"),
            file("Bracket.ipt", "inventor-part"),
        ];
        assert_eq!(name(&files).as_deref(), Some("Bracket.ipt"));
        files.push(file("Frame.iam", "inventor-assembly"));
        assert_eq!(name(&files).as_deref(), Some("Frame.iam"));
        // a tie goes to the first by name, whatever the case
        let parts = [
            file("b.ipt", "inventor-part"),
            file("A.ipt", "inventor-part"),
        ];
        assert_eq!(name(&parts).as_deref(), Some("A.ipt"));
        // only the drawing has a picture: it heads the page
        let drawing = [
            file("Bracket.idw", "inventor-drawing"),
            file("bracket.stp", "step"),
        ];
        assert_eq!(name(&drawing).as_deref(), Some("Bracket.idw"));
    }

    fn referrer(number: &str, filename: &str, referenced: &str) -> FileReferrer {
        FileReferrer {
            item_id: Uuid::nil(),
            item_number: number.into(),
            revision_id: Uuid::nil(),
            revision_code: "A".into(),
            revision_state: "in_work".into(),
            item_name: "Frame".into(),
            file_id: Uuid::nil(),
            filename: filename.into(),
            referenced: referenced.into(),
            export_name: false,
        }
    }

    #[test]
    fn removing_a_referenced_file_warns_with_its_users() {
        assert_eq!(super::used_by_warning("bracket.prt", &[]), "");
        let one = [referrer("ASM-000001", "frame.asm", "Bracket.PRT")];
        let text = super::used_by_warning("bracket.prt", &one);
        assert!(
            text.contains("1 file of other items: ASM-000001/A frame.asm"),
            "{text}"
        );
        let many: Vec<_> = (1..=5)
            .map(|i| referrer(&format!("ASM-00000{i}"), "frame.asm", "bracket.prt"))
            .collect();
        let text = super::used_by_warning("bracket.prt", &many);
        assert!(
            text.contains("5 files") && text.contains("and 2 more"),
            "{text}"
        );
        assert_eq!(super::used_by_warning("other.prt", &many), "");
    }

    #[test]
    fn gzip_only_when_the_client_takes_it() {
        use axum::http::{header::ACCEPT_ENCODING, HeaderMap, HeaderValue};
        let with = |values: &[&str]| {
            let mut h = HeaderMap::new();
            for v in values {
                h.append(ACCEPT_ENCODING, HeaderValue::from_str(v).unwrap());
            }
            super::accepts_gzip(&h)
        };
        assert!(!with(&[]), "no header: plain");
        assert!(with(&["gzip"]));
        assert!(with(&["gzip, deflate, br, zstd"]), "browsers");
        assert!(with(&["br", "GZIP;q=0.5"]), "several headers, any case");
        assert!(with(&["*"]));
        assert!(!with(&["gzip;q=0"]), "refused");
        assert!(!with(&["gzip; q=0.0, br"]));
        assert!(!with(&["identity"]));
        assert!(!with(&["x-gzip-like"]));
    }
}
