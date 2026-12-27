use crate::models::{FileEntry, GitFileStatus};
use anyhow::{anyhow, Context, Result};
use std::path::Path;
use std::process::Command;
use walkdir::WalkDir;

fn run_git(cwd: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new("git")
        .args(args)
        .current_dir(cwd)
        .output()
        .with_context(|| format!("failed to run git {:?} in {}", args, cwd.display()))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Err(anyhow!(
            "git {:?} failed (exit {:?}): {}{}",
            args,
            output.status.code(),
            stderr.trim(),
            if stdout.trim().is_empty() {
                String::new()
            } else {
                format!(" | {}", stdout.trim())
            }
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

pub fn git_available() -> bool {
    Command::new("git")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

pub fn is_git_repo(path: &Path) -> bool {
    run_git(path, &["rev-parse", "--is-inside-work-tree"])
        .map(|s| s.trim() == "true")
        .unwrap_or(false)
}

pub fn init_repo(path: &Path) -> Result<()> {
    std::fs::create_dir_all(path)?;
    run_git(path, &["init", "-b", "main"]).or_else(|_| run_git(path, &["init"]))?;
    Ok(())
}

pub fn current_branch(path: &Path) -> Result<String> {
    match run_git(path, &["rev-parse", "--abbrev-ref", "HEAD"]) {
        Ok(b) => {
            let t = b.trim();
            if t.is_empty() || t == "HEAD" {
                Ok("main".to_string())
            } else {
                Ok(t.to_string())
            }
        }
        Err(_) => Ok("main".to_string()),
    }
}

pub fn list_branches(repo_path: &Path) -> Result<Vec<String>> {
    let out = run_git(repo_path, &["branch", "--format=%(refname:short)"])?;
    Ok(out
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(ToOwned::to_owned)
        .collect())
}

pub fn create_worktree(
    repo_path: &Path,
    worktree_path: &Path,
    branch_name: &str,
    base_ref: Option<&str>,
) -> Result<()> {
    if let Some(parent) = worktree_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let wt_str = worktree_path
        .to_str()
        .ok_or_else(|| anyhow!("non-utf8 worktree path"))?;

    let branch_exists = run_git(repo_path, &["rev-parse", "--verify", branch_name]).is_ok();
    if branch_exists {
        run_git(repo_path, &["worktree", "add", wt_str, branch_name])?;
    } else if let Some(base) = base_ref.filter(|s| !s.is_empty()) {
        run_git(
            repo_path,
            &["worktree", "add", "-b", branch_name, wt_str, base],
        )?;
    } else {
        run_git(repo_path, &["worktree", "add", "-b", branch_name, wt_str])?;
    }
    Ok(())
}

pub fn remove_worktree(repo_path: &Path, worktree_path: &Path, force: bool) -> Result<()> {
    let wt_str = worktree_path
        .to_str()
        .ok_or_else(|| anyhow!("non-utf8 worktree path"))?;
    if force {
        run_git(repo_path, &["worktree", "remove", "--force", wt_str])?;
    } else {
        run_git(repo_path, &["worktree", "remove", wt_str])?;
    }
    Ok(())
}

pub fn status_files(worktree_path: &Path) -> Result<Vec<GitFileStatus>> {
    if !is_git_repo(worktree_path) {
        return Ok(Vec::new());
    }
    let out = run_git(worktree_path, &["status", "--porcelain=v1"])?;
    let mut items = Vec::new();
    for line in out.lines() {
        if line.len() < 4 {
            continue;
        }
        let x = line.chars().next().unwrap_or(' ');
        let y = line.chars().nth(1).unwrap_or(' ');
        let path = line[3..].trim().to_string();
        let (status, staged) = if x == '?' && y == '?' {
            ("untracked".to_string(), false)
        } else if x != ' ' && y == ' ' {
            (status_label(x), true)
        } else {
            (status_label(if y != ' ' { y } else { x }), x != ' ')
        };
        items.push(GitFileStatus {
            path,
            status,
            staged,
        });
    }
    Ok(items)
}

fn status_label(c: char) -> String {
    match c {
        'M' => "modified",
        'A' => "added",
        'D' => "deleted",
        'R' => "renamed",
        'C' => "copied",
        'U' => "conflict",
        _ => "changed",
    }
    .to_string()
}

pub fn unified_diff(worktree_path: &Path, file_path: Option<&str>) -> Result<String> {
    if !is_git_repo(worktree_path) {
        return Ok(String::new());
    }
    let mut args = vec!["diff", "HEAD"];
    if let Some(fp) = file_path {
        args.push("--");
        args.push(fp);
    }
    let diff = match run_git(worktree_path, &args) {
        Ok(d) => d,
        Err(_) => {
            // Repo may have no commits yet: fallback to plain git diff
            let mut fallback = vec!["diff"];
            if let Some(fp) = file_path {
                fallback.push("--");
                fallback.push(fp);
            }
            run_git(worktree_path, &fallback).unwrap_or_default()
        }
    };
    Ok(diff)
}

pub fn stage_and_commit(
    worktree_path: &Path,
    message: &str,
    files: Option<Vec<String>>,
) -> Result<String> {
    if let Some(list) = files.filter(|l| !l.is_empty()) {
        let mut args = vec!["add", "--"];
        let refs: Vec<&str> = list.iter().map(String::as_str).collect();
        args.extend(refs);
        run_git(worktree_path, &args)?;
    } else {
        run_git(worktree_path, &["add", "-A"])?;
    }
    run_git(worktree_path, &["commit", "-m", message])
}

pub fn merge_branch(repo_path: &Path, source_branch: &str) -> Result<String> {
    run_git(repo_path, &["merge", "--no-edit", source_branch])
}

pub fn list_files_tree(root_path: &Path, max_depth: usize) -> Result<Vec<FileEntry>> {
    let mut out = Vec::new();
    let skip_dirs = [".git", "node_modules", "target", ".prabu"];

    for entry in WalkDir::new(root_path)
        .min_depth(1)
        .max_depth(max_depth)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|e| {
            let name = e.file_name().to_string_lossy();
            !(e.file_type().is_dir() && skip_dirs.contains(&name.as_ref()))
        })
    {
        let entry = match entry {
            Ok(e) => e,
            Err(_) => continue,
        };
        let rel = match entry.path().strip_prefix(root_path) {
            Ok(r) => r.to_string_lossy().to_string(),
            Err(_) => continue,
        };
        let meta = entry.metadata().ok();
        out.push(FileEntry {
            name: entry.file_name().to_string_lossy().to_string(),
            path: rel,
            is_dir: entry.file_type().is_dir(),
            size: meta.map(|m| m.len()).unwrap_or(0),
        });
        if out.len() >= 1000 {
            break;
        }
    }
    Ok(out)
}

pub fn safe_join(root: &Path, rel_path: &str) -> Result<std::path::PathBuf> {
    let rel = Path::new(rel_path);
    if rel.is_absolute() {
        return Err(anyhow!("absolute paths are not allowed"));
    }
    for comp in rel.components() {
        if matches!(
            comp,
            std::path::Component::ParentDir | std::path::Component::RootDir
        ) {
            return Err(anyhow!("path traversal is not allowed"));
        }
    }
    let joined = root.join(rel);
    Ok(joined)
}
