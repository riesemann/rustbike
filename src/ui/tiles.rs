//! Asynchronous tile store: fetches XYZ raster tiles, keeps them in a disk
//! cache, decodes them off the UI thread and hands back egui textures.
//!
//! Design notes (these are the bits Rustbike needs to reuse):
//! * Decoding/HTTP happens on plain `std::thread` workers — the egui update
//!   loop must never block. Results come back over a channel and are turned
//!   into textures on the UI thread.
//! * The disk cache is the offline story: a tile that is already cached is
//!   read from disk and never requested again, so the second start works
//!   without network for everything already visited.
//! * Every request carries a meaningful `User-Agent` (OSM policy requirement).

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use egui::{ColorImage, TextureHandle, TextureOptions};

use crate::config::Tiles as TileConfig;

/// Identity of a single XYZ tile.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct TileId {
    pub z: u8,
    pub x: u32,
    pub y: u32,
}

impl TileId {
    pub fn new(z: u8, x: u32, y: u32) -> Self {
        Self { z, x, y }
    }

    /// Human-readable key, also used to name the egui texture.
    pub fn key(&self) -> String {
        format!("{}/{}/{}", self.z, self.x, self.y)
    }
}

enum TileState {
    Loading,
    Ready(TextureHandle),
    Failed(String),
}

struct Request {
    id: TileId,
}

struct Response {
    id: TileId,
    image: Result<ColorImage, String>,
}

/// Upper bound on cached textures; beyond this the cache is dropped wholesale.
/// Crude but bounded — a real app would evict by distance from the viewport.
const MAX_CACHED_TILES: usize = 2048;
/// Number of parallel tile workers.
const WORKERS: usize = 4;

pub struct TileStore {
    config: Arc<TileConfig>,
    cache_dir: PathBuf,
    tiles: HashMap<TileId, TileState>,
    requested: HashSet<TileId>,
    req_tx: Sender<Request>,
    res_rx: Receiver<Response>,
    loaded: usize,
    failed: usize,
    cache_hits: usize,
}

impl TileStore {
    /// Create the store and start its worker threads.
    pub fn new(config: TileConfig, cache_dir: PathBuf) -> Self {
        // One directory per source: a cached tile belongs to the template that
        // produced it. Without this, switching `[tiles] url_template` keeps
        // showing the old source's tiles straight from disk.
        let slug = source_slug(&config.url_template);
        adopt_flat_cache(&cache_dir, &slug);
        let cache_dir = cache_dir.join(slug);
        let config = Arc::new(config);
        let (req_tx, req_rx) = channel::<Request>();
        let (res_tx, res_rx) = channel::<Response>();
        let req_rx = Arc::new(std::sync::Mutex::new(req_rx));

        for _ in 0..WORKERS {
            let cfg = Arc::clone(&config);
            let dir = cache_dir.clone();
            let rx = Arc::clone(&req_rx);
            let tx = res_tx.clone();
            std::thread::Builder::new()
                .name("tile-worker".into())
                .spawn(move || {
                    loop {
                        let req = {
                            let guard = rx.lock().expect("tile request queue poisoned");
                            guard.recv()
                        };
                        match req {
                            Ok(req) => {
                                let image = load_tile(&cfg, &dir, req.id);
                                if tx.send(Response { id: req.id, image }).is_err() {
                                    break;
                                }
                            }
                            Err(_) => break,
                        }
                    }
                })
                .expect("spawn tile worker");
        }
        // Keep one sender alive in the store; workers own the rest.
        drop(res_tx);

        Self {
            config,
            cache_dir,
            tiles: HashMap::new(),
            requested: HashSet::new(),
            req_tx,
            res_rx,
            loaded: 0,
            failed: 0,
            cache_hits: 0,
        }
    }

    /// Return the texture for a tile, requesting it if it is not known yet.
    ///
    /// `None` means "not ready" (either still loading or failed); the caller
    /// simply skips drawing that tile this frame.
    pub fn texture(&mut self, id: TileId) -> Option<TextureHandle> {
        match self.tiles.get(&id) {
            Some(TileState::Ready(t)) => return Some(t.clone()),
            Some(_) => return None, // loading or failed: nothing to draw
            None => {}
        }
        if self.requested.insert(id) {
            let _ = self.req_tx.send(Request { id });
            self.tiles.insert(id, TileState::Loading);
        }
        None
    }

    /// Collect finished loads, creating textures on the UI thread.
    ///
    /// Must be called once per frame *before* drawing.
    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(resp) = self.res_rx.try_recv() {
            match resp.image {
                Ok(image) => {
                    let tex = ctx.load_texture(
                        format!("tile/{}", resp.id.key()),
                        image,
                        TextureOptions::LINEAR,
                    );
                    self.tiles.insert(resp.id, TileState::Ready(tex));
                    self.loaded += 1;
                }
                Err(err) => {
                    self.tiles.insert(resp.id, TileState::Failed(err));
                    self.failed += 1;
                }
            }
        }
        if self.tiles.len() > MAX_CACHED_TILES {
            self.tiles.clear();
            self.requested.clear();
        }
    }

    /// Number of tiles still being fetched.
    pub fn pending(&self) -> usize {
        self.tiles
            .values()
            .filter(|s| matches!(s, TileState::Loading))
            .count()
    }

    pub fn loaded(&self) -> usize {
        self.loaded
    }

    pub fn failed(&self) -> usize {
        self.failed
    }

    /// Tiles that were served from the on-disk cache (informational).
    pub fn cache_hits(&self) -> usize {
        self.cache_hits
    }

    /// Most recent tile error, for display in the status bar.
    pub fn last_error(&self) -> Option<&str> {
        self.tiles.values().find_map(|s| match s {
            TileState::Failed(e) => Some(e.as_str()),
            _ => None,
        })
    }

    /// Forget a failed tile so it can be requested again (used by "reload").
    pub fn retry_failed(&mut self) {
        let retry: Vec<TileId> = self
            .tiles
            .iter()
            .filter(|(_, s)| matches!(s, TileState::Failed(_)))
            .map(|(id, _)| *id)
            .collect();
        for id in retry {
            self.tiles.remove(&id);
            self.requested.remove(&id);
        }
        self.failed = 0;
    }

    pub fn cache_dir(&self) -> &PathBuf {
        &self.cache_dir
    }

    pub fn source_description(&self) -> String {
        self.config.url_template.clone()
    }
}

/// Directory name for a tile source.
///
/// The tile cache is per source: a tile downloaded from one server says nothing
/// about another, and two styles can live on the same host (`tile.openmaps.fr`
/// serves `/opentopomap` and `/openhikingmap`). Mirrors (`a.`/`b.`/`c.`
/// subdomains) are the same source and share a directory.
///
/// A template with placeholders beyond `{z}`/`{x}`/`{y}` (a `{style}`, a `{s}`)
/// does not name its tiles on its own, so those get a hash of the full template
/// appended — two of them could otherwise collide in the same directory.
pub fn source_slug(url_template: &str) -> String {
    let rest = url_template
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(url_template);
    let mut parts = rest.split('/');
    let host = parts.next().unwrap_or_default();
    let host = ["a.", "b.", "c."]
        .iter()
        .find_map(|prefix| host.strip_prefix(prefix))
        .unwrap_or(host);

    let mut slug = sanitise(host);
    if let Some(style) = parts.find(|seg| !seg.is_empty() && !seg.starts_with('{')) {
        slug.push('-');
        slug.push_str(&sanitise(style));
    }
    if exotic_placeholders(url_template) {
        slug.push('-');
        slug.push_str(&format!("{:08x}", fnv1a(url_template.as_bytes())));
    }
    slug
}

fn sanitise(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect()
}

/// Whether the template carries a placeholder other than `{z}`/`{x}`/`{y}`.
fn exotic_placeholders(url_template: &str) -> bool {
    url_template
        .split(['{', '}'])
        .enumerate()
        .any(|(i, part)| i % 2 == 1 && !matches!(part, "z" | "x" | "y"))
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for b in bytes {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Take over a cache written before the sources had directories of their own.
///
/// The old layout put every tile at `tiles/{z}/{x}/{y}.png`, whatever source was
/// configured — and that was OpenStreetMap in every build so far, so those files
/// are moved into its directory. Any other source is refetched once rather than
/// being trusted with tiles it did not download.
fn adopt_flat_cache(base: &std::path::Path, slug: &str) {
    const OSM_SLUG: &str = "tile.openstreetmap.org";
    if slug != OSM_SLUG {
        return;
    }
    let target = base.join(OSM_SLUG);
    if target.exists() {
        return;
    }
    let Ok(entries) = std::fs::read_dir(base) else {
        return;
    };
    let zoom_dirs: Vec<std::path::PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_dir()
                && path
                    .file_name()
                    .map(|name| name.to_string_lossy().chars().all(|c| c.is_ascii_digit()))
                    .unwrap_or(false)
        })
        .collect();
    if zoom_dirs.is_empty() || std::fs::create_dir_all(&target).is_err() {
        return;
    }
    for zoom_dir in zoom_dirs {
        if let Some(name) = zoom_dir.file_name() {
            let _ = std::fs::rename(&zoom_dir, target.join(name));
        }
    }
}

/// Fetch (or read from cache) and decode a single tile.
fn load_tile(
    cfg: &TileConfig,
    cache_dir: &std::path::Path,
    id: TileId,
) -> Result<ColorImage, String> {
    let cache_path = cache_dir
        .join(id.z.to_string())
        .join(id.x.to_string())
        .join(format!("{}.png", id.y));

    let bytes = match std::fs::read(&cache_path) {
        Ok(b) if !b.is_empty() => b,
        _ => {
            let url = cfg
                .url_template
                .replace("{z}", &id.z.to_string())
                .replace("{x}", &id.x.to_string())
                .replace("{y}", &id.y.to_string());
            let fetched = fetch(&url, &cfg.user_agent, cfg.timeout_secs)?;
            // Best-effort cache write; a failure to cache must not fail the tile.
            if let Some(parent) = cache_path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(&cache_path, &fetched);
            fetched
        }
    };

    let img = image::load_from_memory(&bytes)
        .map_err(|e| format!("decode tile {}: {e}", id.key()))?
        .to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    Ok(ColorImage::from_rgba_unmultiplied(size, img.as_raw()))
}

fn fetch(url: &str, user_agent: &str, timeout_secs: u64) -> Result<Vec<u8>, String> {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(timeout_secs.max(1))))
        .build()
        .new_agent();
    let mut resp = agent
        .get(url)
        .header("User-Agent", user_agent)
        .call()
        .map_err(|e| format!("request {url} failed: {e}"))?;
    resp.body_mut()
        .read_to_vec()
        .map_err(|e| format!("read {url} failed: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_source_gets_a_directory_of_its_own() {
        // The bug this prevents: switching `[tiles] url_template` kept showing
        // the previous source, because every tile lived at `{z}/{x}/{y}.png`.
        let osm = source_slug("https://tile.openstreetmap.org/{z}/{x}/{y}.png");
        let topo = source_slug("https://a.tile.opentopomap.org/{z}/{x}/{y}.png");
        let cyclosm =
            source_slug("https://a.tile-cyclosm.openstreetmap.fr/cyclosm/{z}/{x}/{y}.png");

        assert_eq!(osm, "tile.openstreetmap.org");
        assert_eq!(topo, "tile.opentopomap.org");
        assert_eq!(cyclosm, "tile-cyclosm.openstreetmap.fr-cyclosm");
        assert_ne!(osm, topo);
        assert_ne!(topo, cyclosm);

        // Mirrors are the same source, two styles on one host are not.
        for mirror in ["a.", "b.", "c."] {
            assert_eq!(
                source_slug(&format!(
                    "https://{mirror}tile.opentopomap.org/{{z}}/{{x}}/{{y}}.png"
                )),
                topo,
                "the {mirror} mirror must share the directory"
            );
        }
        assert_ne!(
            source_slug("https://tile.openmaps.fr/openhikingmap/{z}/{x}/{y}.png"),
            source_slug("https://tile.openmaps.fr/opentopomap/{z}/{x}/{y}.png"),
        );

        // A template that does not name its tiles on its own is tagged, so two
        // of them cannot land in the same directory.
        let styled = source_slug("https://api.example.com/{style}/{z}/{x}/{y}.png");
        let other = source_slug("https://api.example.com/{other}/{z}/{x}/{y}.png");
        assert_ne!(styled, other);
        assert!(styled.starts_with("api.example.com-"), "got {styled}");
    }

    #[test]
    fn the_old_flat_cache_is_adopted_by_the_osm_source() {
        let root = std::env::temp_dir().join(format!("rbm-adopt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("17").join("69750")).expect("mkdir");
        std::fs::write(root.join("17").join("69750").join("45487.png"), b"x").expect("write");

        adopt_flat_cache(&root, "tile.openstreetmap.org");
        assert!(
            root.join("tile.openstreetmap.org")
                .join("17")
                .join("69750")
                .join("45487.png")
                .exists(),
            "the old layout must end up in the OSM directory"
        );
        assert!(!root.join("17").exists(), "and must not stay behind");

        // A source that never wrote those tiles does not inherit them.
        std::fs::create_dir_all(root.join("18")).expect("mkdir");
        std::fs::write(root.join("18").join("x.png"), b"x").expect("write");
        adopt_flat_cache(&root, "tile-cyclosm.openstreetmap.fr-cyclosm");
        assert!(!root.join("tile-cyclosm.openstreetmap.fr-cyclosm").exists());
        assert!(root.join("18").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn url_substitution() {
        let cfg = TileConfig {
            url_template: "https://tiles.example.org/{z}/{x}/{y}.png".to_string(),
            ..TileConfig::default()
        };
        let url = cfg
            .url_template
            .replace("{z}", "12")
            .replace("{x}", "2188")
            .replace("{y}", "1435");
        assert_eq!(url, "https://tiles.example.org/12/2188/1435.png");
    }

    #[test]
    fn tile_key_is_stable() {
        assert_eq!(TileId::new(3, 4, 5).key(), "3/4/5");
    }

    #[test]
    fn decoding_produces_an_rgba_image() {
        // Build a tiny PNG in memory and run it through the decode path used
        // for tiles, so a broken decoder is caught without network.
        let mut png = Vec::new();
        let img = image::RgbaImage::from_pixel(4, 4, image::Rgba([10, 20, 30, 255]));
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .expect("encode png");
        let decoded = image::load_from_memory(&png).unwrap().to_rgba8();
        let color = ColorImage::from_rgba_unmultiplied(
            [decoded.width() as usize, decoded.height() as usize],
            decoded.as_raw(),
        );
        assert_eq!(color.size, [4, 4]);
        assert_eq!(
            color.pixels[0],
            egui::Color32::from_rgba_unmultiplied(10, 20, 30, 255)
        );
    }
}
