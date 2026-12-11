//! The CAD archive: trash requests and which items the lists show.

use serde::{Deserialize, Serialize};

/// The state of a trash request (`archive_requests.status`; the CHECK
/// constraint in migration 0080 lists the same names).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArchiveRequestStatus {
    /// Waiting for a manager of the group (or an administrator).
    Pending,
    /// The item went to the archive.
    Approved,
    /// A manager decided to keep the item.
    Rejected,
    /// The requester took the request back.
    Withdrawn,
}

impl ArchiveRequestStatus {
    pub const ALL: [ArchiveRequestStatus; 4] = [
        ArchiveRequestStatus::Pending,
        ArchiveRequestStatus::Approved,
        ArchiveRequestStatus::Rejected,
        ArchiveRequestStatus::Withdrawn,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            ArchiveRequestStatus::Pending => "pending",
            ArchiveRequestStatus::Approved => "approved",
            ArchiveRequestStatus::Rejected => "rejected",
            ArchiveRequestStatus::Withdrawn => "withdrawn",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ArchiveRequestStatus::Pending => "Waiting for a decision",
            ArchiveRequestStatus::Approved => "Archived",
            ArchiveRequestStatus::Rejected => "Kept",
            ArchiveRequestStatus::Withdrawn => "Withdrawn",
        }
    }

    pub fn parse(s: &str) -> Option<ArchiveRequestStatus> {
        let s = s.trim().to_ascii_lowercase();
        ArchiveRequestStatus::ALL
            .into_iter()
            .find(|v| v.as_str() == s)
    }
}

/// Which items a list shows: the default leaves archived items out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArchivedFilter {
    /// Only items that are not archived (every list, search and Get).
    #[default]
    Exclude,
    /// Only archived items (the archive view).
    Only,
    /// Both.
    Include,
}

impl ArchivedFilter {
    pub fn as_str(self) -> &'static str {
        match self {
            ArchivedFilter::Exclude => "exclude",
            ArchivedFilter::Only => "only",
            ArchivedFilter::Include => "include",
        }
    }

    /// Lenient parser for query strings and forms: unknown or empty values
    /// keep the default (archived items left out).
    pub fn parse(s: &str) -> ArchivedFilter {
        match s.trim().to_ascii_lowercase().as_str() {
            "only" | "archived" | "true" | "yes" => ArchivedFilter::Only,
            "include" | "all" | "both" => ArchivedFilter::Include,
            _ => ArchivedFilter::Exclude,
        }
    }

    /// [`ArchivedFilter::parse`] of an optional value.
    pub fn parse_opt(s: Option<&str>) -> ArchivedFilter {
        s.map(ArchivedFilter::parse).unwrap_or_default()
    }

    /// SQL condition on the item aliased `alias` (no bind parameters).
    pub fn sql(self, alias: &str) -> String {
        match self {
            ArchivedFilter::Exclude => format!("{alias}.archived_at IS NULL"),
            ArchivedFilter::Only => format!("{alias}.archived_at IS NOT NULL"),
            ArchivedFilter::Include => "TRUE".to_string(),
        }
    }
}

/// What pressing *Send to trash* does for a user: managers of the item's
/// project group and administrators archive at once, the other CAD editors
/// who may change the item send a request, everybody else may do neither.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TrashAction {
    Archive,
    Request,
    Refuse,
}

impl TrashAction {
    /// `manages`: manager of the group or administrator; `edits`: may change
    /// the group's items (a CAD editor who is a member, or an administrator).
    pub fn of(manages: bool, edits: bool) -> TrashAction {
        if manages {
            TrashAction::Archive
        } else if edits {
            TrashAction::Request
        } else {
            TrashAction::Refuse
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            TrashAction::Archive => "archive",
            TrashAction::Request => "request",
            TrashAction::Refuse => "refuse",
        }
    }
}

/// Longest reason or decision note (the CHECK in migration 0080).
pub const MAX_ARCHIVE_TEXT: usize = 2000;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_statuses_round_trip() {
        for s in ArchiveRequestStatus::ALL {
            assert_eq!(ArchiveRequestStatus::parse(s.as_str()), Some(s));
            assert!(!s.label().is_empty());
        }
        assert_eq!(
            ArchiveRequestStatus::parse(" Pending "),
            Some(ArchiveRequestStatus::Pending)
        );
        assert_eq!(ArchiveRequestStatus::parse("done"), None);
    }

    #[test]
    fn the_filter_leaves_archived_items_out_by_default() {
        assert_eq!(ArchivedFilter::default(), ArchivedFilter::Exclude);
        assert_eq!(ArchivedFilter::parse(""), ArchivedFilter::Exclude);
        assert_eq!(ArchivedFilter::parse("nonsense"), ArchivedFilter::Exclude);
        assert_eq!(ArchivedFilter::parse("exclude"), ArchivedFilter::Exclude);
        assert_eq!(ArchivedFilter::parse(" ONLY "), ArchivedFilter::Only);
        assert_eq!(ArchivedFilter::parse("true"), ArchivedFilter::Only);
        assert_eq!(ArchivedFilter::parse("include"), ArchivedFilter::Include);
        assert_eq!(ArchivedFilter::parse("all"), ArchivedFilter::Include);
        assert_eq!(ArchivedFilter::parse_opt(None), ArchivedFilter::Exclude);
        assert_eq!(ArchivedFilter::Exclude.sql("i"), "i.archived_at IS NULL");
        assert_eq!(ArchivedFilter::Only.sql("i"), "i.archived_at IS NOT NULL");
        assert_eq!(ArchivedFilter::Include.sql("i"), "TRUE");
        for f in [
            ArchivedFilter::Exclude,
            ArchivedFilter::Only,
            ArchivedFilter::Include,
        ] {
            assert_eq!(ArchivedFilter::parse(f.as_str()), f);
        }
    }

    #[test]
    fn managers_archive_editors_request() {
        assert_eq!(TrashAction::of(true, true), TrashAction::Archive);
        // an administrator who is no member still manages
        assert_eq!(TrashAction::of(true, false), TrashAction::Archive);
        assert_eq!(TrashAction::of(false, true), TrashAction::Request);
        assert_eq!(TrashAction::of(false, false), TrashAction::Refuse);
        assert_eq!(TrashAction::Request.as_str(), "request");
    }
}
