# Backsight: Requirements

Status: draft 0.3, 2026-12-22.
**Must / should / may** mark priority. Items marked *(proposed)* are defaults chosen for this draft, not yet confirmed.

## 1. Vision

An embeddable, free software library in which a small arms exterior ballistics problem is described by **what you know** instead of by a fixed set of inputs. State any useful mix of facts: muzzle velocity, weather, a zero, a few observed impacts. The engine works out the unknowns, says how well the data supports them, and can then report anything about the trajectory. Where the data leaves freedom, it maps that freedom instead of failing.

The same core runs in desktop, CLI and mobile apps, and on a dedicated rugged calculator for field use.

### What makes it different

Most calculators run one way, from inputs to a drop table, with special-purpose "truing" bolted on. Here, zeroing, truing, BC estimation, chronograph correction and forward prediction are all the same operation with different things known.

## 2. Core concepts

| Concept | Meaning |
|---|---|
| **Quantity** | A named physical value from a fixed registry (muzzle velocity, BC, temperature...), with a dimension and valid range |
| **Shot** | One launch: a projectile, a launch state and an environment |
| **Problem** | One or more shots, which may **share** quantities |
| **Constraint** | A fact: a quantity's value, or an observation at a point on a trajectory. May carry an uncertainty |
| **Solution** | Values for all quantities, plus status, uncertainty and diagnostics |
| **Query** | Anything asked of a solved trajectory: drop at a range, time of flight, max ordinate |
| **Sweep** | Re-solving a problem while one or two of its values vary |

**Why a problem needs several shots.** A rifle zeroed at 30 °C and fired at -5 °C is two shots: they share the BC, sight height and bore-to-sight angle, but not the weather. The same structure lets data from several range days be fitted together.

**A zero is only a constraint.** "Zeroed at 100 yd" means launch elevation is unknown and the bullet's height relative to the line of sight is 0 at 100 yd. It belongs to a rifle with one load, so it is a fact like any other observation, not a property of the rifle.

## 3. Use cases

| # | Known | Solve for |
|---|---|---|
| U1 | v0, BC, environment, zero | Full trajectory (the classic calculator) |
| U2 | v0, environment, zero, observed drops | BC |
| U3 | BC, environment, zero, observed drops | v0 |
| U4 | Velocities at two distances, environment | BC, v0 |
| U5 | Chronograph reading 3 m from the muzzle, BC | v0 at the muzzle |
| U6 | Projectile, v0, target position | Launch elevation (low and high arcs) |
| U7 | Everything but wind, plus observed drift | Effective crosswind |
| U8 | Projectile, v0, vital-zone height | Maximum point-blank range and its zero |
| U9 | Rifle zeroed in known weather, fired in uncertain weather | 2-D map of impact against temperature and humidity |
| U10 | One observed drop; v0 **and** BC unknown | The curve of (v0, BC) pairs that fit |

U8 is an optimisation rather than an equation, so it is a *should*.

## 4. Functional requirements

### 4.1 Problem definition

- **F1** Must describe a problem as a list of facts, each saying that an input, a function of inputs (such as the wind from one direction, or the sea-level pressure) or a measure at a point of the trajectory has a value, with a 1σ uncertainty (zero for exact). An input no exact fact fixes is unknown; its valid range bounds the search.
- **F2** Must accept equivalent descriptions of the same thing and derive the rest. Examples: air density directly, or from pressure, temperature and humidity; BC, or mass, diameter and form factor.
- **F3** Must accept facts about the trajectory at a distance, a time, or an event (apex, ground impact, Mach crossing), of: height, drop angle, windage, velocity, time of flight, energy.
- **F4** Must allow an uncertainty (1 σ) on any fact. An application may fill in a documented typical uncertainty where the user gives none; the core always has one.
- **F5** Must support several shots with shared and per-shot quantities.
- **F6** Must not silently fill in missing inputs. Any default used (e.g. standard atmosphere) is reported in the solution.
- **F7** Must distinguish *station pressure* from *sea-level-corrected pressure* in the API. Mixing them up is a common and large user error.

The registry is fixed at build time. User-defined quantities and equations are out of scope for v1.

### 4.2 Solving

- **F10** Must tell what the facts determine by the independent information in them, **not by counting equations**. Every answer carries its 1σ, which is infinite where it depends on a combination of unknowns the facts leave free. Free unknowns that no answer depends on are no failure. A run fails in only three ways:

| Failure | Meaning | Exit status |
|---|---|---|
| unreadable | An input can't be turned into a fact or question | 2 |
| unmet | The closest fit found misses some facts | 1, listing every fact it misses |
| free | An answer depends on something the facts leave free | 1, listing each such answer and what would fix it |

- **F11** Must report uncertainty for each solved quantity, and the correlation between them.
- **F12** Must handle multiple solutions (low/high arc, near/far zero) through an explicit choice, never an arbitrary one.
- **F13** Must accept prior knowledge, such as "BC is 0.30 ± 5 %", as a soft constraint.
- **F14** Must report invalid input apart from finding no solution, and say why the search stopped: the target was not reached, no improvement, at a bound, or still changing.
- **F15** Should suggest which extra measurement would best reduce the uncertainty.
- **F16** Should propagate uncertainty into query results ("drop 9.26 ± 0.15 mil").

#### Why F10 and F11 matter

Prototype figures for a G7 0.300 bullet at 823 m/s, 100 yd zero, with each drop measured to 0.05 mil (1 σ):

| Drops measured at (yd) | Solving BC alone | Solving BC and v0 together | |
|---|---|---|---|
| | BC error | BC error | v0 error |
| 200, 300 | ±18 % | ±168 % | ±13 % |
| 300, 600 | ±3.5 % | ±24 % | ±3.4 % |
| 600, 1000 | ±0.8 % | ±5.2 % | ±1.3 % |
| 300, 600, 800, 1000 | ±0.8 % | ±4.1 % | ±1.0 % |

Two observations and two unknowns always "add up", yet the first row is worthless when solving both. The two errors are about 98-99 % correlated: a faster bullet with a worse BC looks almost the same. BC and air density are closer still, since drag depends on their ratio, and only the speed of sound helps separate temperature from it.

### 4.3 Queries

- **F20** Must return position, velocity, Mach, time, energy, momentum, drop and windage at any distance or time.
- **F21** Must return angular corrections in mil, MOA and sight clicks.
- **F22** Must return events: zero crossings, apex, transonic and subsonic transitions, ground impact.
- **F23** Must produce range tables with a chosen step.
- **F24** Should return sensitivities (e.g. change in drop per 1 m/s).

### 4.4 Sweeps

- **F30** A sweep must be defined as: vary one or two values in a problem, solve the problem at each point, and evaluate queries on each solution. There are no separate sweep modes.
- **F31** Must be able to sweep the value of any fixed quantity or constraint, including an observation's value or distance. Sweeping an *unknown* quantity fixes it at each point, which uses up one degree of freedom.
- **F32** What stays constant must follow entirely from the problem definition, never from hidden sweep behaviour. Examples:

| Question | Problem to sweep |
|---|---|
| My zero is set; what does temperature do at 1000 yd? | Two shots sharing the rifle: a zeroing shot in fixed weather, and a second shot whose temperature is swept |
| What if I re-zeroed at each temperature? | One shot with a zero constraint; sweep its temperature |
| For each possible v0, what BC fits my data? | One shot with one observed drop, v0 and BC unknown; sweep v0 |

- **F33** Must deliver results incrementally and be cancellable, without storing the full grid.
- **F34** Must mark individual cells that fail, without aborting the sweep.
- **F35** Should rank quantities by influence, to help choose axes worth plotting.
- **F36** Should skip repeated work when the swept value cannot affect some unknowns, such as the zeroing shot in the first example. This is an optimisation only and must not change results.
- **F37** Should allow a solution to be turned into a new problem with chosen quantities fixed at their solved values. This is a convenience; unlike the two-shot form, it discards their uncertainty.

F35 comes from the temperature/humidity example. For the bullet above at 1000 yd, zeroed at 15 °C and 50 % RH, sea-level pressure:

| Drop (mil) | 0 % RH | 50 % RH | 100 % RH |
|---|---|---|---|
| -10 °C | 9.71 | 9.71 | 9.71 |
| 15 °C | 9.28 | 9.26 | 9.25 |
| 40 °C | 8.93 | 8.87 | 8.82 |

Temperature moves impact by about 0.8 mil, humidity by 0.1 mil at most. Temperature × pressure would be a more informative plot.

The core produces data only. Drawing plots belongs to the applications.

## 5. Physical model

- **P1** v1 must use a **point-mass model** with gravity, drag and wind. Models must be replaceable without changing the constraint API.
- **P2** Must support G1 and G7 drag, custom drag-coefficient/Mach tables, and BCs that vary by velocity band. Should support G2, G5, G6, G8 and GL.
- **P3** Must support a no-drag mode, for checking against exact answers.
- **P4** Must model the atmosphere from pressure, temperature, humidity and altitude, including change with height, and offer ICAO and Army Standard Metro presets.
- **P5** Must support uphill and downhill shots, and 3-D wind that varies by distance.
- **P6** Should support optional spin drift, Coriolis effect, and aerodynamic jump.
- **P7** Should estimate gyroscopic stability and warn when results enter the transonic region, where a point-mass model is less reliable.
- **P8** May later add a modified point-mass model.
- **P9** Muzzle velocity is an input or an unknown; the engine does not model what causes it. Shots may share a v0 or each have their own.

### Out of scope for v1

- Interior ballistics: chamber pressure, powder, and powder-temperature effects on velocity
- Terminal ballistics: penetration, expansion
- Moving targets and hardware control

**Not planned for any version:** artillery and other non-small-arms projectiles, powered or guided projectiles, and 6-DOF models. There is no means of validating them here, and the project intends to stay clear of export-controlled (ITAR) subject matter. Small-arms scope lowers that risk but is not itself a legal determination.

## 6. Architecture

- **A1** The core must do no I/O, hold no global state, and be re-entrant.
- **A2** The core must work without heap allocation or an operating system; callers supply the memory.
- **A3** The core must be usable from C, and through it from Swift, Kotlin, Python and WebAssembly.
- **A4** Must run on 32-bit microcontrollers and build with 32-bit or 64-bit floats. The baseline is a chip with single-precision floating-point hardware (Arm Cortex-M4F or M33 class). 8- and 16-bit chips are not supported.
- **A5** Must compute derivatives by a method that stays accurate in 32-bit; plain finite differences probably will not. *(proposed: automatic differentiation)*
- **A6** SI units internally. Unit conversion is a separate layer, and API names must make units unambiguous.
- **A7** Same build, target and inputs must give identical results.
- **A8** Optional features (extra drag tables, sweeps, spin effects) must be removable at build time to save space.
- **A9** All loops must be bounded; bad input must return an error, never crash or hang.
- **A10** The core must contain no `unsafe` Rust. Unsafe code is confined to the C interface, where callers' pointers cannot be checked by the compiler.
- **A11** The core must work fully offline.

**Language: Rust**, `no_std`, with a C interface. It gives memory safety, meets A2 and A3, and its generics cover A4 and A5 from one codebase.

Layers: `core` (physics, solver, sweeps) → `C interface` → `language bindings` → `applications`. Projectile libraries, saved profiles and plotting live above the core.

## 7. Quality targets *(proposed, to be confirmed by measurement)*

| # | Target |
|---|---|
| Q1 | Integration error ≤ 0.01 mil at 1000 m (64-bit), ≤ 0.05 mil (32-bit), against a very fine-step reference |
| Q2 | Agreement ≤ 0.1 mil at 1000 m with established solvers given identical inputs |
| Q3 | Recovers known parameters from synthetic noise-free data to ≤ 0.1 %, where well determined |
| Q4 | Reported uncertainties match the observed spread in Monte Carlo tests |
| Q5 | Desktop: 1000 m trajectory ≤ 1 ms; 100 × 100 sweep ≤ 2 s on one core when unknowns need solving only once (F36) |
| Q6 | Baseline microcontroller (A4): trajectory ≤ 50 ms; two-unknown solve ≤ 1 s |
| Q7 | Embedded footprint ≤ 128 KB flash, ≤ 16 KB RAM |

Q1 measures numerical accuracy only. Real-world accuracy is limited by the inputs, so results should not imply more precision than they have.

## 8. Roadmap

1. **Forward model** *(built; Q1 met, Q2 not yet checked)*: point mass, G1/G7, atmosphere, wind, queries. Validated against Q1 and Q2.
2. **Constraint solver** *(built; Q3 and Q4 met in tests)*: single shot, uncertainty, status classification (U1-U7).
3. **CLI** *(built)*: problem files in, tables and CSV out. The first real test of the API. Output is now one fact per line (`SUBJECT = VALUE +- σ`), the form input will take, and CSV is gone.
4. **Sweeps and multi-shot problems** (U9, U10). *Multi-shot built: up to 4 shots that share every input except those they change; `zero --move`, `mpbr` and inverse questions are second shots.*
5. **C interface and embedded proof**: run on a real microcontroller, measured against Q6 and Q7.
6. **Applications**, secondary effects, further models.

The 32-bit, no-heap build should be checked automatically from step 1; adding it later is expensive.

## 9. Licence

The project is **free software**, in the sense of the user's freedom to run, study, change and share it.

**GPL-3.0-or-later** for the core and the applications; the full text is in `COPYING`. Programs that embed the core must then also be free software. GPLv3 also requires that buyers of a consumer device running the software can install modified versions, which suits a dedicated calculator. All dependencies must be GPLv3-compatible.

Known tension: Apple's App Store terms have conflicted with the GPL before. An iOS app may need an explicit additional permission from the copyright holders, which is far easier to add before accepting outside contributions.

## 10. Decisions

| Decision | Reason |
|---|---|
| Rust core | Memory safety; good support for 32-bit microcontrollers |
| 32-bit microcontrollers only | The work is floating-point heavy |
| One general sweep operation | Fixed-rifle sweeps are the same operation on a two-shot problem |
| Small arms only | No means to validate artillery; avoids ITAR subject matter |
| No interior ballistics in v1 | Muzzle velocity is measured or solved, not predicted |
| GPL-3.0-or-later | Free software is a project principle; programs embedding the core must be free too |

## 11. Open questions

1. **Default measurement error**: what is sensible for observed drops when the user gives none?
2. **Reference data**: which rifles, loads and range data are available for real-world validation?
