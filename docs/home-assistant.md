# Home Assistant

rustbike is a Home Assistant device. It introduces its own entities over MQTT
**discovery** — one retained configuration message per entity — so the values turn up on a
device card called `rustbike` without a line of YAML on the Home Assistant side, with units,
device classes and long-term statistics where they mean something.

## Switching it on

The `[mqtt]` section of the configuration file (the app writes it in the commented template
on its first start):

```toml
[mqtt]
enabled = true
broker = "192.168.1.10"   # name or address, without a protocol
port = 1883
base_topic = "rustbike"   # every topic this app owns starts here
interval_s = 1.0          # seconds between two state messages
username = ""
password = ""             # written by hand, here; the app never prints or writes it
```

`cargo run -- --mqtt` prints the whole conversation — every discovery message, the
availability line and two example state sets — without connecting to anything. That is the
thing to read before pointing the app at a real broker.

The credentials stay in that file, written by hand. The settings page (`c`) offers
everything else (publish on/off, broker, port, base topic, interval) and never touches a
password: a password typed into a form is a password that ends up in a screenshot, a log
line or a commit.

## The entities

Twenty of them, on one device card:

| Entity | What it is | Unit |
| --- | --- | --- |
| Ride state | `idle` / `running` / `paused` / `finished`, as an enum with a picker in HA | — |
| Ride running | `ON` while the ride is running (binary) | — |
| Speed | the trainer's speed | km/h |
| Gradient | the gradient the rider *feels* (route plus the surface's constant term) | % |
| Power | the trainer's power | W |
| Cadence | cadence | rpm |
| Heart rate | from the strap, `unknown` without one | bpm |
| Gear | the virtual gear | — |
| Distance | travelled distance of this ride | km |
| Elapsed | moving time | min |
| Against the best ride | seconds against the best ride on this route, negative = ahead | s |
| Trainer / Heart-rate strap / Click shifter — connected | `ON`/`OFF` (binary) | — |
| … — battery | what the device reported at connect | % |
| … — signal | signal strength, `unknown` (the BLE layer reports RSSI for scans only) | dBm |

## What is published, and when

* **Values every `interval_s`, but only when they changed.** The retained message already
  tells a late reader what it says, so a repeat would only make the topic noisy. The values
  that move (speed, power, gradient, cadence, distance, elapsed) go out on the interval.
* **A change of the ride state goes out at once** — that is the message an automation
  triggers on.
* **`unknown` means "no measurement"**, never zero: no power meter is no power value, and a
  `0` would switch a fan on for a measurement that never happened.
* **An entity that can be empty carries no `device_class` and no `state_class`.** Home
  Assistant treats such a sensor as numerical and answers its `unknown` with *unavailable*,
  which reads like a broken configuration instead of like missing data. The entities that
  always have a number keep both, and with them the statistics.
* **`{base}/status`** is retained, carries `online`, is repeated every ten intervals, and its
  Last Will is `offline`. So a killed process takes its entities down with it (Home Assistant
  shows *unavailable*), and they come back within ten seconds of the app starting again.
* **State is retained**, so a Home Assistant restart has the last values immediately.

## Example: a fan that follows the pedalled watts

The first automation this app was built for. Replace the three entity ids with your own —
Home Assistant generates them from the device and entity names, so they are
`sensor.rustbike_power`, `sensor.rustbike_ride_state` and the fan on *your* installation.

```yaml
alias: Fan follows the ride's power
description: Sets a fan in steps from the pedalled watts.
mode: single
max_exceeded: silent
trigger:
  # The power enters a band and stays there for five seconds — that is what damps the
  # wobble of the watt values. A `state` trigger with `for:` would never fire here, because
  # every new value restarts the dwell.
  - platform: numeric_state
    entity_id: sensor.rustbike_power
    above: 10
    for: "00:00:05"
  - platform: numeric_state
    entity_id: sensor.rustbike_power
    above: 50
    for: "00:00:05"
  - platform: numeric_state
    entity_id: sensor.rustbike_power
    above: 100
    for: "00:00:05"
  - platform: numeric_state
    entity_id: sensor.rustbike_power
    above: 150
    for: "00:00:05"
  - platform: numeric_state
    entity_id: sensor.rustbike_power
    above: 200
    for: "00:00:05"
  - platform: numeric_state
    entity_id: sensor.rustbike_power
    above: 250
    for: "00:00:05"
  # The lowest band needs its own trigger in the other direction: `numeric_state` fires when
  # the value *enters* a band, so a drop out of the bottom one fires nothing by itself.
  - platform: numeric_state
    entity_id: sensor.rustbike_power
    below: 10
    for: "00:00:05"
  # The ride is over, or the app is gone (the Last Will does this part).
  - platform: state
    entity_id: sensor.rustbike_ride_state
    to:
      - "idle"
      - "finished"
      - "unavailable"
  - platform: state
    entity_id: sensor.rustbike_power
    to: "unavailable"
condition: []
action:
  - choose:
      - conditions:
          - condition: or
            conditions:
              - condition: state
                entity_id: sensor.rustbike_ride_state
                state:
                  - "idle"
                  - "finished"
                  - "unavailable"
              # A ride is running and nobody is pedalling.
              - condition: and
                conditions:
                  - condition: state
                    entity_id: sensor.rustbike_ride_state
                    state: "running"
                  - condition: numeric_state
                    entity_id: sensor.rustbike_power
                    below: 10
        sequence:
          - service: fan.turn_off
            target:
              entity_id: fan.living_room_fan
    default:
      # A pause leaves the fan where it is: someone who stops for a drink does not want to
      # lose the airflow.
      - condition: not
        conditions:
          - condition: state
            entity_id: sensor.rustbike_ride_state
            state: "paused"
      - variables:
          level: >-
            {% set w = states('sensor.rustbike_power') | float(0) %}
            {% if w >= 250 %}100
            {% elif w >= 200 %}80
            {% elif w >= 150 %}60
            {% elif w >= 100 %}40
            {% elif w >= 50 %}25
            {% else %}15{% endif %}
      # Only act when the level really changes, or the fan gets a command per second.
      - condition: template
        value_template: >-
          {{ level | int != state_attr('fan.living_room_fan', 'percentage') | int(-1) }}
      # The mode first, the level second: a mode change can overwrite the speed that was
      # just set.
      - service: fan.set_preset_mode
        target:
          entity_id: fan.living_room_fan
        data:
          preset_mode: normal
      # `fan.turn_on` with a percentage, not `fan.set_percentage`: a fan that is *off*
      # accepts the new level as a silent note (it beeps and stays where it is).
      - service: fan.turn_on
        target:
          entity_id: fan.living_room_fan
        data:
          percentage: "{{ level | int }}"
```

The six bands (`10/50/100/150/200/250` W) map onto six levels
(`15/25/40/60/80/100` %). If you change a level, keep the trigger bands in step with it, or
the automation stays silent in the band you left out. The five seconds in every `for:` are
the damping; raise them if the fan still feels nervous. In the "off" branch a resting level
(`fan.set_percentage` with, say, 15) is just as good as switching the fan off.

## Traps

* **"Unbekannt" and "nicht verfügbar" are not the same thing.** *Unknown* means the entity
  works and there is no value right now (no strap, no reference ride, no device connected).
  *Unavailable* means either the app is not running — or, if it is, that an entity carries a
  `device_class`/`state_class` and is being fed an `unknown`. The second one is a
  configuration mistake, and this app no longer makes it.
* **A fan that is off can ignore `set_percentage`.** Use `fan.turn_on` with a `percentage`,
  and set the preset mode *before* the speed.
* **`--no-ble` drives the ride synthetically**, so the "power" is a fixed 180 W. Anything
  that reacts to that sensor — a fan in the room — believes it.
