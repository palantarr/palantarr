//! `problem.report`: a user's report of a problem with a title.

use serde::{Deserialize, Serialize};

/// `problem.report`: something is wrong with a title (or a part of it),
/// for whoever manages it to act on.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ProblemReportRequest {
    pub media_type: String,
    pub item_id: String,
    /// The part it's about (a season, ...), if not all of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
    pub message: String,
    /// What's wrong, in the reporter's words or a kind the app offers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Only this plugin is to act on it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
    /// The report's own id, and who made it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reporter: Option<String>,
}

super::about_title!(ProblemReportRequest, crate::service::PROBLEM_REPORT);

/// What a plugin did about a [`ProblemReportRequest`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ProblemHandled {
    /// It acted on it; if not, `message` says why.
    pub handled: bool,
    /// What it did, e.g. `search_triggered`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    pub message: String,
}

impl ProblemHandled {
    /// Not acted on, because `why`.
    pub fn not(why: &str) -> Self {
        ProblemHandled { handled: false, action: None, message: why.to_owned() }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::AboutTitle;

    #[test]
    fn a_problem_report_names_its_title_and_says_who_its_for() {
        let req = ProblemReportRequest::from_payload(json!({
            "id": "p-1", "media_type": "film", "item_id": " 4031 ", "message": "no sound", "part": " ", "plugin": "films-a"
        }))
        .unwrap();
        assert_eq!((req.item_id.as_str(), req.part.as_deref()), ("4031", None));
        assert!(req.is_for("films-a") && !req.is_for("films-b"));
        assert!(
            ProblemReportRequest::from_payload(json!({ "media_type": "film", "item_id": "", "message": "x" })).is_err()
        );
        assert_eq!(
            serde_json::to_value(ProblemHandled::not("not mine")).unwrap(),
            json!({ "handled": false, "message": "not mine" })
        );
    }
}
