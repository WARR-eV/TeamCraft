//! The page's language and the flash messages of the web UI in it (#379,
//! #476): the catalog IDs `flash.*` of `shared/i18n/`. The services build
//! their one-line summaries in English for the API and the command line; the
//! web UI words the same reports here (the tests keep both English texts
//! equal). The reasons inside them are error messages of the services,
//! translated by `i18n::error_message`.

use std::fmt::Display;

use axum::http::HeaderMap;

use crate::{
    auth::Actor,
    i18n,
    services::{
        bom_references::CheckinBom,
        checkouts::CheckInOutcome,
        deactivation::DeactivationReport,
        ownership::HandoverReport,
        season::{SeasonReport, Step},
    },
};

/// The message `id` in `lang` with the named `params` filled in; a parameter
/// `count` also chooses the plural.
pub(super) fn tr(lang: &str, id: &str, params: &[(&str, &dyn Display)]) -> String {
    let params: Vec<(String, String)> = params
        .iter()
        .map(|(name, value)| ((*name).to_string(), value.to_string()))
        .collect();
    i18n::t(lang, id, &params)
}

/// The language of the request's `Accept-Language`, English without one.
pub(super) use crate::i18n::accept_language;

/// The language of a signed-in user's pages: the one saved on the account,
/// else (`system`) the browser's.
pub(super) fn page_language(me: &Actor, headers: &HeaderMap) -> &'static str {
    i18n::supported(&me.language).unwrap_or_else(|| accept_language(headers))
}

/// `checkouts::release_summary` in `lang`.
pub(super) fn release_summary(lang: &str, outcomes: &[CheckInOutcome]) -> String {
    let ok = outcomes.iter().filter(|o| o.ok).count();
    let failed: Vec<String> = outcomes
        .iter()
        .filter(|o| !o.ok)
        .take(5)
        .map(|o| {
            let why = match &o.error {
                Some(e) => i18n::error_message(lang, e),
                None => tr(lang, "flash.refused_word", &[]),
            };
            format!("{}/{} ({why})", o.item_number, o.code)
        })
        .collect();
    let refused = outcomes.len() - ok;
    if ok == 0 && refused == 0 {
        return tr(lang, "flash.release.none", &[]);
    }
    let head = tr(lang, "flash.release.done", &[("count", &ok)]);
    if refused == 0 {
        format!("{head}.")
    } else {
        let more = if refused > failed.len() { ", …" } else { "" };
        let list = format!("{}{more}", failed.join(", "));
        tr(
            lang,
            "flash.release.refused",
            &[("head", &head), ("count", &refused), ("list", &list)],
        )
    }
}

/// `checkouts::summary` (*Check in all*) in `lang`.
pub(super) fn checkin_summary(lang: &str, outcomes: &[CheckInOutcome]) -> String {
    let ok = outcomes.iter().filter(|o| o.ok).count();
    let failed: Vec<String> = outcomes
        .iter()
        .filter(|o| !o.ok)
        .map(|o| {
            let why = match &o.error {
                Some(e) => i18n::error_message(lang, e),
                None => tr(lang, "flash.failed_word", &[]),
            };
            format!("{}/{} ({why})", o.item_number, o.code)
        })
        .collect();
    if ok == 0 && failed.is_empty() {
        return tr(lang, "flash.checkin_all.none", &[]);
    }
    let head = tr(lang, "flash.checkin_all.done", &[("count", &ok)]);
    if failed.is_empty() {
        format!("{head}.")
    } else {
        let count = failed.len();
        let list = failed.join(", ");
        tr(
            lang,
            "flash.checkin_all.failed",
            &[("head", &head), ("count", &count), ("list", &list)],
        )
    }
}

/// `DeactivationReport::summary` in `lang`.
pub(super) fn deactivation_summary(lang: &str, report: &DeactivationReport) -> String {
    let id = if report.was_active {
        "flash.deactivation.done"
    } else {
        "flash.deactivation.already"
    };
    let mut parts = vec![tr(lang, id, &[("username", &report.username)])];
    if let Some(h) = &report.handover {
        let mut text = tr(
            lang,
            "flash.deactivation.handover",
            &[
                ("name", &h.to_name),
                ("items", &h.count("item")),
                ("changes", &h.count("change")),
                ("requests", &h.count("request")),
                ("reviews", &h.count("review")),
            ],
        );
        if !h.skipped.is_empty() {
            let count = h.skipped.len();
            text.push_str(&tr(lang, "flash.deactivation.stayed", &[("count", &count)]));
        }
        parts.push(text);
    }
    if !report.managers_moved.is_empty() {
        let groups = report.managers_moved.join(", ");
        parts.push(tr(
            lang,
            "flash.deactivation.managers",
            &[("groups", &groups)],
        ));
    }
    if !report.left_without_manager.is_empty() {
        let groups = report.left_without_manager.join(", ");
        parts.push(tr(
            lang,
            "flash.deactivation.no_manager",
            &[("groups", &groups)],
        ));
    }
    if report.tokens_revoked > 0 {
        parts.push(tr(
            lang,
            "flash.deactivation.tokens",
            &[("count", &report.tokens_revoked)],
        ));
    }
    if !report.releases.is_empty() {
        parts.push(release_summary(lang, &report.releases));
    }
    let mut text = parts.join("; ");
    if !text.ends_with('.') {
        text.push('.');
    }
    text
}

/// The message of a hand-over: counts and the first objects that stayed.
pub(super) fn handover_summary(lang: &str, report: &HandoverReport) -> String {
    let mut text = tr(
        lang,
        "flash.handover.done",
        &[
            ("from", &report.from_name),
            ("to", &report.to_name),
            ("items", &report.count("item")),
            ("changes", &report.count("change")),
            ("requests", &report.count("request")),
            ("reviews", &report.count("review")),
        ],
    );
    if !report.skipped.is_empty() {
        let count = report.skipped.len();
        text.push_str(&tr(lang, "flash.handover.not_moved", &[("count", &count)]));
        for e in report.skipped.iter().take(4) {
            let kind = tr(lang, &format!("flash.handover.kind.{}", e.kind), &[]);
            let reason = i18n::error_message(lang, &e.reason);
            text.push_str(&format!(" {kind} {} ({reason});", e.number));
        }
    }
    if report.truncated {
        text.push_str(&tr(lang, "flash.handover.more", &[]));
    }
    text
}

/// `SeasonReport::summary` in `lang`.
pub(super) fn season_summary(lang: &str, report: &SeasonReport) -> String {
    let refused = |count: usize| {
        if count == 0 {
            String::new()
        } else {
            tr(lang, "flash.season.refused", &[("count", &count)])
        }
    };
    let mut parts = Vec::new();
    if let Some(l) = &report.lead {
        parts.push(if l.ok {
            tr(lang, "flash.season.manager", &[("username", &l.username)])
        } else {
            let error = match &l.error {
                Some(e) => i18n::error_message(lang, e),
                None => tr(lang, "flash.refused_word", &[]),
            };
            tr(
                lang,
                "flash.season.not_manager",
                &[("username", &l.username), ("error", &error)],
            )
        });
    }
    if !report.released.is_empty() {
        let released = report.released.iter().filter(|o| o.ok).count();
        let text = tr(lang, "flash.season.released", &[("count", &released)]);
        parts.push(text + &refused(report.released.len() - released));
    }
    let steps: [(&str, &Vec<Step>); 3] = [
        ("flash.season.demoted", &report.demoted),
        ("flash.season.expiry", &report.expiry),
        ("flash.season.removed", &report.removed),
    ];
    for (id, steps) in steps {
        if !steps.is_empty() {
            let ok = steps.iter().filter(|s| s.ok).count();
            let text = tr(lang, id, &[("count", &ok)]);
            parts.push(text + &refused(steps.len() - ok));
        }
    }
    if parts.is_empty() {
        tr(lang, "flash.season.nothing", &[])
    } else {
        let steps = parts.join(", ");
        tr(lang, "flash.season.done", &[("steps", &steps)])
    }
}

/// `CheckinBom::summary` (the BOM step of a check-in) in `lang`.
pub(super) fn checkin_bom_summary(lang: &str, bom: &CheckinBom) -> Option<String> {
    if bom.added.is_empty()
        && bom.updated.is_empty()
        && bom.refused.is_empty()
        && bom.differs.is_empty()
        && !bom.being_read
    {
        return None;
    }
    let mut changes = Vec::new();
    if !bom.added.is_empty() {
        let count = bom.added.len();
        changes.push(tr(lang, "flash.checkin_bom.added", &[("count", &count)]));
    }
    if !bom.updated.is_empty() {
        let count = bom.updated.len();
        changes.push(tr(lang, "flash.checkin_bom.changed", &[("count", &count)]));
    }
    let mut parts = vec![if changes.is_empty() {
        tr(lang, "flash.checkin_bom.unchanged", &[])
    } else {
        let changes = changes.join(", ");
        tr(lang, "flash.checkin_bom.bom", &[("changes", &changes)])
    }];
    let mut listed = |id: &str, names: Vec<&str>| {
        if !names.is_empty() {
            let names = names.join(", ");
            parts.push(tr(lang, id, &[("names", &names)]));
        }
    };
    listed(
        "flash.checkin_bom.refused",
        bom.refused.iter().map(|r| r.child.as_str()).collect(),
    );
    listed(
        "flash.checkin_bom.differs",
        bom.differs.iter().map(String::as_str).collect(),
    );
    if bom.being_read {
        parts.push(tr(lang, "flash.checkin_bom.being_read", &[]));
    }
    let mut listed = |id: &str, names: Vec<&str>| {
        if !names.is_empty() {
            let names = names.join(", ");
            parts.push(tr(lang, id, &[("names", &names)]));
        }
    };
    listed(
        "flash.checkin_bom.not_in_teamcraft",
        bom.not_in_teamcraft.iter().map(String::as_str).collect(),
    );
    listed(
        "flash.checkin_bom.kept",
        bom.kept_not_in_cad.iter().map(String::as_str).collect(),
    );
    Some(parts.join(" · "))
}

#[cfg(test)]
mod tests {
    use axum::http::{header, HeaderValue};
    use uuid::Uuid;

    use super::*;
    use crate::{
        domain::{AdminRead, LineAction, ReferenceKind, RequestStatus, Role},
        services::{bom_references::Refused, checkouts, ownership::HandoverEntry},
    };

    fn outcome(number: &str, ok: bool) -> CheckInOutcome {
        CheckInOutcome {
            revision_id: Uuid::nil(),
            item_number: number.into(),
            code: "A".into(),
            name: "x".into(),
            ok,
            error: (!ok).then(|| "locked".to_string()),
        }
    }

    fn step_of(ok: bool) -> Step {
        Step {
            user_id: None,
            username: "max".into(),
            ok,
            error: (!ok).then(|| "no".to_string()),
        }
    }

    #[test]
    fn the_saved_language_goes_before_the_browsers() {
        let mut me = Actor::test(Role::Viewer, Vec::new(), Vec::new());
        let mut headers = HeaderMap::new();
        assert_eq!(page_language(&me, &headers), "en");
        headers.insert(
            header::ACCEPT_LANGUAGE,
            HeaderValue::from_static("de-DE,de;q=0.9"),
        );
        assert_eq!(page_language(&me, &headers), "de");
        me.language = "en".into();
        assert_eq!(page_language(&me, &headers), "en");
    }

    #[test]
    fn the_english_summaries_are_those_of_the_services() {
        let lists = [
            Vec::new(),
            vec![outcome("P-1", true)],
            vec![outcome("P-1", true), outcome("P-2", true)],
            vec![outcome("P-1", false)],
            (0..7).map(|i| outcome(&format!("P-{i}"), false)).collect(),
        ];
        for list in &lists {
            assert_eq!(
                release_summary("en", list),
                checkouts::release_summary(list)
            );
            assert_eq!(checkin_summary("en", list), checkouts::summary(list));
        }

        let entry = HandoverEntry {
            kind: "item",
            number: "P-1".into(),
            reason: "locked".into(),
        };
        let report = DeactivationReport {
            username: "max".into(),
            was_active: true,
            handover: Some(HandoverReport {
                from_name: "max".into(),
                to_name: "eva".into(),
                moved: vec![entry.clone()],
                skipped: vec![entry],
                truncated: false,
            }),
            managers_moved: vec!["ROVER".into()],
            left_without_manager: vec!["CUBE".into()],
            tokens_revoked: 2,
            releases: lists[2].clone(),
        };
        assert_eq!(deactivation_summary("en", &report), report.summary());

        let season = SeasonReport {
            lead: Some(step_of(false)),
            released: vec![outcome("P-1", true), outcome("P-2", false)],
            demoted: vec![step_of(true)],
            expiry: vec![step_of(false)],
            removed: vec![step_of(true)],
        };
        assert_eq!(season_summary("en", &season), season.summary());
        let nothing = SeasonReport::default();
        assert_eq!(season_summary("en", &nothing), nothing.summary());

        let bom = CheckinBom {
            added: vec!["P-1".into()],
            updated: vec!["P-2".into(), "P-3".into()],
            differs: vec!["P-6".into()],
            being_read: true,
            kept_not_in_cad: vec!["P-4".into()],
            not_in_teamcraft: vec!["a.ipt".into()],
            refused: vec![Refused {
                child: "P-5".into(),
                reason: "circular".into(),
            }],
        };
        assert_eq!(checkin_bom_summary("en", &bom), bom.summary());
        // only a part with several lines differs: still said
        let differs = CheckinBom {
            differs: vec!["P-6".into()],
            ..CheckinBom::default()
        };
        assert!(differs.summary().is_some());
        assert_eq!(checkin_bom_summary("en", &differs), differs.summary());
        assert_eq!(checkin_bom_summary("en", &CheckinBom::default()), None);
        assert_eq!(checkin_summary("de", &lists[1]), "1 Revision eingecheckt.");
    }

    /// Every `"flash.…"` and `"account.language.…"` ID of the web handlers,
    /// and those they put together from a value, is in every catalog.
    #[test]
    fn every_message_id_of_the_web_ui_is_in_every_catalog() {
        let mut ids = Vec::new();
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/web");
        for entry in std::fs::read_dir(dir).unwrap() {
            let source = std::fs::read_to_string(entry.unwrap().path()).unwrap();
            // not the tests: they name the prefixes of the built IDs
            let code = source.split("#[cfg(test)]").next().unwrap_or_default();
            for literal in code.split('"') {
                let known =
                    literal.starts_with("flash.") || literal.starts_with("account.language.");
                let complete = literal
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c == '.' || c == '_');
                if known && complete && !literal.ends_with('.') {
                    ids.push(literal.to_string());
                }
            }
        }
        assert!(ids.len() > 100, "the handlers were read: {}", ids.len());
        let mut built = |prefix: &str, values: Vec<&str>| {
            ids.extend(values.iter().map(|v| format!("{prefix}.{v}")));
        };
        built(
            "flash.project.admin_read",
            [AdminRead::Implicit, AdminRead::WithReason, AdminRead::None]
                .map(AdminRead::as_str)
                .to_vec(),
        );
        built(
            "flash.reference.kind",
            ReferenceKind::ALL.map(ReferenceKind::as_str).to_vec(),
        );
        built(
            "flash.request.status",
            RequestStatus::ALL.map(RequestStatus::as_str).to_vec(),
        );
        built(
            "flash.change.action",
            LineAction::ALL.map(LineAction::as_str).to_vec(),
        );
        built(
            "flash.handover.kind",
            vec!["item", "change", "request", "review"],
        );
        built(
            "flash.branding.kind",
            crate::services::branding::Kind::ALL
                .map(crate::services::branding::Kind::as_str)
                .to_vec(),
        );
        built("flash.webhook.test", vec!["delivered", "failed", "queued"]);
        built(
            "flash.webhook.delivery",
            vec!["delivered", "failed", "queued"],
        );
        built("flash.watch.on", vec!["item", "change", "change_request"]);
        built("flash.watch.off", vec!["item", "change", "change_request"]);
        for text in [
            include_str!("../../shared/i18n/en.json"),
            include_str!("../../shared/i18n/de.json"),
        ] {
            let catalog: serde_json::Value = serde_json::from_str(text).unwrap();
            for id in &ids {
                assert!(catalog.get(id).is_some(), "{id} is missing");
            }
        }
    }
}
