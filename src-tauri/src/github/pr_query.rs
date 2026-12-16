//! GitHub-style pull request search queries (src/shared/prQuery.ts): scoping a query to one
//! repository, and the qualifiers the list needs when GitHub's search is unavailable.

use once_cell::sync::Lazy;
use regex::Regex;

#[derive(Debug, Clone, PartialEq)]
pub struct QueryToken {
    /// Lower-case qualifier name, or None for a free-text word.
    pub key: Option<String>,
    pub value: String,
    pub negated: bool,
}

/// `tokenize`: splits a query into tokens, keeping quoted values together.
pub fn tokenize(q: &str) -> Vec<QueryToken> {
    static RE: Lazy<Regex> =
        Lazy::new(|| Regex::new(r#"(-?)(?:([A-Za-z-]+):)?("([^"]*)"?|\S+)"#).unwrap());
    let mut out = Vec::new();
    for m in RE.captures_iter(q) {
        let neg = !m.get(1).map_or("", |x| x.as_str()).is_empty();
        let key = m.get(2).map(|x| x.as_str());
        let raw = m.get(3).map_or("", |x| x.as_str());
        if key.is_none() && raw.is_empty() {
            continue;
        }
        let value = m.get(4).map_or(raw, |x| x.as_str());
        if key.is_none() && raw.ends_with(':') {
            // "author:" with nothing after it yet (still typing).
            out.push(QueryToken {
                key: Some(raw[..raw.len() - 1].to_lowercase()),
                value: String::new(),
                negated: neg,
            });
            continue;
        }
        out.push(QueryToken {
            key: key.map(str::to_lowercase),
            value: value.to_string(),
            negated: neg,
        });
    }
    out
}

fn quote(v: &str) -> String {
    if v.chars().any(|c| c.is_whitespace() || c == '"') {
        format!("\"{}\"", v.replace('"', ""))
    } else {
        v.to_string()
    }
}

/// `stringify`.
pub fn stringify(tokens: &[QueryToken]) -> String {
    tokens
        .iter()
        .map(|t| {
            let neg = if t.negated { "-" } else { "" };
            match &t.key {
                Some(k) => format!("{neg}{k}:{}", quote(&t.value)),
                None => format!("{neg}{}", t.value),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// `getQualifier`: first value of a (non-negated) qualifier.
pub fn get_qualifier(q: &str, key: &str) -> Option<String> {
    tokenize(q)
        .into_iter()
        .find(|t| t.key.as_deref() == Some(key) && !t.negated)
        .map(|t| t.value)
}

/// `stateOf`: open | closed | merged | all, from is:/state: qualifiers.
pub fn state_of(q: &str) -> &'static str {
    let t: Vec<String> = tokenize(q)
        .into_iter()
        .filter(|x| !x.negated && matches!(x.key.as_deref(), Some("is") | Some("state")))
        .map(|x| x.value.to_lowercase())
        .collect();
    let has = |s: &str| t.iter().any(|x| x == s);
    if has("merged") {
        "merged"
    } else if has("closed") || has("unmerged") {
        "closed"
    } else if has("open") {
        "open"
    } else {
        "all"
    }
}

/// `ensurePr`: every pull request query starts with is:pr, as on github.com.
pub fn ensure_pr(q: &str) -> String {
    let tokens = tokenize(q);
    let is =
        |t: &QueryToken, v: &str| t.key.as_deref() == Some("is") && t.value.to_lowercase() == v;
    if tokens.iter().any(|t| is(t, "pr")) {
        return stringify(&tokens);
    }
    let mut out = vec![QueryToken {
        key: Some("is".into()),
        value: "pr".into(),
        negated: false,
    }];
    out.extend(tokens.into_iter().filter(|t| !is(t, "issue")));
    stringify(&out)
}

/// `scopeToRepo`: drops qualifiers that would widen the search beyond this repository.
pub fn scope_to_repo(q: &str) -> String {
    static IN: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^(title|body|comments)$").unwrap());
    let kept: Vec<QueryToken> = tokenize(q)
        .into_iter()
        .filter(|t| match t.key.as_deref() {
            None => true,
            Some("in") => IN.is_match(&t.value),
            Some(k) => !["repo", "org", "user", "owner", "type"].contains(&k),
        })
        .collect();
    stringify(&kept)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens() {
        let t = tokenize(r#"-author:octo label:"good first" fix author:"#);
        assert_eq!(t.len(), 4);
        assert!(t[0].negated && t[0].key.as_deref() == Some("author") && t[0].value == "octo");
        assert_eq!(t[1].value, "good first");
        assert_eq!(t[2].key, None);
        assert_eq!(t[3].key.as_deref(), Some("author"));
        assert_eq!(t[3].value, "");
        assert_eq!(
            stringify(&t),
            r#"-author:octo label:"good first" fix author:"#
        );
    }

    #[test]
    fn scoping() {
        assert_eq!(ensure_pr("is:issue fix"), "is:pr fix");
        assert_eq!(ensure_pr("fix is:pr"), "fix is:pr");
        assert_eq!(
            scope_to_repo("repo:a/b org:x in:title in:readme fix"),
            "in:title fix"
        );
        assert_eq!(state_of("is:pr is:unmerged"), "closed");
        assert_eq!(state_of("-is:open"), "all");
        assert_eq!(
            get_qualifier("sort:updated-asc", "sort").as_deref(),
            Some("updated-asc")
        );
    }
}
