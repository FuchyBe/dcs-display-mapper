//! Wi-Fi tablets (prototype): DDM captures the screen area of each exported display and serves it
//! as an MJPEG stream on the local network. A tablet opens the page in its browser (QR code) and
//! picks a display. Off by default; only GET requests carrying the secret key are answered.

use std::collections::HashMap;
use std::io::Read;
use std::net::UdpSocket;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq)]
pub struct Region {
    /// URL id (letters, digits, _ and -)
    pub id: String,
    pub label: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Default)]
struct Frames {
    /// latest JPEG per region id, with its sequence number
    jpeg: HashMap<String, (u64, Arc<Vec<u8>>)>,
}

struct Shared {
    regions: RwLock<Vec<Region>>,
    frames: Mutex<Frames>,
    fresh: Condvar,
    stop: AtomicBool,
    fps: AtomicU32,
    seq: AtomicU64,
    /// region id → number of open streams
    watchers: Mutex<HashMap<String, usize>>,
    token: String,
}

pub struct Server {
    shared: Arc<Shared>,
    http: Arc<tiny_http::Server>,
    pub port: u16,
}

/// A URL-safe id for a frame: "LEFT_MFCD", "F14_TID"…
pub fn region_id(name: &str, n: u32) -> String {
    let s: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect();
    if s.is_empty() { format!("frame{n}") } else { s }
}

/// The address other devices on the network reach this PC at (no packet is sent).
pub fn local_ip() -> Option<String> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then(|| ip.to_string())
}

/// A random key for the URLs (hash of time, process and addresses).
pub fn new_token() -> String {
    use sha2::Digest;
    let here = 0u8;
    let seed = format!("{:?}{}{:p}{:?}", std::time::SystemTime::now(), std::process::id(), &here, Instant::now());
    let h = sha2::Sha256::digest(seed.as_bytes());
    h.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

impl Server {
    pub fn start(port: u16, token: &str, fps: u32) -> Result<Server, String> {
        let http = Arc::new(tiny_http::Server::http(("0.0.0.0", port)).map_err(|e| e.to_string())?);
        let shared = Arc::new(Shared {
            regions: RwLock::new(vec![]),
            frames: Mutex::new(Frames::default()),
            fresh: Condvar::new(),
            stop: AtomicBool::new(false),
            fps: AtomicU32::new(fps.clamp(5, 60)),
            seq: AtomicU64::new(0),
            watchers: Mutex::new(HashMap::new()),
            token: token.to_string(),
        });
        {
            let sh = shared.clone();
            std::thread::spawn(move || capture_loop(sh));
        }
        {
            let (sh, srv) = (shared.clone(), http.clone());
            std::thread::spawn(move || {
                while !sh.stop.load(Ordering::Relaxed) {
                    match srv.recv_timeout(Duration::from_millis(500)) {
                        Ok(Some(req)) => {
                            let sh = sh.clone();
                            std::thread::spawn(move || handle(sh, req));
                        }
                        Ok(None) => {}
                        Err(_) => break,
                    }
                }
            });
        }
        Ok(Server { shared, http, port })
    }

    pub fn set_regions(&self, r: Vec<Region>) {
        let mut cur = self.shared.regions.write().unwrap_or_else(|e| e.into_inner());
        if *cur != r {
            *cur = r;
        }
    }

    pub fn set_fps(&self, fps: u32) {
        self.shared.fps.store(fps.clamp(5, 60), Ordering::Relaxed);
    }

    /// Open streams right now.
    pub fn viewers(&self) -> usize {
        self.shared.watchers.lock().unwrap_or_else(|e| e.into_inner()).values().sum()
    }

    pub fn token(&self) -> &str {
        &self.shared.token
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        self.shared.fresh.notify_all();
        self.http.unblock();
    }
}

fn capture_loop(sh: Arc<Shared>) {
    let mut grab = crate::platform::ScreenGrab::default();
    while !sh.stop.load(Ordering::Relaxed) {
        let t0 = Instant::now();
        let wanted: Vec<Region> = {
            let w = sh.watchers.lock().unwrap_or_else(|e| e.into_inner());
            sh.regions.read().unwrap_or_else(|e| e.into_inner()).iter().filter(|r| w.get(&r.id).copied().unwrap_or(0) > 0).cloned().collect()
        };
        for r in &wanted {
            if r.w <= 0 || r.h <= 0 || r.w > 8192 || r.h > 8192 {
                continue;
            }
            if let Some(bgra) = grab.capture(r.x, r.y, r.w, r.h) {
                let mut out = Vec::with_capacity((r.w * r.h / 4) as usize);
                if jpeg_encoder::Encoder::new(&mut out, 80).encode(&bgra, r.w as u16, r.h as u16, jpeg_encoder::ColorType::Bgra).is_ok() {
                    let n = sh.seq.fetch_add(1, Ordering::Relaxed) + 1;
                    sh.frames.lock().unwrap_or_else(|e| e.into_inner()).jpeg.insert(r.id.clone(), (n, Arc::new(out)));
                }
            }
        }
        sh.fresh.notify_all();
        let period = Duration::from_millis(1000 / sh.fps.load(Ordering::Relaxed).max(1) as u64);
        let idle = if wanted.is_empty() { Duration::from_millis(200) } else { period };
        if let Some(rest) = idle.checked_sub(t0.elapsed()) {
            std::thread::sleep(rest);
        }
    }
}

fn header(k: &str, v: &str) -> tiny_http::Header {
    tiny_http::Header::from_bytes(k.as_bytes(), v.as_bytes()).unwrap()
}

fn html(body: String) -> tiny_http::Response<std::io::Cursor<Vec<u8>>> {
    tiny_http::Response::from_data(body.into_bytes()).with_header(header("Content-Type", "text/html; charset=utf-8")).with_header(header("Cache-Control", "no-store"))
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Splits "/path?k=key" into (path, key).
fn parse_url(url: &str) -> (String, String) {
    let (path, q) = url.split_once('?').unwrap_or((url, ""));
    let key = q.split('&').find_map(|kv| kv.strip_prefix("k=")).unwrap_or("").to_string();
    (path.to_string(), key)
}

fn handle(sh: Arc<Shared>, req: tiny_http::Request) {
    if *req.method() != tiny_http::Method::Get {
        let _ = req.respond(tiny_http::Response::empty(405));
        return;
    }
    let (path, key) = parse_url(req.url());
    if key != sh.token {
        let _ = req.respond(html("<h1>403</h1><p>Scan the QR code shown by DCS Display Mapper.</p>".into()).with_status_code(403));
        return;
    }
    let k = esc(&sh.token);
    let regions = sh.regions.read().unwrap_or_else(|e| e.into_inner()).clone();
    if path == "/" {
        let mut items = String::new();
        for r in &regions {
            items.push_str(&format!("<a href=\"/v/{id}?k={k}\"><b>{l}</b><span>{w}×{h}</span></a>", id = esc(&r.id), l = esc(&r.label), w = r.w, h = r.h));
        }
        if items.is_empty() {
            items = "<p>No exported display is placed yet.</p>".into();
        }
        let _ = req.respond(html(format!(
            "<!doctype html><html><head><meta name=viewport content=\"width=device-width,initial-scale=1\"><title>DCS Display Mapper</title><style>body{{background:#0b0f0e;color:#d8e2df;font:16px system-ui;margin:0;padding:18px}}h1{{font-size:20px;color:#3ddc97}}a{{display:flex;justify-content:space-between;padding:16px;margin:8px 0;background:#141b19;border:1px solid #24302c;border-radius:8px;color:#d8e2df;text-decoration:none}}span{{color:#7d8c87}}</style></head><body><h1>DCS Display Mapper</h1>{items}</body></html>"
        )));
        return;
    }
    if let Some(id) = path.strip_prefix("/v/") {
        let Some(r) = regions.iter().find(|r| r.id == id) else {
            let _ = req.respond(html("<h1>404</h1>".into()).with_status_code(404));
            return;
        };
        let _ = req.respond(html(format!(
            "<!doctype html><html><head><meta name=viewport content=\"width=device-width,initial-scale=1,user-scalable=no\"><title>{l}</title><style>html,body{{margin:0;height:100%;background:#000;overflow:hidden}}img{{width:100%;height:100%;object-fit:contain;display:block}}#b{{position:fixed;left:8px;top:8px;color:#555;font:12px system-ui;text-decoration:none}}</style></head><body><a id=b href=\"/?k={k}\">‹ {l}</a><img id=i src=\"/s/{id}?k={k}\"><script>var i=document.getElementById('i');i.onerror=function(){{setTimeout(function(){{i.src='/s/{id}?k={k}&t='+Date.now()}},1000)}};document.body.onclick=function(){{if(document.documentElement.requestFullscreen)document.documentElement.requestFullscreen()}};setTimeout(function(){{document.getElementById('b').style.display='none'}},4000)</script></body></html>",
            l = esc(&r.label),
            id = esc(&r.id)
        )));
        return;
    }
    if let Some(id) = path.strip_prefix("/s/") {
        if !regions.iter().any(|r| r.id == id) {
            let _ = req.respond(tiny_http::Response::empty(404));
            return;
        }
        let stream = Mjpeg::new(sh.clone(), id.to_string());
        let resp = tiny_http::Response::new(
            200.into(),
            vec![header("Content-Type", "multipart/x-mixed-replace; boundary=ddmframe"), header("Cache-Control", "no-store")],
            stream,
            None,
            None,
        );
        let _ = req.respond(resp);
        return;
    }
    let _ = req.respond(tiny_http::Response::empty(404));
}

/// The body of one MJPEG stream: blocks for each new frame of its region.
struct Mjpeg {
    sh: Arc<Shared>,
    id: String,
    last: u64,
    buf: Vec<u8>,
    pos: usize,
}

impl Mjpeg {
    fn new(sh: Arc<Shared>, id: String) -> Mjpeg {
        *sh.watchers.lock().unwrap_or_else(|e| e.into_inner()).entry(id.clone()).or_insert(0) += 1;
        Mjpeg { sh, id, last: 0, buf: vec![], pos: 0 }
    }
}

impl Drop for Mjpeg {
    fn drop(&mut self) {
        if let Some(n) = self.sh.watchers.lock().unwrap_or_else(|e| e.into_inner()).get_mut(&self.id) {
            *n = n.saturating_sub(1);
        }
    }
}

impl Read for Mjpeg {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        if self.pos >= self.buf.len() {
            let mut g = self.sh.frames.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if self.sh.stop.load(Ordering::Relaxed) {
                    return Ok(0);
                }
                if let Some((n, jpg)) = g.jpeg.get(&self.id) {
                    if *n != self.last {
                        self.last = *n;
                        let jpg = jpg.clone();
                        self.buf = format!("--ddmframe\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\n\r\n", jpg.len()).into_bytes();
                        self.buf.extend_from_slice(&jpg);
                        self.buf.extend_from_slice(b"\r\n");
                        self.pos = 0;
                        break;
                    }
                }
                g = self.sh.fresh.wait_timeout(g, Duration::from_secs(2)).unwrap_or_else(|e| e.into_inner()).0;
            }
        }
        let n = (self.buf.len() - self.pos).min(out.len());
        out[..n].copy_from_slice(&self.buf[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

/// QR code of `text` as rows of dark (true) modules, with a quiet zone.
pub fn qr(text: &str) -> Option<Vec<Vec<bool>>> {
    let code = qrcode::QrCode::new(text.as_bytes()).ok()?;
    let w = code.width();
    let colors = code.to_colors();
    let q = 2;
    let mut rows = vec![vec![false; w + 2 * q]; w + 2 * q];
    for y in 0..w {
        for x in 0..w {
            rows[y + q][x + q] = colors[y * w + x] == qrcode::Color::Dark;
        }
    }
    Some(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpStream;

    fn get(port: u16, path: &str) -> (String, Vec<u8>) {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        write!(s, "GET {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n").unwrap();
        let mut r = BufReader::new(s);
        let mut status = String::new();
        r.read_line(&mut status).unwrap();
        let mut body = vec![0u8; 200_000];
        let mut got = 0;
        let t = Instant::now();
        while got < body.len() && t.elapsed() < Duration::from_secs(3) {
            match r.read(&mut body[got..]) {
                Ok(0) | Err(_) => break,
                Ok(n) => got += n,
            }
            if status.contains("200") && path.starts_with("/s/") && body[..got].windows(2).filter(|w| w == b"\xff\xd9").count() >= 2 {
                break;
            }
        }
        body.truncate(got);
        (status, body)
    }

    #[test]
    fn serves_pages_and_frames() {
        let port = 18790 + (std::process::id() % 1000) as u16;
        let srv = Server::start(port, "abc123", 30).unwrap();
        srv.set_regions(vec![Region { id: "LEFT_MFCD".into(), label: "LEFT_MFCD".into(), x: 0, y: 0, w: 64, h: 48 }]);
        assert!(get(port, "/?k=nope").0.contains("403"));
        let (st, body) = get(port, "/?k=abc123");
        assert!(st.contains("200") && String::from_utf8_lossy(&body).contains("/v/LEFT_MFCD?k=abc123"));
        assert!(get(port, "/v/OTHER?k=abc123").0.contains("404"));
        let (st, body) = get(port, "/s/LEFT_MFCD?k=abc123");
        assert!(st.contains("200"), "{st}");
        let text = String::from_utf8_lossy(&body);
        assert!(text.contains("--ddmframe") && text.contains("image/jpeg"));
        assert!(body.windows(3).any(|w| w == b"\xff\xd8\xff"), "a JPEG frame");
        drop(srv);
        assert_eq!(region_id("F14 TID/x", 3), "F14_TID_x");
        assert_eq!(parse_url("/s/A?t=1&k=zz"), ("/s/A".into(), "zz".into()));
        assert_eq!(new_token().len(), 16);
        assert!(qr("http://192.168.1.10:8790/?k=abc").unwrap().len() > 20);
    }
}
