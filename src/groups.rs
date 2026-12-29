//! Which channels go in which figure, and which processes are drawn together.
//!
//! Read from YAML (`bins:` and `processes: merge:`) or TOML (`[[group]]` / `[[merge]]`, or
//! `[[bins]]` / `[[processes.merge]]`). A channel is in a group if it matches an include pattern in full (`*` and `?`
//! wildcards, everything else literal) and no exclude pattern matches anywhere in it; a process goes to the first
//! merge rule (in file order) whose include matches it and whose excludes do not, with `fnmatch` rules
//! (`*`, `?`, `[...]`).

use std::collections::BTreeMap;
use std::path::Path;

use crate::files;

/// A named set of include / exclude patterns.
#[derive(Debug, Clone, PartialEq)]
pub struct Pattern {
    pub name: String,
    pub include: Vec<String>,
    pub exclude: Vec<String>,
}

/// Channel groups (one figure each) and process merge rules.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Groups {
    pub groups: Vec<Pattern>,
    pub merges: Vec<Pattern>,
}

impl Pattern {
    /// Whether a channel belongs to this group.
    pub fn has_channel(&self, channel: &str) -> bool {
        let is_excluded = |part: &String| wildcard(&format!("*{part}*"), channel);
        self.include.iter().any(|p| wildcard(p, channel)) && !self.exclude.iter().any(is_excluded)
    }

    /// Whether a process is taken by this merge rule.
    pub fn takes_process(&self, process: &str) -> bool {
        let matches = |pattern: &String| fnmatch(pattern, process);
        self.include.iter().any(matches) && !self.exclude.iter().any(matches)
    }
}

/// Merges processes according to `rules` in order. Each rule consumes all remaining processes it
/// matches and passes them to `merge` under `rule.name` (overwriting any earlier entry with that
/// name). Unmatched processes are preserved as-is.
pub(crate) fn merge_processes<T>(
    mut processes: BTreeMap<String, T>,
    rules: &[Pattern],
    merge: impl Fn(&str, Vec<T>) -> T,
) -> BTreeMap<String, T> {
    let mut merged = BTreeMap::new();
    for rule in rules {
        let takes = |(name, _): &(String, T)| rule.takes_process(name);
        let (taken, left): (Vec<_>, Vec<_>) = processes.into_iter().partition(takes);
        processes = left.into_iter().collect();
        if !taken.is_empty() {
            let taken = taken.into_iter().map(|(_, process)| process).collect();
            merged.insert(rule.name.clone(), merge(&rule.name, taken));
        }
    }
    merged.extend(processes);
    merged
}

/// Full match with `*` (any run) and `?` (any one character); everything else literal.
pub fn wildcard(pattern: &str, s: &str) -> bool {
    glob(pattern, s, |pattern, c| {
        (pattern[0] == '?' || pattern[0] == c).then_some(1)
    })
}

/// POSIX `fnmatch(pattern, s, 0)`: `*`, `?`, bracket classes `[...]` (with `!` or `^` negation and ranges) and
/// backslash escapes.
pub fn fnmatch(pattern: &str, s: &str) -> bool {
    glob(pattern, s, |pattern, c| match *pattern {
        ['?', ..] => Some(1),
        ['[', ref class @ ..] => match in_class(class, c) {
            Some((matches, length)) => matches.then_some(1 + length),
            None => (c == '[').then_some(1),
        },
        ['\\', escaped, ..] => (c == escaped).then_some(2),
        [literal, ..] => (c == literal).then_some(1),
        [] => None,
    })
}

/// Matches all of `s` against `pattern`, where `*` matches any sequence of characters and
/// `match_one` returns how many chars of the non-empty remaining pattern match one char of `s`.
fn glob(pattern: &str, s: &str, match_one: impl Fn(&[char], char) -> Option<usize>) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let s: Vec<char> = s.chars().collect();
    let (mut at, mut i) = (0, 0);
    // Position right after the last `*` in `pattern`, and the corresponding index in `s`.
    let mut star = None;
    while i < s.len() {
        let rest = &pattern[at..];
        if rest.first() == Some(&'*') {
            at += 1;
            star = Some((at, i));
        } else if let Some(length) = rest.first().and_then(|_| match_one(rest, s[i])) {
            at += length;
            i += 1;
        } else if let Some((behind, tried)) = star {
            star = Some((behind, tried + 1));
            (at, i) = (behind, tried + 1);
        } else {
            return false;
        }
    }
    pattern[at..].iter().all(|&c| c == '*')
}

/// Matches `c` against a bracket class starting after `[`, returning `(matched, consumed_len)`
/// including the closing `]`, or `None` if the bracket class is unclosed.
fn in_class(class: &[char], c: char) -> Option<(bool, usize)> {
    let negate = matches!(class.first(), Some('!' | '^'));
    let start = usize::from(negate);
    let (mut i, mut matches) = (start, false);
    // A leading `]` is treated as a literal member of the class rather than its terminator.
    while let Some(&low) = class.get(i) {
        if low == ']' && i > start {
            return Some((matches != negate, i + 1));
        }
        let (high, length) = match class[i + 1..] {
            ['-', high, ..] if high != ']' => (high, 3),
            _ => (low, 1),
        };
        matches |= (low..=high).contains(&c);
        i += length;
    }
    None
}

impl Groups {
    /// Read an FDpattern YAML (`.yaml`, `.yml`) or the TOML equivalent (`.toml`).
    pub fn load(path: &Path) -> Result<Groups, String> {
        let groups = files::read(path, |text| match files::extension(path).as_str() {
            "yaml" | "yml" => from_yaml(text),
            "toml" => from_toml(text),
            _ => Err("expected an FDpattern .yaml or a .toml".into()),
        })?;
        if groups.groups.is_empty() {
            let nothing =
                "no channel groups (YAML `bins:` entries, or TOML [[group]] / [[bins]] tables)";
            return Err(files::in_file(path, nothing));
        }
        Ok(groups)
    }

    /// The groups with at least one of `channels`, each with its channels in `channels` order.
    pub fn assign<'a>(&'a self, channels: &[String]) -> Vec<(&'a Pattern, Vec<String>)> {
        let with_channels = |group: &'a Pattern| {
            let own = channels.iter().filter(|c| group.has_channel(c)).cloned();
            (group, own.collect::<Vec<_>>())
        };
        let mut assigned: Vec<_> = self.groups.iter().map(with_channels).collect();
        assigned.retain(|(_, channels)| !channels.is_empty());
        assigned
    }

    /// The groups and merges as TOML (`[[group]]` and `[[merge]]` tables), e.g. to turn an FDpattern YAML into
    /// a file to edit.
    pub fn to_toml(&self) -> String {
        let quote = |s: &String| format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""));
        let list = |items: &[String]| items.iter().map(quote).collect::<Vec<_>>().join(", ");
        let mut out = String::new();
        for (table, items) in [("group", &self.groups), ("merge", &self.merges)] {
            for item in items {
                let (name, include) = (quote(&item.name), list(&item.include));
                out += &format!("[[{table}]]\nname = {name}\ninclude = [{include}]\n");
                if !item.exclude.is_empty() {
                    out += &format!("exclude = [{}]\n", list(&item.exclude));
                }
                out.push('\n');
            }
        }
        out
    }
}

fn from_yaml(text: &str) -> Result<Groups, String> {
    use yaml_rust2::{Yaml, YamlLoader};
    let docs = YamlLoader::load_from_str(text).map_err(|e| format!("not valid YAML: {e}"))?;
    let doc = docs.first().ok_or("empty YAML")?;
    // one string, or a list of them
    let strings = |value: &Yaml| -> Vec<String> {
        let items = value
            .as_vec()
            .map_or(std::slice::from_ref(value), Vec::as_slice);
        let items = items.iter().filter_map(Yaml::as_str);
        items.map(String::from).collect()
    };
    let patterns = |list: &Yaml, what: &str| -> Result<Vec<Pattern>, String> {
        let items = list.as_vec().into_iter().flatten().enumerate();
        let patterns = items.map(|(i, item)| {
            let name = item["name"].as_str();
            Ok(Pattern {
                name: name
                    .ok_or_else(|| format!("{what} entry {} has no name", i + 1))?
                    .into(),
                include: match &item["include"] {
                    Yaml::BadValue => vec!["*".into()],
                    given => strings(given),
                },
                exclude: strings(&item["exclude"]),
            })
        });
        patterns.collect()
    };
    Ok(Groups {
        groups: patterns(&doc["bins"], "bins")?,
        merges: patterns(&doc["processes"]["merge"], "processes.merge")?,
    })
}

fn from_toml(text: &str) -> Result<Groups, String> {
    use toml::Value;
    let doc: Value = text.parse().map_err(|e| format!("not valid TOML: {e}"))?;
    // one string, or a list of them
    let strings = |value: Option<&Value>| -> Vec<String> {
        let items = match value {
            Some(Value::Array(items)) => items.as_slice(),
            Some(one) => std::slice::from_ref(one),
            None => &[],
        };
        let items = items.iter().filter_map(Value::as_str);
        items.map(String::from).collect()
    };
    // `names` and `includes` list the candidate keys for the rule name and pattern list.
    let patterns = |list: Option<&Value>, what: &str, names: &[&str], includes: &[&str]| {
        let items = list.and_then(Value::as_array).into_iter().flatten();
        let patterns = items.enumerate().map(|(i, item)| {
            let name = names.iter().find_map(|key| item.get(key)?.as_str());
            let mut includes = includes.iter().map(|key| strings(item.get(key)));
            Ok(Pattern {
                name: name
                    .ok_or_else(|| format!("[[{what}]] number {} has no name", i + 1))?
                    .into(),
                include: includes
                    .find(|include| !include.is_empty())
                    .unwrap_or_else(|| vec!["*".into()]),
                exclude: strings(item.get("exclude")),
            })
        });
        patterns.collect::<Result<Vec<_>, String>>()
    };
    let mut groups = patterns(doc.get("group"), "group", &["name"], &["include", "bins"])?;
    groups.extend(patterns(doc.get("bins"), "bins", &["name"], &["include"])?);
    let (names, includes) = (["name", "label"], ["include", "processes"]);
    let mut merges = patterns(doc.get("merge"), "merge", &names, &includes)?;
    let merge = doc
        .get("processes")
        .and_then(|processes| processes.get("merge"));
    merges.extend(patterns(merge, "processes.merge", &["name"], &["include"])?);
    Ok(Groups { groups, merges })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn framework_matching() {
        let g = Pattern {
            name: "g".into(),
            include: vec!["*Run2*2L_Bronze_0J_P250_R7_*".into()],
            exclude: vec!["Btag".into()],
        };
        assert!(g.has_channel("Bin_Run2_2L_Bronze_0J_P250_R7_Mlt25_OS_ee"));
        assert!(!g.has_channel("Bin_Run2_2L_Bronze_0J_P250_R75_Mlt25_OS_ee"));
        assert!(!g.has_channel("Bin_Run2_2L_Bronze_0J_P250_R7_Btag"));
        let m = Pattern {
            name: "boson_Run2".into(),
            include: vec!["boson*Run2*".into()],
            exclude: vec!["*FAKE*".into()],
        };
        assert!(m.takes_process("boson_Run2") && !m.takes_process("boson_Run2_FAKES_LFElec"));
        assert!(fnmatch("*Run2*FAKES_[HL]FMuon", "top_Run2_FAKES_LFMuon"));
    }

    #[test]
    fn yaml_and_toml_agree() {
        let yaml = "bins:\n  - name: \"A\"\n    include:\n        - \"*R7_*\"\n    exclude:\n        - \"*Btag*\"\n  - name: \"B\"\n    include:\n        \"*Btag\"\nprocesses:\n  merge:\n    - name: \"top\"\n      include:\n        - \"top*\"\n";
        let toml = "[[group]]\nname = \"A\"\ninclude = [\"*R7_*\"]\nexclude = [\"*Btag*\"]\n[[group]]\nname = \"B\"\ninclude = \"*Btag\"\n[[merge]]\nname = \"top\"\ninclude = [\"top*\"]\n";
        assert_eq!(from_yaml(yaml).unwrap(), from_toml(toml).unwrap());
        let g = from_yaml(yaml).unwrap();
        assert_eq!(from_toml(&g.to_toml()).unwrap(), g);
    }
}
