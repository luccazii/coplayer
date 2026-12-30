use serde::Serialize;
use std::cmp::Ordering;
use std::collections::HashMap;

const WIKI_REFERENCE_VERSION: &str = "wiki-reference";
pub const LATEST_VERSION: &str = "latest";

pub fn is_latest_version(version: &str) -> bool {
    version.trim().eq_ignore_ascii_case(LATEST_VERSION)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum VersionSource {
    KnowledgeBase,
    LocalCatalog,
    CampaignHistory,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionOption {
    pub version: String,
    pub sources: Vec<VersionSource>,
    pub build: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AvailableVersionsResponse {
    pub versions: Vec<VersionOption>,
    pub knowledge_base_checked: bool,
    pub knowledge_base_error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteVersionEntry {
    pub version: String,
    pub build: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ParsedVersion {
    numbers: Vec<u64>,
    suffix: String,
}

fn parse_structured_version(raw: &str) -> Option<ParsedVersion> {
    let parts: Vec<&str> = raw.split('.').collect();
    if parts.is_empty() {
        return None;
    }

    let mut numbers = Vec::with_capacity(parts.len());
    let last_index = parts.len() - 1;

    for (index, part) in parts.iter().enumerate() {
        if part.is_empty() {
            return None;
        }

        if index < last_index {
            if !part.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }

            numbers.push(part.parse::<u64>().ok()?);
            continue;
        }

        let digit_len = part
            .bytes()
            .take_while(|byte| byte.is_ascii_digit())
            .count();

        if digit_len == 0 {
            return None;
        }

        let (digits, suffix) = part.split_at(digit_len);
        if !suffix.bytes().all(|byte| byte.is_ascii_lowercase()) {
            return None;
        }

        numbers.push(digits.parse::<u64>().ok()?);

        return Some(ParsedVersion {
            numbers,
            suffix: suffix.to_owned(),
        });
    }

    None
}

fn compare_parsed_desc(a: &ParsedVersion, b: &ParsedVersion) -> Ordering {
    b.numbers
        .cmp(&a.numbers)
        .then_with(|| b.suffix.cmp(&a.suffix))
}

struct MergedEntry {
    option: VersionOption,
    first_seen: usize,
    parsed: Option<ParsedVersion>,
}

pub fn merge_and_sort_versions(
    remote: Vec<RemoteVersionEntry>,
    local_catalog: Vec<String>,
    campaign_history: Vec<String>,
) -> Vec<VersionOption> {
    let mut entries: Vec<MergedEntry> = Vec::new();
    let mut index_by_version: HashMap<String, usize> = HashMap::new();

    let mut push = |raw_version: &str, source: VersionSource, raw_build: Option<&str>| {
        let trimmed = raw_version.trim();
        if trimmed.is_empty()
            || trimmed.eq_ignore_ascii_case(WIKI_REFERENCE_VERSION)
            || is_latest_version(trimmed)
        {
            return;
        }

        let build = raw_build
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);

        if let Some(&idx) = index_by_version.get(trimmed) {
            let entry = &mut entries[idx].option;
            if !entry.sources.contains(&source) {
                entry.sources.push(source);
                entry.sources.sort();
            }

            if entry.build.is_none() && build.is_some() {
                entry.build = build;
            }

            return;
        }

        let idx = entries.len();
        index_by_version.insert(trimmed.to_owned(), idx);
        entries.push(MergedEntry {
            option: VersionOption {
                version: trimmed.to_owned(),
                sources: vec![source],
                build,
            },
            first_seen: idx,
            parsed: parse_structured_version(trimmed),
        });
    };

    for item in remote {
        push(
            &item.version,
            VersionSource::KnowledgeBase,
            Some(&item.build),
        );
    }

    for version in local_catalog {
        push(&version, VersionSource::LocalCatalog, None);
    }

    for version in campaign_history {
        push(&version, VersionSource::CampaignHistory, None);
    }

    entries.sort_by(|left, right| match (&left.parsed, &right.parsed) {
        (Some(a), Some(b)) => {
            compare_parsed_desc(a, b).then_with(|| left.first_seen.cmp(&right.first_seen))
        }
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => left.first_seen.cmp(&right.first_seen),
    });

    entries.into_iter().map(|entry| entry.option).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_sources_in_priority_order_and_ignores_wiki_reference() {
        let merged = merge_and_sort_versions(
            vec![
                RemoteVersionEntry {
                    version: "wiki-reference".into(),
                    build: "wiki".into(),
                },
                RemoteVersionEntry {
                    version: " 1.15.0 ".into(),
                    build: " 1.15.0-build ".into(),
                },
                RemoteVersionEntry {
                    version: "1.9.8".into(),
                    build: "  ".into(),
                },
            ],
            vec!["1.15.0".into(), "0.2.0b".into()],
            vec![
                "1.15.0".into(),
                "1.9.8".into(),
                "".into(),
                "   ".into(),
                "latest".into(),
                "LATEST".into(),
                "wiki-reference".into(),
            ],
        );

        let versions: Vec<&str> = merged.iter().map(|item| item.version.as_str()).collect();
        assert_eq!(versions, vec!["1.15.0", "1.9.8", "0.2.0b"]);
        assert_eq!(
            merged[0].sources,
            vec![
                VersionSource::KnowledgeBase,
                VersionSource::LocalCatalog,
                VersionSource::CampaignHistory,
            ]
        );
        assert_eq!(merged[0].build.as_deref(), Some("1.15.0-build"));
        assert_eq!(
            merged[1].sources,
            vec![VersionSource::KnowledgeBase, VersionSource::CampaignHistory]
        );
        assert_eq!(merged[1].build, None);
    }

    #[test]
    fn sorts_multi_digit_numeric_hotfix_and_repoe_versions_newest_first() {
        let merged = merge_and_sort_versions(
            vec![],
            vec![
                "1.9.8".into(),
                "1.16.0".into(),
                "0.2.0".into(),
                "0.2.0b".into(),
                "0.2.0a".into(),
                "1.0.1.2.2".into(),
                "1.0.1.2.10".into(),
            ],
            vec!["beta-branch".into(), "alpha-test".into()],
        );

        let versions: Vec<&str> = merged.iter().map(|item| item.version.as_str()).collect();
        assert_eq!(
            versions,
            vec![
                "1.16.0",
                "1.9.8",
                "1.0.1.2.10",
                "1.0.1.2.2",
                "0.2.0b",
                "0.2.0a",
                "0.2.0",
                "beta-branch",
                "alpha-test",
            ]
        );
    }
}
