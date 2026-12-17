//! A review as a reviewer's program writes it: one JSON object, the same for every program.

use serde::Deserialize;
use thiserror::Error;

use yw_domain::paths::{RelPath, RelPathError};

use crate::outcome::{Decision, Finding, Review, ReviewError};

/// The JSON schema a reviewer's answer is asked to meet. Every property is required and none may be
/// added, which is what a provider that enforces schemas takes.
pub const REVIEW_SCHEMA: &str = r#"{"type":"object","additionalProperties":false,"required":["verdict","findings"],"properties":{"verdict":{"type":"string","enum":["approve","revise"]},"findings":{"type":"array","items":{"type":"object","additionalProperties":false,"required":["file","line","problem"],"properties":{"file":{"type":"string"},"line":{"type":"integer"},"problem":{"type":"string"}}}}}}"#;

/// Why a text is not a review.
#[derive(Debug, Error)]
pub enum ReviewUnreadable {
    /// It is not the JSON object asked for.
    #[error("the review is not in the form asked for: {0}")]
    Form(#[from] serde_json::Error),
    /// A finding names no file of the repository.
    #[error("the review names a file that cannot be in the repository: {0}")]
    File(#[from] RelPathError),
    /// It cannot be followed.
    #[error(transparent)]
    Review(#[from] ReviewError),
}

#[derive(Deserialize)]
struct Written {
    verdict: Verdict,
    findings: Vec<WrittenFinding>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Verdict {
    Approve,
    Revise,
}

#[derive(Deserialize)]
struct WrittenFinding {
    file: String,
    line: u32,
    problem: String,
}

/// Reads a reviewer's answer.
///
/// # Errors
/// [`ReviewUnreadable`] for a text that is no review; it is never taken for an approval.
pub fn read_review(text: &str) -> Result<Review, ReviewUnreadable> {
    let written: Written = serde_json::from_str(text)?;
    let findings = written
        .findings
        .into_iter()
        .map(|finding| {
            Ok(Finding {
                file: RelPath::parse(&finding.file)?,
                line: finding.line,
                problem: finding.problem,
            })
        })
        .collect::<Result<_, RelPathError>>()?;
    let decision = match written.verdict {
        Verdict::Approve => Decision::Approve,
        Verdict::Revise => Decision::Revise,
    };
    Ok(Review::new(decision, findings)?)
}
