use anyhow::{Context, Result};
use axum::http::{header, HeaderMap};
use rand::RngCore;
use std::path::Path;

pub const COOKIE_NAME: &str = "prabu_session";

#[derive(Clone)]
pub struct AuthState {
    pub token: String,
    pub bind_host: String,
}

impl AuthState {
    pub fn load_or_generate(
        token_file: Option<&Path>,
        env_token: Option<String>,
        bind_host: String,
    ) -> Result<Self> {
        let token = if let Some(t) = env_token.filter(|s| !s.trim().is_empty()) {
            t.trim().to_string()
        } else if let Some(path) = token_file {
            if path.exists() {
                let existing = std::fs::read_to_string(path)
                    .with_context(|| format!("read token file {}", path.display()))?
                    .trim()
                    .to_string();
                if existing.len() >= 32 {
                    existing
                } else {
                    write_new_token(path)?
                }
            } else {
                write_new_token(path)?
            }
        } else {
            generate_hex_token()
        };

        Ok(Self { token, bind_host })
    }

    pub fn verify_token(&self, candidate: &str) -> bool {
        constant_time_eq(self.token.as_bytes(), candidate.as_bytes())
    }

    pub fn extract_token(&self, headers: &HeaderMap, query_token: Option<&str>) -> Option<String> {
        if let Some(auth) = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) {
            if let Some(rest) = auth.strip_prefix("Bearer ").or_else(|| auth.strip_prefix("bearer ")) {
                let t = rest.trim();
                if !t.is_empty() {
                    return Some(t.to_string());
                }
            }
        }
        if let Some(cookie_hdr) = headers.get(header::COOKIE).and_then(|v| v.to_str().ok()) {
            for part in cookie_hdr.split(';') {
                if let Some((k, v)) = part.trim().split_once('=') {
                    if k.trim() == COOKIE_NAME {
                        let t = v.trim();
                        if !t.is_empty() {
                            return Some(t.to_string());
                        }
                    }
                }
            }
        }
        if let Some(qt) = query_token.filter(|s| !s.trim().is_empty()) {
            return Some(qt.trim().to_string());
        }
        None
    }

    pub fn is_authorized(&self, headers: &HeaderMap, query_token: Option<&str>) -> bool {
        self.extract_token(headers, query_token)
            .map(|t| self.verify_token(&t))
            .unwrap_or(false)
    }

    /// Defends against DNS rebinding and cross-origin CSRF requests on localhost.
    pub fn verify_host_and_origin(&self, headers: &HeaderMap) -> bool {
        if let Some(host) = headers.get(header::HOST).and_then(|v| v.to_str().ok()) {
            let bare = strip_port(host);
            if !self.is_allowed_host(bare) {
                return false;
            }
        }
        if let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) {
            let o = origin.trim();
            if !o.is_empty() && o != "null" {
                let after_scheme = o
                    .strip_prefix("http://")
                    .or_else(|| o.strip_prefix("https://"))
                    .unwrap_or(o);
                let authority = after_scheme.split('/').next().unwrap_or(after_scheme);
                let bare = strip_port(authority);
                if !self.is_allowed_host(bare) {
                    return false;
                }
            }
        }
        true
    }

    fn is_allowed_host(&self, host: &str) -> bool {
        let h = host.to_ascii_lowercase();
        h == "127.0.0.1"
            || h == "localhost"
            || h == "::1"
            || h == "[::1]"
            || h == self.bind_host.to_ascii_lowercase()
            || self.bind_host == "0.0.0.0"
    }

    pub fn cookie_header(&self) -> String {
        format!(
            "{COOKIE_NAME}={}; Path=/; HttpOnly; SameSite=Strict",
            self.token
        )
    }
}

fn strip_port(authority: &str) -> &str {
    if let Some(rest) = authority.strip_prefix('[') {
        if let Some(end) = rest.find(']') {
            return &authority[..end + 2];
        }
        return authority;
    }
    authority.split(':').next().unwrap_or(authority)
}

fn generate_hex_token() -> String {
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    hex::encode(bytes)
}

fn write_new_token(path: &Path) -> Result<String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let token = generate_hex_token();
    std::fs::write(path, &token)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(token)
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}
