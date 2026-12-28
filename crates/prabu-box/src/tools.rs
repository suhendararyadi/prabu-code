//! Developer tools as the Settings page offers them: one name for the packages that belong
//! together, and what installing, updating or removing them would do.

use serde::Serialize;

use crate::pkg::{Index, InstallMode, InstalledPackage, PackageRecord, PkgManager};

struct ToolSpec {
    id: &'static str,
    name: &'static str,
    description: &'static str,
    /// The first one stands for the tool's version.
    packages: &'static [&'static str],
    command: &'static str,
}

const TOOLS: &[ToolSpec] = &[
    ToolSpec {
        id: "git",
        name: "Git",
        description: "Version control, with GitHub CLI and SSH. Needed for the Changes tab and to undo what an agent changed.",
        packages: &["git", "gh", "openssh"],
        command: "git",
    },
    ToolSpec {
        id: "node",
        name: "Node.js",
        description: "JavaScript runtime with npm, for web projects and several agents.",
        packages: &["nodejs-lts", "npm"],
        command: "node",
    },
    ToolSpec {
        id: "bun",
        name: "Bun",
        description: "Fast JavaScript runtime, package manager and bundler.",
        packages: &["bun"],
        command: "bun",
    },
    ToolSpec {
        id: "go",
        name: "Go",
        description: "Go compiler and tools, with the C compiler that cgo needs.",
        packages: &["golang"],
        command: "go",
    },
    ToolSpec {
        id: "python",
        name: "Python",
        description: "Python 3 with pip.",
        packages: &["python", "python-pip"],
        command: "python3",
    },
    ToolSpec {
        id: "rust",
        name: "Rust",
        description: "Rust compiler and Cargo.",
        packages: &["rust"],
        command: "cargo",
    },
    ToolSpec {
        id: "build",
        name: "C/C++ build tools",
        description: "Clang, make, CMake and pkg-config, for packages that compile native code.",
        packages: &["clang", "make", "cmake", "pkg-config"],
        command: "clang",
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolState {
    Missing,
    /// Some of its packages are there, some are not.
    Partial,
    Outdated,
    Installed,
}

#[derive(Debug, Clone, Serialize)]
pub struct ToolStatus {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub packages: &'static [&'static str],
    pub state: ToolState,
    pub version: Option<String>,
    pub latest: Option<String>,
    /// What an install or update would download, and need on disk.
    pub download_bytes: u64,
    pub disk_bytes: u64,
    /// Why it can't be installed, for example because of a conflicting package.
    pub problem: Option<String>,
    /// The packages of this tool that are installed.
    pub installed: Vec<&'static str>,
    /// Space that removing it frees, or why it has to stay.
    pub frees_bytes: u64,
    pub keep_reason: Option<String>,
    /// It is not installed here, but the user has set it up on their own.
    pub own_copy: Option<String>,
}

pub fn inspect_tools(manager: &PkgManager, index: &Index) -> Vec<ToolStatus> {
    let installed = manager.list_installed();
    TOOLS.iter().map(|tool| inspect(tool, manager, index, &installed)).collect()
}

fn inspect(
    tool: &'static ToolSpec,
    manager: &PkgManager,
    index: &Index,
    installed_packages: &[InstalledPackage],
) -> ToolStatus {
    let names: Vec<String> = tool.packages.iter().map(|p| p.to_string()).collect();
    let record = |name: &str| installed_packages.iter().find(|p| p.package == name);
    let mut installed: Vec<&str> =
        tool.packages.iter().copied().filter(|p| record(p).is_some()).collect();
    // Go brings clang along, for example. That doesn't make it a half installed toolchain.
    if installed.len() < tool.packages.len() && installed.iter().all(|p| record(p).is_some_and(|p| p.auto)) {
        installed.clear();
    }
    let (packages, problem) = match manager.plan(index, &names, InstallMode::Latest) {
        Ok(plan) => (plan.packages, None),
        // Without a package list nothing is known yet, which is not a problem with the tool.
        Err(_) if index.is_empty() => (Vec::new(), None),
        Err(e) => (Vec::new(), Some(e.to_string())),
    };
    let state = if installed.is_empty() {
        ToolState::Missing
    } else if installed.len() < tool.packages.len() {
        ToolState::Partial
    } else if packages.is_empty() {
        ToolState::Installed
    } else {
        ToolState::Outdated
    };

    let removal = if installed.is_empty() {
        Ok(Vec::new())
    } else {
        let present: Vec<String> = installed.iter().map(|p| p.to_string()).collect();
        manager.plan_removal(index, &present)
    };
    let (removed, keep_reason) = match removal {
        Ok(names) => (names, None),
        Err(e) => (Vec::new(), Some(e.to_string())),
    };

    let main = tool.packages[0];
    let own = manager.prefix.join("home/.local/bin").join(tool.command);
    ToolStatus {
        id: tool.id,
        name: tool.name,
        description: tool.description,
        packages: tool.packages,
        state,
        version: record(main).filter(|_| !installed.is_empty()).map(|p| short_version(&p.version)),
        latest: index.get(main).map(|r| short_version(&r.version)),
        download_bytes: packages.iter().map(|p| p.size).sum(),
        disk_bytes: disk_size(&packages),
        problem,
        installed,
        frees_bytes: removed.iter().filter_map(|n| index.get(n)).map(|r| r.installed_size).sum(),
        keep_reason,
        own_copy: (state == ToolState::Missing && own.exists())
            .then(|| own.to_string_lossy().into_owned()),
    }
}

fn disk_size(packages: &[PackageRecord]) -> u64 {
    packages.iter().map(|p| p.installed_size).sum()
}

/// `3:1.27.5-1` -> `1.27.5`
fn short_version(version: &str) -> String {
    let version = version.split_once(':').map_or(version, |(_, v)| v);
    version.split_once('-').map_or(version, |(v, _)| v).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_lose_their_packaging_parts() {
        assert_eq!(short_version("3:1.27.5"), "1.27.5");
        assert_eq!(short_version("24.24.0-1"), "24.24.0");
        assert_eq!(short_version("10.6p2-2"), "10.6p2");
    }

    #[test]
    fn tools_have_unique_ids_and_packages() {
        let mut ids: Vec<_> = TOOLS.iter().map(|t| t.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), TOOLS.len());
        assert!(TOOLS.iter().all(|t| !t.packages.is_empty()));
    }
}
