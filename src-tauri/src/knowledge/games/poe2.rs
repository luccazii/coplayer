use super::{contains_phrase, fold_text};
use crate::knowledge::diagnostics::LookupStatus;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    env, fs,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex},
    time::SystemTime,
};

type Labels = BTreeMap<String, Vec<String>>;
const PILOT_PATCH: &str = "1.0.0";
const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;

static PILOT: LazyLock<Arc<Vocabulary>> = LazyLock::new(|| {
    let labels = serde_json::from_str(include_str!("poe2.json")).expect("checked PoE2 vocabulary");

    Arc::new(Vocabulary::index(labels, BTreeSet::new()).expect("checked pilot aliases"))
});

static CACHE: Mutex<Option<CachedVocabulary>> = Mutex::new(None);
#[cfg(test)]
static TEST_VOCAB_ROOT: Mutex<Option<PathBuf>> = Mutex::new(None);

#[cfg(test)]
pub(crate) struct TestVocabRootGuard {
    previous: Option<PathBuf>,
}

#[cfg(test)]
impl TestVocabRootGuard {
    pub(crate) fn install(root: PathBuf) -> Self {
        let mut slot = TEST_VOCAB_ROOT.lock().unwrap_or_else(|e| e.into_inner());
        let previous = slot.replace(root);
        drop(slot);
        if let Ok(mut cache) = CACHE.lock() {
            *cache = None;
        }

        Self { previous }
    }
}

#[cfg(test)]
impl Drop for TestVocabRootGuard {
    fn drop(&mut self) {
        let mut slot = TEST_VOCAB_ROOT.lock().unwrap_or_else(|e| e.into_inner());
        *slot = self.previous.take();
        drop(slot);
        if let Ok(mut cache) = CACHE.lock() {
            *cache = None;
        }
    }
}

#[derive(Deserialize)]
struct Export {
    schema_version: u32,
    game_id: String,
    version: String,
    digest: String,
    aliases: Labels,
    #[serde(default)]
    gem_keys: BTreeSet<String>,
}

impl Export {
    fn into_vocabulary(self, version: &str) -> Option<Vocabulary> {
        if self.schema_version != 1 || self.game_id != "poe2" || self.version != version {
            return None;
        }

        let digest = Sha256::digest(serde_json::to_vec(&self.aliases).ok()?);

        if self.digest != format!("sha256:{digest:x}") {
            return None;
        }

        Vocabulary::index(self.aliases, self.gem_keys)
    }
}

fn normalize(text: &str) -> String {
    fold_text(&text.replace(['(', ')'], " "))
        .split_whitespace()
        .map(|word| match word {
            "1" => "i",
            "2" => "ii",
            "3" => "iii",
            other => other,
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Default)]
struct Phrase {
    children: HashMap<String, Phrase>,
    keys: BTreeSet<String>,
}

#[derive(Default)]
struct Vocabulary {
    root: Phrase,
    gem_keys: BTreeSet<String>,
}

impl Vocabulary {
    fn index(labels: Labels, gem_keys: BTreeSet<String>) -> Option<Self> {
        if labels.is_empty() || !gem_keys.iter().all(|key| labels.contains_key(key)) {
            return None;
        }

        let mut root = Phrase::default();
        for (key, names) in labels {
            if key.is_empty()
                || key.len() > 256
                || names.is_empty()
                || !key
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            {
                return None;
            }

            for name in names.iter().chain(std::iter::once(&key)) {
                let label = normalize(name);

                if label.is_empty() || label.len() > 512 || label.split_whitespace().count() > 64 {
                    return None;
                }

                let mut node = &mut root;
                for word in label.split_whitespace() {
                    node = node.children.entry(word.into()).or_default();
                }
                node.keys.insert(key.clone());
            }
        }

        Some(Self { root, gem_keys })
    }

    #[cfg(test)]
    fn matches(&self, question: &str) -> Vec<String> {
        self.try_matches(question).unwrap_or_default()
    }

    fn exact_key(&self, label: &str) -> Option<&str> {
        let mut node = &self.root;
        for word in label.split_whitespace() {
            node = node.children.get(word)?;
        }

        node.keys
            .first()
            .filter(|_| node.keys.len() == 1)
            .map(String::as_str)
    }

    fn try_matches(&self, question: &str) -> Result<Vec<String>, LookupStatus> {
        let words: Vec<_> = question.split_whitespace().collect();
        let mut found = BTreeSet::new();
        let mut start = 0;
        while start < words.len() {
            let mut node = &self.root;
            let mut longest = None;
            for (index, word) in words[start..].iter().enumerate() {
                let Some(next) = node.children.get(*word) else {
                    break;
                };
                node = next;

                if !node.keys.is_empty() {
                    longest = Some((index + 1, &node.keys));
                }
            }

            // Never resolve a shorter label inside an ambiguous multi-word name.
            if let Some((length, keys)) = longest {
                if keys.len() != 1 {
                    return Err(LookupStatus::Ambiguous);
                }

                found.extend(keys.iter().cloned());
                start += length;
            } else {
                start += 1;
            }
        }

        if found.iter().any(|key| self.gem_keys.contains(key))
            && let Some(level) = explicit_level(question)
        {
            found.insert(format!("gem_level_{level}"));
        }

        Ok(found.into_iter().collect())
    }
}

fn explicit_level(question: &str) -> Option<u8> {
    let mut words = question.split_whitespace().peekable();
    let mut level = None;
    while let Some(word) = words.next() {
        if !matches!(word, "nivel" | "level" | "lvl") {
            continue;
        }

        let value = match words.peek().copied()? {
            "i" => 1,
            "ii" => 2,
            "iii" => 3,
            number => number.parse::<u8>().ok()?,
        };

        if value == 0 || level.is_some_and(|old| old != value) {
            return None;
        }

        level = Some(value);
    }

    level
}

struct CachedVocabulary {
    path: PathBuf,
    modified: SystemTime,
    size: u64,
    #[cfg(unix)]
    inode: u64,
    vocabulary: Arc<Vocabulary>,
}

pub(crate) fn vocabulary_root() -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(root) = TEST_VOCAB_ROOT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
    {
        return Some(root);
    }

    if let Some(root) = env::var_os("COPLAYER_POE2_DIR") {
        let path = PathBuf::from(root);

        return path.is_absolute().then_some(path);
    }

    #[cfg(target_os = "macos")]
    let data = env::home_dir()?.join("Library/Application Support");
    #[cfg(target_os = "windows")]
    let data = PathBuf::from(env::var_os("APPDATA")?);
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let data = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| env::home_dir().map(|home| home.join(".local/share")))?;

    Some(data.join("Coplayer/poe2"))
}

pub(crate) fn list_local_versions() -> Vec<String> {
    let Some(root) = vocabulary_root() else {
        return Vec::new();
    };

    list_local_versions_from(&root)
}

fn list_local_versions_from(root: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };

    let mut versions = Vec::new();

    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };

        if !file_type.is_dir() {
            continue;
        }

        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };

        if !patch_supported(&name) {
            continue;
        }

        let dir = entry.path();
        let has_catalog = ["vocabulary.json", "economy.json", "crafting.json"]
            .iter()
            .any(|file| dir.join(file).is_file());

        if has_catalog {
            versions.push(name);
        }
    }

    versions
}

pub(crate) fn patch_supported(version: &str) -> bool {
    let numeric = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    let parts: Vec<_> = version.split('.').collect();

    match parts.as_slice() {
        [major, minor, patch] => {
            let base = patch
                .strip_suffix(|ch: char| ch.is_ascii_lowercase())
                .unwrap_or(patch);

            numeric(major) && numeric(minor) && numeric(base)
        }
        [_, _, _, _, _] => parts.iter().all(|part| numeric(part)),
        _ => false,
    }
}

fn load(
    root: &Path,
    version: &str,
    cache: &Mutex<Option<CachedVocabulary>>,
) -> Option<Arc<Vocabulary>> {
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;

    if !patch_supported(version) {
        return None;
    }

    let path = root.join(version).join("vocabulary.json");
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && version == PILOT_PATCH => {
            return Some(Arc::clone(&PILOT));
        }
        Err(_) => return None,
    };
    let modified = metadata.modified().ok()?;
    let size = metadata.len();

    if !metadata.is_file() || size > MAX_FILE_BYTES {
        return None;
    }

    let mut cached = cache.lock().ok()?;
    if let Some(entry) = cached.as_ref()
        && entry.path == path
        && entry.modified == modified
        && entry.size == size
    {
        #[cfg(unix)]
        let same_file = entry.inode == metadata.ino();
        #[cfg(not(unix))]
        let same_file = true;

        if same_file {
            return Some(Arc::clone(&entry.vocabulary));
        }
    }

    let export: Export = serde_json::from_slice(&fs::read(&path).ok()?).ok()?;
    let vocabulary = Arc::new(export.into_vocabulary(version)?);
    *cached = Some(CachedVocabulary {
        path,
        modified,
        size,
        #[cfg(unix)]
        inode: metadata.ino(),
        vocabulary: Arc::clone(&vocabulary),
    });

    Some(vocabulary)
}

pub(crate) fn resolve(version: &str, text: &str) -> Result<Vec<String>, LookupStatus> {
    let question = normalize(text);

    vocabulary(version, &question)?.try_matches(&question)
}

pub(crate) fn mentions_poe1(text: &str) -> bool {
    let question = normalize(text);
    ["poe i", "poe1", "path of exile i"]
        .iter()
        .any(|pattern| contains_phrase(&question, pattern))
}

fn vocabulary(version: &str, question: &str) -> Result<Arc<Vocabulary>, LookupStatus> {
    if mentions_poe1(question) {
        return Err(LookupStatus::Unmapped);
    }

    let Some(root) = vocabulary_root() else {
        return Err(LookupStatus::MissingVocabulary);
    };

    let target_version = if crate::game::versions::is_latest_version(version) {
        let local = list_local_versions_from(&root);
        crate::game::versions::merge_and_sort_versions(Vec::new(), local, Vec::new())
            .into_iter()
            .next()
            .map(|option| option.version)
            .unwrap_or_else(|| PILOT_PATCH.to_owned())
    } else {
        version.trim().to_owned()
    };

    load(&root, &target_version, &CACHE).ok_or(LookupStatus::MissingVocabulary)
}

/// Only approved labels may leave the desktop when the installed vocabulary is stale.
pub(crate) fn lookup_terms(version: &str, text: &str) -> Result<(Vec<String>, bool), LookupStatus> {
    let question = normalize(text);
    let labels = approved_labels(&question);
    let vocabulary = match vocabulary(version, &question) {
        Ok(value) => value,
        Err(LookupStatus::MissingVocabulary) if !labels.is_empty() => return Ok((labels, true)),
        Err(status) => return Err(status),
    };
    let mut terms = vocabulary.try_matches(&question)?;
    if labels.is_empty() {
        return Ok((terms, false));
    }

    // A refreshed vocabulary may already have mapped all 22 essence labels.
    // Prefer the reviewed label over its redundant local key for discovery.
    for label in labels {
        if let Some(key) = vocabulary.exact_key(&normalize(&label)) {
            terms.retain(|term| term != key);
        }
        terms.push(label);
    }

    terms.sort();
    terms.dedup();
    if terms.len() > 32 || terms.iter().any(|term| term.len() > 128) {
        return Err(LookupStatus::Unmapped);
    }

    Ok((terms, true))
}

fn approved_labels(question: &str) -> Vec<String> {
    let mut labels = Vec::new();
    if !question.contains("essenc") && !question.contains("atlas") {
        return labels;
    }

    for suffix in [
        "the Body",
        "the Mind",
        "Enhancement",
        "Abrasion",
        "Flames",
        "Insulation",
        "Ice",
        "Thawing",
        "Electricity",
        "Grounding",
        "Ruin",
    ] {
        for tier in ["Greater", "Perfect"] {
            let label = format!("{tier} Essence of {suffix}");
            if contains_phrase(question, &label) {
                labels.push(label);
            }
        }
    }

    if contains_phrase(question, "Essence Dowsing") {
        let mut found = false;
        for variant in [
            "Body",
            "Mind",
            "Enhancement",
            "Abrasion",
            "Flames",
            "Ice",
            "Electricity",
            "Ruin",
        ] {
            let label = format!("Essence Dowsing: {variant}");
            if contains_phrase(question, &label) {
                labels.push(label);
                found = true;
            }
        }

        if !found {
            labels.push("Essence Dowsing".into());
        }
    }

    if labels.is_empty()
        && ["essence", "essences", "essência", "essências"]
            .iter()
            .any(|word| contains_phrase(question, word))
    {
        labels.push("essence".into());
    }

    if contains_phrase(question, "Atlas") || contains_phrase(question, "atlas_skills") {
        labels.push("atlas_skills".into());
    }

    labels
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn install(root: &Path, version: &str, label: &str) -> PathBuf {
        let path = root.join(version).join("vocabulary.json");
        let aliases = BTreeMap::from([
            ("ice", vec!["Ice"]),
            ("ice_arrow", vec![label, "Flecha de Gelo", "Arrow"]),
            ("second_arrow", vec!["Arrow"]),
            ("place", vec!["Clearfell"]),
            ("passive_42", vec!["Ice Nova Mastery", "Maestria de Gelo"]),
            (
                "ascendancy_frost",
                vec!["Frost Knight", "Cavaleiro do Gelo"],
            ),
            ("unique_crown", vec!["Knight's Crown", "Coroa do Cavaleiro"]),
        ]);
        let digest = Sha256::digest(serde_json::to_vec(&aliases).unwrap());
        let file = json!({
            "schema_version":1, "game_id":"poe2", "version":version, "digest":format!("sha256:{digest:x}"),
            "aliases":aliases, "gem_keys":["ice", "ice_arrow", "second_arrow"]
        });
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();

        path
    }

    #[test]
    fn vocabulary_resolves_longest_phrases_levels_and_ambiguity() {
        let dir = tempfile::tempdir().unwrap();
        let cache = Mutex::new(None);
        install(dir.path(), "1.0.1.2.2", "Ice Arrow");
        let terms = load(dir.path(), "1.0.1.2.2", &cache).unwrap();
        assert_eq!(
            terms.matches("ice arrow level 12"),
            ["gem_level_12", "ice_arrow"]
        );
        assert_eq!(
            terms.matches(&normalize("Flecha de Gelo nível 2")),
            ["gem_level_2", "ice_arrow"]
        );
        assert!(terms.matches("arrow level 2").is_empty());
        assert_eq!(
            terms.try_matches("arrow clearfell"),
            Err(LookupStatus::Ambiguous)
        );
        assert_eq!(terms.matches("clearfell level 3"), ["place"]);
        assert_eq!(terms.matches("ice level 7 level 9"), ["ice"]);
        assert_eq!(terms.matches("ice level 0"), ["ice"]);
        assert!(load(dir.path(), "1.0.1", &cache).is_none());
        assert!(load(dir.path(), "1.0.1.2", &cache).is_none());
        assert!(load(dir.path(), "1.0.1.2.2a", &cache).is_none());
        assert!(load(dir.path(), "../1.0.1.2.2", &cache).is_none());
    }

    #[test]
    fn passive_ascendancy_and_unique_phrases_never_request_gem_progression_alone() {
        let dir = tempfile::tempdir().unwrap();
        let cache = Mutex::new(None);
        install(dir.path(), "1.0.1.2.2", "Ice Arrow");
        let terms = load(dir.path(), "1.0.1.2.2", &cache).unwrap();

        for question in [
            "Frost Knight level 12, Ice Nova Mastery and Knight’s Crown",
            "Maestria de Gelo e Coroa do Cavaleiro no Cavaleiro do Gelo nível 12",
            "passive_42 ascendancy_frost unique_crown",
        ] {
            assert_eq!(
                terms.matches(&normalize(question)),
                ["ascendancy_frost", "passive_42", "unique_crown"]
            );
        }

        assert_eq!(
            terms.matches(&normalize("Ice Arrow nível 9 com Coroa do Cavaleiro")),
            ["gem_level_9", "ice_arrow", "unique_crown"]
        );
    }

    #[test]
    fn exact_patch_cache_reloads_and_rejects_incomplete_or_mismatched_exports() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let cache = Mutex::new(None);
        let pilot = load(root, "1.0.0", &cache).unwrap();
        assert_eq!(pilot.matches("multishot i level 20"), ["multishot_i"]);
        assert!(load(root, "1.0.0a", &cache).is_none());

        install(root, "1.0.0a", "Ice Arrow");
        let before = load(root, "1.0.0a", &cache).unwrap();
        assert!(Arc::ptr_eq(&before, &load(root, "1.0.0a", &cache).unwrap()));
        let path = install(root, "1.0.0a", "Glacier Shot");
        let after = load(root, "1.0.0a", &cache).unwrap();
        assert_eq!(after.matches("glacier shot"), ["ice_arrow"]);
        assert!(!Arc::ptr_eq(&before, &after));

        let mut malformed: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        malformed["aliases"]["ice"] = json!(["Tampered label"]);
        fs::write(&path, serde_json::to_vec(&malformed).unwrap()).unwrap();
        assert!(load(root, "1.0.0a", &cache).is_none());

        let pilot_path = install(root, "1.0.0", "Ice Arrow");
        fs::copy(&pilot_path, &path).unwrap();
        assert!(load(root, "1.0.0a", &cache).is_none());
        fs::write(pilot_path, b"{").unwrap();
        assert!(load(root, "1.0.0", &cache).is_none());
    }

    #[test]
    fn list_local_versions_discovers_only_valid_catalog_directories() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();

        assert!(list_local_versions_from(&root.join("missing")).is_empty());

        fs::write(root.join("0.1.0"), b"not a directory").unwrap();
        fs::create_dir_all(root.join("0.2.0")).unwrap();
        fs::create_dir_all(root.join("invalid-dir")).unwrap();
        fs::write(root.join("invalid-dir").join("vocabulary.json"), b"{}").unwrap();

        fs::create_dir_all(root.join("0.2.0b")).unwrap();
        fs::write(root.join("0.2.0b").join("vocabulary.json"), b"{}").unwrap();

        fs::create_dir_all(root.join("1.0.1.2.2")).unwrap();
        fs::write(root.join("1.0.1.2.2").join("economy.json"), b"{}").unwrap();

        fs::create_dir_all(root.join("0.3.0")).unwrap();
        fs::write(root.join("0.3.0").join("crafting.json"), b"{}").unwrap();

        let mut found = list_local_versions_from(root);
        found.sort();
        assert_eq!(found, vec!["0.2.0b", "0.3.0", "1.0.1.2.2"]);
    }
}
