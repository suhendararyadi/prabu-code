//! The package index: parsing it, and working out what an install or a removal involves.

use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, HashSet};

use super::InstalledPackage;

/// Everything else stands on these, so they can never be removed.
pub const PROTECTED: &[&str] = &["bash", "ca-certificates", "coreutils", "dash", "termux-exec"];

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PackageRecord {
    pub package: String,
    pub version: String,
    /// Each entry lists the packages that can satisfy it, the preferred one first.
    pub depends: Vec<Vec<String>>,
    /// Packages that can't be installed next to this one, whatever their version.
    #[serde(default)]
    pub conflicts: Vec<String>,
    #[serde(default)]
    pub replaces: Vec<String>,
    pub filename: String,
    pub sha256: String,
    /// Download size in bytes.
    pub size: u64,
    /// Size on disk in bytes.
    #[serde(default)]
    pub installed_size: u64,
    pub description: String,
    #[serde(default)]
    pub repo_base: Option<String>,
}

pub type Index = HashMap<String, PackageRecord>;

/// Parses a Termux/Debian `Packages` index text into structured records.
pub fn parse_packages_index(text: &str) -> Vec<PackageRecord> {
    text.split("\n\n").filter_map(parse_stanza).collect()
}

fn parse_stanza(stanza: &str) -> Option<PackageRecord> {
    let mut rec = PackageRecord::default();
    let mut current_key = "";
    for line in stanza.trim().lines() {
        if line.starts_with([' ', '\t']) {
            let more = line.trim();
            if current_key == "Description" && more != "." && rec.description.len() < 400 {
                if !rec.description.is_empty() {
                    rec.description.push(' ');
                }
                rec.description.push_str(more);
            }
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        current_key = key.trim();
        let value = value.trim();
        match current_key {
            "Package" => rec.package = value.to_string(),
            "Version" => rec.version = value.to_string(),
            "Depends" | "Pre-Depends" => rec.depends.extend(parse_dependencies(value)),
            "Conflicts" => rec.conflicts = parse_unversioned(value),
            "Replaces" => rec.replaces = parse_unversioned(value),
            "Filename" => rec.filename = value.to_string(),
            "SHA256" => rec.sha256 = value.to_ascii_lowercase(),
            "Size" => rec.size = value.parse().unwrap_or(0),
            "Installed-Size" => rec.installed_size = value.parse::<u64>().unwrap_or(0) * 1024,
            "Description" => rec.description = value.to_string(),
            _ => {}
        }
    }
    (!rec.package.is_empty() && !rec.filename.is_empty()).then_some(rec)
}

/// `libc++ (>= 26), nodejs | nodejs-lts` -> `[[libc++], [nodejs, nodejs-lts]]`
fn parse_dependencies(raw: &str) -> Vec<Vec<String>> {
    raw.split(',')
        .map(|item| item.split('|').filter_map(package_name).collect::<Vec<_>>())
        .filter(|alternatives| !alternatives.is_empty())
        .collect()
}

/// Names without a version constraint. `foo (<< 2)` only concerns old builds of foo,
/// which a rolling repository no longer offers.
fn parse_unversioned(raw: &str) -> Vec<String> {
    raw.split(',')
        .filter(|item| !item.contains('('))
        .filter_map(package_name)
        .collect()
}

fn package_name(raw: &str) -> Option<String> {
    let name = raw.split_whitespace().next()?.split(['(', ':']).next()?;
    (!name.is_empty()).then(|| name.to_string())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallMode {
    /// Install what is missing and leave everything that is there alone.
    Missing,
    /// Also bring the requested packages, and what they need, up to date.
    Latest,
    /// Like `Latest`, and write the requested packages again even when they are current.
    Reinstall,
}

#[derive(Debug, Default)]
pub struct InstallPlan {
    /// In the order to install them: dependencies first.
    pub packages: Vec<PackageRecord>,
    /// Installed packages that one of the new ones takes the place of.
    pub replaced: Vec<String>,
}

impl InstallPlan {
    pub fn download_bytes(&self) -> u64 {
        self.packages.iter().map(|p| p.size).sum()
    }

    pub fn disk_bytes(&self) -> u64 {
        self.packages.iter().map(|p| p.installed_size).sum()
    }
}

struct Planner<'a> {
    index: &'a Index,
    installed: &'a HashMap<String, String>,
    requested: HashSet<&'a str>,
    mode: InstallMode,
    seen: HashSet<String>,
    order: Vec<PackageRecord>,
}

impl Planner<'_> {
    fn outdated(&self, rec: &PackageRecord) -> bool {
        self.installed.get(&rec.package).is_some_and(|v| *v != rec.version)
    }

    fn add_requested(&mut self, name: &str) -> Result<()> {
        if self.mode == InstallMode::Missing && self.installed.contains_key(name) {
            return Ok(());
        }
        if !self.index.contains_key(name) {
            return Err(anyhow!("There is no package named `{name}`."));
        }
        self.add(name);
        Ok(())
    }

    fn add(&mut self, name: &str) {
        let index = self.index;
        // The set also ends dependency cycles.
        let Some(rec) = index.get(name).filter(|_| self.seen.insert(name.to_string())) else {
            return;
        };
        for alternatives in &rec.depends {
            if let Some(choice) = self.choose(alternatives) {
                self.add(&choice);
            }
        }
        let again = self.mode == InstallMode::Reinstall && self.requested.contains(name);
        if again || self.outdated(rec) || !self.installed.contains_key(name) {
            self.order.push(rec.clone());
        }
    }

    /// Picks the package for a dependency: one that is there or on its way, else the first known.
    fn choose(&self, alternatives: &[String]) -> Option<String> {
        alternatives
            .iter()
            .find(|a| {
                self.installed.contains_key(*a)
                    || self.requested.contains(a.as_str())
                    || self.seen.contains(*a)
            })
            .or_else(|| alternatives.iter().find(|a| self.index.contains_key(*a)))
            .cloned()
    }

    /// Packages are built against each other, so an old one that uses an updated
    /// library has to move along with it.
    fn add_outdated_dependents(&mut self) {
        loop {
            let updated: HashSet<&str> = self
                .order
                .iter()
                .map(|r| r.package.as_str())
                .filter(|name| self.installed.contains_key(*name))
                .collect();
            let mut next: Vec<String> = self
                .installed
                .keys()
                .filter(|name| !self.seen.contains(*name))
                .filter_map(|name| self.index.get(name))
                .filter(|rec| self.outdated(rec))
                .filter(|rec| rec.depends.iter().flatten().any(|d| updated.contains(d.as_str())))
                .map(|rec| rec.package.clone())
                .collect();
            if next.is_empty() {
                return;
            }
            next.sort();
            for name in next {
                self.add(&name);
            }
        }
    }
}

pub fn plan_install(
    index: &Index,
    requested: &[String],
    installed: &HashMap<String, String>,
    mode: InstallMode,
) -> Result<InstallPlan> {
    let mut planner = Planner {
        index,
        installed,
        requested: requested.iter().map(String::as_str).collect(),
        mode,
        seen: HashSet::new(),
        order: Vec::new(),
    };
    for name in requested {
        planner.add_requested(name)?;
    }
    planner.add_outdated_dependents();
    let packages = planner.order;
    let replaced = resolve_conflicts(index, &packages, installed)?;
    Ok(InstallPlan { packages, replaced })
}

/// Returns the installed packages to drop, or an error when two packages can't be combined.
fn resolve_conflicts(
    index: &Index,
    packages: &[PackageRecord],
    installed: &HashMap<String, String>,
) -> Result<Vec<String>> {
    let planned: HashSet<&str> = packages.iter().map(|p| p.package.as_str()).collect();
    let mut replaced = BTreeSet::new();
    for rec in packages {
        for other in rec.conflicts.iter().filter(|c| **c != rec.package) {
            if planned.contains(other.as_str()) {
                return Err(anyhow!("{} and {other} can't be installed together.", rec.package));
            }
            if !installed.contains_key(other) {
                continue;
            }
            if !rec.replaces.contains(other) {
                return Err(conflict_error(&rec.package, other));
            }
            replaced.insert(other.clone());
        }
        let blocker = installed.keys().find(|name| {
            !planned.contains(name.as_str())
                && !replaced.contains(*name)
                && index.get(*name).is_some_and(|r| r.conflicts.contains(&rec.package))
        });
        if let Some(blocker) = blocker {
            return Err(conflict_error(&rec.package, blocker));
        }
    }
    Ok(replaced.into_iter().collect())
}

fn conflict_error(wanted: &str, installed: &str) -> anyhow::Error {
    anyhow!("{wanted} can't be installed next to {installed}. Remove {installed} first.")
}

/// Works out which packages go when `names` are removed: those, plus the packages that
/// were only installed because of them. `held` maps packages still in use to their user.
pub fn plan_removal(
    index: &Index,
    installed: &[InstalledPackage],
    names: &[String],
    held: &HashMap<String, String>,
) -> Result<Vec<String>> {
    let present: HashSet<&str> = installed.iter().map(|p| p.package.as_str()).collect();
    for name in names {
        if !present.contains(name.as_str()) {
            return Err(anyhow!("{name} is not installed."));
        }
        if PROTECTED.contains(&name.as_str()) {
            return Err(anyhow!("{name} is part of the base system and can't be removed."));
        }
        if let Some(user) = held.get(name) {
            return Err(anyhow!("{name} is used by {user}."));
        }
    }

    let removing: HashSet<&str> = names.iter().map(String::as_str).collect();
    let roots = installed
        .iter()
        .filter(|p| !p.auto && !removing.contains(p.package.as_str()))
        .map(|p| p.package.as_str())
        .chain(PROTECTED.iter().copied())
        .chain(held.keys().map(String::as_str));

    let mut needed_by: HashMap<&str, &str> = HashMap::new();
    let mut queue: Vec<(&str, &str)> = roots.map(|name| (name, name)).collect();
    while let Some((name, root)) = queue.pop() {
        if !present.contains(name) || needed_by.contains_key(name) {
            continue;
        }
        needed_by.insert(name, root);
        queue.extend(installed_dependencies(index, &present, name).map(|dep| (dep, root)));
    }
    if let Some((name, root)) = names.iter().find_map(|n| needed_by.get_key_value(n.as_str())) {
        return Err(anyhow!("{name} is needed by {root}. Remove {root} first."));
    }

    let mut gone = BTreeSet::new();
    let mut queue: Vec<&str> = removing.into_iter().collect();
    while let Some(name) = queue.pop() {
        if !needed_by.contains_key(name) && gone.insert(name.to_string()) {
            queue.extend(installed_dependencies(index, &present, name));
        }
    }
    // A leftover without a file list can't be cleaned up, so it stays registered.
    Ok(gone.into_iter().collect())
}

fn installed_dependencies<'a>(
    index: &'a Index,
    present: &'a HashSet<&str>,
    name: &str,
) -> impl Iterator<Item = &'a str> {
    index
        .get(name)
        .into_iter()
        .flat_map(|rec| rec.depends.iter().flatten())
        .map(String::as_str)
        .filter(|dep| present.contains(dep))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PACKAGES: &str = "\
Package: ripgrep
Version: 14.1.0
Depends: libc++ (>= 26), pcre2 | regex
Filename: pool/ripgrep.deb
Size: 123456
Installed-Size: 5000
SHA256: ABCDEF
Description: Fast line-oriented search tool
 written in Rust.

Package: libc++
Version: 27c
Filename: pool/libcxx.deb
Size: 1000
Description: C++ Standard Library

Package: pcre2
Version: 10.44
Depends: cyclic-pkg
Filename: pool/pcre2.deb
Size: 111

Package: cyclic-pkg
Version: 1.0
Depends: pcre2
Filename: pool/cyclic.deb

Package: nodejs
Version: 25
Depends: libc++
Conflicts: nodejs-lts
Filename: pool/nodejs.deb

Package: nodejs-lts
Version: 24
Depends: libc++
Conflicts: nodejs, old-node (<< 3)
Filename: pool/nodejs-lts.deb

Package: npm
Version: 12
Depends: nodejs | nodejs-lts
Filename: pool/npm.deb

Package: newtool
Version: 2
Conflicts: oldtool
Replaces: oldtool
Filename: pool/newtool.deb
";

    fn index() -> Index {
        parse_packages_index(PACKAGES)
            .into_iter()
            .map(|r| (r.package.clone(), r))
            .collect()
    }

    fn have(items: &[(&str, &str)]) -> HashMap<String, String> {
        items.iter().map(|(n, v)| (n.to_string(), v.to_string())).collect()
    }

    fn plan(names: &[&str], installed: &[(&str, &str)], mode: InstallMode) -> Result<Vec<String>> {
        let names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
        let plan = plan_install(&index(), &names, &have(installed), mode)?;
        Ok(plan.packages.into_iter().map(|p| p.package).collect())
    }

    fn package(name: &str, auto: bool) -> InstalledPackage {
        InstalledPackage {
            package: name.into(),
            version: "1".into(),
            files_count: 1,
            installed_at: "0".into(),
            auto,
        }
    }

    fn removal(installed: &[(&str, bool)], names: &[&str]) -> Result<Vec<String>> {
        let installed: Vec<_> = installed.iter().map(|(n, auto)| package(n, *auto)).collect();
        let names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
        plan_removal(&index(), &installed, &names, &HashMap::new())
    }

    #[test]
    fn reads_package_stanzas() {
        let index = index();
        let rg = &index["ripgrep"];
        assert_eq!(rg.depends, vec![vec!["libc++"], vec!["pcre2", "regex"]]);
        assert_eq!(rg.description, "Fast line-oriented search tool written in Rust.");
        assert_eq!(rg.sha256, "abcdef");
        assert_eq!((rg.size, rg.installed_size), (123_456, 5_120_000));
        assert_eq!(index["nodejs-lts"].conflicts, vec!["nodejs"]);
    }

    #[test]
    fn installs_dependencies_first_and_survives_cycles() {
        let order = plan(&["ripgrep"], &[], InstallMode::Latest).unwrap();
        assert_eq!(order, ["libc++", "cyclic-pkg", "pcre2", "ripgrep"]);
        assert!(plan(&["nope"], &[], InstallMode::Latest).is_err());
    }

    #[test]
    fn an_alternative_that_is_wanted_or_there_wins() {
        let order = plan(&["nodejs-lts", "npm"], &[], InstallMode::Latest).unwrap();
        assert_eq!(order, ["libc++", "nodejs-lts", "npm"]);
        let current = [("nodejs-lts", "24"), ("libc++", "27c")];
        assert_eq!(plan(&["npm"], &current, InstallMode::Latest).unwrap(), ["npm"]);
        assert_eq!(plan(&["npm"], &[], InstallMode::Latest).unwrap(), ["libc++", "nodejs", "npm"]);
    }

    #[test]
    fn the_mode_decides_what_happens_to_installed_packages() {
        let old = [("nodejs-lts", "23"), ("libc++", "27c")];
        assert!(plan(&["nodejs-lts"], &old, InstallMode::Missing).unwrap().is_empty());
        assert_eq!(plan(&["nodejs-lts"], &old, InstallMode::Latest).unwrap(), ["nodejs-lts"]);
        let current = [("nodejs-lts", "24"), ("libc++", "27c")];
        assert!(plan(&["nodejs-lts"], &current, InstallMode::Latest).unwrap().is_empty());
        assert_eq!(plan(&["nodejs-lts"], &current, InstallMode::Reinstall).unwrap(), ["nodejs-lts"]);
    }

    #[test]
    fn updating_a_library_takes_its_old_users_along() {
        let installed = [("libc++", "26"), ("nodejs-lts", "23"), ("pcre2", "9")];
        let order = plan(&["ripgrep"], &installed, InstallMode::Missing).unwrap();
        assert_eq!(order, ["libc++", "cyclic-pkg", "pcre2", "ripgrep", "nodejs-lts"]);
    }

    #[test]
    fn conflicts_are_refused_unless_the_new_package_replaces_the_old_one() {
        let lts = [("nodejs-lts", "24"), ("libc++", "27c")];
        let err = plan(&["nodejs"], &lts, InstallMode::Latest).unwrap_err().to_string();
        assert!(err.contains("Remove nodejs-lts first"), "{err}");
        assert!(plan(&["nodejs", "nodejs-lts"], &[], InstallMode::Latest).is_err());

        let plan = plan_install(
            &index(),
            &["newtool".into()],
            &have(&[("oldtool", "1")]),
            InstallMode::Latest,
        )
        .unwrap();
        assert_eq!(plan.replaced, ["oldtool"]);
    }

    #[test]
    fn removal_takes_leftovers_but_nothing_still_in_use() {
        let installed = [("nodejs-lts", false), ("npm", false), ("libc++", true)];
        assert_eq!(
            removal(&installed, &["nodejs-lts", "npm"]).unwrap(),
            ["libc++", "nodejs-lts", "npm"]
        );
        let err = removal(&installed, &["nodejs-lts"]).unwrap_err().to_string();
        assert!(err.contains("needed by npm"), "{err}");

        let shared = [("nodejs-lts", false), ("ripgrep", false), ("libc++", true)];
        assert_eq!(removal(&shared, &["nodejs-lts"]).unwrap(), ["nodejs-lts"]);
        let chosen = [("nodejs-lts", false), ("libc++", false)];
        assert_eq!(removal(&chosen, &["nodejs-lts"]).unwrap(), ["nodejs-lts"]);
    }

    #[test]
    fn protected_and_held_packages_stay() {
        assert!(removal(&[("bash", false)], &["bash"]).is_err());
        let held = HashMap::from([("nodejs-lts".to_string(), "Qwen Code".to_string())]);
        let installed = [package("nodejs-lts", false)];
        let err = plan_removal(&index(), &installed, &["nodejs-lts".into()], &held).unwrap_err();
        assert!(err.to_string().contains("Qwen Code"));
    }
}
