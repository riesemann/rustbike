//! The eframe application: map, elevation profile and telemetry, driven by the
//! ride engine.
//!
//! The view is the ported prototype; what is new is that the position comes from
//! [`crate::ride::RideEngine`] instead of the demo's file replay. For this step
//! the engine is fed a **synthetic** constant speed, so the whole view can be
//! looked at without a trainer; the live BLE feed replaces that next.
//!
//! egui 0.36 hands the app a root `Ui` (its entry point is `App::ui`, not the
//! older `update(ctx, frame)`) and panels are `egui::Panel::top/bottom(..)`.

use std::path::PathBuf;
use std::time::Instant;

use crate::config::Config;
use crate::ride::{Inputs, RideEngine, RideState};
use crate::route::Route;
use crate::route::climb::ClimbList;
use crate::route::profile::{ElevationProfile, ProfileReading};
use crate::ui::map::{self, MapState, PositionMarker};
use crate::ui::profile as profile_view;
use crate::ui::tiles::TileStore;

/// Where the map sits before a route is loaded.
const FALLBACK_CENTER: crate::geo::LatLon = crate::geo::LatLon::new(48.1374, 11.5755);
const FALLBACK_ZOOM: u8 = 12;

/// Speed of the synthetic drive while the trainer is not wired in yet.
const SYNTHETIC_SPEED_KMH: f64 = 25.0;

pub struct RustbikeApp {
    config: Config,
    route: Route,
    profile: ElevationProfile,
    climbs: ClimbList,
    map: MapState,
    tiles: TileStore,
    engine: RideEngine,

    nav_enabled: bool,
    nav_zoom: u8,
    /// Fit the route into the viewport on the next frame (there is no viewport
    /// size yet when the app is constructed).
    fit_pending: bool,
    last_frame: Option<Instant>,
    /// The synthetic drive runs until the live trainer feeds the engine.
    synthetic: bool,
}

impl RustbikeApp {
    pub fn new(
        _cc: &eframe::CreationContext<'_>,
        config: Config,
        route: Route,
        profile: ElevationProfile,
        climbs: ClimbList,
    ) -> Self {
        let min_zoom = config.tiles.min_zoom;
        let max_zoom = config.tiles.max_zoom;
        let cache_dir = config
            .tiles
            .cache_dir
            .clone()
            .unwrap_or_else(default_tile_cache);
        let tiles = TileStore::new(config.tiles.clone(), cache_dir);
        let nav_zoom = config.nav.zoom.clamp(min_zoom, max_zoom);
        let map = MapState::new(FALLBACK_CENTER, FALLBACK_ZOOM, min_zoom, max_zoom);
        let engine = RideEngine::new(
            profile.clone(),
            &config.ride,
            config.difficulty.scale,
            config.record.record_gps,
        );
        let nav_enabled = config.nav.enabled;
        Self {
            config,
            route,
            profile,
            climbs,
            map,
            tiles,
            engine,
            nav_enabled,
            nav_zoom,
            fit_pending: true,
            last_frame: None,
            synthetic: true,
        }
    }

    fn reading_at_position(&self) -> Option<ProfileReading> {
        self.profile.at_distance(self.engine.position_m())
    }

    /// Centre, rotation, zoom and tilt for the navigation view, set before the
    /// map is drawn so the frame has no lag.
    fn apply_nav(&mut self, reading: &ProfileReading) {
        if !self.nav_enabled {
            return;
        }
        let window = self.config.nav.heading_window_m;
        if let Some(heading) = self.profile.heading_at(reading.distance_m, window) {
            self.map.bearing_up = heading;
        }
        self.map.zoom = self.nav_zoom.clamp(self.map.min_zoom, self.map.max_zoom);
        self.map.tilt = self.config.nav.tilt.clamp(0.0, 8.0);
        self.map.anchor_from_top = self.config.nav.anchor.clamp(0.0, 1.0);
        self.map.center = reading.latlon;
    }

    /// Leave the navigation view (a pan means looking around).
    fn leave_nav(&mut self) {
        self.nav_enabled = false;
        self.map.bearing_up = 0.0;
        self.map.tilt = 0.0;
        self.map.anchor_from_top = 0.5;
    }

    fn advance(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        let dt = self
            .last_frame
            .map(|last| now.saturating_duration_since(last).as_secs_f64().min(0.25))
            .unwrap_or(0.0);
        self.last_frame = Some(now);

        if self.engine.state() == RideState::Running {
            let inputs = Inputs {
                speed_kmh: if self.synthetic {
                    SYNTHETIC_SPEED_KMH
                } else {
                    0.0
                },
                power_w: if self.synthetic { Some(180) } else { None },
                cadence_rpm: if self.synthetic { Some(85.0) } else { None },
                heart_rate_bpm: None,
            };
            self.engine.tick(dt, inputs);
        }
        // Without this egui only repaints on input — the ride would stand still
        // as long as nobody moves the mouse.
        if self.engine.state() != RideState::Idle {
            ctx.request_repaint();
        }
    }

    fn telemetry_bar(&self, ui: &mut egui::Ui) {
        let units = crate::units::Units::from_name(&self.config.ui.units);
        let reading = self.reading_at_position();
        ui.horizontal(|ui| {
            metric(ui, "Time", &format_duration(self.engine.elapsed_s()));
            metric(
                ui,
                "Distance",
                &units.format_distance(self.engine.position_m()),
            );
            metric(ui, "Speed", &units.format_speed(SYNTHETIC_SPEED_KMH));
            metric(ui, "Power", "180 W");
            metric(ui, "Cadence", "85 rpm");
            metric(
                ui,
                "Grade",
                &format!("{:+.1} %", self.engine.grade_sent_pct()),
            );
            if let Some(reading) = reading {
                metric(
                    ui,
                    "Elevation",
                    &units.format_elevation(reading.elevation_m),
                );
            }
        });
        ui.horizontal(|ui| {
            let state = match self.engine.state() {
                RideState::Idle => "idle",
                RideState::Running => "riding",
                RideState::Paused => "paused",
                RideState::Finished => "finished",
            };
            ui.label(
                egui::RichText::new(format!(
                    "{state} · {} climb(s) · {} tiles loaded",
                    self.climbs.climbs.len(),
                    self.tiles.loaded(),
                ))
                .weak(),
            );
            if self.synthetic {
                ui.label(
                    egui::RichText::new("· simulated drive (trainer not wired in yet)")
                        .weak()
                        .italics(),
                );
            }
            if self.nav_enabled {
                ui.label(egui::RichText::new("· nav view").weak());
            }
        });
    }

    fn handle_keys(&mut self, ctx: &egui::Context) {
        ctx.input(|input| {
            if input.key_pressed(egui::Key::Space) {
                match self.engine.state() {
                    RideState::Running => self.engine.pause(),
                    RideState::Paused => self.engine.resume(),
                    _ => self.engine.start(),
                }
            }
            if input.key_pressed(egui::Key::F) {
                self.fit_pending = true;
                self.leave_nav();
            }
            if input.key_pressed(egui::Key::N) {
                self.nav_enabled = !self.nav_enabled;
            }
            if input.key_pressed(egui::Key::R) {
                self.tiles.retry_failed();
            }
        });
    }
}

impl eframe::App for RustbikeApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        self.advance(&ctx);
        self.handle_keys(&ctx);

        egui::Panel::top("telemetry").show(ui, |ui| self.telemetry_bar(ui));

        let panel_height = self.config.map.panel_height.clamp(60.0, 600.0);
        egui::Panel::bottom("profile")
            .resizable(true)
            .default_size(panel_height)
            .show(ui, |ui| {
                let playhead = Some(self.engine.position_m());
                let _ = profile_view::show(
                    ui,
                    &self.profile,
                    self.config.profile.steep_max_pct,
                    playhead,
                );
            });

        // The navigation view is driven from the ride's own position.
        let shown = self.reading_at_position();
        if let Some(reading) = shown {
            self.apply_nav(&reading);
        }

        egui::CentralPanel::default().show(ui, |ui| {
            if self.fit_pending {
                if let Some(bounds) = self.route.bounds() {
                    self.map.fit_bounds(bounds, ui.available_size(), 40.0);
                }
                self.fit_pending = false;
            }
            let marker = shown.map(|reading| PositionMarker {
                latlon: reading.latlon,
                heading_deg: self
                    .profile
                    .heading_at(reading.distance_m, self.config.nav.heading_window_m),
            });
            let style = self.config.map.clone();
            let response = map::show(
                ui,
                &mut self.map,
                &mut self.tiles,
                Some(&self.route),
                &style,
                marker,
            );
            if response.panned {
                self.leave_nav();
            }
            if response.zoomed {
                // Zooming *sets* the navigation view's zoom instead of leaving it.
                self.nav_zoom = self.map.zoom;
            }
        });

        // Turn the tile loads that finished this frame into textures.
        self.tiles.poll(&ctx);
    }
}

/// The default tile cache lives under the user's cache directory.
fn default_tile_cache() -> PathBuf {
    directories::ProjectDirs::from("", "", "rustbike")
        .map(|dirs| dirs.cache_dir().join("tiles"))
        .unwrap_or_else(|| PathBuf::from("tiles"))
}

fn metric(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.vertical(|ui| {
        ui.label(egui::RichText::new(label).weak().small());
        ui.label(egui::RichText::new(value).strong());
    });
    ui.add_space(12.0);
}

fn format_duration(seconds: f64) -> String {
    let total = seconds.max(0.0).round() as u64;
    let (h, m, s) = (total / 3600, (total % 3600) / 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}
