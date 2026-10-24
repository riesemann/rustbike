//! Unit handling: everything is stored in SI, and this module is the **only**
//! place where values are converted for display.
//!
//! The rule (a decision in the project notes) is that no domain value is ever
//! kept imperial — a retrofit of units across a finished codebase is a
//! search-and-replace nightmare, whereas converting at the display boundary is
//! cheap. Each conversion has an explicit forward and backward function so the
//! round trip is testable.

use serde::{Deserialize, Serialize};

/// Which unit system the UI displays. Storage is unaffected.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Units {
    #[default]
    Metric,
    Imperial,
}

const M_PER_MILE: f64 = 1609.344;
const M_PER_FOOT: f64 = 0.3048;
const KMH_PER_MPH: f64 = 1.609_344;
const KG_PER_LB: f64 = 0.453_592_37;

impl Units {
    /// Parse the config string, falling back to metric (never fatal).
    pub fn from_name(name: &str) -> Self {
        match name.trim().to_ascii_lowercase().as_str() {
            "imperial" | "us" | "mi" => Units::Imperial,
            _ => Units::Metric,
        }
    }

    /// Short unit label for distance.
    pub fn distance_unit(self) -> &'static str {
        match self {
            Units::Metric => "km",
            Units::Imperial => "mi",
        }
    }

    /// Short unit label for speed.
    pub fn speed_unit(self) -> &'static str {
        match self {
            Units::Metric => "km/h",
            Units::Imperial => "mph",
        }
    }

    /// Short unit label for elevation.
    pub fn elevation_unit(self) -> &'static str {
        match self {
            Units::Metric => "m",
            Units::Imperial => "ft",
        }
    }

    /// Short unit label for mass.
    pub fn mass_unit(self) -> &'static str {
        match self {
            Units::Metric => "kg",
            Units::Imperial => "lb",
        }
    }

    /// Distance in display units, from metres.
    pub fn distance(self, meters: f64) -> f64 {
        match self {
            Units::Metric => meters / 1000.0,
            Units::Imperial => meters / M_PER_MILE,
        }
    }

    /// Speed in display units, from km/h.
    pub fn speed(self, kmh: f64) -> f64 {
        match self {
            Units::Metric => kmh,
            Units::Imperial => kmh / KMH_PER_MPH,
        }
    }

    /// Elevation in display units, from metres.
    pub fn elevation(self, meters: f64) -> f64 {
        match self {
            Units::Metric => meters,
            Units::Imperial => meters / M_PER_FOOT,
        }
    }

    /// Mass in display units, from kilograms.
    pub fn mass(self, kg: f64) -> f64 {
        match self {
            Units::Metric => kg,
            Units::Imperial => kg / KG_PER_LB,
        }
    }

    /// Reverse of [`Units::distance`]: display units back to metres.
    pub fn to_meters(self, distance: f64) -> f64 {
        match self {
            Units::Metric => distance * 1000.0,
            Units::Imperial => distance * M_PER_MILE,
        }
    }

    /// Reverse of [`Units::speed`]: display units back to km/h.
    pub fn to_kmh(self, speed: f64) -> f64 {
        match self {
            Units::Metric => speed,
            Units::Imperial => speed * KMH_PER_MPH,
        }
    }

    /// Reverse of [`Units::elevation`]: display units back to metres.
    pub fn to_elevation_m(self, elevation: f64) -> f64 {
        match self {
            Units::Metric => elevation,
            Units::Imperial => elevation * M_PER_FOOT,
        }
    }

    /// A ready-to-print distance, e.g. `12.34 km`.
    pub fn format_distance(self, meters: f64) -> String {
        format!("{:.2} {}", self.distance(meters), self.distance_unit())
    }

    /// A ready-to-print speed, e.g. `31.5 km/h`.
    pub fn format_speed(self, kmh: f64) -> String {
        format!("{:.1} {}", self.speed(kmh), self.speed_unit())
    }

    /// A ready-to-print elevation, e.g. `842 m`.
    pub fn format_elevation(self, meters: f64) -> String {
        format!("{:.0} {}", self.elevation(meters), self.elevation_unit())
    }

    /// A ready-to-print duration — `33:46`, or `1:02:05` once it runs past an
    /// hour.
    ///
    /// Not a unit conversion but a format, and it lives here so that the finish
    /// banner and the log agree on how a ride's length is written (the log writes
    /// `[mm:ss]` from the very same numbers).
    pub fn format_duration(seconds: f64) -> String {
        let total = seconds.max(0.0).round() as u64;
        let (hours, minutes, secs) = (total / 3600, (total % 3600) / 60, total % 60);
        if hours > 0 {
            format!("{hours}:{minutes:02}:{secs:02}")
        } else {
            format!("{minutes}:{secs:02}")
        }
    }

    /// A signed duration, e.g. `+0:12` (behind) or `-1:05` (ahead).
    ///
    /// A delta that rounds to zero reads as `+0:00`, never as `-0:00`: a minus
    /// sign on a zero-second difference reads as a loss that did not happen.
    pub fn format_delta(seconds: f64) -> String {
        let rounded = seconds.round();
        let sign = if rounded < 0.0 { "-" } else { "+" };
        format!("{sign}{}", Self::format_duration(rounded.abs()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metric_is_the_identity() {
        assert_eq!(Units::Metric.distance(1234.0), 1.234);
        assert_eq!(Units::Metric.speed(30.0), 30.0);
        assert_eq!(Units::Metric.elevation(500.0), 500.0);
        assert_eq!(Units::Metric.mass(78.0), 78.0);
    }

    #[test]
    fn imperial_values_are_what_a_us_rider_expects() {
        // A metric century is ~62.1 miles.
        assert!((Units::Imperial.distance(100_000.0) - 62.137).abs() < 0.01);
        // 40 km/h is ~24.9 mph.
        assert!((Units::Imperial.speed(40.0) - 24.855).abs() < 0.01);
        // 1000 m is ~3280.8 ft.
        assert!((Units::Imperial.elevation(1000.0) - 3280.84).abs() < 0.1);
    }

    #[test]
    fn conversions_round_trip() {
        for &v in &[0.0, 1.0, 12.5, 1234.5, 100_000.0] {
            let back = Units::Imperial.to_meters(Units::Imperial.distance(v));
            assert!(
                (back - v).abs() < 1e-6,
                "distance round trip: {v} -> {back}"
            );
        }
        for &v in &[0.0, 5.0, 30.0, 88.0] {
            let back = Units::Imperial.to_kmh(Units::Imperial.speed(v));
            assert!((back - v).abs() < 1e-9, "speed round trip: {v} -> {back}");
        }
        for &v in &[0.0, 100.0, 842.0, 4000.0] {
            let back = Units::Imperial.to_elevation_m(Units::Imperial.elevation(v));
            assert!(
                (back - v).abs() < 1e-6,
                "elevation round trip: {v} -> {back}"
            );
        }
    }

    #[test]
    fn from_name_is_lenient() {
        assert_eq!(Units::from_name("imperial"), Units::Imperial);
        assert_eq!(Units::from_name("Imperial"), Units::Imperial);
        assert_eq!(Units::from_name("metric"), Units::Metric);
        assert_eq!(Units::from_name("nonsense"), Units::Metric);
    }

    /// The finish banner and the log write a ride's length from the same
    /// numbers, so the format has to hold past the hour mark and never go
    /// negative (a rounded-down sample can hand in -0.4 s).
    #[test]
    fn a_duration_is_written_the_way_the_rider_reads_it() {
        assert_eq!(Units::format_duration(2026.0), "33:46");
        assert_eq!(Units::format_duration(59.0), "0:59");
        assert_eq!(Units::format_duration(3600.0), "1:00:00");
        assert_eq!(Units::format_duration(3725.4), "1:02:05");
        assert_eq!(Units::format_duration(-3.0), "0:00", "never negative");
    }

    /// The delta of the best-time comparison: signed, and a difference that
    /// rounds away is a plus, not a minus.
    #[test]
    fn a_delta_carries_its_sign() {
        assert_eq!(Units::format_delta(12.4), "+0:12", "behind");
        assert_eq!(Units::format_delta(-65.0), "-1:05", "ahead");
        assert_eq!(Units::format_delta(-0.4), "+0:00", "not a minus zero");
        assert_eq!(Units::format_delta(0.0), "+0:00");
        assert_eq!(Units::format_delta(-3725.0), "-1:02:05", "past the hour");
    }
}
