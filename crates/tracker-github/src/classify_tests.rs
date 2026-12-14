use time::Duration;

use yw_app::ports::{RefusedReason, TrackerError};

use crate::classify::{GraphError, Refusal, classify};

fn rest(status: u16, message: &str) -> Refusal {
    Refusal {
        status,
        message: Some(message.to_owned()),
        errors: Vec::new(),
        retry_after: None,
        remaining: None,
        reset_in: None,
    }
}

fn graph(kind: Option<&str>, message: &str) -> Refusal {
    Refusal {
        status: 200,
        message: None,
        errors: vec![GraphError {
            kind: kind.map(str::to_owned),
            message: Some(message.to_owned()),
        }],
        retry_after: None,
        remaining: None,
        reset_in: None,
    }
}

fn secondary(retry_after: Option<i64>) -> TrackerError {
    TrackerError::RateLimited {
        retry_after: retry_after.map(Duration::seconds),
        secondary: true,
    }
}

fn primary(seconds: i64) -> TrackerError {
    TrackerError::RateLimited {
        retry_after: Some(Duration::seconds(seconds)),
        secondary: false,
    }
}

const SECONDARY: &str = "You have exceeded a secondary rate limit. Please wait a few minutes.";
const PRIMARY: &str = "API rate limit exceeded for user ID 1.";
const NOT_ACCESSIBLE: &str = "Resource not accessible by personal access token";

#[test]
fn each_refusal_is_answered_as_the_worker_must_act_on_it() {
    let spent = |mut refusal: Refusal| {
        refusal.remaining = Some(0);
        refusal.reset_in = Some(Duration::seconds(600));
        refusal
    };
    let left = |mut refusal: Refusal| {
        refusal.remaining = Some(12);
        refusal.reset_in = Some(Duration::seconds(600));
        refusal
    };
    let waiting = |mut refusal: Refusal, seconds: i64| {
        refusal.retry_after = Some(Duration::seconds(seconds));
        refusal
    };
    let rows: Vec<(&str, Refusal, TrackerError)> = vec![
        // The burst limiter by its words, with no wait named.
        (
            "secondary by message",
            rest(403, SECONDARY),
            secondary(None),
        ),
        // Its other wording.
        (
            "secondary by abuse wording",
            rest(403, "You have triggered an abuse detection mechanism."),
            secondary(None),
        ),
        // A refusal naming a wait, whatever it says.
        (
            "secondary by retry-after",
            waiting(rest(403, "Forbidden"), 30),
            secondary(Some(30)),
        ),
        // Too many requests is always a limit.
        ("429 alone", rest(429, ""), secondary(None)),
        // The burst limiter's words win while the hourly allowance also stands at zero.
        (
            "secondary over a spent allowance",
            spent(rest(403, SECONDARY)),
            secondary(None),
        ),
        // The hourly allowance spent: wait until it starts again.
        ("primary", spent(rest(403, PRIMARY)), primary(600)),
        // The same words with allowance left are the burst limiter.
        (
            "rate limit with allowance left",
            left(rest(403, PRIMARY)),
            secondary(None),
        ),
        // The graph interface's limit, spent.
        (
            "graph primary",
            spent(graph(Some("RATE_LIMITED"), "API rate limit exceeded")),
            primary(600),
        ),
        // A limit is checked before the token: a wait that says "not accessible" is a wait.
        (
            "limit before permission",
            waiting(rest(403, NOT_ACCESSIBLE), 60),
            secondary(Some(60)),
        ),
        (
            "bad credentials",
            rest(401, "Bad credentials"),
            TrackerError::TokenRefused(RefusedReason::Refused),
        ),
        (
            "not accessible by the token",
            rest(403, NOT_ACCESSIBLE),
            TrackerError::TokenRefused(RefusedReason::MissingPermission),
        ),
        (
            "rest scopes",
            rest(
                403,
                "Your token has not been granted the required scopes to execute this query.",
            ),
            TrackerError::TokenRefused(RefusedReason::MissingPermission),
        ),
        (
            "graph scopes",
            graph(
                Some("INSUFFICIENT_SCOPES"),
                "Your token has not been granted the required scopes.",
            ),
            TrackerError::TokenRefused(RefusedReason::MissingPermission),
        ),
        (
            "graph forbidden to the token",
            graph(Some("FORBIDDEN"), "Resource not accessible by integration"),
            TrackerError::TokenRefused(RefusedReason::MissingPermission),
        ),
        // A 403 about the action, not the token, fails the same way again.
        (
            "locked issue",
            rest(403, "Unable to create comment because issue is locked."),
            TrackerError::Refused {
                reason: "Unable to create comment because issue is locked.".to_owned(),
            },
        ),
        (
            "not found",
            rest(404, "Not Found"),
            TrackerError::Refused {
                reason: "Not Found".to_owned(),
            },
        ),
        (
            "validation",
            rest(422, "Validation Failed"),
            TrackerError::Refused {
                reason: "Validation Failed".to_owned(),
            },
        ),
        (
            "graph not found",
            graph(
                Some("NOT_FOUND"),
                "Could not resolve to an Issue with the number of 7.",
            ),
            TrackerError::Refused {
                reason: "Could not resolve to an Issue with the number of 7.".to_owned(),
            },
        ),
        (
            "graph unprocessable",
            graph(Some("UNPROCESSABLE"), "The option does not exist."),
            TrackerError::Refused {
                reason: "The option does not exist.".to_owned(),
            },
        ),
        // A graph error of no known kind is a fault of the moment.
        (
            "graph untyped",
            graph(None, "Something went wrong while executing your query."),
            TrackerError::Transient {
                reason:
                    "GitHub refused the query: Something went wrong while executing your query."
                        .to_owned(),
            },
        ),
        (
            "server fault",
            rest(502, "Server Error"),
            TrackerError::Transient {
                reason: "GitHub answered 502".to_owned(),
            },
        ),
        // A status no rule names is tried again rather than given up.
        (
            "unexpected status",
            rest(302, ""),
            TrackerError::Transient {
                reason: "GitHub answered 302".to_owned(),
            },
        ),
    ];
    for (name, refusal, expected) in rows {
        assert_eq!(classify(&refusal), expected, "{name}");
    }
}

#[test]
fn a_reason_is_cut_to_a_sentence_a_log_can_carry() {
    let long = "x".repeat(2_000);
    let TrackerError::Refused { reason } = classify(&rest(422, &long)) else {
        panic!("refused");
    };
    assert!(reason.chars().count() <= 300, "{}", reason.len());
}
