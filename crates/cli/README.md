# backsight: the command line

Describe a shot by what you know, in one or more files, and let the solver work out the rest.

```bash
cargo run --release -p backsight-cli -- table samples/tikka.toml samples/eldm-140.toml @level @calm @icao
```

The examples below are run from [`samples/`](samples), using its files.

## The idea

- **Several files, merged.** Keep the rifle, the load and the day's weather and observations in separate files, and pass the ones you want. Each fact may be given only once across all files.
- **Anything not given is unknown.** There is no list of unknowns to write. `check` says what the data leaves free; `solve` and `table` need nothing free.
- **Values carry units.** `"2710 fps"`, `"41 F"`, `"600 yd"`. A value with a dimension and no unit is an error, except a ballistic coefficient, which is always published in lb/in² and may be bare.
- **Presets** start with `@` and work like files: `@level`, `@calm`, `@icao`, `@metro`, `@stp`. See `backsight presets`.

## Commands

```
backsight check FILES...    what is given, what is unknown, how many unknowns are free
backsight solve FILES...    find the unknowns, with uncertainties and correlations
backsight table FILES...    solve, then print a range table
backsight presets           list the presets
```

Options for all three:

| Option | Meaning |
|---|---|
| `--set KEY=VALUE` | Give a fact, or replace what the files say. Replacements are listed in the output. |
| `--free KEY` | Make a given fact unknown, e.g. `--free load.bc`. `--free wind` frees both parts of the wind. |
| `--units imperial\|metric` | Units for results (default imperial). |

Options for `table`:

| Option | Meaning |
|---|---|
| `--range "100 yd..1000 yd step 100 yd"` | Distances. A unit given once applies throughout. |
| `--show "COLUMN [UNIT]"` | A column; repeat for more. Columns: `elevation`, `windage` (what to dial, ± shown), `height`, `right` (position relative to the line of sight, ± shown), `velocity`, `mach`, `energy`, `time`. |
| `--csv` | CSV, with an uncertainty column after each value. |

## Examples

What is still missing?

```bash
backsight check tikka.toml eldm-140.toml @level
```

A dope card for standard air:

```bash
backsight table tikka.toml eldm-140.toml @level @calm @icao
```

Fit the BC to a day's drops, keeping the published value in the load file:

```bash
backsight solve tikka.toml eldm-140.toml range-day.toml @level --set wind.head="0 mph" --free load.bc
```

Today's temperature instead of the preset's:

```bash
backsight table tikka.toml eldm-140.toml @level @calm @icao --set weather.temperature="28 F" --csv > today.csv
```

## Files

TOML, one table per subject. Every value is a string with its unit.

```toml
[rifle]
sight_height = "1.9 in"
zero         = "100 yd"   # on target in height and windage: fixes elevation and azimuth
elevation    = "2.1 mil"  # bore above line of sight; rarely given
azimuth      = "0 mil"    # bore right of line of sight; rarely given

[load]
drag     = "G7"           # G1 or G7; required
bc       = "0.315"        # lb/in2 if bare, or "214 kg/m2"
velocity = "2710 fps"
mass     = "140 gr"       # needed for energy

[shot]
look_angle = "5 deg"      # uphill positive

[weather]
temperature      = "41 F"
station_pressure = "25.10 inHg"   # actual pressure where you stand
# or: sea_level_pressure = "30.02 inHg" with altitude = "4500 ft"
humidity         = "30 %"

[wind]                    # the same over the whole range
speed = "10 mph"
from  = "3 o'clock"       # or an angle clockwise from ahead: "90 deg"
# or by parts: from_right = "8 mph", head = "-3 mph" (negative is a tailwind)

[settings]
step     = "10 m"         # calculation step
max_time = "30 s"         # give up after this flight time

[[observe]]               # repeat for each observation; files add to the list
at        = "600 yd"      # a distance, or a time such as "0.8 s"
elevation = "3.9 mil"     # dialled up to hit
windage   = "0.2 mil +- 0.1"
# also: height, right (positions), velocity, time, energy
```

### Uncertainties

Add `+- σ` (or `± σ`) to any quantity the solver can find, or to an observation:

- `velocity = "2710 fps +- 15"` makes the velocity a prior: known to about ±15 fps. The solver may move it, at a cost.
- `bc = "0.315 +- 3%"`: a `%` is relative to the value (for humidity it is percentage points).
- An observation without one gets a default, listed in the output: 0.1 mil for angles, 0.1 mil times the distance for heights, 1 m/s, 1 ms, 1 % of an energy.

### Merging

- A key given in two files is an error that names both places. So is the same quantity given two ways, such as `station_pressure` in one file and `sea_level_pressure` in another.
- `--set` replaces instead, including a preset's value or the same quantity written another way, and says what it replaced.
- `--free` removes a fact. Freeing one part of a wind given by speed and direction keeps the other part.

### Starting values

Unknowns need somewhere for the solver to start: 800 m/s, a typical BC for the drag model, standard weather, no wind. They are never treated as data.

## When the solver refuses

`check`, `solve` and `table` count a combination as free when the data cannot pin it down, including when it pins it down so loosely that a quantity's uncertainty is wider than its whole valid range. Each free combination comes with what would fix it:

```
Free         1 (one combination, involving BC, head/tailwind)
             give load.bc, or observe at more distances
             give a wind, use @calm, or observe windage
```
