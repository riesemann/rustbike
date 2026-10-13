//! Load a track file without caring which format it is.
//!
//! The app accepts **GPX** (planned routes and recorded tracks) and **TCX**
//! (Garmin/Strava export). The format is sniffed from the content, not the file
//! extension — exports often carry odd names (`Nordrunde .tcx`, `.gpx.txt`).

use std::path::Path;

use anyhow::{Context, Result, anyhow};

use crate::route::Route;
use crate::route::tcx;

/// Parse track bytes, guessing the format. `hint_name` is used as a fallback
/// route name when the document carries none.
pub fn load_bytes(bytes: &[u8], hint_name: Option<&str>) -> Result<Route> {
    if tcx::looks_like_tcx(bytes) {
        return tcx::parse(bytes);
    }
    match Route::from_gpx_bytes(bytes, hint_name) {
        Ok(route) => Ok(route),
        Err(gpx_err) => match tcx::parse(bytes) {
            Ok(route) => Ok(route),
            // Neither worked: report both attempts so the cause is visible.
            Err(tcx_err) => Err(anyhow!(
                "unrecognised track format (expected GPX or TCX)\n  as GPX: {gpx_err:#}\n  as TCX: {tcx_err:#}"
            )),
        },
    }
}

/// Read and parse a track file from disk.
pub fn load(path: &Path) -> Result<Route> {
    let bytes = std::fs::read(path)
        .with_context(|| format!("cannot read track file {}", path.display()))?;
    let hint = path.file_stem().and_then(|s| s.to_str());
    load_bytes(&bytes, hint).with_context(|| format!("cannot parse track file {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_gpx_by_content() {
        let gpx = include_bytes!("../../tests/fixtures/route.gpx");
        let route = load_bytes(gpx, None).expect("gpx must load");
        assert_eq!(route.segments.len(), 2);
    }

    #[test]
    fn picks_tcx_by_content() {
        let tcx = br#"<TrainingCenterDatabase><Courses><Course><Name>C</Name><Track>
            <Trackpoint><Position><LatitudeDegrees>48.1</LatitudeDegrees><LongitudeDegrees>11.5</LongitudeDegrees></Position></Trackpoint>
            <Trackpoint><Position><LatitudeDegrees>48.2</LatitudeDegrees><LongitudeDegrees>11.6</LongitudeDegrees></Position></Trackpoint>
        </Track></Course></Courses></TrainingCenterDatabase>"#;
        let route = load_bytes(tcx, None).expect("tcx must load");
        assert_eq!(route.name.as_deref(), Some("C"));
        assert_eq!(route.point_count(), 2);
    }

    #[test]
    fn unknown_content_reports_both_attempts() {
        let err = load_bytes(b"not xml at all", None).unwrap_err().to_string();
        assert!(err.contains("as GPX:"), "{err}");
        assert!(err.contains("as TCX:"), "{err}");
        assert!(err.contains("GPX or TCX"), "{err}");
    }
}
