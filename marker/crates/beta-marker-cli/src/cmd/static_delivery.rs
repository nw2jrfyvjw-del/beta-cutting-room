//! Negotiation for public static assets only. API/authentication responses keep their existing path.
use hyper::{body::Bytes, header::HeaderMap};
use std::{
    collections::hash_map::DefaultHasher,
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
};

#[derive(Clone, Copy)]
pub struct Preferences {
    br: f64,
    gzip: f64,
}
fn quality(headers: &HeaderMap, wanted: &str) -> f64 {
    let mut explicit = None;
    let mut wildcard = 0.0;
    for part in headers
        .get_all("accept-encoding")
        .iter()
        .filter_map(|h| h.to_str().ok())
        .flat_map(|h| h.split(','))
    {
        let mut bits = part.split(';');
        let name = bits.next().unwrap_or("").trim();
        let q = bits
            .find_map(|p| {
                let (k, v) = p.split_once('=')?;
                k.trim()
                    .eq_ignore_ascii_case("q")
                    .then(|| v.trim().parse::<f64>().unwrap_or(0.0))
            })
            .unwrap_or(1.0);
        let q = if q.is_finite() && (0.0..=1.0).contains(&q) {
            q
        } else {
            0.0
        };
        if name.eq_ignore_ascii_case(wanted) {
            explicit = Some(q);
        } else if name == "*" {
            wildcard = q;
        }
    }
    explicit.unwrap_or(wildcard)
}
impl Preferences {
    pub fn new(headers: &HeaderMap) -> Self {
        Self {
            br: quality(headers, "br"),
            gzip: quality(headers, "gzip"),
        }
    }
    pub fn gzip(self) -> bool {
        self.gzip > 0.0
    }
    pub fn select(self, file: &Path) -> Option<(Bytes, &'static str)> {
        let mut order = [("br", self.br), ("gzip", self.gzip)];
        order.sort_by(|a, b| b.1.total_cmp(&a.1));
        for (encoding, q) in order {
            if q <= 0.0 {
                continue;
            }
            let suffix = if encoding == "br" { ".br" } else { ".gz" };
            let suffix = if file.extension().and_then(|x| x.to_str()) == Some("html") {
                format!(".server{suffix}")
            } else {
                suffix.into()
            };
            let mut name = file.as_os_str().to_os_string();
            name.push(suffix);
            let sidecar = PathBuf::from(name);
            let Ok(real) = sidecar.canonicalize() else {
                continue;
            };
            let Ok(base) = file.canonicalize() else {
                continue;
            };
            if real.parent() != base.parent() {
                continue;
            }
            let (Ok(meta), Ok(original)) = (real.metadata(), base.metadata()) else {
                continue;
            };
            if meta.modified().ok()? < original.modified().ok()? {
                continue;
            }
            if let Ok(bytes) = std::fs::read(real) {
                return Some((Bytes::from(bytes), encoding));
            }
        }
        None
    }
}
pub fn immutable(path: &str) -> bool {
    if path.contains("/assets/") {
        return true;
    }
    let file = path.rsplit('/').next().unwrap_or("");
    let stem = file.rsplit_once('.').map_or("", |x| x.0);
    path.contains("/wasm/")
        && stem.rsplit_once('-').is_some_and(|(_, hash)| {
            hash.len() == 16 && hash.bytes().all(|b| b.is_ascii_hexdigit())
        })
}
pub fn etag(body: &[u8], encoding: &str) -> String {
    let mut h = DefaultHasher::new();
    body.hash(&mut h);
    format!("W/\"{:016x}-{encoding}\"", h.finish())
}
pub fn unchanged(header: Option<&str>, etag: &str) -> bool {
    header.is_some_and(|h| {
        h.split(',').any(|x| {
            let x = x.trim();
            x == "*" || x.trim_start_matches("W/") == etag.trim_start_matches("W/")
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn honors_quality_and_explicit_refusal() {
        let mut h = HeaderMap::new();
        h.insert("accept-encoding", "gzip;q=0.5, br;q=1".parse().unwrap());
        let p = Preferences::new(&h);
        assert!(p.br > p.gzip);
        h.insert(
            "accept-encoding",
            "*;q=1, br;q=0, gzip;q=0.00".parse().unwrap(),
        );
        let p = Preferences::new(&h);
        assert_eq!(p.br, 0.0);
        assert!(!p.gzip());
    }
    #[test]
    fn immutable_only_content_addressed_engines_and_vite_assets() {
        assert!(immutable("/app/assets/editor-Abcd1234.js"));
        assert!(immutable("/wasm/beta_marker_bg-0123456789abcdef.wasm"));
        assert!(!immutable("/wasm/beta_marker_bg.wasm"));
        assert!(!immutable("/sw.js"));
    }
    #[test]
    fn conditional_requests_do_not_mix_representations() {
        let br = etag(b"same source", "br");
        let gz = etag(b"same source", "gzip");
        assert_ne!(br, gz);
        assert!(unchanged(Some(&br), &br));
        assert!(!unchanged(Some(&br), &gz));
        assert!(unchanged(Some("*"), &br));
    }
}
