//! Installs, updates and removes Termux packages inside the app's own prefix.

mod files;
mod index;

pub use files::FileList;
pub use index::{Index, InstallMode, InstallPlan, PackageRecord};

use anyhow::{anyhow, bail, Context, Result};
use flate2::read::GzDecoder;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File, TryLockError};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use index::{parse_packages_index, plan_install, plan_removal};

pub const DEFAULT_TERMUX_REPO: &str = "https://packages.termux.dev/apt/termux-main";
pub const DEFAULT_GLIBC_REPO: &str = "https://packages.termux.dev/apt/termux-glibc";
pub const PRESETS: &[(&str, &str)] = &[
    ("ripgrep", "Fast code search (rg), which agents use to find things"),
    ("fd", "Fast file search"),
    ("jq", "Reads and edits JSON on the command line"),
    ("uv", "Fast Python package installer"),
    ("sqlite", "SQLite database and its command line"),
    ("curl", "Downloads files and calls web APIs"),
    ("tmux", "Keeps several terminals running in one"),
    ("nano", "Simple text editor for the terminal"),
];

/// Installed along with anything else, because scripts and agents count on them.
const ESSENTIALS: &[&str] = &["dash", "ca-certificates", "bash"];

const INDEX_MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);
const PARALLEL_DOWNLOADS: usize = 4;
const DOWNLOAD_ATTEMPTS: u32 = 3;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledPackage {
    pub package: String,
    pub version: String,
    pub files_count: usize,
    pub installed_at: String,
    /// Only here because another package needs it, so it may leave together with that one.
    #[serde(default)]
    pub auto: bool,
}

/// The server no longer has a file our index lists, so the index is out of date.
#[derive(Debug)]
struct Gone(String);

impl std::fmt::Display for Gone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} is no longer on the package server", self.0)
    }
}

impl std::error::Error for Gone {}

pub fn ensure_dns_files(prefix: &Path) -> Result<()> {
    for rel in ["etc", "glibc/etc"] {
        let dir = prefix.join(rel);
        fs::create_dir_all(&dir)?;
        let resolv = dir.join("resolv.conf");
        let resolv_empty = fs::metadata(&resolv)
            .map(|m| m.len() == 0)
            .unwrap_or(true);
        if resolv_empty {
            fs::write(&resolv, "nameserver 1.1.1.1\nnameserver 8.8.8.8\n")?;
        }
        let hosts = dir.join("hosts");
        let hosts_empty = fs::metadata(&hosts)
            .map(|m| m.len() == 0)
            .unwrap_or(true);
        if hosts_empty {
            fs::write(&hosts, "127.0.0.1 localhost\n::1 ip6-localhost\n")?;
        }
        let nss = dir.join("nsswitch.conf");
        let nss_empty = fs::metadata(&nss)
            .map(|m| m.len() == 0)
            .unwrap_or(true);
        if nss_empty {
            fs::write(&nss, "hosts: files dns\n")?;
        }
    }
    Ok(())
}

pub fn ensure_open_url_wrapper(prefix: &Path, target_pkg: &[u8; 10]) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let pkg_str = std::str::from_utf8(target_pkg).unwrap_or("com.prb.cc");
        let shebang = if prefix.to_string_lossy().starts_with("/data/") {
            format!("#!/data/data/{pkg_str}/files/usr/bin/sh")
        } else {
            "#!/bin/sh".to_string()
        };
        let script = format!(
            "{shebang}\n\
             URL=\"${{1:-}}\"\n\
             [ -n \"$URL\" ] || exit 0\n\
             PREFIX_DIR=\"${{PREFIX:-$(cd \"$(dirname \"$0\")/..\" && pwd)}}\"\n\
             if [ -x \"$PREFIX_DIR/bin/prabu-box\" ]; then\n\
               exec \"$PREFIX_DIR/bin/prabu-box\" open-url \"$URL\"\n\
             fi\n\
             echo \"$URL\"\n"
        );
        let bin_dir = prefix.join("bin");
        fs::create_dir_all(&bin_dir)?;
        for name in ["prabu-open-url", "xdg-open"] {
            let p = bin_dir.join(name);
            if p.symlink_metadata().is_ok() {
                let _ = fs::remove_file(&p);
            }
            fs::write(&p, &script)?;
            let _ = fs::set_permissions(&p, fs::Permissions::from_mode(0o755));
        }
    }
    Ok(())
}

fn default_profile(target_pkg: &[u8; 10]) -> String {
    let pkg = std::str::from_utf8(target_pkg).unwrap_or("com.prb.cc");
    format!(
        "export PREFIX=\"/data/data/{pkg}/files/usr\"\n\
         export PATH=\"$PREFIX/bin:$PATH\"\n\
         export TMPDIR=\"$PREFIX/tmp\"\n"
    )
}

pub fn bootstrap_prefix(prefix: &Path, target_pkg: &[u8; 10]) -> Result<()> {
    let dirs = [
        "bin",
        "lib",
        "etc",
        "glibc/etc",
        "share",
        "tmp",
        "home",
        "var/lib/prabu-pkg/files",
        "var/cache/prabu-pkg",
    ];
    for d in dirs {
        fs::create_dir_all(prefix.join(d))?;
    }
    let profile = prefix.join("etc/profile");
    if !profile.exists() {
        fs::write(&profile, default_profile(target_pkg))?;
    }
    ensure_dns_files(prefix)?;
    let sh_link = prefix.join("bin/sh");
    if sh_link.symlink_metadata().is_err() && Path::new("/system/bin/sh").exists() {
        let _ = std::os::unix::fs::symlink("/system/bin/sh", &sh_link);
    }
    ensure_open_url_wrapper(prefix, target_pkg)?;
    crate::shell::write_agent_shell(prefix, target_pkg)?;
    Ok(())
}

fn write_atomic(path: &Path, content: &[u8]) -> Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    fs::write(&tmp, content)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

fn unix_now() -> String {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs().to_string())
        .unwrap_or_default()
}

fn free_bytes(path: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut stat = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: `path` is NUL-terminated and `stat` is only read after the call filled it.
    let stat = unsafe {
        if libc::statvfs(path.as_ptr(), stat.as_mut_ptr()) != 0 {
            return None;
        }
        stat.assume_init()
    };
    Some(stat.f_bavail as u64 * stat.f_frsize as u64)
}

fn megabytes(bytes: u64) -> String {
    match bytes {
        0..1_000_000 => format!("{} KB", bytes.div_ceil(1000)),
        _ => format!("{} MB", bytes.div_ceil(1_000_000)),
    }
}

#[derive(Clone)]
pub struct PkgManager {
    pub prefix: PathBuf,
    pub target_pkg: [u8; 10],
    pub repo_url: String,
    pub glibc_repo_url: String,
    http: reqwest::Client,
}

impl PkgManager {
    pub fn new(prefix: PathBuf, target_pkg: [u8; 10], repo_url: Option<String>) -> Self {
        let http = reqwest::Client::builder()
            .user_agent(concat!("prabu-box/", env!("CARGO_PKG_VERSION"), " (Android ARM64)"))
            .connect_timeout(Duration::from_secs(20))
            .read_timeout(Duration::from_secs(45))
            .build()
            .unwrap_or_default();
        let glibc_repo_url = std::env::var("PRABU_GLIBC_REPO")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_GLIBC_REPO.to_string());
        let repo_url = repo_url.unwrap_or_else(|| DEFAULT_TERMUX_REPO.to_string());
        Self {
            prefix,
            target_pkg,
            repo_url: repo_url.trim_end_matches('/').to_string(),
            glibc_repo_url: glibc_repo_url.trim_end_matches('/').to_string(),
            http,
        }
    }

    fn state_dir(&self) -> PathBuf {
        self.prefix.join("var/lib/prabu-pkg")
    }

    fn cache_dir(&self) -> PathBuf {
        self.prefix.join("var/cache/prabu-pkg")
    }

    fn index_path(&self) -> PathBuf {
        self.state_dir().join("Packages")
    }

    fn glibc_index_path(&self) -> PathBuf {
        self.state_dir().join("Packages.glibc")
    }

    fn installed_path(&self) -> PathBuf {
        self.state_dir().join("installed.json")
    }

    fn file_list_path(&self, package: &str) -> PathBuf {
        self.state_dir().join("files").join(format!("{package}.json"))
    }

    /// Fetches the package lists and returns how many packages they offer.
    pub async fn update(&self) -> Result<usize> {
        bootstrap_prefix(&self.prefix, &self.target_pkg)?;
        let _lock = self.lock(&mut |_| {}).await?;
        self.fetch_lists().await
    }

    async fn fetch_lists(&self) -> Result<usize> {
        let main = self.fetch_index(format!(
            "{}/dists/stable/main/binary-aarch64/Packages.gz",
            self.repo_url
        ));
        let glibc = self.fetch_index(format!(
            "{}/dists/glibc/stable/binary-aarch64/Packages.gz",
            self.glibc_repo_url
        ));
        let (main, glibc) = tokio::join!(main, glibc);
        let main = main.context("Could not load the package list")?;
        let mut count = parse_packages_index(&main).len();
        if count == 0 {
            bail!("The package server sent an empty list.");
        }
        // Only Claude Code needs the glibc packages, so do without them if they fail.
        if let Ok(glibc) = glibc {
            count += parse_packages_index(&glibc).len();
            write_atomic(&self.glibc_index_path(), glibc.as_bytes())?;
        }
        write_atomic(&self.index_path(), main.as_bytes())?;
        Ok(count)
    }

    async fn fetch_index(&self, url: String) -> Result<String> {
        let resp = self.http.get(url).send().await?.error_for_status()?;
        let packed = resp.bytes().await?;
        let mut text = String::new();
        GzDecoder::new(packed.as_ref()).read_to_string(&mut text)?;
        Ok(text)
    }

    /// Time since the package list was last fetched. `None` when there is none yet.
    pub fn index_age(&self) -> Option<Duration> {
        let modified = fs::metadata(self.index_path()).ok()?.modified().ok()?;
        Some(modified.elapsed().unwrap_or_default())
    }

    async fn refresh_index(&self, on_log: &mut impl FnMut(String)) -> Result<()> {
        let age = self.index_age();
        if age.is_some_and(|age| age < INDEX_MAX_AGE) && self.glibc_index_path().exists() {
            return Ok(());
        }
        on_log("Refreshing the package list…".into());
        match self.fetch_lists().await {
            Err(e) if age.is_some() => on_log(format!("{e:#}. Using the saved one.")),
            result => {
                result?;
            }
        }
        Ok(())
    }

    pub fn load_index_map(&self) -> Result<Index> {
        let text = fs::read_to_string(self.index_path())
            .map_err(|_| anyhow!("There is no package list yet. Refresh it first."))?;
        let glibc = fs::read_to_string(self.glibc_index_path()).unwrap_or_default();
        let mut map = Index::new();
        for (text, repo) in [(&text, &self.repo_url), (&glibc, &self.glibc_repo_url)] {
            for mut rec in parse_packages_index(text) {
                rec.repo_base = Some(repo.clone());
                map.entry(rec.package.clone()).or_insert(rec);
            }
        }
        Ok(map)
    }

    pub fn search(&self, query: &str) -> Result<Vec<PackageRecord>> {
        let q = query.trim().to_ascii_lowercase();
        let mut matches: Vec<PackageRecord> = self
            .load_index_map()?
            .into_values()
            .filter(|r| r.package.contains(&q) || r.description.to_ascii_lowercase().contains(&q))
            .collect();
        // Exact name first, then names that start with the query, then names that contain it.
        matches.sort_by_cached_key(|r| {
            let rank = match r.package.find(&q) {
                Some(0) if r.package.len() == q.len() => 0,
                Some(0) => 1,
                Some(_) => 2,
                None => 3,
            };
            (rank, r.package.clone())
        });
        matches.truncate(100);
        Ok(matches)
    }

    pub fn list_installed(&self) -> Vec<InstalledPackage> {
        read_json(&self.installed_path()).unwrap_or_default()
    }

    pub fn installed_versions(&self) -> HashMap<String, String> {
        self.list_installed().into_iter().map(|p| (p.package, p.version)).collect()
    }

    fn save_installed(&self, items: &[InstalledPackage]) -> Result<()> {
        write_atomic(&self.installed_path(), &serde_json::to_vec_pretty(items)?)
    }

    fn file_lists(&self, installed: &[InstalledPackage]) -> HashMap<String, FileList> {
        installed
            .iter()
            .filter_map(|p| Some((p.package.clone(), read_json(&self.file_list_path(&p.package))?)))
            .collect()
    }

    /// Packages from before v1.6.0 have no file list, so there is no telling what to delete.
    pub fn has_file_list(&self, package: &str) -> bool {
        self.file_list_path(package).exists()
    }

    /// Installed packages with a newer version in the list, as (name, installed, available).
    pub fn outdated(&self, index: &Index) -> Vec<(String, String, String)> {
        let mut outdated: Vec<_> = self
            .list_installed()
            .into_iter()
            .filter_map(|p| {
                let latest = index.get(&p.package)?.version.clone();
                (latest != p.version).then_some((p.package, p.version, latest))
            })
            .collect();
        outdated.sort();
        outdated
    }

    /// Only one install or removal may touch the prefix at a time, also across processes:
    /// the app, `pkg` in a terminal, and agents share it.
    async fn lock(&self, on_log: &mut impl FnMut(String)) -> Result<File> {
        let file = File::create(self.state_dir().join("lock"))?;
        let mut waiting = false;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(file),
                Err(TryLockError::Error(e)) => return Err(e).context("lock the package folder"),
                Err(TryLockError::WouldBlock) if !waiting => {
                    waiting = true;
                    on_log("Waiting for another install to finish…".into());
                }
                Err(TryLockError::WouldBlock) => {}
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }

    pub async fn install<F>(
        &self,
        names: &[String],
        mode: InstallMode,
        mut on_log: F,
    ) -> Result<Vec<InstalledPackage>>
    where
        F: FnMut(String) + Send,
    {
        bootstrap_prefix(&self.prefix, &self.target_pkg)?;
        let _lock = self.lock(&mut on_log).await?;
        self.refresh_index(&mut on_log).await?;
        let changed = self.install_locked(names, mode, &mut on_log).await?;
        let mut installed = self.list_installed();
        for entry in installed.iter_mut().filter(|p| names.contains(&p.package)) {
            entry.auto = false;
        }
        self.save_installed(&installed)?;
        Ok(changed)
    }

    /// Brings every installed package up to date.
    pub async fn upgrade<F>(&self, mut on_log: F) -> Result<Vec<InstalledPackage>>
    where
        F: FnMut(String) + Send,
    {
        bootstrap_prefix(&self.prefix, &self.target_pkg)?;
        let _lock = self.lock(&mut on_log).await?;
        on_log("Refreshing the package list…".into());
        self.fetch_lists().await?;
        let index = self.load_index_map()?;
        let names: Vec<String> = self.outdated(&index).into_iter().map(|(name, ..)| name).collect();
        self.install_locked(&names, InstallMode::Latest, &mut on_log).await
    }

    /// What installing `names` involves, including the basics every install brings along.
    pub fn plan(&self, index: &Index, names: &[String], mode: InstallMode) -> Result<InstallPlan> {
        let installed = self.installed_versions();
        let missing_essentials = ESSENTIALS
            .iter()
            .filter(|e| index.contains_key(**e) && !installed.contains_key(**e))
            .map(|e| e.to_string());
        let mut wanted: Vec<String> = missing_essentials.collect();
        wanted.extend(names.iter().cloned());
        plan_install(index, &wanted, &installed, mode)
    }

    async fn install_locked(
        &self,
        names: &[String],
        mode: InstallMode,
        on_log: &mut (impl FnMut(String) + Send),
    ) -> Result<Vec<InstalledPackage>> {
        let mut plan = self.plan(&self.load_index_map()?, names, mode)?;
        let debs = match self.download(&plan, on_log).await {
            Err(e) if e.is::<Gone>() => {
                on_log("The package list is out of date. Refreshing it…".into());
                self.fetch_lists().await?;
                plan = self.plan(&self.load_index_map()?, names, mode)?;
                self.download(&plan, on_log).await?
            }
            result => result?,
        };

        let mut installed = self.list_installed();
        let mut lists = self.file_lists(&installed);
        let mut changed = Vec::new();
        let total = plan.packages.len();
        for (i, (rec, deb)) in plan.packages.iter().zip(&debs).enumerate() {
            on_log(format!("[{}/{total}] Installing {} {}", i + 1, rec.package, rec.version));
            let list = self.unpack(deb).await.with_context(|| format!("install {}", rec.package))?;
            let old = lists.insert(rec.package.clone(), list.clone());
            if let Some(old) = old {
                files::remove_files(&self.prefix, &old.files, &all_files(&lists));
            }
            write_atomic(&self.file_list_path(&rec.package), &serde_json::to_vec(&list)?)?;

            let before = installed.iter().find(|p| p.package == rec.package);
            let entry = InstalledPackage {
                package: rec.package.clone(),
                version: rec.version.clone(),
                files_count: list.files.len() + list.config.len(),
                installed_at: unix_now(),
                auto: before.is_none_or(|p| p.auto),
            };
            installed.retain(|p| p.package != rec.package);
            installed.push(entry.clone());
            self.save_installed(&installed)?;
            let _ = fs::remove_file(deb);
            changed.push(entry);
        }

        for name in &plan.replaced {
            self.forget(name, &mut installed, &mut lists)?;
        }
        // Packages may bring their own versions of these.
        bootstrap_prefix(&self.prefix, &self.target_pkg)?;
        if changed.is_empty() {
            on_log("Everything is installed and up to date.".into());
        }
        Ok(changed)
    }

    async fn unpack(&self, deb: &Path) -> Result<FileList> {
        let (deb, scratch) = (deb.to_path_buf(), self.cache_dir().join("unpacking.tar"));
        let (prefix, target_pkg) = (self.prefix.clone(), self.target_pkg);
        tokio::task::spawn_blocking(move || files::unpack_deb(&deb, &scratch, &prefix, &target_pkg))
            .await?
    }

    /// Downloads the packages of `plan` and returns the files in the same order.
    async fn download(
        &self,
        plan: &InstallPlan,
        on_log: &mut (impl FnMut(String) + Send),
    ) -> Result<Vec<PathBuf>> {
        if plan.packages.is_empty() {
            return Ok(Vec::new());
        }
        let total = plan.download_bytes();
        let needed = total + plan.disk_bytes();
        if let Some(free) = free_bytes(&self.prefix).filter(|free| *free < needed) {
            bail!(
                "Not enough storage. This needs about {}, and {} is free.",
                megabytes(needed),
                megabytes(free)
            );
        }

        let files: Vec<PathBuf> = plan
            .packages
            .iter()
            .map(|rec| self.cache_dir().join(format!("{}.deb", rec.sha256)))
            .collect();
        self.clear_cache_except(&files);
        let names: Vec<&str> = plan.packages.iter().map(|p| p.package.as_str()).collect();
        on_log(format!(
            "Downloading {} ({}): {}",
            if names.len() == 1 { "1 package".into() } else { format!("{} packages", names.len()) },
            megabytes(total),
            names.join(", ")
        ));

        let received = Arc::new(AtomicU64::new(0));
        let slots = Arc::new(Semaphore::new(PARALLEL_DOWNLOADS));
        let mut downloads = JoinSet::new();
        for (rec, file) in plan.packages.iter().cloned().zip(files.clone()) {
            let (manager, slots, received) = (self.clone(), slots.clone(), received.clone());
            downloads.spawn(async move {
                let _slot = slots.acquire_owned().await?;
                manager.fetch_package(&rec, &file, &received).await
            });
        }
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        let mut shown = 0;
        loop {
            tokio::select! {
                done = downloads.join_next() => match done {
                    Some(Ok(Ok(()))) => {}
                    Some(result) => {
                        // Wait for the others to stop, so a new try has the files to itself.
                        downloads.shutdown().await;
                        result??;
                    }
                    None => return Ok(files),
                },
                _ = tick.tick() => {
                    let percent = received.load(Ordering::Relaxed) * 100 / total.max(1);
                    if percent >= shown + 10 && percent < 100 {
                        shown = percent;
                        on_log(format!("Downloading: {percent}% of {}", megabytes(total)));
                    }
                }
            }
        }
    }

    async fn fetch_package(
        &self,
        rec: &PackageRecord,
        file: &Path,
        received: &AtomicU64,
    ) -> Result<()> {
        if rec.sha256.is_empty() {
            bail!("The package list has no checksum for {}.", rec.package);
        }
        if file.exists() {
            received.fetch_add(rec.size, Ordering::Relaxed);
            return Ok(());
        }
        let mut attempt = 1;
        loop {
            let error = match self.try_fetch(rec, file, received).await {
                Ok(()) => return Ok(()),
                Err(e) if e.is::<Gone>() => return Err(e),
                Err(e) => e,
            };
            if attempt == DOWNLOAD_ATTEMPTS {
                return Err(error.context(format!("download {}", rec.package)));
            }
            tokio::time::sleep(Duration::from_secs(1 << attempt)).await;
            attempt += 1;
        }
    }

    /// The file only gets its final name once its checksum is right.
    async fn try_fetch(
        &self,
        rec: &PackageRecord,
        file: &Path,
        received: &AtomicU64,
    ) -> Result<()> {
        let base = rec.repo_base.as_deref().unwrap_or(&self.repo_url);
        let mut resp = self.http.get(format!("{base}/{}", rec.filename)).send().await?;
        if matches!(resp.status().as_u16(), 404 | 410) {
            return Err(Gone(rec.package.clone()).into());
        }
        resp = resp.error_for_status()?;

        let part = file.with_extension("part");
        let mut out = File::create(&part)?;
        let mut hash = Sha256::new();
        let mut size = 0;
        let result = async {
            while let Some(chunk) = resp.chunk().await? {
                hash.update(&chunk);
                out.write_all(&chunk)?;
                size += chunk.len() as u64;
                received.fetch_add(chunk.len() as u64, Ordering::Relaxed);
            }
            if hex::encode(hash.finalize()) != rec.sha256 {
                bail!("the checksum doesn't match");
            }
            Ok(fs::rename(&part, file)?)
        }
        .await;
        if result.is_err() {
            received.fetch_sub(size, Ordering::Relaxed);
            let _ = fs::remove_file(&part);
        }
        result
    }

    /// Finished downloads of an interrupted install are used again, anything else goes.
    fn clear_cache_except(&self, files: &[PathBuf]) {
        for entry in fs::read_dir(self.cache_dir()).into_iter().flatten().flatten() {
            if !files.contains(&entry.path()) {
                let _ = fs::remove_file(entry.path());
            }
        }
    }

    /// What removing `names` would take along. Fails when something still needs them.
    pub fn plan_removal(&self, index: &Index, names: &[String]) -> Result<Vec<String>> {
        let installed = self.list_installed();
        let held = crate::engines::packages_in_use(&self.prefix);
        let mut plan = plan_removal(index, &installed, names, &held)?;
        if let Some(name) = names.iter().find(|n| !self.has_file_list(n)) {
            bail!("{name} was installed by an older version of Prabu Code. Reinstall it once to be able to remove it.");
        }
        plan.retain(|name| self.has_file_list(name));
        Ok(plan)
    }

    pub async fn remove<F>(&self, names: &[String], mut on_log: F) -> Result<Vec<String>>
    where
        F: FnMut(String) + Send,
    {
        bootstrap_prefix(&self.prefix, &self.target_pkg)?;
        let _lock = self.lock(&mut on_log).await?;
        let plan = self.plan_removal(&self.load_index_map()?, names)?;
        let mut installed = self.list_installed();
        let mut lists = self.file_lists(&installed);
        for name in &plan {
            on_log(format!("Removing {name}"));
            self.forget(name, &mut installed, &mut lists)?;
        }
        bootstrap_prefix(&self.prefix, &self.target_pkg)?;
        Ok(plan)
    }

    /// Deletes a package's files, as far as no other package has them too, and its record.
    fn forget(
        &self,
        name: &str,
        installed: &mut Vec<InstalledPackage>,
        lists: &mut HashMap<String, FileList>,
    ) -> Result<()> {
        if let Some(list) = lists.remove(name) {
            files::remove_files(&self.prefix, &list.files, &all_files(lists));
        }
        let _ = fs::remove_file(self.file_list_path(name));
        installed.retain(|p| p.package != name);
        self.save_installed(installed)
    }
}

fn all_files(lists: &HashMap<String, FileList>) -> HashSet<&str> {
    lists.values().flat_map(|l| l.files.iter().chain(&l.config)).map(String::as_str).collect()
}

#[cfg(test)]
mod tests {
    use super::files::tests::build_deb;
    use super::*;
    use flate2::{write::GzEncoder, Compression};
    use std::sync::Mutex;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// A package server on localhost whose contents a test can change.
    #[derive(Clone, Default)]
    struct Repo(Arc<Mutex<HashMap<String, Vec<u8>>>>);

    struct Package<'a> {
        name: &'a str,
        version: &'a str,
        depends: &'a str,
        files: &'a [(&'a str, &'a str)],
    }

    impl Repo {
        fn publish(&self, packages: &[Package]) {
            let mut served = HashMap::new();
            let mut index = String::new();
            for p in packages {
                let deb = build_deb(p.files, &[]);
                let path = format!("pool/{}_{}.deb", p.name, p.version);
                index += &format!(
                    "Package: {}\nVersion: {}\nDepends: {}\nFilename: {path}\nSize: {}\nSHA256: {}\n\n",
                    p.name,
                    p.version,
                    p.depends,
                    deb.len(),
                    hex::encode(Sha256::digest(&deb)),
                );
                served.insert(format!("/{path}"), deb);
            }
            let mut gz = GzEncoder::new(Vec::new(), Compression::fast());
            gz.write_all(index.as_bytes()).unwrap();
            let list = "/dists/stable/main/binary-aarch64/Packages.gz";
            served.insert(list.into(), gz.finish().unwrap());
            *self.0.lock().unwrap() = served;
        }

        async fn serve(&self) -> String {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            let served = self.0.clone();
            tokio::spawn(async move {
                while let Ok((mut stream, _)) = listener.accept().await {
                    let served = served.clone();
                    tokio::spawn(async move {
                        let mut request = vec![0; 4096];
                        let len = stream.read(&mut request).await.unwrap_or(0);
                        let request = String::from_utf8_lossy(&request[..len]).into_owned();
                        let path = request.split(' ').nth(1).unwrap_or_default();
                        let body = served.lock().unwrap().get(path).cloned();
                        let status = if body.is_some() { "200 OK" } else { "404 Not Found" };
                        let body = body.unwrap_or_default();
                        let head = format!(
                            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = stream.write_all(head.as_bytes()).await;
                        let _ = stream.write_all(&body).await;
                    });
                }
            });
            url
        }
    }

    async fn setup() -> (tempfile::TempDir, Repo, PkgManager) {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repo::default();
        let url = repo.serve().await;
        let mut manager = PkgManager::new(dir.path().to_path_buf(), *b"com.prb.cc", Some(url.clone()));
        manager.glibc_repo_url = url;
        (dir, repo, manager)
    }

    fn names(packages: &[InstalledPackage]) -> Vec<&str> {
        packages.iter().map(|p| p.package.as_str()).collect()
    }

    const LIB_1: Package = Package {
        name: "lib",
        version: "1",
        depends: "",
        files: &[("lib/one.so", "1"), ("lib/old/data", "1")],
    };
    const LIB_2: Package =
        Package { name: "lib", version: "2", depends: "", files: &[("lib/one.so", "2")] };
    const TOOL: Package =
        Package { name: "tool", version: "1", depends: "lib", files: &[("bin/tool", "x")] };

    #[tokio::test]
    async fn installs_updates_and_removes() {
        let (dir, repo, manager) = setup().await;
        let file = |rel: &str| fs::read_to_string(dir.path().join(rel)).ok();
        repo.publish(&[LIB_1, TOOL]);

        let done = manager.install(&["tool".into()], InstallMode::Latest, |_| {}).await.unwrap();
        assert_eq!(names(&done), ["lib", "tool"]);
        let auto: Vec<bool> = manager.list_installed().iter().map(|p| p.auto).collect();
        assert_eq!(auto, [true, false]);
        assert_eq!(file("lib/one.so").as_deref(), Some("1"));

        // The old packages are gone from the server, as in a rolling repository.
        repo.publish(&[LIB_2, TOOL]);
        let done = manager.upgrade(|_| {}).await.unwrap();
        assert_eq!(names(&done), ["lib"]);
        assert_eq!(file("lib/one.so").as_deref(), Some("2"));
        assert!(!dir.path().join("lib/old").exists());
        assert!(manager.list_installed().iter().any(|p| p.package == "lib" && p.auto));

        let gone = manager.remove(&["tool".into()], |_| {}).await.unwrap();
        assert_eq!(gone, ["lib", "tool"]);
        assert!(manager.list_installed().is_empty());
        assert_eq!((file("bin/tool"), file("lib/one.so")), (None, None));
        assert!(manager.remove(&["tool".into()], |_| {}).await.is_err());
    }

    #[tokio::test]
    async fn an_outdated_list_is_refreshed_when_a_file_is_gone() {
        let (dir, repo, manager) = setup().await;
        repo.publish(&[LIB_1]);
        manager.update().await.unwrap();
        fs::write(manager.glibc_index_path(), "").unwrap();
        repo.publish(&[LIB_2]);
        let done = manager.install(&["lib".into()], InstallMode::Latest, |_| {}).await.unwrap();
        assert_eq!(done[0].version, "2");
        assert_eq!(fs::read_to_string(dir.path().join("lib/one.so")).unwrap(), "2");
    }

    #[tokio::test]
    async fn a_damaged_download_is_refused() {
        let (dir, repo, manager) = setup().await;
        repo.publish(&[LIB_1]);
        repo.0.lock().unwrap().insert("/pool/lib_1.deb".into(), b"not the package".to_vec());
        let err = manager.install(&["lib".into()], InstallMode::Latest, |_| {}).await.unwrap_err();
        assert!(format!("{err:#}").contains("checksum"), "{err:#}");
        assert!(manager.list_installed().is_empty());
        assert!(!dir.path().join("lib/one.so").exists());
    }

    #[tokio::test]
    async fn packages_without_a_file_list_have_to_be_reinstalled_before_removal() {
        let (dir, repo, manager) = setup().await;
        repo.publish(&[LIB_1]);
        manager.install(&["lib".into()], InstallMode::Latest, |_| {}).await.unwrap();
        fs::remove_file(manager.file_list_path("lib")).unwrap();
        let err = manager.remove(&["lib".into()], |_| {}).await.unwrap_err().to_string();
        assert!(err.contains("Reinstall it once"), "{err}");
        manager.install(&["lib".into()], InstallMode::Reinstall, |_| {}).await.unwrap();
        manager.remove(&["lib".into()], |_| {}).await.unwrap();
        assert!(!dir.path().join("lib/one.so").exists());
    }

    #[tokio::test]
    async fn a_second_install_waits_for_the_first() {
        let (_dir, repo, manager) = setup().await;
        repo.publish(&[LIB_1]);
        bootstrap_prefix(&manager.prefix, &manager.target_pkg).unwrap();
        let lock = manager.lock(&mut |_| {}).await.unwrap();
        let log = Arc::new(Mutex::new(Vec::new()));
        let (second, log_c) = (manager.clone(), log.clone());
        let job = tokio::spawn(async move {
            let on_log = move |line| log_c.lock().unwrap().push(line);
            second.install(&["lib".into()], InstallMode::Latest, on_log).await
        });
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(log.lock().unwrap().len(), 1);
        assert!(log.lock().unwrap()[0].starts_with("Waiting"));
        drop(lock);
        assert_eq!(job.await.unwrap().unwrap().len(), 1);
    }
}
