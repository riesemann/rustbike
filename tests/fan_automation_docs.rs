//! The fan automation in `docs/home-assistant.md` has a rule that nothing else checks: its trigger bands and
//! the thresholds in its level template have to be **the same numbers**, or the fan stays silent in the band
//! that was left out — and the two lists are edited by hand, in two different places, in a YAML block that
//! Home Assistant only ever finds out about at runtime.
//!
//! The page says "keep both trigger lists in step" in prose. This is the same sentence as a test.

use std::path::PathBuf;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// The fan automation as the documentation shows it: the first fenced `yaml` block that starts with `alias:`.
fn automation() -> String {
    let path = repo().join("docs/home-assistant.md");
    let text = std::fs::read_to_string(&path).expect("the page is part of the repository");
    let start = text
        .find("```yaml\nalias:")
        .expect("docs/home-assistant.md shows no fan automation: is the example gone?");
    let after = &text[start + "```yaml\n".len()..];
    let end = after.find("\n```").expect("the fence is closed");
    after[..end].to_string()
}

/// The trigger list, one entry per `- platform:` line (deeper list items belong to their parent).
fn triggers(text: &str) -> Vec<String> {
    text.split("\n  - ")
        .skip(1)
        .map(|item| item.split("\n  - ").next().unwrap_or(item).to_string())
        .collect()
}

/// The numbers one trigger item carries for one key (`above`/`below`), in the order they appear.
fn numbers(item: &str, key: &str) -> Vec<u32> {
    item.lines()
        .filter_map(|line| line.trim().strip_prefix(key)?.trim().strip_prefix(':'))
        .filter_map(|value| value.trim().trim_matches('"').parse().ok())
        .collect()
}

/// The bands of one sensor: the `numeric_state` triggers that name it, `above` and `below` apart.
fn trigger_bands(text: &str, entity: &str) -> (Vec<u32>, Vec<u32>) {
    let mine: Vec<String> = triggers(text)
        .into_iter()
        .filter(|item| is_band(item) && item.contains(&format!("entity_id: {entity}")))
        .collect();
    assert!(
        !mine.is_empty(),
        "the automation has no band trigger for {entity}"
    );
    let flat = |key: &str| -> Vec<u32> {
        let mut all: Vec<u32> = mine.iter().flat_map(|item| numbers(item, key)).collect();
        all.sort_unstable();
        all
    };
    (flat("above"), flat("below"))
}

/// A trigger list entry that follows a number into a band — `trigger:`/`platform:`, whichever
/// spelling the page is written in.
fn is_band(item: &str) -> bool {
    item.starts_with("trigger: numeric_state") || item.starts_with("platform: numeric_state")
}

/// The body of one `{% set … %}` chain in the level template, from the value on.
fn chain(text: &str, name: &str) -> String {
    let from = text
        .find(&format!("{{% set {name} ="))
        .unwrap_or_else(|| panic!("the level template has no `{name}`"));
    let rest = &text[from..];
    let end = rest.find("%}").expect("the set tag is closed");
    rest[..end]
        .split_once('=')
        .expect("a `set` tag has an `=`")
        .1
        .to_string()
}

/// The percentages the chain can answer with: the number each `else` branch leads to, plus the last one.
fn levels(chain: &str) -> Vec<u32> {
    chain
        .split(" else ")
        .map(|branch| {
            branch
                .trim()
                .chars()
                .take_while(char::is_ascii_digit)
                .collect::<String>()
                .parse()
                .unwrap_or_else(|_| {
                    panic!("a branch of the level chain starts with no number: {branch:?}")
                })
        })
        .collect()
}

/// The band a chain switches at: every number that follows a `>=`.
fn thresholds(chain: &str) -> Vec<u32> {
    let mut found = Vec::new();
    let mut rest = chain;
    while let Some(at) = rest.find(">= ") {
        rest = &rest[at + 3..];
        let number: String = rest.chars().take_while(char::is_ascii_digit).collect();
        found.push(number.parse().unwrap_or_else(|_| {
            panic!("`>= ` in the level chain is followed by no number: {rest:?}")
        }));
    }
    found
}

/// Every band a trigger fires on is also a threshold in the template that turns it into a level — for the
/// watts and the speed alike. The lowest band is the exception by design: it is the one that switches the fan
/// **off**, and the template's `else` is the level just above it.
#[test]
fn the_trigger_bands_are_the_template_thresholds() {
    let text = automation();
    for (entity, name) in [
        ("sensor.rustbike_power", "by_watts"),
        ("sensor.rustbike_speed", "by_speed"),
    ] {
        let (above, below) = trigger_bands(&text, entity);
        assert!(
            above.len() >= 2,
            "{entity}: a curve with one band is not a curve"
        );
        let mut wanted = thresholds(&chain(&text, name));
        wanted.sort_unstable();
        assert_eq!(
            wanted,
            above[1..],
            "{entity}: the trigger bands and the `{name}` thresholds have drifted apart"
        );
        assert_eq!(
            below,
            vec![above[0]],
            "{entity}: the band that switches the fan off has to be the lowest one"
        );
    }
}

/// Both curves are the same curve twice: the level a band asks for has to mean the same thing on either side,
/// or the `max()` of the two would be a comparison of apples and pears.
#[test]
fn the_two_curves_offer_the_same_levels() {
    let text = automation();
    assert!(
        text.contains("entity_id: sensor.rustbike_speed"),
        "the speed is no longer part of the automation"
    );
    let watts = chain(&text, "by_watts");
    let speed = chain(&text, "by_speed");
    assert_eq!(
        levels(&watts),
        levels(&speed),
        "the watt levels and the speed levels have drifted apart"
    );
    assert!(
        levels(&watts).windows(2).all(|pair| pair[0] > pair[1]),
        "the levels have to fall as the bands do: {:?}",
        levels(&watts)
    );
    let (watts_bands, _) = trigger_bands(&text, "sensor.rustbike_power");
    let (speed_bands, _) = trigger_bands(&text, "sensor.rustbike_speed");
    assert_eq!(
        watts_bands.len(),
        speed_bands.len(),
        "the two curves no longer have the same number of bands: {watts_bands:?} watts, {speed_bands:?} km/h"
    );
}

/// The damping is what makes the fan bearable, and it lives on every band trigger — a band added without a
/// `for:` would make the fan chase the wobble it was built to ignore.
#[test]
fn every_band_waits_for_its_dwell() {
    let text = automation();
    let bands: Vec<String> = triggers(&text)
        .into_iter()
        .filter(|item| is_band(item))
        .collect();
    assert!(bands.len() >= 4, "the automation has almost no bands left");
    for band in &bands {
        assert!(
            band.contains("for: \"00:00:05\""),
            "a band trigger has lost its dwell:\n{band}"
        );
    }
}

/// The fan is named **once**, in the automation's own `variables`, and the places that need it read that one
/// name. A placeholder written out four times is a placeholder that gets replaced three times — and then the
/// automation fires, the level is computed, and only the last step fails, where nothing warns you.
#[test]
fn the_fan_is_named_once() {
    let text = automation();
    let written_out = text.matches("fan.living_room_fan").count();
    assert_eq!(
        written_out, 1,
        "the fan entity is spelled out {written_out} times; it belongs in `variables` once"
    );
    assert!(
        text.contains("variables:\n  fan_entity: fan.living_room_fan"),
        "the one place the fan is named is not the top-level `variables` block"
    );
    for call in ["fan.turn_off", "fan.set_preset_mode", "fan.turn_on"] {
        assert!(
            text.contains(&format!(
                "action: {call}\n            target:\n              entity_id: \"{{{{ fan_entity }}}}\""
            )) || text.contains(&format!(
                "action: {call}\n        target:\n          entity_id: \"{{{{ fan_entity }}}}\""
            )),
            "{call} no longer takes its target from the `fan_entity` variable"
        );
    }
    assert!(
        text.contains("state_attr(fan_entity, 'percentage')"),
        "the check on what the fan is already doing still names the entity itself"
    );
}

/// A ride with neither watts nor speed is the one the fan is switched off for — both halves, because a rider
/// rolling downhill has no watts and should keep his air.
#[test]
fn the_fan_is_switched_off_only_with_both_halves_at_the_bottom() {
    let text = automation();
    let off = text
        .split("condition: or")
        .nth(1)
        .expect("the automation has no branch that switches the fan off");
    for entity in ["sensor.rustbike_power", "sensor.rustbike_speed"] {
        let (_, below) = trigger_bands(&text, entity);
        let wanted = format!(
            "entity_id: {entity}\n                    below: {}",
            below[0]
        );
        assert!(
            off.contains(&wanted),
            "the off branch no longer asks {entity} to be below {}",
            below[0]
        );
    }
}
