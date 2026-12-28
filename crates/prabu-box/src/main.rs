use anyhow::{anyhow, Result};
use prabu_box::{
    bootstrap_prefix, fix_tree_paths, install_official_claude_native, parse_target_pkg,
    InstallMode, PkgManager, DEFAULT_PRABU_PKG, PRESETS,
};
use std::path::PathBuf;

fn default_prefix(target_pkg: &[u8; 10]) -> PathBuf {
    if let Ok(p) = std::env::var("PREFIX") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    let pkg = std::str::from_utf8(target_pkg).unwrap_or("com.prb.cc");
    PathBuf::from(format!("/data/data/{pkg}/files/usr"))
}

fn default_target_pkg() -> [u8; 10] {
    if let Ok(p) = std::env::var("PRABU_PKG_ID") {
        if let Ok(parsed) = parse_target_pkg(p.trim()) {
            return parsed;
        }
    }
    *DEFAULT_PRABU_PKG
}

#[tokio::main]
async fn main() -> Result<()> {
    let argv: Vec<String> = std::env::args().collect();
    let prog = argv
        .first()
        .and_then(|s| std::path::Path::new(s).file_name())
        .and_then(|n| n.to_str())
        .unwrap_or("prabu-box");

    // Support multicall invocation via `pkg` symlink.
    let args: Vec<String> = if prog == "pkg" {
        argv[1..].to_vec()
    } else if argv.len() > 1 && argv[1] == "pkg" {
        argv[2..].to_vec()
    } else if argv.len() > 1 {
        return handle_non_pkg(&argv[1..]).await;
    } else {
        print_usage();
        return Ok(());
    };

    if args.is_empty() {
        print_usage();
        return Ok(());
    }

    let mut target_pkg = default_target_pkg();
    let mut prefix = default_prefix(&target_pkg);
    let mut rest = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--prefix" => {
                i += 1;
                if i < args.len() {
                    prefix = PathBuf::from(&args[i]);
                }
            }
            "--pkg" => {
                i += 1;
                if i < args.len() {
                    target_pkg = parse_target_pkg(&args[i])?;
                }
            }
            other => rest.push(other.to_string()),
        }
        i += 1;
    }

    let mgr = PkgManager::new(prefix, target_pkg, std::env::var("PRABU_TERMUX_REPO").ok());
    let sub = rest.first().map(String::as_str).unwrap_or("help");

    match sub {
        "update" => {
            let count = mgr.update().await?;
            println!("Updated index: {count} aarch64 packages available.");
        }
        "search" => {
            let q = rest.get(1).map(String::as_str).unwrap_or("");
            for rec in mgr.search(q)? {
                println!("{:<22} {:<16} {}", rec.package, rec.version, rec.description);
            }
        }
        "install" | "reinstall" => {
            let mode = if sub == "install" { InstallMode::Latest } else { InstallMode::Reinstall };
            mgr.install(&package_args(&rest)?, mode, |line| println!("{line}")).await?;
        }
        "upgrade" => {
            mgr.upgrade(|line| println!("{line}")).await?;
        }
        "remove" | "uninstall" => {
            mgr.remove(&package_args(&rest)?, |line| println!("{line}")).await?;
        }
        "list" | "list-installed" => {
            for item in mgr.list_installed() {
                println!(
                    "{:<22} {:<16} ({} files)",
                    item.package, item.version, item.files_count
                );
            }
        }
        "presets" => {
            for (name, desc) in PRESETS {
                println!("{:<12} {desc}", name);
            }
        }
        _ => print_usage(),
    }
    Ok(())
}

/// The package names after the subcommand. Termux's own `pkg` takes `-y`, so accept it.
fn package_args(rest: &[String]) -> Result<Vec<String>> {
    let names: Vec<String> = rest[1..].iter().filter(|a| *a != "-y").cloned().collect();
    if names.is_empty() {
        return Err(anyhow!("usage: pkg {} <package...>", rest[0]));
    }
    Ok(names)
}

async fn handle_non_pkg(args: &[String]) -> Result<()> {
    let mut target_pkg = default_target_pkg();
    let mut prefix = default_prefix(&target_pkg);
    let mut positional = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--pkg" && i + 1 < args.len() {
            i += 1;
            target_pkg = parse_target_pkg(&args[i])?;
        } else if args[i] == "--prefix" && i + 1 < args.len() {
            i += 1;
            prefix = PathBuf::from(&args[i]);
        } else {
            positional.push(args[i].clone());
        }
        i += 1;
    }
    match positional.first().map(String::as_str) {
        Some("fix-paths") => {
            let dir = positional
                .get(1)
                .ok_or_else(|| anyhow!("usage: prabu-box fix-paths <dir> [--pkg com.prb.cc]"))?;
            let stats = fix_tree_paths(std::path::Path::new(dir), &target_pkg)?;
            println!(
                "Scanned {} files; patched {} files, {} symlinks ({} replacements).",
                stats.files_scanned, stats.files_patched, stats.symlinks_patched, stats.replacements
            );
            Ok(())
        }
        Some("bootstrap") => {
            let dir = positional
                .get(1)
                .ok_or_else(|| anyhow!("usage: prabu-box bootstrap <prefix> [--pkg com.prb.cc]"))?;
            bootstrap_prefix(std::path::Path::new(dir), &target_pkg)?;
            println!("Bootstrapped prefix at {dir}");
            Ok(())
        }
        Some("claude-install") => {
            let res = install_official_claude_native(&prefix, &target_pkg, None, None, |line| {
                println!("{line}");
            })
            .await?;
            println!(
                "Ready! Claude Code {} ({}) -> {}",
                res.version, res.platform, res.wrapper_path
            );
            Ok(())
        }
        Some("open-url") => {
            let url = positional
                .get(1)
                .ok_or_else(|| anyhow!("usage: prabu-box open-url <url>"))?;
            if let (Ok(daemon_url), Ok(token)) = (
                std::env::var("PRABU_DAEMON_URL"),
                std::env::var("PRABU_TOKEN"),
            ) {
                let endpoint = format!("{}/api/host/open-url", daemon_url.trim_end_matches('/'));
                let http = reqwest::Client::new();
                let resp = http
                    .post(endpoint)
                    .bearer_auth(token)
                    .json(&serde_json::json!({ "url": url }))
                    .send()
                    .await;
                if let Ok(r) = resp {
                    if r.status().is_success() {
                        return Ok(());
                    }
                }
            }
            println!("{url}");
            Ok(())
        }
        _ => {
            print_usage();
            Ok(())
        }
    }
}

fn print_usage() {
    println!(
        "prabu-box — Pure-Rust Bionic package manager & prefix rewriter\n\
         Usage:\n\
           prabu-box pkg update\n\
           prabu-box pkg search <query>\n\
           prabu-box pkg install <pkg...>\n\
           prabu-box pkg reinstall <pkg...>\n\
           prabu-box pkg upgrade\n\
           prabu-box pkg remove <pkg...>\n\
           prabu-box pkg list\n\
           prabu-box pkg presets\n\
           prabu-box claude-install [--prefix <dir>] [--pkg com.prb.cc]\n\
           prabu-box open-url <url>\n\
           prabu-box fix-paths <dir> [--pkg com.prb.cc]\n\
           prabu-box bootstrap <prefix> [--pkg com.prb.cc]"
    );
}
