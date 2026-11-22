//! The `.erg` workout format: a power prescription over time.
//!
//! An `.erg` is what a training platform hands over when the workout *is* the watts: RacerMate's
//! CompuTrainer wrote it, TrainerRoad, GoldenCheetah and PerfPRO read it, and (per icTrainer's own answer)
//! that is the file an icTrainer workout is exported as when it is built in absolute watts rather than in
//! percent of FTP. It is a plain text file — a header, then one line per time mark:
//!
//! ```text
//! [COURSE HEADER]
//! VERSION = 2
//! UNITS = ENGLISH
//! DESCRIPTION = 5 MINUTE TEST
//! FILE NAME = FIVE_MINUTE_TEST.ERG
//! MINUTES  WATTS     (a tab in a real file; any whitespace is read)
//! [END COURSE HEADER]
//! [COURSE DATA]
//! 0.0  300
//! 1.0  300
//! 1.0  400
//! 2.0  400
//! 2.0  500
//! 3.0  500
//! 3.0  400
//! 5.0  400
//! [END COURSE DATA]
//! ```
//!
//! **Two rules hold the whole format**, and they are what this module exists to get right:
//!
//! * The time marks are **minutes in decimal** (`1.5` is one minute thirty) and are **non-decreasing**.
//!   Two marks carrying the *same* minute are a **step**: the load jumps at that instant. That is why the
//!   example above is a step test and why 1.0 appears twice — 300 W up to the minute, 400 W from it on.
//! * Between two marks with *different* minutes the value **ramps** linearly. `0.0 300 / 5.0 400` is five
//!   minutes of ramp, not five minutes at 300 W.
//!
//! So the file is a list of points and the ride is the polyline through them — [`ErgWorkout::marks`] keeps
//! them as read, [`ErgWorkout::target_w_at`] is the only place the two rules are applied, and
//! [`ErgWorkout::segments`] is the same polyline without the zero-length steps, for anything that wants to
//! draw or step through blocks.
//!
//! **Watts or percent.** A file built on a rider's FTP writes `MINUTES PERCENT` instead of `MINUTES WATTS`
//! (that is the `.mrc` flavour). Percent can only become watts with an FTP, so one has to be there: the
//! header's own `FTP = 220`, or the one the caller passes (the rider's configured FTP). A file that has
//! neither is **refused with the reason** rather than guessed at — reading `85` as 85 watts instead of 85 %
//! of a threshold is the one mistake this format makes easy, and it makes a rider's workout four times
//! harder than he asked for.
//!
//! Everything else in a file is **tolerated**: extra columns after the pair (they exist — some tools write
//! minutes/watts/%FTP), tabs or spaces, `;`-comments, CRLF line endings, and a `[COURSE TEXT]` section,
//! which is skipped whole because it holds German prose with the words in it that a data line is made of.

use std::path::Path;

use anyhow::{Context, Result, bail};

/// The highest watt a file may ask for. A trainer takes an `i16`, and 2500 W is already twice what a
/// professional can hold for a few seconds — anything above it is a typo (a percent value read as watts, or
/// a stray column), and a typo that drives the trainer is worth refusing.
const MAX_W: f64 = 2500.0;

/// One time mark: the load the workout asks for **from** this moment on (see the module note for the two
/// rules that make a repeated minute a step and a changed value a ramp).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ErgMark {
    /// Seconds from the start of the workout — the file's own minutes, decimal, already converted, because
    /// every clock in this app counts seconds.
    pub at_s: f64,
    /// The load asked for, in watts.
    pub watts: f64,
}

/// One block of the workout: a stretch of time and the two loads it runs between. A step has **no**
/// segment — it is a single instant, and [`ErgWorkout::segments`] leaves it out while its value carries on
/// into the next block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ErgSegment {
    pub start_s: f64,
    pub end_s: f64,
    pub from_w: f64,
    pub to_w: f64,
}

impl ErgSegment {
    /// How long the block lasts, in seconds.
    pub fn duration_s(&self) -> f64 {
        self.end_s - self.start_s
    }

    /// Whether the block holds one load rather than ramping to another.
    pub fn is_steady(&self) -> bool {
        (self.to_w - self.from_w).abs() < 1e-9
    }
}

/// A parsed workout: its marks, and what the file says about itself.
///
/// The whole thing travels in a ride's sidecar when the ride was a workout ([`crate::record::RideMeta`]), so it
/// is serialised — and nothing more than what the file itself said. The segments, the peak and the duration are
/// all **worked out** from the marks, so they are not stored: a stored copy of a derived value is a copy that
/// can disagree with its own source.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ErgWorkout {
    /// What the workout is called — see [`name_of`].
    pub name: String,
    /// The file's own `DESCRIPTION`, when it has one.
    pub description: Option<String>,
    /// The FTP a percent-based file was read with, when it was read with one. Kept because it belongs in
    /// what the app says about the workout: "85 % of 220 W" is the file's content, and a rider looking at
    /// 187 W has to be able to see where it came from.
    pub ftp_w: Option<f64>,
    /// The time marks, in order and in seconds.
    pub marks: Vec<ErgMark>,
}

impl ErgWorkout {
    /// How long the workout runs: the last mark's own time.
    pub fn duration_s(&self) -> f64 {
        self.marks.last().map(|mark| mark.at_s).unwrap_or(0.0)
    }

    /// The load asked for at a moment, in watts — the two rules of the format in one place.
    ///
    /// Before the first mark and after the last one the workout holds that mark's value: a ride that is
    /// started early or left running at the end must not read a load nobody wrote.
    pub fn target_w_at(&self, at_s: f64) -> f64 {
        let Some(first) = self.marks.first() else {
            return 0.0;
        };
        if at_s <= first.at_s {
            return first.watts;
        }
        // The **last** mark at or before the moment: with two marks on the same minute, that is the second
        // one, which is exactly what makes the step land on the instant it was written for.
        let index = self
            .marks
            .partition_point(|mark| mark.at_s <= at_s)
            .saturating_sub(1);
        let left = self.marks[index];
        let Some(right) = self.marks.get(index + 1) else {
            return left.watts;
        };
        let span = right.at_s - left.at_s;
        if span <= 0.0 {
            return right.watts;
        }
        let t = ((at_s - left.at_s) / span).clamp(0.0, 1.0);
        left.watts + (right.watts - left.watts) * t
    }

    /// The workout as blocks: the polyline without its steps, which are instants and not blocks.
    pub fn segments(&self) -> Vec<ErgSegment> {
        self.marks
            .windows(2)
            .filter(|pair| pair[1].at_s > pair[0].at_s)
            .map(|pair| ErgSegment {
                start_s: pair[0].at_s,
                end_s: pair[1].at_s,
                from_w: pair[0].watts,
                to_w: pair[1].watts,
            })
            .collect()
    }

    /// The workout's average load over its whole length, in watts — time-weighted, so a five-minute block at
    /// 300 W weighs four times what a one-minute block at 500 W does. What the home screen's row shows and
    /// what a rider compares his ride against.
    pub fn average_w(&self) -> f64 {
        let (mut area, mut span) = (0.0, 0.0);
        for segment in self.segments() {
            let dt = segment.duration_s();
            area += (segment.from_w + segment.to_w) / 2.0 * dt;
            span += dt;
        }
        if span > 0.0 { area / span } else { 0.0 }
    }

    /// The highest load the workout asks for, in watts.
    pub fn peak_w(&self) -> f64 {
        self.marks.iter().map(|mark| mark.watts).fold(0.0, f64::max)
    }

    /// What the workout **changes to next**, as `(when, load)` in seconds and watts — `None` once the ride
    /// is past the last change.
    ///
    /// A *change*, not the next mark: a file that writes a value and repeats it a second later (which is how
    /// a step is written — the old value and the new one on the same minute) has a mark there that changes
    /// nothing, and a rider asking "what is coming" does not want to be told the number he is already on.
    pub fn next_change(&self, at_s: f64) -> Option<(f64, f64)> {
        let current = self.target_w_at(at_s);
        self.marks
            .iter()
            .find(|mark| mark.at_s > at_s + 1e-9 && (mark.watts - current).abs() > 1e-9)
            .map(|mark| (mark.at_s, mark.watts))
    }

    /// How much of the workout is still ahead of a moment, in seconds (never negative).
    pub fn remaining_s(&self, at_s: f64) -> f64 {
        (self.duration_s() - at_s).max(0.0)
    }
}

/// Which column the data lines carry — the header's own table description, and the one line that decides
/// whether a file's numbers are watts or a share of a threshold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Columns {
    Watts,
    Percent,
}

impl Columns {
    /// Read the header's table-description line (`MINUTES WATTS`, `MINUTES PERCENT`, tab or space between).
    fn of(line: &str) -> Result<Self> {
        let upper = line.to_ascii_uppercase();
        if upper.contains("WATTS") {
            Ok(Self::Watts)
        } else if upper.contains("PERCENT") {
            Ok(Self::Percent)
        } else {
            bail!(
                "the header's column line says '{line}' — this app reads 'MINUTES WATTS' \
                 (and 'MINUTES PERCENT' only with an FTP)"
            )
        }
    }
}

/// What section of the file the reader is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Section {
    None,
    Header,
    Data,
    /// The optional `[COURSE TEXT]` block: prose for a rider, skipped whole.
    Cues,
}

/// Parse a `.erg` (or `.mrc`) workout.
///
/// `name_hint` is what the file is called when it says nothing about itself — the file's own name, in
/// practice. `ftp_w` is the rider's threshold, and it is only used for a `MINUTES PERCENT` file that has no
/// `FTP` of its own; pass `None` and such a file is refused with the reason.
pub fn parse(text: &str, name_hint: Option<&str>, ftp_w: Option<u16>) -> Result<ErgWorkout> {
    let mut section = Section::None;
    let mut description: Option<String> = None;
    let mut file_name: Option<String> = None;
    let mut header_ftp: Option<f64> = None;
    let mut columns: Option<Columns> = None;
    let mut raw_marks: Vec<(usize, f64, f64)> = Vec::new();

    for (index, line) in text.lines().enumerate() {
        let number = index + 1;
        // A ';' opens a comment anywhere in this format ("Comments of any kind can go after semicolon").
        let line = line.split(';').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let marker = line.to_ascii_uppercase();
        match marker.as_str() {
            "[COURSE HEADER]" => {
                section = Section::Header;
                continue;
            }
            "[END COURSE HEADER]" => {
                section = Section::None;
                continue;
            }
            "[COURSE DATA]" => {
                section = Section::Data;
                continue;
            }
            "[END COURSE DATA]" => {
                section = Section::None;
                continue;
            }
            "[COURSE TEXT]" => {
                section = Section::Cues;
                continue;
            }
            "[END COURSE TEXT]" => {
                section = Section::None;
                continue;
            }
            _ => {}
        }

        match section {
            Section::Header => match line.split_once('=') {
                Some((key, value)) => {
                    let value = value.trim().to_string();
                    match key.trim().to_ascii_uppercase().as_str() {
                        "DESCRIPTION" => description = non_empty(value).or(description),
                        "FILE NAME" => file_name = non_empty(value).or(file_name),
                        "FTP" => {
                            let parsed: f64 = value.parse().with_context(|| {
                                format!("line {number}: FTP is not a number ('{value}')")
                            })?;
                            if parsed <= 0.0 {
                                bail!(
                                    "line {number}: FTP has to be greater than nothing ('{value}')"
                                );
                            }
                            header_ftp = Some(parsed);
                        }
                        _ => {}
                    }
                }
                // No '=': this is the table description — the one header line that says what the columns
                // below are, and therefore the line that decides how the numbers are read.
                None => {
                    columns = Some(Columns::of(line).with_context(|| format!("line {number}"))?)
                }
            },
            Section::Data => {
                let mut fields = line.split_whitespace();
                let minutes: f64 = fields
                    .next()
                    .and_then(|field| field.parse().ok())
                    .with_context(|| {
                        format!(
                            "line {number}: '{line}' does not start with a time mark in minutes \
                             (the data is 'minutes<tab>watts')"
                        )
                    })?;
                let value: f64 = fields
                    .next()
                    .and_then(|field| field.parse().ok())
                    .with_context(|| {
                        format!("line {number}: '{line}' has no value after its time mark")
                    })?;
                if !minutes.is_finite() || minutes < 0.0 {
                    bail!("line {number}: '{line}' is a time mark in the past ({minutes})");
                }
                if let Some((_, previous, _)) = raw_marks.last()
                    && minutes < *previous
                {
                    bail!(
                        "line {number}: time goes backwards, {minutes} after {previous} — the marks \
                         are read in the order they are written"
                    );
                }
                raw_marks.push((number, minutes, value));
            }
            Section::Cues | Section::None => {}
        }
    }

    let columns = columns.context(
        "the header has no column line ('MINUTES\tWATTS'), so the numbers cannot be read",
    )?;
    if raw_marks.len() < 2 {
        bail!(
            "the file has {} time mark(s): a workout needs a beginning and an end",
            raw_marks.len()
        );
    }

    let ftp = header_ftp.or(ftp_w.map(f64::from));
    if columns == Columns::Percent && ftp.is_none() {
        bail!(
            "this file gives its loads in percent of FTP, and neither the file ('FTP = 220') nor the app \
             carries an FTP — reading 85 as 85 watts would make the workout four times too hard"
        );
    }

    let marks = raw_marks
        .into_iter()
        .map(|(number, minutes, value)| {
            let watts = match columns {
                Columns::Watts => value,
                Columns::Percent => value * ftp.unwrap_or(100.0) / 100.0,
            };
            if !watts.is_finite() || !(0.0..=MAX_W).contains(&watts) {
                bail!("line {number}: {watts:.0} W is not a load a ride can be given");
            }
            Ok(ErgMark {
                at_s: minutes * 60.0,
                watts,
            })
        })
        .collect::<Result<Vec<_>>>()?;

    Ok(ErgWorkout {
        name: name_of(description.as_deref(), file_name.as_deref(), name_hint),
        description,
        ftp_w: (columns == Columns::Percent).then_some(ftp).flatten(),
        marks,
    })
}

/// Read a workout from a file. `ftp_w` is the rider's threshold, for a file written in percent of it — the
/// file's own header wins when it carries one, because the file's content is what it is.
pub fn parse_file(path: &Path, ftp_w: Option<u16>) -> Result<ErgWorkout> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("cannot read the workout {}", path.display()))?;
    let stem = path.file_stem().and_then(|stem| stem.to_str());
    parse(&text, stem, ftp_w).with_context(|| format!("in {}", path.display()))
}

/// What the workout is called: its description, else the file name it carries (without the extension), else
/// what it is called on disk. Read in that order because a file made by a platform has a description that
/// says what the session *is* ("4x4 min @ 110 %") and a file name that says what it is called.
fn name_of(description: Option<&str>, file_name: Option<&str>, name_hint: Option<&str>) -> String {
    let from_file_name = file_name.map(|name| {
        Path::new(name)
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or(name)
            .trim()
            .to_string()
    });
    for candidate in [
        description.map(str::trim),
        from_file_name.as_deref(),
        name_hint.map(str::trim),
    ] {
        if let Some(text) = candidate
            && !text.is_empty()
        {
            return text.to_string();
        }
    }
    "ERG workout".to_string()
}

/// `Some` for a value that is not blank, so an empty `DESCRIPTION = ` does not win over the file name.
fn non_empty(value: String) -> Option<String> {
    (!value.trim().is_empty()).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The CompuTrainer manual's own Example 1 — a step test, and the case the format's first rule is for.
    const STEP_TEST: &str = "[COURSE HEADER]\r\nVERSION = 2\r\nUNITS = ENGLISH\r\n\
DESCRIPTION = 5 MINUTE TEST\r\nFILE NAME = FIVE_MINUTE_TEST.ERG\r\nMINUTES WATTS\r\n[END COURSE HEADER]\r\n\
[COURSE DATA]\r\n0.0 300\r\n1.0 300\r\n1.0 400\r\n2.0 400\r\n2.0 500\r\n3.0 500\r\n3.0 400\r\n5.0 400\r\n\
[END COURSE DATA]\r\n";

    /// The manual's Example 3 — the same shape without a single repeated mark, so every pair is a ramp.
    const RAMP_TEST: &str = "[COURSE HEADER]\nVERSION = 2\nUNITS = ENGLISH\nDESCRIPTION = 5 MINUTE RAMP\n\
FILE NAME = FIVE_MINUTE_RAMP.ERG\nMINUTES\tWATTS\n[END COURSE HEADER]\n[COURSE DATA]\n\
0.0\t300\n1.0\t400\n2.0\t500\n3.0\t400\n4.0\t300\n5.0\t0\n[END COURSE DATA]\n";

    #[test]
    fn a_step_test_is_read_as_a_step() {
        let workout =
            parse(STEP_TEST, Some("ignored"), None).expect("the manual's own example parses");
        assert_eq!(workout.name, "5 MINUTE TEST");
        assert_eq!(workout.duration_s(), 300.0);
        assert_eq!(
            workout.marks.len(),
            8,
            "every mark is kept, repeated ones too"
        );

        // The two rules, read off the same file: 300 W up to the minute, then the step to 400 W **at** it.
        assert_eq!(workout.target_w_at(0.0), 300.0);
        assert_eq!(workout.target_w_at(30.0), 300.0);
        assert_eq!(
            workout.target_w_at(60.0),
            400.0,
            "a repeated mark is a step, and the step lands on the instant"
        );
        assert_eq!(workout.target_w_at(61.0), 400.0);
        assert_eq!(workout.target_w_at(120.0), 500.0);
        assert_eq!(workout.target_w_at(180.0), 400.0);
        assert_eq!(workout.target_w_at(299.0), 400.0);
        // And nothing is invented outside the file: the first and last loads hold.
        assert_eq!(workout.target_w_at(-30.0), 300.0);
        assert_eq!(workout.target_w_at(900.0), 400.0);
    }

    #[test]
    fn a_changed_value_between_two_marks_is_a_ramp() {
        let workout = parse(RAMP_TEST, None, None).expect("the ramp example parses");
        assert_eq!(workout.duration_s(), 300.0);
        assert_eq!(workout.target_w_at(0.0), 300.0);
        assert_eq!(
            workout.target_w_at(30.0),
            350.0,
            "halfway through the first minute the ramp is halfway"
        );
        assert_eq!(workout.target_w_at(90.0), 450.0);
        assert_eq!(workout.target_w_at(270.0), 150.0);
        assert_eq!(workout.target_w_at(300.0), 0.0);
    }

    /// The blocks are the polyline without its steps: a step is an instant, so it is not a block — but its
    /// value is the one the next block starts from.
    #[test]
    fn the_segments_are_the_blocks_and_a_step_carries_into_the_next_one() {
        let workout = parse(STEP_TEST, None, None).expect("parses");
        let segments = workout.segments();
        assert_eq!(segments.len(), 4, "four blocks, three steps: {segments:?}");
        assert_eq!(
            segments,
            vec![
                ErgSegment {
                    start_s: 0.0,
                    end_s: 60.0,
                    from_w: 300.0,
                    to_w: 300.0
                },
                ErgSegment {
                    start_s: 60.0,
                    end_s: 120.0,
                    from_w: 400.0,
                    to_w: 400.0
                },
                ErgSegment {
                    start_s: 120.0,
                    end_s: 180.0,
                    from_w: 500.0,
                    to_w: 500.0
                },
                ErgSegment {
                    start_s: 180.0,
                    end_s: 300.0,
                    from_w: 400.0,
                    to_w: 400.0
                },
            ]
        );
        assert!(segments.iter().all(ErgSegment::is_steady));
        let total: f64 = segments.iter().map(ErgSegment::duration_s).sum();
        assert_eq!(total, workout.duration_s(), "the blocks cover the workout");

        // A ramp is one block, and it is not steady.
        let ramped = parse(RAMP_TEST, None, None).expect("parses").segments();
        assert_eq!(ramped.len(), 5);
        assert!(!ramped[0].is_steady());
        assert_eq!(ramped[0].from_w, 300.0);
        assert_eq!(ramped[0].to_w, 400.0);
    }

    /// The average is time-weighted, not the mean of the marks: the long tail of the step test counts for
    /// what it lasts.
    #[test]
    fn the_average_weighs_a_block_by_its_own_length() {
        let workout = parse(STEP_TEST, None, None).expect("parses");
        // 60 s at 300, 60 at 400, 60 at 500 and 120 at 400: 120000 Ws over 300 s.
        assert_eq!(workout.average_w(), 400.0);
        assert_eq!(workout.peak_w(), 500.0);
        // A ramp's average is the area under its line over its length: 1 min each of 300→400, 400→500,
        // 500→400, 400→300 and 300→0 is 105000 Ws over 300 s.
        let ramped = parse(RAMP_TEST, None, None).expect("parses");
        assert!(
            (ramped.average_w() - 350.0).abs() < 1e-9,
            "{}",
            ramped.average_w()
        );
    }

    /// The next thing the workout asks for, and what is left of the whole session: the two questions a rider
    /// has about a workout he is riding.
    #[test]
    fn the_next_change_is_the_next_mark_and_remaining_counts_down() {
        let workout = parse(STEP_TEST, None, None).expect("parses");
        assert_eq!(
            workout.next_change(0.0),
            Some((60.0, 400.0)),
            "the step at a minute"
        );
        assert_eq!(workout.next_change(59.0), Some((60.0, 400.0)));
        assert_eq!(
            workout.next_change(60.0),
            Some((120.0, 500.0)),
            "exactly on a mark, the next one is asked for — not the one already reached"
        );
        assert_eq!(workout.next_change(120.0), Some((180.0, 400.0)));
        assert_eq!(
            workout.next_change(240.0),
            None,
            "the last block runs to the end: nothing changes again"
        );
        assert_eq!(workout.next_change(300.0), None, "the end of the file");
        assert_eq!(workout.next_change(900.0), None);

        assert_eq!(workout.remaining_s(0.0), 300.0);
        assert_eq!(workout.remaining_s(120.0), 180.0);
        assert_eq!(workout.remaining_s(400.0), 0.0, "never negative");
    }

    /// The `.mrc` flavour: percent, which can only become watts with an FTP — the header's own, or the
    /// rider's. Without either, the file is refused with the reason rather than read as watts.
    #[test]
    fn percent_is_only_read_with_an_ftp() {
        let mrc = "[COURSE HEADER]\nVERSION = 2\nUNITS = ENGLISH\nDESCRIPTION = A description\n\
FILE NAME = blah.mrc\nMINUTES PERCENT\n[END COURSE HEADER]\n[COURSE DATA]\n0.00 50\n6.60 50\n6.60 140\n\
7.98 140\n[END COURSE DATA]\n";

        let refused = parse(mrc, Some("blah"), None).expect_err("no FTP anywhere");
        let said = format!("{refused:#}");
        assert!(
            said.contains("FTP"),
            "the refusal names what is missing: {said}"
        );

        let with_header = parse(
            &mrc.replace("DESCRIPTION", "FTP = 200\nDESCRIPTION"),
            None,
            None,
        )
        .expect("the header's FTP is enough");
        assert_eq!(with_header.ftp_w, Some(200.0));
        assert_eq!(with_header.target_w_at(0.0), 100.0, "50 % of 200 W");
        assert_eq!(with_header.target_w_at(6.6 * 60.0), 140.0 * 2.0);

        let with_config = parse(mrc, None, Some(250)).expect("the rider's FTP is enough too");
        assert_eq!(with_config.ftp_w, Some(250.0));
        assert_eq!(with_config.target_w_at(0.0), 125.0);
    }

    /// The tolerance the format needs in the wild: spaces instead of tabs, extra columns after the pair,
    /// `;`-comments, and a `[COURSE TEXT]` block whose prose looks exactly like data.
    #[test]
    fn a_real_file_is_read_past_its_comments_extra_columns_and_cues() {
        let messy = "; made by something that thinks it is helpful\n[COURSE HEADER]\nVERSION=2\n\
UNITS=ENGLISH\nDESCRIPTION=Intervals\nFILE NAME=intervals.erg\nFTP=250\nMINUTES\tWATTS\t%FTP\tCOMMENT\n\
[END COURSE HEADER]\n[COURSE DATA]\n0.00\t120 48 warm up\n10.00   120 48\n10.00   250 100 ; here we go\n\
20.00\t250 100\n[END COURSE DATA]\n[COURSE TEXT]\n600\tThis message will show up at 10:15\t10\n\
615\tAnd this one 120 watts later\t10\n[END COURSE TEXT]\n";

        let workout = parse(messy, Some("hint"), None).expect("a file from the wild parses");
        assert_eq!(workout.name, "Intervals", "the description names it");
        assert_eq!(workout.duration_s(), 1200.0);
        assert_eq!(workout.marks.len(), 4, "the cues' numbers are not marks");
        assert_eq!(workout.target_w_at(0.0), 120.0);
        assert_eq!(workout.target_w_at(600.0), 250.0, "the step at ten minutes");
        assert_eq!(
            workout.ftp_w, None,
            "watts were written, so no FTP was used"
        );
    }

    /// What a file cannot be is refused **with its line**, because the two mistakes this format invites are
    /// silent ones.
    #[test]
    fn a_broken_file_says_which_line_and_why() {
        let no_columns = "[COURSE HEADER]\nDESCRIPTION = x\n[END COURSE HEADER]\n\
[COURSE DATA]\n0.0 100\n1.0 200\n[END COURSE DATA]\n";
        let error = parse(no_columns, None, None).expect_err("no column line");
        assert!(format!("{error:#}").contains("column line"), "{error:#}");

        let one_mark = "[COURSE HEADER]\nMINUTES WATTS\n[END COURSE HEADER]\n\
[COURSE DATA]\n0.0 100\n[END COURSE DATA]\n";
        let error = parse(one_mark, None, None).expect_err("no end mark");
        assert!(
            format!("{error:#}").contains("beginning and an end"),
            "{error:#}"
        );

        let backwards = "[COURSE HEADER]\nMINUTES WATTS\n[END COURSE HEADER]\n\
[COURSE DATA]\n5.0 100\n1.0 200\n[END COURSE DATA]\n";
        let error = parse(backwards, None, None).expect_err("time goes backwards");
        assert!(format!("{error:#}").contains("backwards"), "{error:#}");

        let absurd = "[COURSE HEADER]\nMINUTES WATTS\n[END COURSE HEADER]\n\
[COURSE DATA]\n0.0 100\n1.0 9999\n[END COURSE DATA]\n";
        let error = parse(absurd, None, None).expect_err("9999 W is a typo");
        let said = format!("{error:#}");
        assert!(
            said.contains("line 6") && said.contains("9999 W"),
            "the refusal names the line and the value: {said}"
        );

        let no_value = "[COURSE HEADER]\nMINUTES WATTS\n[END COURSE HEADER]\n\
[COURSE DATA]\n0.0 100\n1.0\n[END COURSE DATA]\n";
        let error = parse(no_value, None, None).expect_err("a mark with no value");
        assert!(format!("{error:#}").contains("no value"), "{error:#}");
    }

    /// The name comes from the description, else from the file name in the header (without its extension),
    /// else from what the file is called on disk — and an empty line never wins.
    #[test]
    fn the_name_is_the_description_then_the_file_name_then_the_hint() {
        let described = parse(STEP_TEST, Some("on disk"), None).expect("parses");
        assert_eq!(described.name, "5 MINUTE TEST");

        let bare = "[COURSE HEADER]\nDESCRIPTION =\nFILE NAME = _Indoor_40_20.mrc\nMINUTES WATTS\n\
[END COURSE HEADER]\n[COURSE DATA]\n0.0 100\n1.0 100\n[END COURSE DATA]\n";
        let file_named = parse(bare, Some("on disk"), None).expect("parses");
        assert_eq!(
            file_named.name, "_Indoor_40_20",
            "the header's file name, no extension"
        );
        assert_eq!(file_named.description, None);

        let silent = "[COURSE HEADER]\nMINUTES WATTS\n[END COURSE HEADER]\n\
[COURSE DATA]\n0.0 100\n1.0 100\n[END COURSE DATA]\n";
        assert_eq!(
            parse(silent, Some("workout-3"), None).unwrap().name,
            "workout-3"
        );
        assert_eq!(parse(silent, None, None).unwrap().name, "ERG workout");
    }

    /// Minutes are decimal and the app counts seconds: the conversion is the file's own unit, and it is
    /// pinned here because a workout that is 60× too long is not a subtle failure.
    #[test]
    fn decimal_minutes_become_seconds() {
        let workout = parse(
            "[COURSE HEADER]\nMINUTES WATTS\n[END COURSE HEADER]\n\
[COURSE DATA]\n0.00 100\n1.50 100\n[END COURSE DATA]\n",
            None,
            None,
        )
        .expect("parses");
        assert_eq!(workout.duration_s(), 90.0, "1.50 minutes is ninety seconds");
    }
}
