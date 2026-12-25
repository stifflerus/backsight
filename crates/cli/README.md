# backsight: the command line

Describe a shot by what you know, in one or more files, and let the solver work out the rest.

```bash
cargo run --release -p backsight-cli -- table samples/tikka.facts samples/eldm-140.facts samples/zero-100yd.facts @std
```

The examples below are run from [`samples/`](samples), using its files.

## The idea

- **Several files, merged.** Keep the rifle, the load and the day's weather and observations in separate files, and pass the ones you want. Every fact counts; `:=` replaces one instead.
- **Anything not given is unknown.** There is no list of unknowns to write. `check` says what the data leaves free; every other command needs nothing free.
- **Common jobs have their own commands; `solve` does everything.** `dope`, `zero`, `mpbr`, `events` and `fit` are fixed recipes on `solve`. Add `--explain` to any of them to print the `solve` command it stands for, as a starting point for your own.
- **Values carry units.** `2710fps`, `41F`, `600yd`. A space before the unit is allowed (`2710 fps`) but never needed, so on the command line most values need no quotes. A value with a dimension and no unit is an error, except a ballistic coefficient, which is always published in lb/in² and may be bare.
- **Presets** start with `@` and work like files: `@level`, `@calm`, `@icao`, `@metro`, `@stp`, and `@std`, which is `@level @calm @icao` together. Use the parts on their own when you have real weather or wind, or `:=` to replace one value. See `backsight presets`.

## Commands

```
backsight dope FILES... --at 650yd      what to dial at a distance, with velocity, energy, time
backsight table FILES...                a range table
backsight zero FILES... [--move 200yd]  where the bullet crosses the line of sight; moving the zero
backsight mpbr FILES... --vital 8in     maximum point-blank range, and the zero that gives it
backsight events FILES...               crossings, highest point, transonic, subsonic
backsight fit bc|velocity FILES...      fit the BC or muzzle velocity to observations
backsight check FILES...                what is given, what is unknown, how many unknowns are free
backsight solve FILES...                anything: find the unknowns and answer --ask questions
backsight presets                       list the presets
```

Options for every command but `presets`:

| Option | Meaning |
|---|---|
| `--fact LINE` | Add a fact line, read after the files: `--fact "elevation at 600yd = 3.9mil"`, `--fact "load.bc := 0.3"` to replace one, `--fact "shot moved changes rifle.elevation"` to add a [shot](#shots). See [Files](#files). |
| `--drop WHAT` | Forget what was said about a key, `wind`, `weather` or a measure at a place, so that it becomes unknown: `--drop load.bc`, `--drop "right at 100yd"`. Read after every `--fact`. |
| `--units imperial\|metric` | Units for results (default imperial). |
| `--angle moa\|mil` | Unit for angles to dial: elevation and windage in tables, dope, `zero --move` and solved estimates. Defaults to moa with imperial units and mil with metric, the turrets most shooters use with each. |
| `--explain` | For `dope`, `zero`, `mpbr`, `events` and `fit`: print the equivalent `solve` command instead of running. |

Exit status: 0 for a result, 2 for input that can't be read (including a mistake in the command line), and 1 for the other two failures: facts that can't be met, or an answer that depends on something left free. See [When the solver refuses](#when-the-solver-refuses).

Options for `solve`:

| Option | Meaning |
|---|---|
| `--ask "QUESTION"` | A question, answered with its uncertainty; repeat for more. See [Questions](#questions). |

Options for `table`:

| Option | Meaning |
|---|---|
| `--range 100yd..1000yd` | Distances. A unit given once covers both ends: `100..1000yd`. |
| `--step 50yd` | Distance between rows. Without it: 100 yd (or m), or a tenth of `--range`. |
| `--show "COLUMN [UNIT]"` | A column; repeat for more. Columns: `elevation`, `windage` (what to dial, ± shown), `height`, `right` (position relative to the line of sight, ± shown), `velocity`, `mach`, `energy`, `time`. |

A table is a fact line per column per distance. It stops after the last distance the bullet reaches within `settings.max_time`, and a note on standard error says which distances are left out.

### Output

Every command but `check` and `presets` prints facts, one per line, in the form it reads them:

```
SUBJECT = VALUE +- SIGMA # COMMENT
```

- The subject is a key (`load.bc`) or a measure at a place (`elevation at 650yd`, `distance at far zero`). A fact about a shot other than the first starts with its name: `moved: distance at far zero`.
- The value has its unit and no space before it. The σ is in the same unit; it is left out when the value is exact.
- `none` is the value of a place the bullet does not get to, and `free` of an unknown the facts leave free. The comment says why, or what would fix it.
- A line starting with `#` is a comment. The first says how many facts and unknowns there were and how well they fit (χ²), and `# correlation A B +0.97` lines follow strongly correlated unknowns.
- Notes go to standard error, each starting `note: `, so standard output holds only the results. On a terminal the columns are lined up; in a pipe each line is written as it is, so `grep`, `cut -d=` and `awk` work on it.

```bash
backsight dope tikka.facts eldm-140.facts zero-100yd.facts @std --at 650yd
```

```
# 6 facts, 6 unknowns, χ² 0.00
elevation at 650yd = 15.2moa +- 0.5
windage at 650yd = 0.0moa +- 0.3
height at 650yd = -103.5in +- 3.3
velocity at 650yd = 1845fps +- 41
energy at 650yd = 1058ft-lb +- 47
time at 650yd = 0.873s +- 0.011
```

`solve` prints every unknown it found, then the answers to its questions. A value that is asked for is printed once, as asked.

### Measures and places

Observations and questions use the same words.

- **Measures:** `elevation`, `windage` (angles to dial up and right), `height`, `right` (position relative to the line of sight), `velocity`, `time`, `energy`, `distance` (along the line of sight), `mach`.
- **Where:** a distance (`600yd`), a time (`0.8s`), `near zero` (rising through the line of sight), `far zero` (falling through it), `highest` (the highest point above the line of sight), `apex` (above the ground), `transonic` (mach 1.2), `subsonic` (mach 1.0), `mach 1.5`, `rising to -4in`, `falling to -4in`, or where any measure first passes a value: `energy 1000ft-lb`, `velocity=1800fps`, `height 1in falling`.

### Questions

```
MEASURE [UNIT] at WHERE                  the measure at one point
MEASURE [UNIT] where CONDITION           the measure at every point where the condition holds
KEY [UNIT] where CONDITION at WHERE      the value of an input that makes the condition hold there
CONDITION:  MEASURE=VALUE [rising|falling]   (spaces around = are optional)
```

- `--ask "distance yd at far zero"` asks about one point. If the bullet never gets there, the answer is `none`.
- `--ask "distance yd where energy=1000ft-lb"` finds every place, from the muzzle to `settings.max_time`, where the energy passes 1000 ft-lb, and says which way it was going. `rising` or `falling` keeps only those. Where a measure only touches the value, as at the highest point, two crossings merge and their uncertainties grow large.
- `--ask "wind.from_right mph where right=2in at 1000yd"` solves for an input. The question is a shot of its own, named `ask1` (then `ask2`, and so on), that changes the key and holds the condition exactly. Everything else is shared with the first shot and solved with it, so the uncertainty comes from everything else, and nothing given is dropped. If no value of the key meets the condition, the run fails with the condition as an unmet fact. The search starts from the key's current value and finds one solution: of the low and high angles for `rifle.elevation deg where height=0in at 600yd`, the low one. The keys are `load.velocity`, `load.bc`, `rifle.elevation`, `rifle.azimuth`, `rifle.sight_height`, `shot.look_angle`, `weather.temperature`, `weather.station_pressure`, `weather.humidity`, `wind.from_right` and `wind.head`.

`MEASURE where CONDITION` is answered with a line per solution, and each says which way the measure was going. When there are none, the answer is `none`, and the comment says what the measure did instead:

```bash
backsight solve tikka.facts eldm-140.facts zero-100yd.facts @std --ask "distance yd where energy=1000ft-lb" --ask "distance yd where energy=5000ft-lb"
```

```
distance at energy=1000ft-lb falling = 694yd +- 36
distance at energy=5000ft-lb = none # the energy ran from 2283 ft-lb to 89 ft-lb in 30 s of flight (settings.max_time)
```

An inverse question is answered by its shot, with the question as the comment: `ask1: wind.from_right = -0.3mph +- 0.5 # wind.from_right mph where right=2in at 1000yd`.

A question that cannot be worked out at all is an error, not `none`: an energy without `load.mass`, a name that is not a measure or a key, or a value without its unit.

### Shots

A shot is everything that happens with one set of inputs. There is one unless you add more. `--fact "shot moved changes rifle.elevation rifle.azimuth"` adds a shot named `moved` that shares every input with the first except the two it names, which become unknowns of its own. Prefix a measure or a question with `moved:` to make it about that shot. Every shot is solved at once, so facts in either shot inform what they share.

`zero --move`, `mpbr` and inverse questions are all second shots. This is `zero --move 200yd`:

```bash
backsight solve tikka.facts eldm-140.facts zero-100yd.facts @std --fact "shot moved changes rifle.elevation rifle.azimuth" --fact "moved: height at 200yd = 0in+-0" --fact "moved: right at 200yd = 0in+-0" --ask "moved: distance yd at far zero"
```

Up to 3 shots can be added, and between them they can change up to 9 inputs. A question about an input counts as a shot.

## Examples

What is still missing?

```bash
backsight check tikka.facts eldm-140.facts zero-100yd.facts @level
```

A dope card for standard air:

```bash
backsight table tikka.facts eldm-140.facts zero-100yd.facts @std
```

What to dial at 650 yd, with today's temperature instead of the preset's:

```bash
backsight dope tikka.facts eldm-140.facts zero-100yd.facts @std --at 650yd --fact "weather.temperature := 28F"
```

Angles are in moa with imperial units and mil with metric; for a mil scope with yards, add `--angle mil`:

```bash
backsight dope tikka.facts eldm-140.facts zero-100yd.facts @std --at 650yd --angle mil
```

Repeat `--at` for lines at each distance, in the order given:

```bash
backsight dope tikka.facts eldm-140.facts zero-100yd.facts @std --at 300yd --at 600yd
```

Where the 100 yd zero crosses the line of sight, and what a 200 yd zero would do:

```bash
backsight zero tikka.facts eldm-140.facts zero-100yd.facts @std --move 200yd
```

```
# 8 facts, 8 unknowns, χ² 0.00
height at highest = 0.0in +- 0.3
distance at highest = 88yd +- 7
distance at near zero = 75yd +- 42
distance at far zero = 100yd +- 56
elevation at 200yd = 1.6moa +- 0.3 # dial this to move the zero to 200yd
moved: height at highest = 1.8in +- 0.04
moved: distance at highest = 120yd +- 0.4
moved: distance at near zero = 37yd +- 1
moved: distance at far zero = 200yd +- 0.0
```

The 100 yd zero barely rises above the line of sight, so standard error adds: `note: the highest point is only 0.04in +- 0.32 above the line of sight, so the bullet may only touch it, and the near zero may not exist; a farther zero gives clear crossings`.

Maximum point-blank range for an 8 in vital zone:

```bash
backsight mpbr tikka.facts eldm-140.facts zero-100yd.facts @std --vital 8in
```

```
# mpbr: within 4in of the line of sight out to the MPBR
# 7 facts, 7 unknowns, χ² 0.00
mpbr: distance at far zero = 266yd +- 2 # set your zero here
mpbr: distance at near zero = 27yd +- 1
mpbr: distance at highest = 149yd +- 1 # 4in above the line of sight
mpbr: distance at falling to -4in = 313yd +- 2 # the MPBR
mpbr: height at 100yd = 3.3in +- 0.02 # sight in here on a 100yd range
```

Here the near limit is the muzzle, since the sight height is within 4 in, and a note says so; otherwise a last line gives where the bullet rises into the zone. Most ranges are 100 yd, so `height at 100yd` says how high above the point of aim to put the group there to get the zero that gives the MPBR (100 m in metric).

The same with `solve`, as `--explain` prints it. The MPBR zero is a second shot with its own elevation, aimed so that the bullet is 4 in up at the highest point. The first shot keeps the 100 yd zero and everything else it knows:

```bash
backsight solve tikka.facts eldm-140.facts zero-100yd.facts @std --fact "shot mpbr changes rifle.elevation" --fact "mpbr: height at highest = 4in+-0.004in" --ask "mpbr: distance yd at far zero" --ask "mpbr: distance yd at near zero" --ask "mpbr: distance yd at highest" --ask "mpbr: distance yd at falling to -4in" --ask "mpbr: height in at 100yd"
```

Fit the BC to a day's drops, keeping the published value in the load file:

```bash
backsight fit bc tikka.facts eldm-140.facts zero-100yd.facts range-day.facts @level --fact "wind.head := 0mph"
```

Fit it instead to where the bullet was seen to go subsonic:

```bash
backsight fit bc tikka.facts eldm-140.facts zero-100yd.facts @std --fact "distance at subsonic = 1290yd+-20yd"
```

## Files

A file holds fact lines, the same lines the commands print:

```
# eldm-140.facts
load.drag     = G7            # G1 or G7; required
load.bc       = 0.315         # lb/in2 if bare, or 214kg/m2
load.mass     = 140gr         # needed for energy
load.velocity = 2710fps +- 15
```

Each line is one of:

- a fact, `SUBJECT = VALUE [+- SIGMA]`, where the subject is a key (`load.bc`) or a measure at a place (`height at 100yd`). Write `:=` in place of `=` to replace what was said about the subject before. Prefix a measure with a shot's name to put it in that shot. A value of `free` or `none` says nothing, so output reads back in;
- a question, `? distance at far zero`, answered by every command after its own;
- a shot, `shot moved changes rifle.elevation`;
- `drop SUBJECT`, which forgets what was said about a key (or `wind`, or `weather`) or a measure at a place.

`#` starts a comment. Files, presets and `--fact` lines are read in the order given, then `--drop`, then a command's own lines.

A zero is not part of the rifle: it belongs to a rifle with one load, in one kind of weather. It is two facts, the bullet on the point of aim in height and windage, so it goes in a file of its own that you pass with the rifle and load, like `samples/zero-100yd.facts`:

```
height at 100yd = 0in
right at 100yd  = 0in
```

The keys:

```
rifle.sight_height         = 1.9in
rifle.elevation            = 2.1mil    # bore above line of sight; rarely given
rifle.azimuth              = 0mil      # bore right of line of sight; rarely given
load.drag                  = G7
load.bc                    = 0.315
load.velocity              = 2710fps
load.mass                  = 140gr
shot.look_angle            = 5deg      # uphill positive
weather.temperature        = 41F
weather.station_pressure   = 25.10inHg # actual pressure where you stand
weather.sea_level_pressure = 30.02inHg # instead, with weather.altitude = 4500ft
weather.humidity           = 30%       # or a fraction: 0.3
wind.speed                 = 10mph     # the same over the whole range
wind.from                  = 3 o'clock # or an angle clockwise from ahead: 90deg
wind.from_right            = 8mph      # or by parts, with wind.head (negative is a tailwind)
settings.step              = 10m       # calculation step
settings.max_time          = 30s       # give up after this flight time
```

A measure at a place is any of the measures and places under [Measures and places](#measures-and-places): `elevation at 600yd = 3.9mil`, `distance at subsonic = 1290yd +- 20yd`.

### Uncertainties

Every value is known to within some uncertainty. Add `+- σ` (or `± σ`) to say how well, to any quantity the solver can find or to an observation:

- `load.velocity = 2710fps +- 15`: known to about ±15 fps (1σ). The solver may move it, at a cost.
- `load.bc = 0.315 +- 3%`: a `%` is relative to the value (for humidity it is percentage points).
- `+-0` makes a value exact. The presets are definitions, so all of their values are exact.
- `wind.from = 3 o'clock +- 1`: a clock direction's uncertainty is in hours, unless it has a unit of its own.

A value without one gets a default that is typical of how it is measured, and `check` lists every default it used:

| Value | Default 1σ |
|---|---|
| `load.velocity` | 1 % |
| `load.bc` | 5 % |
| `load.mass` | 0.5 % |
| `rifle.sight_height` | 1 mm |
| `rifle.elevation`, `rifle.azimuth` | 0.1 mil |
| `shot.look_angle` | 0.5° |
| `wind.from_right`, `wind.head`, `wind.speed` | 1 m/s |
| `wind.from` | 30° (one clock hour) |
| `weather.temperature` | 1 K |
| `weather.station_pressure`, `weather.sea_level_pressure` | 1 hPa |
| `weather.humidity` | 10 percentage points |
| `weather.altitude` | 10 m |
| An angle observed | 0.1 mil |
| A height or windage observed at a distance | 0.1 mil times the distance, at least 1 mm (1 cm elsewhere) |
| A velocity, time, distance, energy or mach observed | 1 m/s, 1 ms, 1 m, 1 %, 0.01 |

So an answer carries the uncertainty of everything given, and a value you give is fixed only if you write `+-0`.

### Merging

- Two facts about one input both count, as two measurements do: `load.velocity = 2700fps +- 20` and `load.velocity = 2600fps +- 20` give 2650 fps. Two exact values that differ can't both be met, which is the unmet failure. So the output of `solve` reads back in beside the files it came from, its values as priors.
- The model is chosen once: `load.drag`, `settings.step` or `settings.max_time` given twice is an error that names both places. So is the same quantity given two ways, such as `weather.station_pressure` in one file and `weather.sea_level_pressure` in another, or a wind given both by speed and direction and by parts.
- `:=` replaces instead, including a preset's value or the same quantity written another way, and a note says what it replaced.
- `drop` forgets a fact so that it becomes unknown. Dropping one part of a wind given by speed and direction keeps the other part.
- A command's recipe works the same way: its lines come last, and `--explain` prints them. `fit bc` drops `load.bc`; `mpbr` and `zero --move` add a shot.

### Starting values

Unknowns need somewhere for the solver to start: 800 m/s, a typical BC for the drag model, standard weather, no wind, and the elevation of a 100 m zero. They are never treated as data.

## When the solver refuses

A run fails in one of three ways. Each goes to standard error and prints no numbers. Its first line names the failure, and each line after that stands alone and starts with a label, so a program can pick out what it needs, as `grep '^unmet: '` does.

**unreadable** (exit status 2): an input can't be turned into a fact or question. The line says which and why:

```
error: unreadable
unreadable: --fact: load.bc: "0.3x": unknown unit "x"
```

**free** (exit status 1): an answer depends on a combination of unknowns that the facts leave free. That includes a combination they pin down so loosely that a quantity's uncertainty is wider than its whole valid range. Each answer is listed with the free unknowns it depends on, then what would fix each one:

```
error: free
free: "height at 300yd" (--ask): depends on head/tailwind
hint: head/tailwind: give a wind, use @calm, or observe windage
```

Free unknowns that no answer depends on are not a failure. `solve` and `fit` print them as `KEY = free # what would fix it`. For example, the mass is free when it isn't given, which matters only to energies. A command's own questions count as answers, and so does every column of a table.

**unmet** (exit status 1): the solver ends anywhere that does not meet the facts. Every command stops with the same failure, since the numbers would contradict what was given:

```
error: unmet
unmet: "time at 600yd = 57.0s+-1s" (--fact): time: 0.793 s, not 57.000 s (56.2σ off)
stopped: no small change fits any better
hint: try another starting value or longer settings.max_time, or check the facts
```

| Label | Meaning |
|---|---|
| `error` | Which failure: `unreadable`, `free` or `unmet`. |
| `unreadable` | What can't be read, and why. |
| `free` | An answer, where it was asked, and the free unknowns it depends on. |
| `unmet` | A fact that is not met, where it was given, and what the closest trajectory did instead in the same quantity. One line each, and none if every fact is nearly met but the search could not finish. |
| `stopped` | Why the search ended: no small change fits any better, a value hit its limit, it was still changing after the most trajectories allowed, or the first trajectory never got to where a fact is. In that last case only the facts it did not get to are listed. |
| `hint` | What to try, or what would fix a free unknown. |

An unmet fact does not mean that there is no solution. The solver improves one trajectory from one [starting point](#starting-values), so it cannot tell facts that are impossible from ones that a longer `settings.max_time`, or another start, would meet. To start an unknown somewhere else, give it a value with a wide uncertainty, such as `--fact "rifle.elevation := 1deg +- 5deg"`. It may take a start close to the answer. One wrong fact pulls the closest trajectory away from the right ones too, so start with the one furthest off.

A place that the solved bullet does not get to is not an error. It is answered `none`, or left out of a table, with `not reached in 30 s of flight (settings.max_time)`.
