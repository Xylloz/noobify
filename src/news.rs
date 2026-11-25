//! What is new in each version, shown once after an update and from Settings, read
//! from CHANGELOG.md: written for the person using noobify, newest version first.

/// One change: its name in a few words, then a sentence or two about it.
pub type Item = (&'static str, &'static str);

/// One version's notes: its number, a one-line summary, and its changes in groups
/// ("New", "Improved", "Changed", "Fixed"), in the order the changelog gives them.
pub struct Version {
    pub number: &'static str,
    pub summary: &'static str,
    pub groups: Vec<(&'static str, Vec<Item>)>,
}

/// CHANGELOG.md, the one place the notes are written: the GitHub release is cut from
/// the same file (see release.sh), so the app and the release never disagree.
const CHANGELOG: &str = include_str!("../CHANGELOG.md");

static NEWS: std::sync::LazyLock<Vec<Version>> = std::sync::LazyLock::new(|| parse(CHANGELOG));

/// Reads `## version`, a summary line, `### group` headings and `- **name**: about`
/// entries. Anything else (the file's own introduction) is skipped.
fn parse(text: &'static str) -> Vec<Version> {
    let mut out: Vec<Version> = Vec::new();
    for line in text.lines().map(str::trim) {
        if let Some(number) = line.strip_prefix("## ") {
            out.push(Version { number: number.trim(), summary: "", groups: Vec::new() });
        } else if let Some(v) = out.last_mut() {
            if let Some(group) = line.strip_prefix("### ") {
                v.groups.push((group.trim(), Vec::new()));
            } else if let Some(entry) = line.strip_prefix("- **") {
                let (name, about) = entry.split_once("**").unwrap_or((entry, ""));
                let about = about.trim_start_matches(':').trim();
                match v.groups.last_mut() {
                    Some(g) => g.1.push((name, about)),
                    None => v.groups.push(("New", vec![(name, about)])),
                }
            } else if !line.is_empty() && v.summary.is_empty() && v.groups.is_empty() {
                v.summary = line;
            }
        }
    }
    out
}

/// The numbers of a version, to compare two of them.
fn parts(version: &str) -> ([u64; 4], u64) {
    crate::update::order(version).unwrap_or_default()
}

/// Whether this is a hotfix (a fourth number, 0.3.6.1): its changelog entry is one line
/// for the record and never shown, so a hotfix arrives without a What's new.
pub fn hotfix(version: &str) -> bool {
    version.split('-').next().unwrap_or(version).split('.').count() > 3
}

/// What came after the version `seen`, newest first; everything when it is unknown.
/// Hotfixes are left out.
pub fn since(seen: &str) -> Vec<&'static Version> {
    NEWS.iter().filter(|v| !hotfix(v.number) && (seen.is_empty() || parts(v.number) > parts(seen))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_came_after_the_version_last_seen_is_news() {
        let versions = |seen: &str| since(seen).iter().map(|v| v.number).collect::<Vec<_>>();
        // (Every version since, newest first: the older end stays as it was.)
        assert!(versions("0.3.0").ends_with(&["0.3.6", "0.3.5", "0.3.2", "0.3.1"]));
        assert!(versions("0.2.1").ends_with(&["0.3.6", "0.3.5", "0.3.2", "0.3.1", "0.3.0"]));
        assert_eq!(versions("0.3.0").first(), versions("").first());
        assert!(versions("0.10.0").is_empty());
        assert_eq!(versions("").len(), NEWS.iter().filter(|v| !hotfix(v.number)).count());
    }

    #[test]
    fn a_hotfix_brings_no_news_and_the_next_version_still_does() {
        let mut news = parse("## 0.3.7\n\nMore.\n\n### New\n- **A**: b.\n\n## 0.3.6.1\n\nFixes for 0.3.6.\n\n## 0.3.6\n\nSome.\n\n### New\n- **C**: d.\n");
        news.retain(|v| !hotfix(v.number));
        assert_eq!(news.iter().map(|v| v.number).collect::<Vec<_>>(), ["0.3.7", "0.3.6"]);
        assert!(parts("0.3.7") > parts("0.3.6.1") && parts("0.3.6.1") > parts("0.3.6"));
        assert!(since("0.3.6").iter().all(|v| !hotfix(v.number)));
    }

    #[test]
    fn the_changelog_reads_as_versions_with_grouped_entries() {
        let newest = &NEWS[0];
        assert_eq!(newest.number, crate::update::CURRENT, "CHANGELOG.md's newest version is not this build's");
        assert!(!newest.summary.is_empty());
        for v in NEWS.iter() {
            // (A hotfix's entry is its summary alone.)
            assert!(!v.groups.is_empty() || hotfix(v.number), "{} has no changes", v.number);
            for (group, items) in &v.groups {
                assert!(["New", "Improved", "Changed", "Fixed"].contains(group), "{}: unknown group {group}", v.number);
                assert!(items.iter().all(|(name, about)| !name.is_empty() && !about.is_empty()), "{}: an entry lacks its name or sentence", v.number);
            }
        }
    }
}
