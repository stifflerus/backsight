// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{Error, Real};

/// Drag coefficient against Mach number, joined by straight lines.
///
/// Outside the table, the nearest end value is used.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DragTable<'a> {
    points: &'a [(f32, f32)],
}

impl<'a> DragTable<'a> {
    /// Creates a table from (Mach, drag coefficient) pairs in rising Mach order.
    pub fn new(points: &'a [(f32, f32)]) -> Result<Self, Error> {
        let valid = !points.is_empty()
            && points
                .iter()
                .all(|&(m, cd)| m.is_finite() && m >= 0.0 && cd.is_finite() && cd >= 0.0)
            && points.windows(2).all(|w| w[0].0 < w[1].0);
        if valid {
            Ok(Self { points })
        } else {
            Err(Error::InvalidInput("drag table"))
        }
    }

    /// Drag coefficient at a Mach number.
    pub fn coefficient<R: Real>(&self, mach: R) -> R {
        let above = self.points.partition_point(|p| R::from_f32(p.0) <= mach);
        let at = |i: usize| (R::from_f32(self.points[i].0), R::from_f32(self.points[i].1));
        if above == 0 {
            return at(0).1;
        }
        if above == self.points.len() {
            return at(above - 1).1;
        }
        let (m0, c0) = at(above - 1);
        let (m1, c1) = at(above);
        c0 + (c1 - c0) * (mach - m0) / (m1 - m0)
    }
}

/// How well a projectile resists drag, relative to a [`DragTable`]'s projectile.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub struct BallisticCoefficient<R> {
    kg_m2: R,
}

impl<R: Real> BallisticCoefficient<R> {
    /// From lb/in², the unit of nearly all published coefficients.
    pub fn from_lb_in2(value: R) -> Self {
        Self::from_kg_m2(value * R::from_f64(703.069_58))
    }
    /// From kg/m².
    pub fn from_kg_m2(kg_m2: R) -> Self {
        Self { kg_m2 }
    }
    /// From mass, diameter and form factor. Use a form factor of 1 when the
    /// drag table was measured for this exact projectile.
    pub fn from_form_factor(mass_kg: R, diameter_m: R, form_factor: R) -> Self {
        Self::from_kg_m2(mass_kg / (form_factor * diameter_m * diameter_m))
    }
    /// Value in lb/in².
    pub fn lb_in2(self) -> R {
        self.kg_m2 / R::from_f64(703.069_58)
    }
    /// Value in kg/m².
    pub fn kg_m2(self) -> R {
        self.kg_m2
    }
}

/// A ballistic coefficient that applies at and above a given speed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BcBand<R> {
    /// Lowest speed through the air at which this coefficient applies.
    pub min_speed_mps: R,
    /// The coefficient.
    pub bc: BallisticCoefficient<R>,
}

/// How a projectile is slowed by air.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Drag<'a, R> {
    /// No drag: motion in a vacuum.
    None,
    /// A drag table with one ballistic coefficient.
    Constant(DragTable<'a>, BallisticCoefficient<R>),
    /// A drag table with coefficients that vary by speed, fastest band first.
    /// The last band also covers all lower speeds.
    Banded(DragTable<'a>, &'a [BcBand<R>]),
}

impl<'a, R: Real> Drag<'a, R> {
    /// A drag table with one ballistic coefficient.
    pub fn table(table: &DragTable<'a>, bc: BallisticCoefficient<R>) -> Self {
        Drag::Constant(*table, bc)
    }

    pub(crate) fn validate(&self) -> Result<(), Error> {
        let good = |bc: BallisticCoefficient<R>| bc.kg_m2.is_finite() && bc.kg_m2 > R::zero();
        let valid = match self {
            Drag::None => true,
            Drag::Constant(_, bc) => good(*bc),
            Drag::Banded(_, bands) => {
                !bands.is_empty()
                    && bands
                        .iter()
                        .all(|b| good(b.bc) && b.min_speed_mps.is_finite())
                    && bands
                        .windows(2)
                        .all(|w| w[0].min_speed_mps > w[1].min_speed_mps)
            }
        };
        if valid {
            Ok(())
        } else {
            Err(Error::InvalidInput("ballistic coefficient"))
        }
    }

    /// Deceleration divided by (air density × speed through the air).
    pub(crate) fn factor(&self, speed: R, mach: R) -> R {
        let (table, bc) = match self {
            Drag::None => return R::zero(),
            Drag::Constant(table, bc) => (table, *bc),
            Drag::Banded(table, bands) => {
                let i = bands.partition_point(|b| b.min_speed_mps > speed);
                (table, bands[i.min(bands.len() - 1)].bc)
            }
        };
        R::from_f64(core::f64::consts::PI / 8.0) * table.coefficient(mach) * speed / bc.kg_m2
    }
}

/// Standard G1 drag: flat-based projectile, used for most commercial coefficients.
pub static G1: DragTable<'static> = DragTable {
    points: &[
        (0.0, 0.2629),
        (0.05, 0.2558),
        (0.1, 0.2487),
        (0.15, 0.2413),
        (0.2, 0.2344),
        (0.25, 0.2278),
        (0.3, 0.2214),
        (0.35, 0.2155),
        (0.4, 0.2104),
        (0.45, 0.2061),
        (0.5, 0.2032),
        (0.55, 0.202),
        (0.6, 0.2034),
        (0.7, 0.2165),
        (0.725, 0.223),
        (0.75, 0.2313),
        (0.775, 0.2417),
        (0.8, 0.2546),
        (0.825, 0.2706),
        (0.85, 0.2901),
        (0.875, 0.3136),
        (0.9, 0.3415),
        (0.925, 0.3734),
        (0.95, 0.4084),
        (0.975, 0.4448),
        (1.0, 0.4805),
        (1.025, 0.5136),
        (1.05, 0.5427),
        (1.075, 0.5677),
        (1.1, 0.5883),
        (1.125, 0.6053),
        (1.15, 0.6191),
        (1.2, 0.6393),
        (1.25, 0.6518),
        (1.3, 0.6589),
        (1.35, 0.6621),
        (1.4, 0.6625),
        (1.45, 0.6607),
        (1.5, 0.6573),
        (1.55, 0.6528),
        (1.6, 0.6474),
        (1.65, 0.6413),
        (1.7, 0.6347),
        (1.75, 0.628),
        (1.8, 0.621),
        (1.85, 0.6141),
        (1.9, 0.6072),
        (1.95, 0.6003),
        (2.0, 0.5934),
        (2.05, 0.5867),
        (2.1, 0.5804),
        (2.15, 0.5743),
        (2.2, 0.5685),
        (2.25, 0.563),
        (2.3, 0.5577),
        (2.35, 0.5527),
        (2.4, 0.5481),
        (2.45, 0.5438),
        (2.5, 0.5397),
        (2.6, 0.5325),
        (2.7, 0.5264),
        (2.8, 0.5211),
        (2.9, 0.5168),
        (3.0, 0.5133),
        (3.1, 0.5105),
        (3.2, 0.5084),
        (3.3, 0.5067),
        (3.4, 0.5054),
        (3.5, 0.504),
        (3.6, 0.503),
        (3.7, 0.5022),
        (3.8, 0.5016),
        (3.9, 0.501),
        (4.0, 0.5006),
        (4.2, 0.4998),
        (4.4, 0.4995),
        (4.6, 0.4992),
        (4.8, 0.499),
        (5.0, 0.4988),
    ],
};

/// Standard G7 drag: long boat-tail projectile, a better match for modern match bullets.
pub static G7: DragTable<'static> = DragTable {
    points: &[
        (0.0, 0.1198),
        (0.05, 0.1197),
        (0.1, 0.1196),
        (0.15, 0.1194),
        (0.2, 0.1193),
        (0.25, 0.1194),
        (0.3, 0.1194),
        (0.35, 0.1194),
        (0.4, 0.1193),
        (0.45, 0.1193),
        (0.5, 0.1194),
        (0.55, 0.1193),
        (0.6, 0.1194),
        (0.65, 0.1197),
        (0.7, 0.1202),
        (0.725, 0.1207),
        (0.75, 0.1215),
        (0.775, 0.1226),
        (0.8, 0.1242),
        (0.825, 0.1266),
        (0.85, 0.1306),
        (0.875, 0.1368),
        (0.9, 0.1464),
        (0.925, 0.166),
        (0.95, 0.2054),
        (0.975, 0.2993),
        (1.0, 0.3803),
        (1.025, 0.4015),
        (1.05, 0.4043),
        (1.075, 0.4034),
        (1.1, 0.4014),
        (1.125, 0.3987),
        (1.15, 0.3955),
        (1.2, 0.3884),
        (1.25, 0.381),
        (1.3, 0.3732),
        (1.35, 0.3657),
        (1.4, 0.358),
        (1.5, 0.344),
        (1.55, 0.3376),
        (1.6, 0.3315),
        (1.65, 0.326),
        (1.7, 0.3209),
        (1.75, 0.316),
        (1.8, 0.3117),
        (1.85, 0.3078),
        (1.9, 0.3042),
        (1.95, 0.301),
        (2.0, 0.298),
        (2.05, 0.2951),
        (2.1, 0.2922),
        (2.15, 0.2892),
        (2.2, 0.2864),
        (2.25, 0.2835),
        (2.3, 0.2807),
        (2.35, 0.2779),
        (2.4, 0.2752),
        (2.45, 0.2725),
        (2.5, 0.2697),
        (2.55, 0.267),
        (2.6, 0.2643),
        (2.65, 0.2615),
        (2.7, 0.2588),
        (2.75, 0.2561),
        (2.8, 0.2533),
        (2.85, 0.2506),
        (2.9, 0.2479),
        (2.95, 0.2451),
        (3.0, 0.2424),
        (3.1, 0.2368),
        (3.2, 0.2313),
        (3.3, 0.2258),
        (3.4, 0.2205),
        (3.5, 0.2154),
        (3.6, 0.2106),
        (3.7, 0.206),
        (3.8, 0.2017),
        (3.9, 0.1975),
        (4.0, 0.1935),
        (4.2, 0.1861),
        (4.4, 0.1793),
        (4.6, 0.173),
        (4.8, 0.1672),
        (5.0, 0.1618),
    ],
};
