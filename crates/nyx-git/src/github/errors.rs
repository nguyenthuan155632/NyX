//! Reading gh's failures: its stderr and exit code, the HTTP status it
//! reports, and the `errors` of a GraphQL response, sorted into the crate's
//! [`Error`] cases.

use serde_json::Value;

use crate::error::{Error, summarize};

/// gh's exit code when no account is signed in for the host.
const EXIT_AUTH: i32 = 4;

/// Sorts a failed gh run into an [`Error`] from its stderr and exit code.
///
/// - Exit code 4, or a message asking for `gh auth login`: not signed in.
/// - "error connecting to", dial and DNS failures: offline.
/// - A rate limit (HTTP 403 or 429 that says so): rate limited.
/// - HTTP 401, 403: the sign-in is refused or lacks access.
/// - HTTP 404, "Could not resolve to": not found.
pub(crate) fn classify(stderr: &[u8], code: Option<i32>) -> Error {
    let text = String::from_utf8_lossy(stderr);
    let lower = text.to_ascii_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|n| lower.contains(n));
    let message = message(&text);
    if code == Some(EXIT_AUTH) || has(&["gh auth login", "not logged in", "not logged into", "authentication required"]) {
        return Error::NotSignedIn(message);
    }
    if has(&[
        "error connecting to",
        "check your internet connection",
        "no such host",
        "dial tcp",
        "dial udp",
        "connection refused",
        "network is unreachable",
        "no route to host",
        "i/o timeout",
        "tls handshake timeout",
        "proxyconnect",
        "connection reset by peer",
        "server misbehaving",
    ]) {
        return Error::Offline(message);
    }
    if has(&["rate limit", "(http 429)", "http 429", "abuse detection"]) {
        return Error::RateLimited(message);
    }
    if has(&["(http 401)", "http 401", "401 unauthorized", "bad credentials", "(http 403)", "http 403", "403 forbidden", "resource not accessible", "saml", "must have push access"]) {
        return Error::Auth(message);
    }
    if has(&["(http 404)", "http 404", "could not resolve to", "not found"]) {
        return Error::NotFound(message);
    }
    Error::Other(message)
}

/// One GraphQL error: GitHub's `type` (`NOT_FOUND`, `FORBIDDEN`,
/// `RATE_LIMITED`, …; absent for schema errors) and its message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GraphqlError {
    pub kind: String,
    pub message: String,
}

/// Sorts a GraphQL response's errors by the first one's type.
pub(crate) fn classify_graphql(errors: &[GraphqlError]) -> Error {
    let Some(first) = errors.first() else { return Error::Other("GitHub failed without saying why".into()) };
    let message = message(&first.message);
    match first.kind.as_str() {
        "RATE_LIMITED" => Error::RateLimited(message),
        "NOT_FOUND" => Error::NotFound(message),
        "FORBIDDEN" | "INSUFFICIENT_SCOPES" => Error::Auth(message),
        _ if first.message.to_ascii_lowercase().contains("rate limit") => Error::RateLimited(message),
        _ => Error::Other(message),
    }
}

/// Reads what `gh api graphql` printed. gh prints the response body on
/// stdout even when it fails, and exits 1 whenever the body has `errors`,
/// also when `data` came back with them. So the body decides:
///
/// - `data` without `errors`: success.
/// - `errors` in a query whose `data` is there and whose errors are all
///   `FORBIDDEN` or `INSUFFICIENT_SCOPES` (a field the account or its token
///   may not read, such as a branch protection rule, or a team review
///   request without `read:org`): the partial data is used, with those
///   fields null.
/// - Any other `errors`, and any error in a mutation: the classified error.
/// - No JSON body (a network failure, a 401): stderr and the exit code.
pub(crate) fn read_graphql(stdout: &[u8], stderr: &[u8], code: Option<i32>, mutation: bool) -> crate::Result<Value> {
    let body: Option<Value> = serde_json::from_slice(stdout).ok();
    let Some(Value::Object(mut body)) = body else {
        return Err(if code == Some(0) { Error::Other("GitHub sent an answer that is not JSON".into()) } else { classify(stderr, code) });
    };
    let errors: Vec<GraphqlError> = match body.get("errors") {
        Some(Value::Array(list)) => list
            .iter()
            .map(|e| GraphqlError {
                kind: e.get("type").and_then(Value::as_str).unwrap_or_default().to_string(),
                message: e.get("message").and_then(Value::as_str).unwrap_or_default().to_string(),
            })
            .collect(),
        _ => Vec::new(),
    };
    let data = body.remove("data").filter(|d| !d.is_null());
    match data {
        Some(data) if errors.is_empty() => Ok(data),
        Some(data) if !mutation && errors.iter().all(|e| e.kind == "FORBIDDEN" || e.kind == "INSUFFICIENT_SCOPES") => Ok(data),
        _ if !errors.is_empty() => Err(classify_graphql(&errors)),
        // A REST-style error body such as {"message": "Bad credentials"}.
        _ => Err(classify(stderr, code.filter(|&c| c != 0).or(Some(1)))),
    }
}

/// gh's message without its `gh:` prefix, cut like git's.
fn message(text: &str) -> String {
    let cleaned: String = text.lines().map(|l| l.trim().strip_prefix("gh:").unwrap_or(l).trim()).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n");
    if cleaned.is_empty() { "gh failed without saying why".into() } else { summarize(&cleaned) }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Messages as gh 2.103 prints them.
    const NOT_SIGNED_IN: &str = "To get started with GitHub CLI, please run:  gh auth login\nAlternatively, populate the GH_TOKEN environment variable with a GitHub API authentication token.\n";
    const NOT_FOUND_REST: &str = "gh: Not Found (HTTP 404)\n";
    const BAD_TOKEN: &str = "gh: Bad credentials (HTTP 401)\n";
    const DNS: &str = "error connecting to api.github.com\ncheck your internet connection or https://githubstatus.com\n";
    const PROXY: &str = "Post \"https://api.github.com/graphql\": proxyconnect tcp: dial tcp 127.0.0.1:1: connect: connection refused\n";
    const RATE: &str = "gh: API rate limit exceeded for user ID 1000001. If you reach out to GitHub Support for help, please include the request ID 0000:0000:0000000:0000000:00000000 and timestamp 2026-12-21 00:00:00 UTC. (HTTP 403)\n";
    const SECONDARY: &str = "gh: You have exceeded a secondary rate limit. Please wait a few minutes before you try again. (HTTP 403)\n";
    const FORBIDDEN: &str = "gh: Resource not accessible by personal access token (HTTP 403)\n";

    #[test]
    fn gh_failures() {
        assert!(matches!(classify(NOT_SIGNED_IN.as_bytes(), Some(4)), Error::NotSignedIn(_)));
        assert!(matches!(classify(b"", Some(4)), Error::NotSignedIn(_)));
        assert_eq!(classify(NOT_FOUND_REST.as_bytes(), Some(1)), Error::NotFound("Not Found (HTTP 404)".into()));
        assert_eq!(classify(BAD_TOKEN.as_bytes(), Some(1)), Error::Auth("Bad credentials (HTTP 401)".into()));
        assert_eq!(classify(DNS.as_bytes(), Some(1)), Error::Offline("error connecting to api.github.com · check your internet connection or https://githubstatus.com".into()));
        assert!(matches!(classify(PROXY.as_bytes(), Some(1)), Error::Offline(_)));
        assert!(matches!(classify(RATE.as_bytes(), Some(1)), Error::RateLimited(_)));
        assert!(matches!(classify(SECONDARY.as_bytes(), Some(1)), Error::RateLimited(_)));
        assert!(matches!(classify(FORBIDDEN.as_bytes(), Some(1)), Error::Auth(_)));
        assert!(matches!(classify(b"non-200 OK status code: 401 Unauthorized body: \"{}\"", Some(1)), Error::Auth(_)));
        assert_eq!(classify(b"gh: Something odd\n", Some(1)), Error::Other("Something odd".into()));
        assert_eq!(classify(b"", Some(1)), Error::Other("gh failed without saying why".into()));
    }

    #[test]
    fn graphql_bodies() {
        let ok = br#"{"data":{"viewer":{"login":"mona"}}}"#;
        assert_eq!(read_graphql(ok, b"", Some(0), false), Ok(serde_json::json!({ "viewer": { "login": "mona" } })));

        let not_found = br#"{"data":{"repository":{"pullRequest":null}},"errors":[{"type":"NOT_FOUND","path":["repository","pullRequest"],"message":"Could not resolve to a PullRequest with the number of 9999."}]}"#;
        assert_eq!(read_graphql(not_found, b"gh: Could not resolve to a PullRequest with the number of 9999.\n", Some(1), false), Err(Error::NotFound("Could not resolve to a PullRequest with the number of 9999.".into())));

        let schema = br#"{"errors":[{"path":["query","repository","nope"],"extensions":{"code":"undefinedField"},"message":"Field 'nope' doesn't exist on type 'Repository'"}]}"#;
        assert_eq!(read_graphql(schema, b"", Some(1), false), Err(Error::Other("Field 'nope' doesn't exist on type 'Repository'".into())));

        let partial = br#"{"data":{"repository":{"name":"nyx","rule":null}},"errors":[{"type":"FORBIDDEN","path":["repository","rule"],"message":"Resource not accessible by integration"}]}"#;
        assert_eq!(read_graphql(partial, b"", Some(1), false), Ok(serde_json::json!({ "repository": { "name": "nyx", "rule": null } })));
        assert!(matches!(read_graphql(partial, b"", Some(1), true), Err(Error::Auth(_))), "a mutation never takes partial data");

        // A classic token without read:org, and a pull request with a team
        // review request: the team is null, the list is still there.
        let scopes = br#"{"data":{"search":{"nodes":[{"number":1,"reviewRequests":{"nodes":[{"requestedReviewer":null}]}}]}},"errors":[{"type":"INSUFFICIENT_SCOPES","locations":[{"line":9,"column":5}],"message":"Your token has not been granted the required scopes to execute this query. The 'slug' field requires one of the following scopes: ['read:org'], but your token has only been granted the: ['repo'] scopes."}]}"#;
        assert_eq!(read_graphql(scopes, b"", Some(1), false), Ok(serde_json::json!({ "search": { "nodes": [{ "number": 1, "reviewRequests": { "nodes": [{ "requestedReviewer": null }] } }] } })));
        let no_data = br#"{"errors":[{"type":"INSUFFICIENT_SCOPES","message":"Your token has not been granted the required scopes."}]}"#;
        assert!(matches!(read_graphql(no_data, b"", Some(1), false), Err(Error::Auth(_))), "without data it is still an error");

        let rate = br#"{"errors":[{"type":"RATE_LIMITED","message":"API rate limit exceeded for user ID 1000001."}]}"#;
        assert!(matches!(read_graphql(rate, b"", Some(1), false), Err(Error::RateLimited(_))));

        let bad_token = b"{\n  \"message\": \"Bad credentials\",\n  \"documentation_url\": \"https://docs.github.com/rest\",\n  \"status\": \"401\"\n}";
        assert_eq!(read_graphql(bad_token, BAD_TOKEN.as_bytes(), Some(1), false), Err(Error::Auth("Bad credentials (HTTP 401)".into())));
        assert!(matches!(read_graphql(b"", DNS.as_bytes(), Some(1), false), Err(Error::Offline(_))));
        assert!(matches!(read_graphql(b"", NOT_SIGNED_IN.as_bytes(), Some(4), false), Err(Error::NotSignedIn(_))));
        assert!(matches!(read_graphql(b"<html>", b"", Some(0), false), Err(Error::Other(_))));
    }
}
