//! Shows a local dev server inside the app.
//!
//! The previewed page runs code that is not ours, so it is served from a port of its own.
//! To the browser that is another origin, which cannot read the app's token or its pages.

use anyhow::{bail, Context, Result};
use axum::body::{to_bytes, Body};
use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, HeaderName, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use regex::Regex;
use serde::Serialize;
use serde_json::json;
use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

const MAX_REQUEST_BYTES: usize = 16 * 1024 * 1024;
const MAX_HTML_BYTES: usize = 4 * 1024 * 1024;
const MAX_OPEN_PREVIEWS: usize = 8;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PreviewServer {
    pub port: u16,
    pub url: String,
    pub source: String,
    pub label: String,
}

fn url_port_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"https?://(?:127\.0\.0\.1|localhost|0\.0\.0\.0|\[::1?\]):(\d{4,5})").unwrap()
    })
}

fn infer_label(port: u16, context: &str) -> String {
    let low = context.to_ascii_lowercase();
    if low.contains("vite") {
        return "Vite".into();
    }
    if low.contains("next.js") || low.contains("nextjs") {
        return "Next.js".into();
    }
    if low.contains("astro") {
        return "Astro".into();
    }
    if low.contains("webpack") {
        return "Webpack".into();
    }
    if low.contains("python") || low.contains("flask") || low.contains("uvicorn") {
        return "Python Server".into();
    }
    match port {
        5173 | 5174 => "Vite".into(),
        3000 | 3001 => "Dev Server".into(),
        4173 => "Preview Build".into(),
        8000 | 8080 | 8888 => "HTTP Server".into(),
        _ => format!("Port {port}"),
    }
}

fn is_loopback_or_wildcard_v4(hex_ip: &str) -> bool {
    // /proc/net/tcp encodes IPv4 little-endian: 127.0.0.1 -> 0100007F, 0.0.0.0 -> 00000000
    hex_ip == "0100007F" || hex_ip == "00000000"
}

fn is_loopback_or_wildcard_v6(hex_ip: &str) -> bool {
    hex_ip == "00000000000000000000000000000000"
        || hex_ip == "00000000000000000000000001000000"
}

fn parse_proc_net_tcp(content: &str, is_v6: bool, daemon_port: u16, out: &mut BTreeMap<u16, PreviewServer>) {
    for line in content.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 4 || cols[3] != "0A" {
            continue; // LISTEN state only
        }
        let Some((ip_hex, port_hex)) = cols[1].split_once(':') else {
            continue;
        };
        let ip_ok = if is_v6 {
            is_loopback_or_wildcard_v6(ip_hex)
        } else {
            is_loopback_or_wildcard_v4(ip_hex)
        };
        if !ip_ok {
            continue;
        }
        let Ok(port) = u16::from_str_radix(port_hex, 16) else {
            continue;
        };
        if port < 1024 || port == daemon_port {
            continue;
        }
        out.entry(port).or_insert_with(|| PreviewServer {
            port,
            url: format!("http://127.0.0.1:{port}"),
            source: "proc".into(),
            label: infer_label(port, ""),
        });
    }
}

/// `listening` holds the ports of the app's own programs with their commands. The rest of the
/// device can only be asked before Android 10.
pub fn discover_local_servers(
    daemon_port: u16,
    listening: &[(u16, String)],
    pty_snapshots: &[(String, String)],
) -> Vec<PreviewServer> {
    let mut found: BTreeMap<u16, PreviewServer> = BTreeMap::new();
    for (port, command) in listening.iter().filter(|(p, _)| *p >= 1024 && *p != daemon_port) {
        found.entry(*port).or_insert_with(|| PreviewServer {
            port: *port,
            url: format!("http://127.0.0.1:{port}"),
            source: "proc".into(),
            label: infer_label(*port, command),
        });
    }

    if let Ok(tcp) = std::fs::read_to_string("/proc/net/tcp") {
        parse_proc_net_tcp(&tcp, false, daemon_port, &mut found);
    }
    if let Ok(tcp6) = std::fs::read_to_string("/proc/net/tcp6") {
        parse_proc_net_tcp(&tcp6, true, daemon_port, &mut found);
    }

    let re = url_port_regex();
    for (_pty_id, snap) in pty_snapshots {
        for cap in re.captures_iter(snap) {
            if let Some(m) = cap.get(1) {
                if let Ok(port) = m.as_str().parse::<u16>() {
                    if port >= 1024 && port != daemon_port {
                        let label = infer_label(port, snap);
                        found
                            .entry(port)
                            .and_modify(|s| {
                                if s.source == "proc" && label != format!("Port {port}") {
                                    s.label = label.clone();
                                    s.source = "proc+pty".into();
                                }
                            })
                            .or_insert_with(|| PreviewServer {
                                port,
                                url: format!("http://127.0.0.1:{port}"),
                                source: "pty".into(),
                                label,
                            });
                    }
                }
            }
        }
    }

    found.into_values().collect()
}

pub fn parse_daemon_port(daemon_url: &str) -> u16 {
    daemon_url
        .trim_end_matches('/')
        .rsplit(':')
        .next()
        .and_then(|p| p.parse::<u16>().ok())
        .unwrap_or(45207)
}

const DESIGN_MODE_SCRIPT: &str = r#"<script data-prabu-design="1">
(function(){
  if (window.__prabuDesignLoaded) return;
  window.__prabuDesignLoaded = true;
  var active = false;
  var appOrigin = null;
  var overlay = null;
  var tip = null;

  function ensureOverlay(){
    if (overlay) return;
    overlay = document.createElement('div');
    overlay.style.cssText = 'position:fixed;pointer-events:none;z-index:2147483646;border:2px solid #111112;background:rgba(17,17,18,0.08);box-shadow:0 0 0 1px rgba(255,255,255,0.85);display:none;transition:all 60ms ease;';
    tip = document.createElement('div');
    tip.style.cssText = 'position:fixed;pointer-events:none;z-index:2147483647;background:#111112;color:#fff;font:11px/1.3 monospace;padding:2px 6px;border-radius:4px;display:none;max-width:260px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;';
    document.documentElement.appendChild(overlay);
    document.documentElement.appendChild(tip);
  }

  function selectorFor(el){
    if (!el || el.nodeType !== 1) return '';
    if (el.id) return '#' + el.id;
    var parts = [];
    var cur = el;
    for (var i = 0; i < 4 && cur && cur.nodeType === 1 && cur !== document.body; i++) {
      var seg = cur.tagName.toLowerCase();
      if (typeof cur.className === 'string' && cur.className.trim()) {
        var cls = cur.className.trim().split(/\s+/).slice(0, 2).join('.');
        if (cls) seg += '.' + cls;
      }
      parts.unshift(seg);
      cur = cur.parentElement;
    }
    return parts.join(' > ') || el.tagName.toLowerCase();
  }

  function highlight(el){
    if (!el || el === overlay || el === tip || el === document.documentElement) return;
    ensureOverlay();
    var r = el.getBoundingClientRect();
    overlay.style.display = 'block';
    overlay.style.left = r.left + 'px';
    overlay.style.top = r.top + 'px';
    overlay.style.width = r.width + 'px';
    overlay.style.height = r.height + 'px';
    tip.textContent = selectorFor(el) + ' (' + Math.round(r.width) + 'x' + Math.round(r.height) + ')';
    tip.style.display = 'block';
    tip.style.left = Math.max(4, Math.min(r.left, window.innerWidth - 220)) + 'px';
    tip.style.top = Math.max(4, r.top > 24 ? r.top - 22 : r.bottom + 4) + 'px';
  }

  function hide(){
    if (overlay) overlay.style.display = 'none';
    if (tip) tip.style.display = 'none';
  }

  function onMove(e){
    if (!active) return;
    highlight(e.target);
  }

  function onClick(e){
    if (!active) return;
    var el = e.target;
    if (!el || el === overlay || el === tip) return;
    e.preventDefault();
    e.stopPropagation();
    var r = el.getBoundingClientRect();
    var cs = window.getComputedStyle(el);
    var html = (el.outerHTML || '').slice(0, 800);
    var classes = typeof el.className === 'string' ? el.className.trim().split(/\s+/).filter(Boolean) : [];
    var payload = {
      type: 'prabu:element-picked',
      element: {
        selector: selectorFor(el),
        tag: el.tagName.toLowerCase(),
        id: el.id || '',
        classes: classes,
        text: (el.innerText || el.textContent || '').trim().slice(0, 140),
        rect: { width: Math.round(r.width), height: Math.round(r.height) },
        styles: {
          display: cs.display,
          color: cs.color,
          backgroundColor: cs.backgroundColor,
          fontSize: cs.fontSize,
          fontWeight: cs.fontWeight,
          padding: cs.padding,
          margin: cs.margin,
          borderRadius: cs.borderRadius
        },
        html: html
      }
    };
    window.parent.postMessage(payload, appOrigin);
  }

  window.addEventListener('mousemove', onMove, true);
  window.addEventListener('click', onClick, true);
  window.addEventListener('message', function(e){
    if (e.source !== window.parent) return;
    if (e.data && e.data.type === 'prabu:design-mode') {
      appOrigin = e.origin;
      active = Boolean(e.data.enabled);
      if (!active) hide();
    }
  });
})();
</script>"#;

fn add_design_script(html: &str) -> String {
    let mut page = html.to_string();
    match page.to_ascii_lowercase().rfind("</body>") {
        Some(pos) => page.insert_str(pos, DESIGN_MODE_SCRIPT),
        None => page.push_str(DESIGN_MODE_SCRIPT),
    }
    page
}

fn is_hop_by_hop_or_blocked(name: &str) -> bool {
    matches!(
        name,
        "connection"
            | "keep-alive"
            | "proxy-authenticate"
            | "proxy-authorization"
            | "te"
            | "trailer"
            | "transfer-encoding"
            | "upgrade"
            | "host"
            | "content-length"
            | "content-encoding"
            | "x-frame-options"
            | "content-security-policy"
            | "content-security-policy-report-only"
    )
}

/// The previews open right now, each listening on its own loopback port.
#[derive(Clone, Default)]
pub struct PreviewProxies {
    open: Arc<tokio::sync::Mutex<Vec<OpenPreview>>>,
}

struct OpenPreview {
    target: u16,
    port: u16,
    server: JoinHandle<()>,
}

impl Drop for OpenPreview {
    fn drop(&mut self) {
        self.server.abort();
    }
}

impl PreviewProxies {
    /// Returns the port that shows the dev server on `target`, opening it if needed.
    pub async fn open(&self, target: u16, daemon_port: u16) -> Result<u16> {
        let mut open = self.open.lock().await;
        if target < 1024 || target == daemon_port || open.iter().any(|p| p.port == target) {
            bail!("preview port {target} is not allowed");
        }
        open.retain(|p| !p.server.is_finished());
        if let Some(found) = open.iter().find(|p| p.target == target) {
            return Ok(found.port);
        }

        let listener = bind(target).await.context("open a port for the preview")?;
        let port = listener.local_addr()?.port();
        let proxy = Proxy {
            target,
            port,
            client: reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(5))
                .read_timeout(Duration::from_secs(60))
                .redirect(reqwest::redirect::Policy::none())
                .build()?,
        };
        let app = Router::new().fallback(forward).with_state(proxy);
        let server = tokio::spawn(async move {
            if let Err(e) = axum::serve(listener, app).await {
                tracing::warn!("preview of port {target} stopped: {e}");
            }
        });
        if open.len() >= MAX_OPEN_PREVIEWS {
            open.remove(0);
        }
        open.push(OpenPreview { target, port, server });
        Ok(port)
    }

    pub async fn ports(&self) -> Vec<u16> {
        self.open.lock().await.iter().map(|p| p.port).collect()
    }
}

/// Prefers the same port every time, so that a page finds its `localStorage` again.
async fn bind(target: u16) -> std::io::Result<TcpListener> {
    match TcpListener::bind(("127.0.0.1", 49_152 + target % 16_000)).await {
        Ok(listener) => Ok(listener),
        Err(_) => TcpListener::bind(("127.0.0.1", 0)).await,
    }
}

#[derive(Clone)]
struct Proxy {
    target: u16,
    port: u16,
    client: reqwest::Client,
}

impl Proxy {
    /// The page believes it lives on the preview port, the dev server on its own.
    fn to_target(&self, value: &str) -> String {
        replace_origin(value, self.port, &format!("http://127.0.0.1:{}", self.target))
    }

    fn to_page(&self, location: &str) -> String {
        replace_origin(location, self.target, &format!("http://127.0.0.1:{}", self.port))
    }
}

/// Swaps the origin of `url` when it is a loopback address on `port`.
fn replace_origin(url: &str, port: u16, origin: &str) -> String {
    for host in ["127.0.0.1", "localhost"] {
        if let Some(rest) = url.strip_prefix(&format!("http://{host}:{port}")) {
            if rest.is_empty() || rest.starts_with(['/', '?', '#']) {
                return format!("{origin}{rest}");
            }
        }
    }
    url.to_string()
}

fn is_loopback_host(headers: &HeaderMap) -> bool {
    headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .and_then(|host| host.split(':').next())
        .is_some_and(|host| host == "127.0.0.1" || host == "localhost")
}

async fn forward(State(proxy): State<Proxy>, req: Request) -> Response {
    // Keeps websites from reaching the dev server through a name that points here.
    if !is_loopback_host(req.headers()) {
        return preview_error(StatusCode::FORBIDDEN, "forbidden host");
    }
    let (parts, body) = req.into_parts();
    let Ok(body) = to_bytes(body, MAX_REQUEST_BYTES).await else {
        return preview_error(StatusCode::PAYLOAD_TOO_LARGE, "request body exceeds 16 MiB");
    };

    let path = parts.uri.path_and_query().map_or("/", |p| p.as_str());
    let url = format!("http://127.0.0.1:{}{path}", proxy.target);
    let mut upstream = proxy.client.request(parts.method, &url);
    for (name, value) in &parts.headers {
        if is_hop_by_hop_or_blocked(name.as_str()) || name == header::ACCEPT_ENCODING {
            continue;
        }
        match (name, value.to_str()) {
            (&header::ORIGIN | &header::REFERER, Ok(v)) => {
                upstream = upstream.header(name, proxy.to_target(v));
            }
            _ => upstream = upstream.header(name, value),
        }
    }
    if !body.is_empty() {
        upstream = upstream.body(body);
    }
    let resp = match upstream.send().await {
        Ok(resp) => resp,
        Err(e) => {
            let msg = format!("nothing answered on 127.0.0.1:{}: {e}", proxy.target);
            return preview_error(StatusCode::BAD_GATEWAY, &msg);
        }
    };

    let status = resp.status();
    let mut headers = HeaderMap::new();
    for (name, value) in resp.headers() {
        if is_hop_by_hop_or_blocked(name.as_str()) {
            continue;
        }
        let moved = (name == header::LOCATION)
            .then(|| HeaderValue::from_str(&proxy.to_page(value.to_str().ok()?)).ok())
            .flatten();
        headers.append(HeaderName::clone(name), moved.unwrap_or_else(|| value.clone()));
    }

    let is_html = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.to_ascii_lowercase().contains("text/html"));
    let body = if is_html {
        let html = match resp.bytes().await {
            Ok(bytes) if bytes.len() <= MAX_HTML_BYTES => bytes,
            Ok(_) => return preview_error(StatusCode::BAD_GATEWAY, "the page exceeds 4 MiB"),
            Err(e) => return preview_error(StatusCode::BAD_GATEWAY, &format!("page cut off: {e}")),
        };
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/html; charset=utf-8"),
        );
        Body::from(add_design_script(&String::from_utf8_lossy(&html)))
    } else {
        Body::from_stream(resp.bytes_stream())
    };
    (status, headers, body).into_response()
}

fn preview_error(status: StatusCode, msg: &str) -> Response {
    (status, Json(json!({ "error": msg }))).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovers_pty_servers_and_excludes_daemon_port() {
        let snaps = vec![
            (
                "pty-1".into(),
                "VITE v5.4 ready\n  Local: http://localhost:5173/\n  Ignore: http://127.0.0.1:45207/\n".into(),
            ),
            (
                "pty-2".into(),
                "Serving on http://127.0.0.1:8080/api".into(),
            ),
        ];
        let listening = [(8000, "python app.py".into()), (45207, "daemon".into()), (22, "x".into())];
        let list = discover_local_servers(45207, &listening, &snaps);
        assert!(list.iter().any(|s| s.port == 8000 && s.label == "Python Server"));
        assert!(!list.iter().any(|s| s.port == 22));
        assert!(list.iter().any(|s| s.port == 5173 && s.label == "Vite"));
        assert!(list.iter().any(|s| s.port == 8080));
        assert!(!list.iter().any(|s| s.port == 45207));
    }

    async fn serve(app: Router) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move { axum::serve(listener, app).await });
        port
    }

    #[tokio::test]
    async fn page_keeps_its_own_paths_cookies_and_redirects() {
        use axum::routing::{get, post};
        let app = Router::new()
            .route(
                "/",
                get(|| async {
                    let page = "<html><body><script src=\"/main.js\"></script></body></html>";
                    ([(header::CONTENT_TYPE, "text/html")], page)
                }),
            )
            .route("/api/health", get(|| async { "from the dev server" }))
            .route(
                "/login",
                post(|headers: HeaderMap| async move {
                    let sent = |name| headers.get(name).unwrap().to_str().unwrap().to_string();
                    let origin = sent(header::ORIGIN);
                    let back = format!("{origin}/home");
                    (
                        StatusCode::FOUND,
                        [(header::LOCATION, back), (header::SET_COOKIE, sent(header::COOKIE))],
                    )
                }),
            );
        let target = serve(app).await;
        let previews = PreviewProxies::default();
        let port = previews.open(target, 45207).await.unwrap();
        assert_ne!(port, target);
        assert_eq!(previews.open(target, 45207).await.unwrap(), port);
        let page = format!("http://127.0.0.1:{port}");

        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap();
        let html = http.get(&page).send().await.unwrap().text().await.unwrap();
        assert!(html.contains("src=\"/main.js\"") && html.contains("prabu:element-picked"));
        // This path belongs to the page, not to the daemon's API.
        let health = http.get(format!("{page}/api/health")).send().await.unwrap();
        assert_eq!(health.text().await.unwrap(), "from the dev server");

        let login = http
            .post(format!("{page}/login"))
            .header("origin", &page)
            .header("cookie", "app=1")
            .send()
            .await
            .unwrap();
        // The dev server saw its own origin, and the redirect stays inside the preview.
        assert_eq!(login.headers()["location"], format!("{page}/home"));
        assert_eq!(login.headers()["set-cookie"], "app=1");

        let rebound = http.get(&page).header("host", "evil.example").send().await.unwrap();
        assert_eq!(rebound.status(), 403);
    }

    #[tokio::test]
    async fn refuses_the_daemon_itself_and_other_previews() {
        let previews = PreviewProxies::default();
        assert!(previews.open(45207, 45207).await.is_err());
        assert!(previews.open(80, 45207).await.is_err());
        let port = previews.open(5173, 45207).await.unwrap();
        assert!(previews.open(port, 45207).await.is_err());
        assert_eq!(previews.ports().await, vec![port]);
    }
}
