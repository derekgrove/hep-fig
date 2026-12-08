//! Which channels go in which figure, and which processes are drawn together.
//!
//! Read from YAML (`bins:` and `processes: merge:`) or TOML (`[[group]]` / `[[merge]]`, or
//! `[[bins]]` / `[[processes.merge]]`). A channel is in a group if it matches an include pattern in full (`*` and `?`
//! wildcards, everything else literal) and no exclude pattern matches anywhere in it; a process goes to the first
//! merge rule (in file order) whose include matches it and whose excludes do not, with `fnmatch` rules
//! (`*`, `?`, `[...]`).

use std::path::Path;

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
        self.include.iter().any(|p| wildcard(p, channel))
            && !self
                .exclude
                .iter()
                .any(|p| wildcard(&format!("*{p}*"), channel))
    }

    /// Whether a process is taken by this merge rule.
    pub fn takes_process(&self, process: &str) -> bool {
        self.include.iter().any(|p| fnmatch(p, process))
            && !self.exclude.iter().any(|p| fnmatch(p, process))
    }
}

/// Full match with `*` (any run) and `?` (any one character); everything else literal.
pub fn wildcard(pattern: &str, s: &str) -> bool {
    let (p, s): (Vec<char>, Vec<char>) = (pattern.chars().collect(), s.chars().collect());
    let (mut pi, mut si, mut star, mut mark) = (0, 0, None, 0);
    while si < s.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == s[si]) {
            pi += 1;
            si += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = si;
            pi += 1;
        } else if let Some(st) = star {
            pi = st + 1;
            mark += 1;
            si = mark;
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|&c| c == '*')
}

/// POSIX `fnmatch(pattern, s, 0)`: `*`, `?`, bracket classes `[...]` (with `!` or `^` negation and ranges) and
/// backslash escapes.
pub fn fnmatch(pattern: &str, s: &str) -> bool {
    fn class(p: &[char], c: char) -> Option<(bool, usize)> {
        // p starts after '['; returns (matched, length consumed including ']')
        let mut i = 0;
        let negate = matches!(p.first(), Some('!') | Some('^'));
        if negate {
            i += 1;
        }
        let mut matched = false;
        let mut first = true;
        while i < p.len() {
            if p[i] == ']' && !first {
                return Some((matched != negate, i + 1));
            }
            first = false;
            let lo = p[i];
            if i + 2 < p.len() && p[i + 1] == '-' && p[i + 2] != ']' {
                if lo <= c && c <= p[i + 2] {
                    matched = true;
                }
                i += 3;
            } else {
                if lo == c {
                    matched = true;
                }
                i += 1;
            }
        }
        None
    }
    fn go(p: &[char], s: &[char]) -> bool {
        match p.first() {
            None => s.is_empty(),
            Some('*') => (0..=s.len()).any(|k| go(&p[1..], &s[k..])),
            Some('?') => !s.is_empty() && go(&p[1..], &s[1..]),
            Some('[') => match (s.first(), class(&p[1..], *s.first().unwrap_or(&'\0'))) {
                (Some(_), Some((true, n))) => go(&p[1 + n..], &s[1..]),
                (Some(_), Some((false, _))) => false,
                (_, None) => !s.is_empty() && s[0] == '[' && go(&p[1..], &s[1..]),
                (None, _) => false,
            },
            Some('\\') if p.len() > 1 => !s.is_empty() && s[0] == p[1] && go(&p[2..], &s[1..]),
            Some(&c) => !s.is_empty() && s[0] == c && go(&p[1..], &s[1..]),
        }
    }
    let (p, s): (Vec<char>, Vec<char>) = (pattern.chars().collect(), s.chars().collect());
    go(&p, &s)
}

impl Groups {
    /// Read an FDpattern YAML (`.yaml`, `.yml`) or the TOML equivalent (`.toml`).
    pub fn load(path: &Path) -> Result<Groups, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let g = match ext.as_str() {
            "yaml" | "yml" => from_yaml(&text),
            "toml" => from_toml(&text),
            _ => Err("expected an FDpattern .yaml or a .toml".to_string()),
        }
        .map_err(|e| format!("{}: {e}", path.display()))?;
        if g.groups.is_empty() {
            return Err(format!(
                "{}: no channel groups (YAML `bins:` entries, or TOML [[group]] / [[bins]] tables)",
                path.display()
            ));
        }
        Ok(g)
    }

    /// The groups with at least one of `channels`, each with its channels in `channels` order.
    pub fn assign<'a>(&'a self, channels: &[String]) -> Vec<(&'a Pattern, Vec<String>)> {
        self.groups
            .iter()
            .map(|g| {
                (
                    g,
                    channels
                        .iter()
                        .filter(|c| g.has_channel(c))
                        .cloned()
                        .collect::<Vec<_>>(),
                )
            })
            .filter(|(_, c)| !c.is_empty())
            .collect()
    }
}

impl Groups {
    /// The groups and merges as TOML (`[[group]]` and `[[merge]]` tables), e.g. to turn an FDpattern YAML into
    /// a file to edit.
    pub fn to_toml(&self) -> String {
        let q = |s: &str| format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""));
        let list = |v: &[String]| {
            format!(
                "[{}]",
                v.iter().map(|s| q(s)).collect::<Vec<_>>().join(", ")
            )
        };
        let mut out = String::new();
        for (table, items) in [("group", &self.groups), ("merge", &self.merges)] {
            for p in items.iter() {
                out.push_str(&format!(
                    "[[{table}]]\nname = {}\ninclude = {}\n",
                    q(&p.name),
                    list(&p.include)
                ));
                if !p.exclude.is_empty() {
                    out.push_str(&format!("exclude = {}\n", list(&p.exclude)));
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
    let list = |y: &Yaml| -> Vec<String> {
        match y {
            Yaml::String(s) => vec![s.clone()],
            Yaml::Array(a) => a
                .iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect(),
            _ => vec![],
        }
    };
    let patterns = |y: &Yaml, what: &str| -> Result<Vec<Pattern>, String> {
        let Some(items) = y.as_vec() else {
            return Ok(vec![]);
        };
        items
            .iter()
            .enumerate()
            .map(|(i, it)| {
                let name = it["name"]
                    .as_str()
                    .ok_or(format!("{what} entry {} has no name", i + 1))?;
                let include = if it["include"].is_badvalue() {
                    vec!["*".into()]
                } else {
                    list(&it["include"])
                };
                Ok(Pattern {
                    name: name.into(),
                    include,
                    exclude: list(&it["exclude"]),
                })
            })
            .collect()
    };
    Ok(Groups {
        groups: patterns(&doc["bins"], "bins")?,
        merges: patterns(&doc["processes"]["merge"], "processes.merge")?,
    })
}

fn from_toml(text: &str) -> Result<Groups, String> {
    let v: toml::Value = text.parse().map_err(|e| format!("not valid TOML: {e}"))?;
    let list = |v: Option<&toml::Value>| -> Vec<String> {
        match v {
            Some(toml::Value::String(s)) => vec![s.clone()],
            Some(toml::Value::Array(a)) => a
                .iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect(),
            _ => vec![],
        }
    };
    let patterns = |v: Option<&toml::Value>,
                    names: &[&str],
                    includes: &[&str],
                    what: &str|
     -> Result<Vec<Pattern>, String> {
        let Some(items) = v.and_then(|v| v.as_array()) else {
            return Ok(vec![]);
        };
        items
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let name = names
                    .iter()
                    .find_map(|n| t.get(*n).and_then(|x| x.as_str()))
                    .ok_or(format!("[[{what}]] number {} has no name", i + 1))?;
                let include = includes
                    .iter()
                    .map(|k| list(t.get(*k)))
                    .find(|l| !l.is_empty())
                    .unwrap_or(vec!["*".into()]);
                Ok(Pattern {
                    name: name.into(),
                    include,
                    exclude: list(t.get("exclude")),
                })
            })
            .collect()
    };
    let mut groups = patterns(v.get("group"), &["name"], &["include", "bins"], "group")?;
    groups.extend(patterns(v.get("bins"), &["name"], &["include"], "bins")?);
    let mut merges = patterns(
        v.get("merge"),
        &["name", "label"],
        &["include", "processes"],
        "merge",
    )?;
    merges.extend(patterns(
        v.get("processes").and_then(|p| p.get("merge")),
        &["name"],
        &["include"],
        "processes.merge",
    )?);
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
