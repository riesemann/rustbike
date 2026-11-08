# Home Assistant

rustbike is a Home Assistant device. It introduces its own entities over MQTT
**discovery** — one retained configuration message per entity — so the values turn up on a
device card called `rustbike` without a line of YAML on the Home Assistant side, with units,
device classes and long-term statistics where they mean something.

The publisher belongs to the **app**, not to a ride: while rustbike runs, Home Assistant has the device —
with the ride's numbers during a ride and `idle` between two rides — and it says goodbye (the will covers a
crash) when the app quits.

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
| Speed | the ridden speed, computed from the rider's power — not the trainer's | km/h |
| Gradient | the gradient the rider *feels* (route × difficulty, plus the surface's and the gear's constant terms) | % |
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

**The same curve is built into rustbike.** For a rider who has no Home Assistant, the app drives a
SwitchBot fan itself — over its own Bluetooth link, with these bands and these rules ([`[fan]` in the
config](configuration.md#fan-a-fan-that-follows-the-watts)). **Pick one owner**: if both drive the same
fan, they will take turns and the fan stutters — and while Home Assistant polls the fan it is also holding
the Bluetooth link the app needs.

## Example: a lamp that glows with the watts (a blueprint)

The "Dynamo" the ride invites: a lamp that is barely lit while you spin up and bright at effort, so the room
glows with what your legs are doing. It is a **blueprint**, not a hand-written automation — it takes the
sensors, the lamp and three numbers as inputs, and nothing in it names an installation.

The file is [`blueprints/automation/rustbike/dynamo.yaml`](../blueprints/automation/rustbike/dynamo.yaml) in
this repository, and the text below is that file, unchanged.

**Getting it in** — any one of these:

1. **Copy the file** to `config/blueprints/automation/rustbike/dynamo.yaml` in your Home Assistant
   installation.
2. **Import it by URL** once the repository is reachable: *Settings → Automations & scenes → Blueprints →
   Import blueprint*, and paste the raw link to that file.
3. **Paste it as a plain automation**: delete the `blueprint:` block, replace every `!input …` with the entity
   or number it names, and put it under `automation:` in `configuration.yaml`.

Then: *Settings → Automations & scenes → Blueprints → Dynamo → Create automation*, pick rustbike's **Power**
sensor, its **Ride state** sensor and the lamp. The three numbers default to something sane: full brightness at
400 W, 25 of 255 at rest (on a bike that is one or two lamps — raise it if the room is too dark), one second of
fade.

**What it does**

| Situation | The lamp |
| --- | --- |
| ride `running`, power below 5 W | off |
| ride `running`, pedalling | brightness follows the watts, linearly to `max_watts` |
| ride `paused` | unchanged (someone stopping for a drink does not want the room to go dark) |
| ride `idle` / `finished` | off |
| power `unknown` / `unavailable`, or the app is gone (Last Will) | off |

```yaml
blueprint:
  name: Dynamo - a lamp that glows with the pedalled watts
  description: >-
    Sets a lamp's brightness from the power rustbike publishes: dim while the rider spins up, bright at
    effort, so the room glows with the watts. Switched off when the ride is idle or over, and left alone
    while it is paused.

    Needs rustbike's MQTT entities (see docs/home-assistant.md in the repository). Nothing is written by
    hand: pick the two sensors and the lamp, and the rest are numbers.
  domain: automation
  source_url: https://github.com/riesemann/rustbike/blob/main/blueprints/automation/rustbike/dynamo.yaml
  input:
    power_sensor:
      name: Power
      description: rustbike's power sensor (W) - the device card's "Power".
      selector:
        entity:
          domain: sensor
          device_class: power
    ride_state_sensor:
      name: Ride state
      description: >-
        rustbike's ride state (idle / running / paused / finished). The lamp goes off when the ride is idle
        or finished, and stays where it is while it is paused.
      selector:
        entity:
          domain: sensor
    light_entity:
      name: Lamp
      description: The lamp (or light group) that glows with the watts.
      selector:
        entity:
          domain: light
    max_watts:
      name: Watts for full brightness
      description: The power at which the lamp is at its brightest. Below it the brightness follows the watts.
      default: 400
      selector:
        number:
          min: 50
          max: 1500
          step: 25
          unit_of_measurement: W
          mode: slider
    min_brightness:
      name: Brightness at rest
      description: What the lamp shows when the rider is only just turning the pedals.
      default: 25
      selector:
        number:
          min: 1
          max: 200
          mode: slider
    max_brightness:
      name: Brightness at full power
      description: What the lamp shows at "watts for full brightness". Keep it above the brightness at rest.
      default: 255
      selector:
        number:
          min: 10
          max: 255
          mode: slider
    transition_s:
      name: Fade
      description: >-
        Seconds the lamp takes to reach a new brightness. One second is enough to turn the watt values (one a
        second) into a glow instead of a flicker; zero makes it step.
      default: 1
      selector:
        number:
          min: 0
          max: 5
          step: 0.5
          unit_of_measurement: s

# The inputs, as names the templates below can read.
variables:
  power: !input power_sensor
  ride: !input ride_state_sensor
  lamp: !input light_entity
  full_watts: !input max_watts
  low: !input min_brightness
  high: !input max_brightness
  fade: !input transition_s

# The power sensor publishes once a second, so this fires once a second; `single` keeps them from queuing up
# behind a lamp that is slow to answer, and `silent` keeps the log quiet about the ones that were dropped.
mode: single
max_exceeded: silent

trigger:
  # Every new watt value. A `numeric_state` trigger with `for:` would never fire here: every new value
  # restarts the dwell, and the brightness would never follow.
  - platform: state
    entity_id: !input power_sensor
  # The ride ends, the app goes away (its Last Will does this), or nothing is being measured.
  - platform: state
    entity_id: !input ride_state_sensor
    to:
      - "idle"
      - "finished"
      - "unavailable"
  - platform: state
    entity_id: !input power_sensor
    to:
      - "unavailable"
      - "unknown"

condition: []

action:
  - choose:
      # Off: the ride is not running, there is no measurement at all, or nobody is pedalling.
      - conditions:
          - or:
              - condition: template
                value_template: "{{ states(ride) in ['idle', 'finished', 'unavailable'] }}"
              - condition: template
                value_template: "{{ states(power) in ['unavailable', 'unknown'] }}"
              - condition: template
                value_template: "{{ states(power) | float(0) < 5 }}"
        sequence:
          - service: light.turn_off
            target:
              entity_id: !input light_entity
            data:
              transition: "{{ fade | float(1) }}"
    default:
      # A pause leaves the lamp where it is: someone who stops for a drink does not want the room to go dark.
      - condition: template
        value_template: "{{ states(ride) != 'paused' }}"
      - variables:
          watts: "{{ states(power) | float(0) }}"
          level: >-
            {%- set share = [watts / (full_watts | float(400)), 1] | min -%}
            {{ (low | int + (high | int - low | int) * share) | round(0) | int }}
      # Only act when the brightness really changes, or the lamp gets a command per second for nothing.
      - condition: template
        value_template: "{{ (state_attr(lamp, 'brightness') | int(-1)) != level }}"
      # `brightness` and not `brightness_pct`: this is the 1..255 the attribute itself carries, so the level
      # that was computed is the level that is set.
      - service: light.turn_on
        target:
          entity_id: !input light_entity
        data:
          brightness: "{{ level | int }}"
          transition: "{{ fade | float(1) }}"
```

**Three things worth knowing**

* **`brightness`, not `brightness_pct`.** The number computed here is the 1–255 the attribute itself carries,
  so the level that is computed is the level that is set. `brightness_pct` would round it twice.
* **`transition` is the smoothing.** The power sensor publishes once a second, so without a fade the lamp steps
  once a second — which reads as flickering, not as effort. One second is enough at the default interval;
  `interval_s` in the app's `[mqtt]` section and this value belong together.
* **`mode: single`** with `max_exceeded: silent`: a lamp that is slow to answer must not build a queue of
  second-old brightnesses. The dropped ones are the same value anyway.

And the same trap the fan example has: a **`state` trigger**, not `numeric_state` with `for:`. Every new watt
value restarts a dwell, so `for:` would never fire and the lamp would never follow.

## Traps

* **"Unbekannt" and "nicht verfügbar" are not the same thing.** *Unknown* means the entity
  works and there is no value right now (no strap, no reference ride, no device connected).
  *Unavailable* means either the app is not running — or, if it is, that an entity carries a
  `device_class`/`state_class` and is being fed an `unknown`. The second one is a
  configuration mistake, and this app no longer makes it.
* **A message about a missing state class is Home Assistant's, not the app's.** The entities that
  can be empty (heart rate, the delta against the best ride, the batteries, the signal strengths)
  stopped carrying a `state_class` in 0.5.0 — for the reason in the bullet above — and Home
  Assistant, which had already written long-term statistics for them, now says so: *"Entity
  sensor.rustbike_against_the_best_ride no longer has a state class, therefore we cannot track
  long term statistics for it anymore"*. Nothing is broken, nothing needs publishing again, and the
  entity keeps working; it simply accumulates no statistics any more (for a delta or a signal
  strength there is nothing worth accumulating). It clears where Home Assistant offers it —
  **Developer tools → Statistics**, the *state class removed* entry with its delete button — and
  leaving it is harmless too: it is a repair card, not an error. Turning the class back on would
  silence it the other way, at the price of the whole point: an entity that can be empty would
  answer its honest *unknown* with *unavailable*, so a ride without a reference route would look
  like a broken integration for as long as it lasted.
* **A fan that is off can ignore `set_percentage`.** Use `fan.turn_on` with a `percentage`,
  and set the preset mode *before* the speed.
* **`--no-ble` drives the ride synthetically**, so the "power" is a fixed 180 W — *unless* `--speed`
  names a speed: then the ride is driven at that speed and **no** power is simulated, so the power
  sensor has no value at all and anything that reacts to it (a fan in the room) sees nothing.
