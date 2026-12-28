use crate::models::{FileEntry, GitFileStatus};
use anyhow::{anyhow, Context, Result};
use std::path::Path;
use std::process::Command;
use walkdir::WalkDir;

/// Git knows this tree without it being stored.
const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
const MAX_NEW_FILE_DIFF: u64 = 1024 * 1024;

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

/// Explains why there is no Git history for `path`, instead of leaving it at "no changes".
pub fn require_repo(path: &Path) -> Result<()> {
    if is_git_repo(path) {
        return Ok(());
    }
    if !git_available() {
        return Err(anyhow!("Git is not installed. Install it in Settings -> Tools."));
    }
    Err(anyhow!("{} is not a Git repository. Run `git init` there first.", path.display()))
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
    let out = run_git(worktree_path, &["status", "--porcelain=v1", "-uall"])?;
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

/// Every file of the repository that Git does not ignore, committed or not.
pub fn list_files(repo: &Path) -> Result<Vec<String>> {
    let out = run_git(repo, &["ls-files", "-z", "--cached", "--others", "--exclude-standard"])?;
    let mut files: Vec<String> =
        out.split('\0').filter(|f| !f.is_empty()).map(String::from).collect();
    files.sort_unstable();
    files.dedup();
    Ok(files)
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
    let diff = run_git(worktree_path, &args).unwrap_or_else(|_| {
        // Without a commit there is no HEAD yet.
        args[1] = EMPTY_TREE;
        run_git(worktree_path, &args).unwrap_or_default()
    });
    match file_path {
        Some(path) if diff.is_empty() => new_file_diff(worktree_path, path),
        _ => Ok(diff),
    }
}

/// `git diff` leaves out files that were never added, so they are compared with nothing.
fn new_file_diff(worktree_path: &Path, rel_path: &str) -> Result<String> {
    let size = std::fs::symlink_metadata(safe_join(worktree_path, rel_path)?).map(|m| m.len());
    let tracked = || run_git(worktree_path, &["ls-files", "--error-unmatch", "--", rel_path]);
    if size.map_or(true, |size| size > MAX_NEW_FILE_DIFF) || tracked().is_ok() {
        return Ok(String::new());
    }
    // Exits with 1 because the two differ.
    let output = Command::new("git")
        .args(["diff", "--no-index", "--", "/dev/null", rel_path])
        .current_dir(worktree_path)
        .output()?;
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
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

pub fn commit_changes(
    worktree_path: &Path,
    message: &str,
    files: Option<Vec<String>>,
    staged_only: bool,
) -> Result<String> {
    if staged_only && files.as_ref().map(|l| l.is_empty()).unwrap_or(true) {
        return run_git(worktree_path, &["commit", "-m", message]);
    }
    stage_and_commit(worktree_path, message, files)
}

pub fn validate_branch_name(name: &str) -> Result<()> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > 120 {
        return Err(anyhow!("branch name must be 1..120 characters"));
    }
    if trimmed.starts_with('-') || trimmed.starts_with('/') || trimmed.ends_with('/') || trimmed.ends_with(".lock") {
        return Err(anyhow!("invalid branch name: {trimmed}"));
    }
    if trimmed.contains("..") || trimmed.contains("//") || trimmed.contains("@{") {
        return Err(anyhow!("invalid branch name: {trimmed}"));
    }
    let bad = trimmed.chars().any(|c| {
        c.is_whitespace()
            || c.is_control()
            || matches!(c, '~' | '^' | ':' | '?' | '*' | '[' | '\\')
    });
    if bad {
        return Err(anyhow!("branch name contains invalid characters: {trimmed}"));
    }
    Ok(())
}

pub fn stage_file(worktree_path: &Path, rel_path: &str) -> Result<()> {
    let _ = safe_join(worktree_path, rel_path)?;
    run_git(worktree_path, &["add", "--", rel_path])?;
    Ok(())
}

pub fn unstage_file(worktree_path: &Path, rel_path: &str) -> Result<()> {
    let _ = safe_join(worktree_path, rel_path)?;
    if run_git(worktree_path, &["reset", "HEAD", "--", rel_path]).is_err() {
        run_git(worktree_path, &["rm", "--cached", "--", rel_path])?;
    }
    Ok(())
}

pub fn discard_file(worktree_path: &Path, rel_path: &str) -> Result<()> {
    let full = safe_join(worktree_path, rel_path)?;
    let tracked = run_git(worktree_path, &["ls-files", "--error-unmatch", "--", rel_path]).is_ok();
    if tracked {
        run_git(worktree_path, &["checkout", "--", rel_path])?;
    } else if full.is_dir() {
        std::fs::remove_dir_all(&full)
            .with_context(|| format!("failed to remove untracked dir {}", full.display()))?;
    } else if full.exists() {
        std::fs::remove_file(&full)
            .with_context(|| format!("failed to remove untracked file {}", full.display()))?;
    }
    Ok(())
}

pub fn checkout_branch(worktree_path: &Path, branch: &str, create: bool) -> Result<String> {
    let b = branch.trim();
    validate_branch_name(b)?;
    if create {
        run_git(worktree_path, &["checkout", "-b", b])
    } else {
        run_git(worktree_path, &["checkout", b])
    }
}

pub fn pull_branch(worktree_path: &Path) -> Result<String> {
    run_git(worktree_path, &["pull", "--ff-only"])
}

pub fn push_branch(worktree_path: &Path, set_upstream: bool) -> Result<String> {
    if set_upstream {
        let cur = current_branch(worktree_path)?;
        validate_branch_name(&cur)?;
        run_git(worktree_path, &["push", "-u", "origin", &cur])
    } else {
        run_git(worktree_path, &["push"])
    }
}

pub fn diff_stat(worktree_path: &Path) -> Result<String> {
    if !is_git_repo(worktree_path) {
        return Ok(String::new());
    }
    match run_git(worktree_path, &["diff", "--stat", "HEAD"]) {
        Ok(s) => Ok(s),
        Err(_) => Ok(run_git(worktree_path, &["diff", "--stat"]).unwrap_or_default()),
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_files_have_a_diff_before_the_first_commit() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path();
        init_repo(repo).unwrap();
        std::fs::write(repo.join(".gitignore"), "*.log\n").unwrap();
        for name in ["a b.txt", "staged.txt", "x.log"] {
            std::fs::write(repo.join(name), "one\n").unwrap();
        }
        assert_eq!(list_files(repo).unwrap(), [".gitignore", "a b.txt", "staged.txt", "x.log"][..3]);
        assert_eq!(unified_diff(repo, None).unwrap(), "");
        assert!(unified_diff(repo, Some("a b.txt")).unwrap().ends_with("+one\n"));
        assert!(unified_diff(repo, Some("missing")).unwrap().is_empty());
        assert!(unified_diff(repo, Some("../a")).is_err());

        stage_file(repo, "staged.txt").unwrap();
        for path in [None, Some("staged.txt")] {
            let diff = unified_diff(repo, path).unwrap();
            assert!(diff.contains("+++ b/staged.txt") && diff.ends_with("+one\n"), "{diff}");
        }
    }
}
