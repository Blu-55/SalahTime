//! Calculation method parameters shared by the online and offline providers.

use crate::types::CalculationMethod;

/// Parameters for one calculation method.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MethodParameters {
    /// Method id used by the AlAdhan API.
    pub aladhan_id: i32,
    /// Fajr depression angle in degrees.
    pub fajr_angle: f64,
    /// Isha depression angle in degrees. Zero when `isha_interval_minutes` is used.
    pub isha_angle: f64,
    /// Minutes after Maghrib for Isha. Zero when an angle is used.
    pub isha_interval_minutes: i32,
}

pub struct MethodCatalog;

impl MethodCatalog {
    pub fn get(method: CalculationMethod) -> MethodParameters {
        let (aladhan_id, fajr_angle, isha_angle, isha_interval_minutes) = match method {
            CalculationMethod::MuslimWorldLeague => (3, 18.0, 17.0, 0),
            CalculationMethod::Egyptian => (5, 19.5, 17.5, 0),
            CalculationMethod::Karachi => (1, 18.0, 18.0, 0),
            CalculationMethod::UmmAlQura => (4, 18.5, 0.0, 90),
            CalculationMethod::Isna => (2, 15.0, 15.0, 0),
            CalculationMethod::Gulf => (8, 19.5, 0.0, 90),
            CalculationMethod::Kuwait => (9, 18.0, 17.5, 0),
            CalculationMethod::Qatar => (10, 18.0, 0.0, 90),
            CalculationMethod::Singapore => (11, 20.0, 18.0, 0),
            CalculationMethod::Turkey => (13, 18.0, 17.0, 0),
            CalculationMethod::France => (12, 12.0, 12.0, 0),
            CalculationMethod::Dubai => (16, 18.2, 18.2, 0),
            CalculationMethod::Jakim => (17, 20.0, 18.0, 0),
            CalculationMethod::Tunisia => (18, 18.0, 18.0, 0),
            CalculationMethod::Algeria => (19, 18.0, 17.0, 0),
            CalculationMethod::Indonesia => (20, 20.0, 18.0, 0),
            CalculationMethod::Morocco => (21, 19.0, 17.0, 0),
            CalculationMethod::Jordan => (23, 18.0, 18.0, 0),
            CalculationMethod::Portugal => (22, 18.0, 17.0, 0),
        };
        MethodParameters {
            aladhan_id,
            fajr_angle,
            isha_angle,
            isha_interval_minutes,
        }
    }
}
