//! The two commits a pull request compares, by name and id. That is all a
//! local review of one needs from GitHub: the code itself it reads from the
//! repository.

use serde_json::{Value, json};

use super::raw::at;
use super::{GitHub, Request};
use crate::error::{Error, Result};

/// See the module. The ids are full ones.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrEnds {
    /// The branch it goes into, and the commit that is at.
    pub base: String,
    pub base_sha: String,
    /// The branch it is from, and the last commit pushed to it.
    pub head: String,
    pub head_sha: String,
}

fn ends_request(owner: &str, name: &str, number: u32) -> Request {
    Request::query(
        "query($owner: String!, $name: String!, $number: Int!) { repository(owner: $owner, name: $name) { pullRequest(number: $number) { baseRefName baseRefOid headRefName headRefOid } } }",
        json!({ "owner": owner, "name": name, "number": number }),
    )
}

fn parse_ends(data: &Value) -> Result<PrEnds> {
    let text = |key: &str| at::<String>(data, &["repository", "pullRequest", key]);
    let sha = |key: &str| {
        let sha = text(key)?;
        let whole = matches!(sha.len(), 40 | 64) && sha.bytes().all(|b| b.is_ascii_hexdigit());
        if whole { Ok(sha) } else { Err(Error::Other(format!("GitHub's {key} is not a commit"))) }
    };
    Ok(PrEnds { base: text("baseRefName")?, base_sha: sha("baseRefOid")?, head: text("headRefName")?, head_sha: sha("headRefOid")? })
}

impl GitHub {
    /// The commits pull request `number` compares, as GitHub has them now.
    /// One small query; it changes nothing there.
    pub fn pull_request_ends(&self, number: u32) -> Result<PrEnds> {
        parse_ends(&self.graphql(&ends_request(self.owner(), self.name(), number))?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_ends_are_whole_commits() {
        let answer = |head: &str| json!({ "repository": { "pullRequest": { "baseRefName": "main", "baseRefOid": "b".repeat(40), "headRefName": "feat/x", "headRefOid": head } } });
        let ends = parse_ends(&answer(&"a".repeat(40))).unwrap();
        assert_eq!((ends.base.as_str(), ends.head.as_str(), ends.head_sha), ("main", "feat/x", "a".repeat(40)));
        for bad in ["", "--output=x", "abc1234"] {
            assert!(parse_ends(&answer(bad)).unwrap_err().to_string().contains("headRefOid is not a commit"), "{bad:?}");
        }
        assert!(matches!(parse_ends(&json!({ "repository": { "pullRequest": null } })), Err(Error::NotFound(_))));
        assert!(!ends_request("o", "n", 1).mutation);
    }
}
