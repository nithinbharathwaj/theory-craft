//! The PoB pin of the repository and the data directory it names.

/// The repository-relative path of the PoB pin.
pub const POB_LOCK: &str = "harness/pob.lock.toml";

/// The repository-relative path of the data directory of the commit pinned by the lock file
/// text `lock`, `data/pob-<sha8>`, if its `commit` key is 40 lowercase hex digits.
#[must_use]
pub fn locked_data_path(lock: &str) -> Option<String> {
    let name = locked_commit(lock).and_then(data_dir_name)?;
    Some(format!("data/{name}"))
}

fn locked_commit(lock: &str) -> Option<&str> {
    lock.lines()
        .find_map(|line| {
            let (key, value) = line.split_once('=')?;
            let value = value.trim().strip_prefix('"')?.strip_suffix('"')?;
            (key.trim() == "commit").then_some(value)
        })
        .filter(|commit| commit.len() == 40 && is_lower_hex(commit))
}

/// The name of the data directory of `commit`, `pob-` and its first 8 digits, if `commit` is
/// at least 8 lowercase hex digits.
#[must_use]
pub fn data_dir_name(commit: &str) -> Option<String> {
    let short = commit.get(..8).filter(|_| is_lower_hex(commit))?;
    Some(format!("pob-{short}"))
}

fn is_lower_hex(text: &str) -> bool {
    text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

    fn lock(commit: &str) -> String {
        format!(
            "schema = \"pob-lock.v1\"\nrepo = \"https://example.test/r\"\ncommit = \"{commit}\"\n\
             tree_version = \"1_0\"\n"
        )
    }

    #[test]
    fn locked_commit_reads_the_commit_key() {
        assert_eq!(locked_commit(&lock(COMMIT)), Some(COMMIT));
    }

    #[test]
    fn locked_commit_rejects_a_missing_short_or_uppercase_commit() {
        assert_eq!(locked_commit("schema = \"pob-lock.v1\"\n"), None);
        assert_eq!(locked_commit(&lock(&COMMIT[..39])), None);
        assert_eq!(locked_commit(&lock(&COMMIT.to_uppercase())), None);
        assert_eq!(locked_commit(&format!("commit = {COMMIT}\n")), None);
    }

    #[test]
    fn locked_commit_ignores_other_keys_holding_a_commit() {
        let text = format!(
            "pob_commit = \"{COMMIT}\"\ncommit = \"{}\"\n",
            "f".repeat(40)
        );
        assert_eq!(locked_commit(&text), Some("f".repeat(40).as_str()));
    }

    #[test]
    fn locked_data_path_is_the_data_directory_of_the_commit_key() {
        assert_eq!(
            locked_data_path(&lock(COMMIT)).as_deref(),
            Some("data/pob-01234567")
        );
        assert_eq!(locked_data_path(&lock("0123")), None);
    }

    #[test]
    fn data_dir_name_is_pob_and_the_first_8_digits() {
        assert_eq!(data_dir_name(COMMIT).as_deref(), Some("pob-01234567"));
        assert_eq!(data_dir_name("01234567").as_deref(), Some("pob-01234567"));
    }

    #[test]
    fn data_dir_name_rejects_a_short_or_non_hex_commit() {
        assert_eq!(data_dir_name("0123456"), None);
        assert_eq!(data_dir_name("0123456g89"), None);
        assert_eq!(data_dir_name("ABCDEF0123"), None);
    }
}
