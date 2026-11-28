//! TCX writer.
//!
//! v1 writes **TCX** (Garmin Training Center XML): plain XML, trivial to
//! serialise, carries GPS, power, cadence and heart rate, and is accepted by
//! Strava and Garmin. Rust has no mature FIT *encoder* (the crates only read),
//! so TCX is the pragmatic choice for v1 — a minimal FIT writer can come later.

use std::fmt::Write as _;

use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::record::RideMeta;
use crate::ride::Sample;

/// Render the ride as a TCX document.
///
/// Paused samples are left out: a rider standing at the start line is not a ride
/// with 0 W and 0 km/h in it, and a file that carries those zeros makes Strava and
/// every other reader average them in (a real 152 W ride came out as 143 W). What
/// the file says and what the sidecar's [`crate::record::RideSummary`] says are the
/// same numbers, by construction: both skip the same samples.
pub fn write(samples: &[Sample], meta: &RideMeta) -> String {
    let start = meta.started_at_unix;
    // The ride's own clock, which stands still while it is paused: this is the
    // time the rider rode, not the time the file happens to span.
    let moving: Vec<&Sample> = samples.iter().filter(|sample| !sample.paused).collect();
    let total_time = moving.last().map(|sample| sample.elapsed_s).unwrap_or(0.0);
    let hr_avg = average(moving.iter().filter_map(|s| s.heart_rate_bpm));
    let hr_max = moving.iter().filter_map(|s| s.heart_rate_bpm).max();
    let cadence_avg = average_f(moving.iter().filter_map(|s| s.cadence_rpm));

    let mut out = String::with_capacity(256 + moving.len() * 256);
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str(
        "<TrainingCenterDatabase xmlns=\"http://www.garmin.com/xmlschemas/TrainingCenterDatabase/v2\" \
         xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
         xsi:schemaLocation=\"http://www.garmin.com/xmlschemas/TrainingCenterDatabase/v2 \
         http://www.garmin.com/xmlschemas/TrainingCenterDatabasev2.xsd\">\n",
    );
    out.push_str("  <Activities>\n    <Activity Sport=\"Biking\">\n");
    let _ = writeln!(out, "      <Id>{}</Id>", rfc3339(start));
    let _ = writeln!(out, "      <Lap StartTime=\"{}\">", rfc3339(start));
    let _ = writeln!(
        out,
        "        <TotalTimeSeconds>{total_time:.0}</TotalTimeSeconds>"
    );
    let _ = writeln!(
        out,
        "        <DistanceMeters>{:.1}</DistanceMeters>",
        meta.distance_m
    );
    if let Some(kcal) = calories_kcal(&moving) {
        let _ = writeln!(out, "        <Calories>{kcal}</Calories>");
    }
    if let Some(hr) = hr_avg {
        let _ = writeln!(
            out,
            "        <AverageHeartRateBpm><Value>{hr}</Value></AverageHeartRateBpm>"
        );
    }
    if let Some(hr) = hr_max {
        let _ = writeln!(
            out,
            "        <MaximumHeartRateBpm><Value>{hr}</Value></MaximumHeartRateBpm>"
        );
    }
    out.push_str("        <Intensity>Active</Intensity>\n");
    if let Some(cadence) = cadence_avg {
        let _ = writeln!(out, "        <Cadence>{cadence}</Cadence>");
    }
    out.push_str("        <TriggerMethod>Manual</TriggerMethod>\n");
    out.push_str("        <Track>\n");
    for sample in &moving {
        write_trackpoint(&mut out, start, sample);
    }
    out.push_str("        </Track>\n");
    out.push_str("      </Lap>\n    </Activity>\n  </Activities>\n");
    out.push_str("</TrainingCenterDatabase>\n");
    out
}

fn write_trackpoint(out: &mut String, start: f64, sample: &Sample) {
    out.push_str("          <Trackpoint>\n");
    let _ = writeln!(
        out,
        "            <Time>{}</Time>",
        rfc3339(start + sample.wall_s)
    );
    if let (Some(lat), Some(lon)) = (sample.lat, sample.lon) {
        let _ = writeln!(
            out,
            "            <Position><LatitudeDegrees>{lat:.7}</LatitudeDegrees><LongitudeDegrees>{lon:.7}</LongitudeDegrees></Position>"
        );
    }
    if let Some(ele) = sample.elevation_m {
        let _ = writeln!(out, "            <AltitudeMeters>{ele:.2}</AltitudeMeters>");
    }
    let _ = writeln!(
        out,
        "            <DistanceMeters>{:.2}</DistanceMeters>",
        sample.distance_m
    );
    if let Some(hr) = sample.heart_rate_bpm {
        let _ = writeln!(
            out,
            "            <HeartRateBpm><Value>{hr}</Value></HeartRateBpm>"
        );
    }
    if let Some(cadence) = sample.cadence_rpm {
        let _ = writeln!(out, "            <Cadence>{cadence:.0}</Cadence>");
    }
    if let Some(watts) = sample.power_w {
        let _ = writeln!(
            out,
            "            <Extensions><ns3:TPX xmlns:ns3=\"http://www.garmin.com/xmlschemas/ActivityExtension/v2\"><ns3:Watts>{watts}</ns3:Watts></ns3:TPX></Extensions>"
        );
    }
    out.push_str("          </Trackpoint>\n");
}

/// RFC 3339 in UTC, e.g. `2026-10-13T19:00:00Z`.
fn rfc3339(unix: f64) -> String {
    let seconds = unix.floor() as i64;
    OffsetDateTime::from_unix_timestamp(seconds)
        .ok()
        .and_then(|t| t.format(&Rfc3339).ok())
        .unwrap_or_else(|| "1970-01-01T00:00:00Z".to_string())
}

/// Energy estimate: mechanical kJ from power integrated over time, turned into
/// food kcal at ~24 % efficiency (the usual approximation). `None` without power.
///
/// The step is the **ride's** clock (`elapsed_s`), not the file's: a pause stands
/// still there, so a break does not get charged at the watts the rider happened to
/// be pushing before it.
fn calories_kcal(moving: &[&Sample]) -> Option<u32> {
    let mut kj = 0.0;
    let mut any = false;
    for pair in moving.windows(2) {
        if let Some(watts) = pair[0].power_w {
            any = true;
            let dt = (pair[1].elapsed_s - pair[0].elapsed_s).max(0.0);
            kj += watts.max(0) as f64 * dt / 1000.0;
        }
    }
    any.then(|| (kj / 0.24 / 4.184).round() as u32)
}

fn average(values: impl Iterator<Item = u16>) -> Option<u16> {
    let (sum, count) = values.fold((0u64, 0u64), |(s, c), v| (s + v as u64, c + 1));
    (count > 0).then(|| (sum / count) as u16)
}

fn average_f(values: impl Iterator<Item = f64>) -> Option<u16> {
    let (sum, count) = values.fold((0.0f64, 0u64), |(s, c), v| (s + v, c + 1));
    (count > 0).then(|| (sum / count as f64).round() as u16)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::splits::BinSplits;

    fn meta() -> RideMeta {
        RideMeta {
            route_id: "deadbeef".into(),
            route_name: Some("Test & Route".into()),
            started_at_unix: 1_700_000_000.0,
            difficulty: 1.0,
            record_gps: true,
            total_distance_m: 200.0,
            distance_m: 200.0,
            duration_s: 10.0,
            bins: BinSplits {
                size_m: 100.0,
                count: 2,
                split_s: vec![Some(0.0), Some(5.0)],
            },
            summary: crate::record::RideSummary::default(),
            strava: None,
            handed_over: None,
            workout: false,
            prescription: None,
            simulated: false,
        }
    }

    fn sample(i: usize) -> Sample {
        Sample {
            trainer_speed_kmh: 0.0,
            wall_s: i as f64,
            elapsed_s: i as f64,
            distance_m: i as f64 * 20.0,
            lat: Some(48.0 + i as f64 * 0.0001),
            lon: Some(11.0),
            elevation_m: Some(500.0 + i as f64),
            gradient_real_pct: 1.0,
            gradient_ridden_pct: 1.0,
            speed_kmh: 72.0,
            power_w: Some(200),
            cadence_rpm: Some(90.0),
            heart_rate_bpm: Some(140 + i as u16),
            paused: false,
        }
    }

    #[test]
    fn writes_a_parseable_document_with_every_trackpoint() {
        let samples: Vec<Sample> = (0..=10).map(sample).collect();
        let tcx = write(&samples, &meta());
        // Well-formed XML and the right root.
        let doc = roxmltree::Document::parse(&tcx).expect("the TCX must be well-formed");
        assert_eq!(
            doc.root_element().tag_name().name(),
            "TrainingCenterDatabase"
        );
        let trackpoints = doc
            .descendants()
            .filter(|n| n.is_element() && n.tag_name().name() == "Trackpoint")
            .count();
        assert_eq!(trackpoints, 11);
    }

    #[test]
    fn carries_time_position_power_cadence_and_heart_rate() {
        let samples: Vec<Sample> = (0..=2).map(sample).collect();
        let tcx = write(&samples, &meta());
        assert!(tcx.contains("<Id>2023-11-14T22:13:20Z</Id>"), "{tcx}");
        assert!(tcx.contains("<LatitudeDegrees>48.0000000</LatitudeDegrees>"));
        assert!(tcx.contains("<ns3:Watts>200</ns3:Watts>"));
        assert!(tcx.contains("<Cadence>90</Cadence>"));
        assert!(tcx.contains("<HeartRateBpm><Value>140</Value></HeartRateBpm>"));
        assert!(tcx.contains("<DistanceMeters>200.0</DistanceMeters>"));
    }

    #[test]
    fn gps_absent_means_no_position_elements() {
        let mut samples: Vec<Sample> = (0..=2).map(sample).collect();
        for s in &mut samples {
            s.lat = None;
            s.lon = None;
            s.elevation_m = None;
        }
        let tcx = write(&samples, &meta());
        assert!(!tcx.contains("<Position>"));
        assert!(!tcx.contains("<AltitudeMeters>"));
        // But the time and distance are still there.
        assert!(tcx.contains("<Time>"));
        assert!(tcx.contains("<DistanceMeters>"));
    }

    #[test]
    fn an_empty_ride_is_still_valid() {
        let tcx = write(&[], &meta());
        assert!(roxmltree::Document::parse(&tcx).is_ok());
        assert!(tcx.contains("<Track>"));
    }

    /// A rider who waited at the start line is not a rider who rode at 0 W: the wait
    /// is not in the file, the lap's time is the time he rode, and the averages are
    /// the riding ones. The sidecar's summary says the same numbers.
    #[test]
    fn a_pause_never_reaches_the_file() {
        let mut samples: Vec<Sample> = Vec::new();
        for i in 0..=120 {
            let mut waiting = sample(0);
            waiting.wall_s = i as f64;
            waiting.elapsed_s = 0.0;
            waiting.distance_m = 0.0;
            waiting.power_w = Some(0);
            waiting.cadence_rpm = Some(0.0);
            waiting.heart_rate_bpm = Some(80);
            waiting.paused = true;
            samples.push(waiting);
        }
        for i in 1..=60 {
            let mut riding = sample(i);
            riding.wall_s = 120.0 + i as f64;
            riding.elapsed_s = i as f64;
            riding.distance_m = i as f64 * 20.0;
            samples.push(riding);
        }
        let tcx = write(&samples, &meta());
        let doc = roxmltree::Document::parse(&tcx).expect("the TCX must be well-formed");
        let trackpoints = doc
            .descendants()
            .filter(|n| n.is_element() && n.tag_name().name() == "Trackpoint")
            .count();
        assert_eq!(
            trackpoints, 60,
            "the waiting two minutes are not trackpoints"
        );
        assert!(
            tcx.contains("<TotalTimeSeconds>60</TotalTimeSeconds>"),
            "the lap is the time he rode, not the time the file spans: {tcx}"
        );
        assert!(
            tcx.contains("<AverageHeartRateBpm><Value>170</Value>"),
            "the resting heart rate is not in the average: {tcx}"
        );
        assert!(!tcx.contains("<ns3:Watts>0</ns3:Watts>"), "{tcx}");
        assert!(
            tcx.contains("<Calories>12</Calories>"),
            "200 W for 59 s of riding, not for the wait: {tcx}"
        );
    }
}
