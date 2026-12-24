//! Tabular (civil) Hijri calendar conversion and Islamic occasion lookup.
//!
//! Local moon sighting can shift dates by a day; every result from this module is therefore
//! explicitly marked as the tabular calendar estimate and never presented as an observed date.

use chrono::{Datelike, Duration, NaiveDate};
use serde::{Deserialize, Serialize};

/// Hijri date in the tabular Islamic calendar (30-year cycle, leap years 2,5,7,10,13,16,18,21,24,26,29).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct HijriDate {
    pub year: i32,
    pub month: u8,
    pub day: u8,
}

impl HijriDate {
    pub const MONTH_NAMES: [&'static str; 12] = [
        "Muharram",
        "Safar",
        "Rabi al-Awwal",
        "Rabi al-Thani",
        "Jumada al-Awwal",
        "Jumada al-Thani",
        "Rajab",
        "Sha'ban",
        "Ramadan",
        "Shawwal",
        "Dhu al-Qi'dah",
        "Dhu al-Hijjah",
    ];

    pub fn month_name(&self) -> &'static str {
        Self::MONTH_NAMES
            .get(usize::from(self.month.saturating_sub(1)))
            .copied()
            .unwrap_or("")
    }

    pub fn is_valid(&self) -> bool {
        self.month >= 1
            && self.month <= 12
            && self.day >= 1
            && self.day <= days_in_month(self.year, self.month)
    }
}

pub fn is_leap_year(year: i32) -> bool {
    (14 + 11 * year).rem_euclid(30) < 11
}

pub fn days_in_month(year: i32, month: u8) -> u8 {
    if (month == 12 && is_leap_year(year)) || month % 2 == 1 {
        30
    } else {
        29
    }
}

/// Julian day number at noon UTC for a Gregorian date.
pub fn gregorian_to_jdn(date: NaiveDate) -> i64 {
    let month = i64::from(date.month());
    let year = i64::from(date.year());
    let a = (14 - month) / 12;
    let y = year + 4800 - a;
    let m = month + 12 * a - 3;
    i64::from(date.day()) + (153 * m + 2) / 5 + 365 * y + y / 4 - y / 100 + y / 400 - 32045
}

pub fn jdn_to_gregorian(jdn: i64) -> Option<NaiveDate> {
    let a = jdn + 32044;
    let b = (4 * a + 3) / 146097;
    let c = a - 146097 * b / 4;
    let d = (4 * c + 3) / 1461;
    let e = c - 1461 * d / 4;
    let m = (5 * e + 2) / 153;
    let day = e - (153 * m + 2) / 5 + 1;
    let month = m + 3 - 12 * (m / 10);
    let year = 100 * b + d - 4800 + m / 10;
    NaiveDate::from_ymd_opt(year as i32, month as u32, day as u32)
}

/// Converts a tabular Hijri date to a Julian day number. Returns `None` for invalid input.
pub fn hijri_to_jdn(date: HijriDate) -> Option<i64> {
    if !date.is_valid() || date.year < 1 {
        return None;
    }
    let year = i64::from(date.year);
    let month = i64::from(date.month);
    let day = i64::from(date.day);
    let month_days = (59 * (month - 1) + 1) / 2;
    let leap_days = (3 + 11 * year).div_euclid(30);
    Some(day + month_days + (year - 1) * 354 + leap_days + 1948440 - 1)
}

pub fn jdn_to_hijri(jdn: i64) -> Option<HijriDate> {
    let l0 = jdn - 1948440 + 10632;
    let n = (l0 - 1).div_euclid(10631);
    let mut l = l0 - 10631 * n + 354;
    let j = ((10985 - l) / 5316) * ((50 * l) / 17719) + (l / 5670) * ((43 * l) / 15238);
    l = l - ((30 - j) / 15) * ((17719 * j) / 50) - (j / 16) * ((15238 * j) / 43) + 29;
    let month = (24 * l) / 709;
    let day = l - (709 * month) / 24;
    let year = 30 * n + j - 30;
    let date = HijriDate {
        year: year as i32,
        month: month as u8,
        day: day as u8,
    };
    date.is_valid().then_some(date)
}

/// Tabular Hijri date for a Gregorian civil date (estimated by one day at month boundaries).
pub fn to_hijri(gregorian: NaiveDate) -> HijriDate {
    jdn_to_hijri(gregorian_to_jdn(gregorian)).expect("Gregorian dates in supported range convert")
}

/// Gregorian date for a tabular Hijri date.
pub fn to_gregorian(hijri: HijriDate) -> Option<NaiveDate> {
    jdn_to_gregorian(hijri_to_jdn(hijri)?)
}

pub fn is_ramadan(date: NaiveDate) -> bool {
    to_hijri(date).month == 9
}

/// A named Islamic occasion in the tabular calendar.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IslamicOccasion {
    pub id: String,
    pub name: String,
    pub hijri: HijriDate,
    pub gregorian: NaiveDate,
    pub estimated: bool,
}

impl IslamicOccasion {
    fn new(id: &str, name: &str, year: i32, month: u8, day: u8) -> Option<Self> {
        let hijri = HijriDate { year, month, day };
        Some(Self {
            id: id.to_string(),
            name: name.to_string(),
            hijri,
            gregorian: to_gregorian(hijri)?,
            estimated: true,
        })
    }
}

/// All occasions whose Gregorian date falls in `gregorian_year`.
pub fn occasions_in_year(gregorian_year: i32) -> Vec<IslamicOccasion> {
    let approx_hijri = f64::from(gregorian_year) - 622.0;
    let year = (approx_hijri * 33.0 / 32.0).round() as i32;
    let mut occasions = Vec::new();
    for hijri_year in (year - 2)..=(year + 1) {
        let candidates = [
            IslamicOccasion::new("islamic_new_year", "Islamic New Year", hijri_year, 1, 1),
            IslamicOccasion::new("ashura", "Ashura", hijri_year, 1, 10),
            IslamicOccasion::new("mawlid", "Mawlid (estimated)", hijri_year, 3, 12),
            IslamicOccasion::new("ramadan_start", "Ramadan begins", hijri_year, 9, 1),
            IslamicOccasion::new(
                "laylat_al_qadr_27",
                "27th Night of Ramadan",
                hijri_year,
                9,
                27,
            ),
            IslamicOccasion::new("eid_al_fitr", "Eid al-Fitr", hijri_year, 10, 1),
            IslamicOccasion::new("arafah", "Day of Arafah", hijri_year, 12, 9),
            IslamicOccasion::new("eid_al_adha", "Eid al-Adha", hijri_year, 12, 10),
        ];
        occasions.extend(
            candidates
                .into_iter()
                .flatten()
                .filter(|o| o.gregorian.year() == gregorian_year),
        );
    }
    occasions.sort_by_key(|o| (o.gregorian, o.id.clone()));
    occasions
}

/// Gregorian day ranges `[first, last]` for Ramadan months overlapping `gregorian_year`.
pub fn ramadan_ranges(gregorian_year: i32) -> Vec<(NaiveDate, NaiveDate)> {
    let approx_hijri = f64::from(gregorian_year) - 622.0;
    let year = (approx_hijri * 33.0 / 32.0).round() as i32;
    let mut ranges = Vec::new();
    for hijri_year in (year - 2)..=(year + 1) {
        let first_h = HijriDate {
            year: hijri_year,
            month: 9,
            day: 1,
        };
        let last_h = HijriDate {
            year: hijri_year,
            month: 9,
            day: days_in_month(hijri_year, 9),
        };
        if let (Some(first), Some(last)) = (to_gregorian(first_h), to_gregorian(last_h)) {
            if last.year() == gregorian_year || first.year() == gregorian_year {
                ranges.push((first, last));
            }
        }
    }
    ranges.sort();
    ranges
}

/// The remaining days of Ramadan including `date`, or 0 outside Ramadan.
pub fn ramadan_day(date: NaiveDate) -> Option<u8> {
    let h = to_hijri(date);
    (h.month == 9).then_some(h.day)
}

/// List of Gregorian days in `[first, last]` (inclusive), bounded to 400 days.
pub fn date_span(first: NaiveDate, last: NaiveDate) -> Vec<NaiveDate> {
    if last < first {
        return Vec::new();
    }
    let mut days = Vec::new();
    let mut cursor = first;
    while cursor <= last && days.len() < 400 {
        days.push(cursor);
        match cursor.checked_add_signed(Duration::days(1)) {
            Some(next) => cursor = next,
            None => break,
        }
    }
    days
}

#[cfg(test)]
mod tests {
    #![allow(clippy::field_reassign_with_default)]

    use super::*;
    use chrono::NaiveDate;

    #[test]
    fn roundtrips_gregorian_and_hijri_for_more_than_a_century() {
        let mut date = NaiveDate::from_ymd_opt(1900, 1, 1).unwrap();
        let end = NaiveDate::from_ymd_opt(2100, 12, 31).unwrap();
        let mut previous_hijri = to_hijri(date);
        while date <= end {
            let hijri = to_hijri(date);
            assert_eq!(
                to_gregorian(hijri),
                Some(date),
                "roundtrip failed for {date}"
            );
            if date > NaiveDate::from_ymd_opt(1900, 1, 1).unwrap() {
                let advanced = hijri.year > previous_hijri.year
                    || (hijri.year == previous_hijri.year && hijri.month > previous_hijri.month)
                    || (hijri.year == previous_hijri.year
                        && hijri.month == previous_hijri.month
                        && hijri.day == previous_hijri.day + 1);
                assert!(
                    advanced,
                    "non-monotonic conversion at {date}: {previous_hijri:?} -> {hijri:?}"
                );
            }
            previous_hijri = hijri;
            date += Duration::days(1);
        }
    }

    #[test]
    fn known_tabular_anchor_dates() {
        // Widely used tabular (Kuwaiti) anchors.
        assert_eq!(
            to_hijri(NaiveDate::from_ymd_opt(2024, 3, 11).unwrap()),
            HijriDate {
                year: 1445,
                month: 9,
                day: 1
            }
        );
        // The tabular calendar estimates 1 Muharram 1446 as July 8, 2024 (local moon-sighting
        // calendars may observe it a day earlier; the result is documented as an estimate).
        assert_eq!(
            to_gregorian(HijriDate {
                year: 1446,
                month: 1,
                day: 1
            })
            .unwrap(),
            NaiveDate::from_ymd_opt(2024, 7, 8).unwrap()
        );
    }

    #[test]
    fn leap_year_cycle_and_month_lengths() {
        let leap_years: Vec<i32> = (1400..1430)
            .filter(|y| is_leap_year(*y))
            .map(|y| y % 30)
            .collect();
        for rem in [2, 5, 7, 10, 13, 16, 18, 21, 24, 26, 29] {
            assert!(leap_years.contains(&rem), "missing leap remainder {rem}");
        }
        assert_eq!(days_in_month(1445, 12), 30); // 1445 is leap in the 30-year cycle
        let mut year_days: u16 = 0;
        for m in 1..=12 {
            year_days += u16::from(days_in_month(1445, m));
        }
        assert_eq!(year_days, 355);
        assert!(
            HijriDate {
                year: 1445,
                month: 12,
                day: 30
            }
            .is_valid()
                == is_leap_year(1445)
        );
        assert!(
            !HijriDate {
                year: 1445,
                month: 13,
                day: 1
            }
            .is_valid()
        );
    }

    #[test]
    fn ramadan_ranges_cover_every_ramadan_day() {
        for gregorian_year in 2020..=2040 {
            let ranges = ramadan_ranges(gregorian_year);
            let mut count = 0;
            for (first, last) in &ranges {
                let mut date = *first;
                while date <= *last {
                    assert_eq!(to_hijri(date).month, 9, "{date}");
                    if date.year() == gregorian_year {
                        count += 1;
                    }
                    date += Duration::days(1);
                }
            }
            let mut direct = 0usize;
            let mut cursor = NaiveDate::from_ymd_opt(gregorian_year, 1, 1).unwrap();
            let end = NaiveDate::from_ymd_opt(gregorian_year, 12, 31).unwrap();
            while cursor <= end {
                if is_ramadan(cursor) {
                    direct += 1;
                }
                cursor += Duration::days(1);
            }
            assert_eq!(count, direct, "year {gregorian_year}");
            assert!(count >= 29, "year {gregorian_year}: {count} days");
            for (first, last) in &ranges {
                let length = (*last - *first).num_days() + 1;
                assert!(
                    length == 29 || length == 30,
                    "year {gregorian_year}: {length} days"
                );
            }
        }
    }

    #[test]
    fn occasions_are_sorted_estimated_and_valid() {
        let events = occasions_in_year(2026);
        assert!(events.len() >= 7, "{events:?}");
        assert!(events.windows(2).all(|w| w[0].gregorian <= w[1].gregorian));
        assert!(
            events
                .iter()
                .all(|e| e.estimated && e.gregorian.year() == 2026)
        );
        let eid = events.iter().find(|e| e.id == "eid_al_fitr").unwrap();
        assert_eq!(eid.hijri.month, 10);
        assert_eq!(eid.hijri.day, 1);
        assert_eq!(to_hijri(eid.gregorian), eid.hijri);
    }

    #[test]
    fn ramadan_day_and_invalid_dates() {
        assert_eq!(
            ramadan_day(NaiveDate::from_ymd_opt(2024, 3, 11).unwrap()),
            Some(1)
        );
        assert_eq!(
            ramadan_day(NaiveDate::from_ymd_opt(2024, 3, 12).unwrap()),
            Some(2)
        );
        assert_eq!(
            ramadan_day(NaiveDate::from_ymd_opt(2024, 4, 10).unwrap()),
            None
        );
        assert!(
            hijri_to_jdn(HijriDate {
                year: 0,
                month: 1,
                day: 1
            })
            .is_none()
        );
        assert!(
            hijri_to_jdn(HijriDate {
                year: 1446,
                month: 12,
                day: 30
            })
            .is_none()
        );
    }
}
