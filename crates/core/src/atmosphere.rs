// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{Error, Real};

const GAS_CONSTANT_DRY_AIR: f64 = 287.052_87; // J/(kg K)
const HEAT_CAPACITY_RATIO: f64 = 1.4;
const LAPSE_RATE: f64 = 0.0065; // K/m, ICAO troposphere
const PRESSURE_EXPONENT: f64 = 5.255_88; // g / (R * lapse rate)

/// Air conditions at the shooter, and how they change with height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Atmosphere<R> {
    density_kg_m3: R,
    sound_speed_mps: R,
}

impl<R: Real> Atmosphere<R> {
    /// From **station pressure**: the actual pressure where the shooter stands,
    /// as shown by a handheld weather meter not corrected for altitude.
    ///
    /// Weather reports give sea-level pressure instead; use
    /// [`from_sea_level_pressure`](Self::from_sea_level_pressure) for those.
    /// `humidity` runs from 0 to 1.
    pub fn from_station_pressure(
        pressure_pa: R,
        temperature_k: R,
        humidity: R,
    ) -> Result<Self, Error> {
        let c = R::from_f64;
        // Range over which the vapour pressure formula and small arms use make sense.
        if !(temperature_k >= c(200.0) && temperature_k <= c(340.0)) {
            return Err(Error::InvalidInput("temperature_k"));
        }
        if !(pressure_pa >= c(20_000.0) && pressure_pa <= c(120_000.0)) {
            return Err(Error::InvalidInput("pressure_pa"));
        }
        if !(humidity >= c(0.0) && humidity <= c(1.0)) {
            return Err(Error::InvalidInput("humidity"));
        }
        // Magnus formula for saturation vapour pressure over water.
        let t = temperature_k - c(273.15);
        let vapour = humidity * c(611.2) * (c(17.62) * t / (c(243.12) + t)).exp();
        // Water vapour is lighter than the dry air it displaces.
        let density = (pressure_pa - c(0.378) * vapour) / (c(GAS_CONSTANT_DRY_AIR) * temperature_k);
        let sound = (c(HEAT_CAPACITY_RATIO) * pressure_pa / density).sqrt();
        Ok(Self {
            density_kg_m3: density,
            sound_speed_mps: sound,
        })
    }

    /// From **sea-level-corrected pressure**, as given by weather reports and
    /// altimeter settings, plus the shooter's altitude.
    pub fn from_sea_level_pressure(
        pressure_pa: R,
        altitude_m: R,
        temperature_k: R,
        humidity: R,
    ) -> Result<Self, Error> {
        let station = station_pressure(pressure_pa, altitude_m)?;
        Self::from_station_pressure(station, temperature_k, humidity)
    }

    /// ICAO standard atmosphere (dry) at an altitude.
    pub fn icao(altitude_m: R) -> Result<Self, Error> {
        let t = icao_temperature(altitude_m)?;
        Self::from_sea_level_pressure(R::from_f64(101_325.0), altitude_m, t, R::zero())
    }

    /// Army Standard Metro at sea level: 59 °F, 750 mmHg, 78 % humidity.
    ///
    /// Many published G1 ballistic coefficients refer to this air.
    pub fn army_standard_metro() -> Self {
        Self {
            density_kg_m3: R::from_f64(1.2034),
            sound_speed_mps: R::from_f64(341.02),
        }
    }

    /// From air density and speed of sound directly.
    pub fn from_density(density_kg_m3: R, sound_speed_mps: R) -> Result<Self, Error> {
        if !(density_kg_m3 > R::zero() && density_kg_m3 < R::from_f64(3.0)) {
            return Err(Error::InvalidInput("density_kg_m3"));
        }
        if !(sound_speed_mps > R::from_f64(200.0) && sound_speed_mps < R::from_f64(500.0)) {
            return Err(Error::InvalidInput("sound_speed_mps"));
        }
        Ok(Self {
            density_kg_m3,
            sound_speed_mps,
        })
    }

    /// Air density at the shooter.
    pub fn density_kg_m3(&self) -> R {
        self.density_kg_m3
    }

    /// Speed of sound at the shooter.
    pub fn sound_speed_mps(&self) -> R {
        self.sound_speed_mps
    }

    /// Density and speed of sound at a height above (or below) the shooter,
    /// assuming the standard fall in temperature with height.
    pub fn at_height(&self, height_m: R) -> (R, R) {
        let c = R::from_f64;
        let temperature = self.sound_speed_mps * self.sound_speed_mps
            / c(HEAT_CAPACITY_RATIO * GAS_CONSTANT_DRY_AIR);
        // Clamped so that extreme heights stay physical.
        let ratio = (c(1.0) - c(LAPSE_RATE) * height_m / temperature)
            .max(c(0.7))
            .min(c(1.3));
        (
            self.density_kg_m3 * ratio.powf(c(PRESSURE_EXPONENT - 1.0)),
            self.sound_speed_mps * ratio.sqrt(),
        )
    }
}

/// Station pressure from sea-level-corrected pressure and altitude.
pub(crate) fn station_pressure<R: Real>(sea_level_pa: R, altitude_m: R) -> Result<R, Error> {
    let ratio = icao_temperature(altitude_m)? / R::from_f64(288.15);
    Ok(sea_level_pa * ratio.powf(R::from_f64(PRESSURE_EXPONENT)))
}

fn icao_temperature<R: Real>(altitude_m: R) -> Result<R, Error> {
    if !(altitude_m >= R::from_f64(-1_000.0) && altitude_m <= R::from_f64(11_000.0)) {
        return Err(Error::InvalidInput("altitude_m"));
    }
    Ok(R::from_f64(288.15) - R::from_f64(LAPSE_RATE) * altitude_m)
}
