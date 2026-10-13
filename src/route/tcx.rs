//! TCX (Garmin Training Center XML) reading.
//!
//! TCX is the format Strava/Garmin export for rides and courses. For the map
//! overlay only `<Trackpoint>` matters: each carries an optional `<Position>`
//! (latitude/longitude) and `<AltitudeMeters>`. A TCX has no `<trkseg>`
//! equivalent, so segments are derived from **gaps**: a jump larger than
//! [`SEGMENT_GAP_M`] between consecutive points starts a new segment (that is
//! what a pause or a device reset looks like).
//!
//! Both document shapes are handled:
//! * `<Courses><Course><Track>…` — a planned route (Strava export of a route)
//! * `<Activities><Activity><Lap><Track>…` — a recorded ride

use anyhow::{Context, Result, anyhow};
use roxmltree::{Document, Node};

use crate::geo::{LatLon, haversine_m};
use crate::route::{Point, Route};

/// Largest step between consecutive trackpoints that still counts as the same
/// continuous line; anything bigger starts a new segment.
pub const SEGMENT_GAP_M: f64 = 200.0;

/// Heuristic: does this look like a TCX document?
pub fn looks_like_tcx(bytes: &[u8]) -> bool {
    // Cheap check on the first slice is enough; the real validation happens in
    // `parse`, which reports a proper error if the root element is wrong.
    let head = &bytes[..bytes.len().min(4096)];
    let head = String::from_utf8_lossy(head);
    head.contains("TrainingCenterDatabase")
}

/// Parse TCX bytes into the neutral [`Route`] model.
pub fn parse(bytes: &[u8]) -> Result<Route> {
    let text = std::str::from_utf8(bytes).context("TCX file is not valid UTF-8")?;
    let doc = Document::parse(text).context("TCX is not well-formed XML")?;
    let root = doc.root_element();
    if root.tag_name().name() != "TrainingCenterDatabase" {
        return Err(anyhow!(
            "not a TCX document (root element is <{}>)",
            root.tag_name().name()
        ));
    }

    let name = document_name(root);

    // All trackpoints in document order; laps/segments are not joined by the
    // format, so the gap rule below reconstructs them.
    let mut points: Vec<Point> = Vec::new();
    for tp in doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "Trackpoint")
    {
        // A trackpoint without a position (indoor/HR-only samples) is useless
        // for a map overlay and must not become a (0, 0) point.
        let Some(pos) = child(tp, "Position") else {
            continue;
        };
        let (Some(lat), Some(lon)) = (
            child_text(pos, "LatitudeDegrees").and_then(|s| s.trim().parse::<f64>().ok()),
            child_text(pos, "LongitudeDegrees").and_then(|s| s.trim().parse::<f64>().ok()),
        ) else {
            continue;
        };
        let ele = child_text(tp, "AltitudeMeters").and_then(|s| s.trim().parse::<f64>().ok());
        let time = child_text(tp, "Time").as_deref().and_then(parse_time);
        points.push(Point {
            latlon: LatLon::new(lat, lon),
            ele,
            time,
        });
    }

    if points.is_empty() {
        return Err(anyhow!("TCX contains no trackpoints with a position"));
    }

    Ok(Route {
        name,
        segments: split_at_gaps(points, SEGMENT_GAP_M),
    })
}

/// Parse an ISO 8601 / RFC 3339 timestamp into seconds since the Unix epoch.
///
/// TCX writes `<Time>2021-06-20T11:57:25Z</Time>`; some exports carry a numeric
/// offset and/or fractional seconds instead, so parse the well-known RFC 3339
/// form first and fall back to ISO 8601 without an offset (assumed UTC), the
/// same way the `gpx` crate does it.
fn parse_time(text: &str) -> Option<f64> {
    use time::format_description::well_known::{Iso8601, Rfc3339};
    if let Ok(t) = time::OffsetDateTime::parse(text, &Rfc3339) {
        return Some(t.unix_timestamp() as f64);
    }
    time::PrimitiveDateTime::parse(text, &Iso8601::PARSING)
        .ok()
        .map(|t| t.assume_utc().unix_timestamp() as f64)
}

/// Split a flat point list into segments wherever consecutive points are more
/// than `gap_m` apart. Duplicate points stay in the line (they are harmless).
fn split_at_gaps(points: Vec<Point>, gap_m: f64) -> Vec<Vec<Point>> {
    let mut segments: Vec<Vec<Point>> = Vec::new();
    let mut current: Vec<Point> = Vec::new();
    for p in points {
        if let Some(prev) = current.last()
            && haversine_m(prev.latlon, p.latlon) > gap_m
        {
            segments.push(std::mem::take(&mut current));
        }
        current.push(p);
    }
    if !current.is_empty() {
        segments.push(current);
    }
    segments
}

/// Course name, else the activity `<Id>` timestamp, else nothing.
fn document_name(root: Node<'_, '_>) -> Option<String> {
    let interesting = root
        .descendants()
        .filter(|n| n.is_element() && matches!(n.tag_name().name(), "Course" | "Activity"));
    for node in interesting {
        if let Some(name) = child_text(node, "Name") {
            let name = name.trim().to_string();
            if !name.is_empty() {
                return Some(name);
            }
        }
        if let Some(id) = child_text(node, "Id") {
            let id = id.trim().to_string();
            if !id.is_empty() {
                return Some(id);
            }
        }
    }
    None
}

/// Direct element child with the given local tag name.
fn child<'a, 'input>(node: Node<'a, 'input>, name: &str) -> Option<Node<'a, 'input>> {
    node.children()
        .find(|c| c.is_element() && c.tag_name().name() == name)
}

/// Text of a direct element child with the given local tag name.
fn child_text(node: Node<'_, '_>, name: &str) -> Option<String> {
    child(node, name).and_then(|n| n.text().map(str::to_string))
}

#[cfg(test)]
mod tests {
    use super::*;

    const COURSE: &[u8] = br#"<?xml version="1.0" encoding="UTF-8"?>
<TrainingCenterDatabase xmlns="http://www.garmin.com/xmlschemas/TrainingCenterDatabase/v2">
  <Courses><Course>
    <Name>Test Course</Name>
    <Lap><TotalTimeSeconds>60</TotalTimeSeconds><DistanceMeters>1000</DistanceMeters></Lap>
    <Track>
      <Trackpoint><Position><LatitudeDegrees>48.1000</LatitudeDegrees><LongitudeDegrees>11.5000</LongitudeDegrees></Position><AltitudeMeters>500.0</AltitudeMeters></Trackpoint>
      <Trackpoint><Position><LatitudeDegrees>48.1010</LatitudeDegrees><LongitudeDegrees>11.5020</LongitudeDegrees></Position><AltitudeMeters>510.0</AltitudeMeters></Trackpoint>
      <Trackpoint><Time>2021-01-01T00:00:10Z</Time><AltitudeMeters>511.0</AltitudeMeters></Trackpoint>
    </Track>
  </Course></Courses>
</TrainingCenterDatabase>"#;

    const ACTIVITY_WITH_GAP: &[u8] = br#"<?xml version="1.0" encoding="UTF-8"?>
<TrainingCenterDatabase xmlns="http://www.garmin.com/xmlschemas/TrainingCenterDatabase/v2">
  <Activities><Activity Sport="Biking">
    <Id>2021-06-20T11:57:25Z</Id>
    <Lap StartTime="2021-06-20T11:57:25Z"><Track>
      <Trackpoint><Position><LatitudeDegrees>47.5000</LatitudeDegrees><LongitudeDegrees>10.5000</LongitudeDegrees></Position></Trackpoint>
      <Trackpoint><Position><LatitudeDegrees>47.5005</LatitudeDegrees><LongitudeDegrees>10.5005</LongitudeDegrees></Position></Trackpoint>
      <Trackpoint><Position><LatitudeDegrees>47.6000</LatitudeDegrees><LongitudeDegrees>10.6000</LongitudeDegrees></Position></Trackpoint>
    </Track></Lap>
  </Activity></Activities>
</TrainingCenterDatabase>"#;

    #[test]
    fn detects_tcx() {
        assert!(looks_like_tcx(COURSE));
        assert!(!looks_like_tcx(b"<gpx version=\"1.1\"></gpx>"));
    }

    #[test]
    fn parses_a_course() {
        let route = parse(COURSE).expect("course must parse");
        assert_eq!(route.name.as_deref(), Some("Test Course"));
        assert_eq!(route.segments.len(), 1);
        // The trackpoint without a <Position> is skipped, not turned into 0/0.
        assert_eq!(route.point_count(), 2);
        assert_eq!(
            route.points().next().unwrap().latlon,
            LatLon::new(48.1, 11.5)
        );
    }

    #[test]
    fn trackpoint_timestamps_are_read_as_unix_seconds() {
        // The ride simulation takes its pace from these, so a silent parse
        // failure would look like "the track has no timestamps".
        const WITH_TIMES: &str = r#"<?xml version="1.0"?>
        <TrainingCenterDatabase xmlns="http://www.garmin.com/xmlschemas/TrainingCenterDatabase/v2">
          <Activities><Activity Sport="Biking"><Lap><Track>
            <Trackpoint><Time>2021-06-20T11:57:25Z</Time>
              <Position><LatitudeDegrees>48.1</LatitudeDegrees><LongitudeDegrees>11.5</LongitudeDegrees></Position>
              <AltitudeMeters>500.0</AltitudeMeters></Trackpoint>
            <Trackpoint><Time>2021-06-20T11:57:33Z</Time>
              <Position><LatitudeDegrees>48.2</LatitudeDegrees><LongitudeDegrees>11.6</LongitudeDegrees></Position>
              <AltitudeMeters>501.0</AltitudeMeters></Trackpoint>
          </Track></Lap></Activity></Activities>
        </TrainingCenterDatabase>"#;
        let route = parse(WITH_TIMES.as_bytes()).expect("parses");
        let times: Vec<Option<f64>> = route.points().map(|p| p.time).collect();
        assert_eq!(
            times,
            vec![Some(1_624_190_245.0), Some(1_624_190_253.0)],
            "the <Time> elements must become seconds since the Unix epoch"
        );

        // A document without times still parses, with the field empty.
        const WITHOUT_TIMES: &str = r#"<?xml version="1.0"?>
        <TrainingCenterDatabase xmlns="http://www.garmin.com/xmlschemas/TrainingCenterDatabase/v2">
          <Courses><Course><Track>
            <Trackpoint><Position><LatitudeDegrees>48.1</LatitudeDegrees>
              <LongitudeDegrees>11.5</LongitudeDegrees></Position></Trackpoint>
            <Trackpoint><Position><LatitudeDegrees>48.2</LatitudeDegrees>
              <LongitudeDegrees>11.6</LongitudeDegrees></Position></Trackpoint>
          </Track></Course></Courses>
        </TrainingCenterDatabase>"#;
        let route = parse(WITHOUT_TIMES.as_bytes()).expect("parses");
        assert!(route.points().all(|p| p.time.is_none()));
    }

    #[test]
    fn elevation_is_read() {
        let route = parse(COURSE).expect("course must parse");
        assert_eq!(route.elevation_range(), Some((500.0, 510.0)));
    }

    #[test]
    fn a_large_jump_starts_a_new_segment() {
        let route = parse(ACTIVITY_WITH_GAP).expect("activity must parse");
        // ~14 km jump between points 2 and 3 -> two segments.
        assert_eq!(route.segments.len(), 2, "segments = {:?}", route.segments);
        assert_eq!(route.point_count(), 3);
    }

    #[test]
    fn falls_back_to_the_activity_id_as_name() {
        let route = parse(ACTIVITY_WITH_GAP).expect("activity must parse");
        assert_eq!(route.name.as_deref(), Some("2021-06-20T11:57:25Z"));
    }

    #[test]
    fn rejects_a_gpx_document() {
        let err = parse(b"<gpx version=\"1.1\"><trk/></gpx>").unwrap_err();
        assert!(err.to_string().contains("not a TCX document"), "{err}");
    }

    #[test]
    fn rejects_a_tcx_without_positions() {
        let no_positions = br#"<TrainingCenterDatabase><Activities><Activity>
            <Lap><Track><Trackpoint><AltitudeMeters>500</AltitudeMeters></Trackpoint></Track></Lap>
        </Activity></Activities></TrainingCenterDatabase>"#;
        assert!(
            parse(no_positions)
                .unwrap_err()
                .to_string()
                .contains("no trackpoints")
        );
    }

    #[test]
    fn malformed_xml_is_an_error_not_a_panic() {
        assert!(parse(b"<TrainingCenterDatabase><unclosed>").is_err());
    }
}
