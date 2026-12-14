//! What a refusal from GitHub means for the call that met it: a limit to wait out, a token its
//! owner must replace, a refusal that would come again, or a fault of the moment. The rules are
//! asked in order and the first that recognises the refusal names it. The limits come first,
//! since GitHub answers its burst limit with the same 403 a missing permission gets, and the burst
//! limit before the hourly one, since its sentence also says "rate limit".

use time::Duration;

use yw_app::ports::{RefusedReason, TrackerError};

/// The most characters of GitHub's words a reason carries.
const LONGEST_REASON: usize = 300;

/// One error of an answer of the graph interface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GraphError {
    /// Its type, such as `NOT_FOUND`.
    pub kind: Option<String>,
    /// What it says.
    pub message: Option<String>,
}

/// Everything known of a call GitHub refused: a status that is not a success, or an answer of the
/// graph interface that carries errors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Refusal {
    /// The status.
    pub status: u16,
    /// The `message` of the answer's body, when it had one.
    pub message: Option<String>,
    /// The graph interface's errors.
    pub errors: Vec<GraphError>,
    /// The wait the answer named.
    pub retry_after: Option<Duration>,
    /// What the answer said was left of the allowance.
    pub remaining: Option<u32>,
    /// How long until the allowance starts again, as the answer said.
    pub reset_in: Option<Duration>,
}

impl Refusal {
    /// Whether the answer's words hold `needle`, their case aside.
    fn says(&self, needle: &str) -> bool {
        self.message
            .iter()
            .chain(
                self.errors
                    .iter()
                    .filter_map(|error| error.message.as_ref()),
            )
            .any(|text| text.to_lowercase().contains(needle))
    }

    /// Whether a graph error has a type `accepts` takes.
    fn has_kind(&self, accepts: impl Fn(&str) -> bool) -> bool {
        self.errors
            .iter()
            .filter_map(|error| error.kind.as_deref())
            .any(accepts)
    }

    /// Whether the status is one a limit answers with.
    const fn limited_status(&self) -> bool {
        matches!(self.status, 403 | 429)
    }

    /// GitHub's own words, the first it gave, cut to a sentence a log can carry.
    fn words(&self) -> Option<String> {
        self.errors
            .iter()
            .find_map(|error| error.message.clone())
            .or_else(|| self.message.clone())
            .filter(|words| !words.trim().is_empty())
            .map(|words| words.chars().take(LONGEST_REASON).collect())
    }

    fn status_reason(&self) -> String {
        format!("GitHub answered {}", self.status)
    }
}

/// A rule: which refusals it recognises, and what it makes of them.
struct Rule {
    matches: fn(&Refusal) -> bool,
    answer: fn(&Refusal) -> TrackerError,
}

/// The rules, in the order they are asked.
const RULES: [Rule; 8] = [
    Rule {
        matches: |refusal| {
            refusal.says("secondary rate limit")
                || refusal.says("abuse detection")
                || (refusal.limited_status() && refusal.retry_after.is_some())
        },
        answer: |refusal| TrackerError::RateLimited {
            retry_after: refusal.retry_after,
            secondary: true,
        },
    },
    Rule {
        matches: |refusal| {
            refusal.has_kind(|kind| kind.starts_with("RATE_LIMIT"))
                || refusal.status == 429
                || (refusal.limited_status() && refusal.says("rate limit"))
        },
        answer: |refusal| {
            if refusal.remaining == Some(0) {
                TrackerError::RateLimited {
                    retry_after: refusal.reset_in.map(|wait| wait.max(Duration::ZERO)),
                    secondary: false,
                }
            } else {
                TrackerError::RateLimited {
                    retry_after: refusal.retry_after,
                    secondary: true,
                }
            }
        },
    },
    Rule {
        matches: |refusal| refusal.status == 401,
        answer: |_| TrackerError::TokenRefused(RefusedReason::Refused),
    },
    Rule {
        matches: |refusal| {
            refusal.has_kind(|kind| kind == "INSUFFICIENT_SCOPES")
                || (refusal.has_kind(|kind| kind == "FORBIDDEN") && refusal.says("not accessible"))
                || (refusal.status == 403
                    && (refusal.says("not accessible by") || refusal.says("scopes")))
        },
        answer: |_| TrackerError::TokenRefused(RefusedReason::MissingPermission),
    },
    Rule {
        matches: |refusal| refusal.has_kind(|kind| matches!(kind, "NOT_FOUND" | "UNPROCESSABLE")),
        answer: |refusal| TrackerError::Refused {
            reason: refusal
                .words()
                .unwrap_or_else(|| "GitHub found nothing to act on".to_owned()),
        },
    },
    Rule {
        matches: |refusal| refusal.status >= 500,
        answer: |refusal| TrackerError::Transient {
            reason: refusal.status_reason(),
        },
    },
    Rule {
        matches: |refusal| (400..500).contains(&refusal.status),
        answer: |refusal| TrackerError::Refused {
            reason: refusal.words().unwrap_or_else(|| refusal.status_reason()),
        },
    },
    Rule {
        matches: |refusal| !refusal.errors.is_empty(),
        answer: |refusal| TrackerError::Transient {
            reason: format!(
                "GitHub refused the query: {}",
                refusal
                    .words()
                    .unwrap_or_else(|| "it gave no reason".to_owned())
            ),
        },
    },
];

/// What the refusal means for the call that met it. A refusal no rule recognises is a fault of
/// the moment, tried again rather than given up.
pub(crate) fn classify(refusal: &Refusal) -> TrackerError {
    RULES
        .iter()
        .find(|rule| (rule.matches)(refusal))
        .map_or_else(
            || TrackerError::Transient {
                reason: refusal.status_reason(),
            },
            |rule| (rule.answer)(refusal),
        )
}
