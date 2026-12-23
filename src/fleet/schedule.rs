use std::collections::BTreeSet;

use anyhow::{Result, bail, ensure};
use jiff::{Timestamp, tz::TimeZone};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Schedule {
    days: BTreeSet<i8>,
    time: String,
    zone: String,
    minutes: u16,
}

impl Schedule {
    pub fn duration(&self) -> i64 {
        i64::from(self.minutes) * 60
    }

    pub fn next(&self, after: i64) -> Result<i64> {
        ensure!(
            !self.days.is_empty()
                && self.days.iter().all(|day| (1..=7).contains(day))
                && (1..=720).contains(&self.minutes),
            "Invalid maintenance window"
        );
        let [h, hh, b':', m, mm] = *self.time.as_bytes() else {
            bail!("Invalid clock time");
        };
        ensure!([h, hh, m, mm].iter().all(u8::is_ascii_digit));
        let hour = (h - b'0') * 10 + (hh - b'0');
        let minute = (m - b'0') * 10 + (mm - b'0');
        ensure!(hour < 24 && minute < 60);
        let zone = TimeZone::get(&self.zone)?;
        let mut date = Timestamp::from_second(after)?
            .to_zoned_datetime(zone.clone())
            .date();
        // Walk local calendar dates, not 24-hour durations. Jiff resolves a
        // spring gap forward and chooses the first occurrence in an autumn fold.
        for _ in 0..=7 {
            if self.days.contains(&date.weekday().to_monday_one_offset()) {
                let time = date.at(hour as i8, minute as i8, 0, 0);
                let start = zone.to_timestamp(time)?.as_second();
                if start > after {
                    return Ok(start);
                }
            }
            date = date.tomorrow()?;
        }
        bail!("No matching day")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn epoch(utc: &str) -> i64 {
        utc.parse::<Timestamp>().unwrap().as_second()
    }

    #[test]
    fn weekly_windows_keep_wall_clock_and_never_repeat_in_a_fold() {
        let mut when = Schedule {
            days: [7].into(),
            time: "02:30".into(),
            zone: "Europe/Berlin".into(),
            minutes: 45,
        };
        let next = |utc: &str| when.next(epoch(utc)).unwrap();
        assert_eq!(next("2026-03-28T15:00Z"), epoch("2026-03-29T01:30Z"));
        assert_eq!(next("2026-03-29T01:30Z"), epoch("2026-04-05T00:30Z"));
        assert_eq!(next("2026-10-24T15:00Z"), epoch("2026-10-25T00:30Z"));
        assert_eq!(next("2026-10-25T00:30Z"), epoch("2026-11-01T01:30Z"));
        when.days = (1..=7).collect();
        assert_eq!(
            when.next(epoch("2026-10-25T00:30Z")).unwrap(),
            epoch("2026-10-26T01:30Z")
        );
        for invalid in ["25:00", "12:70", "00+00", "0:00", ":0:0:"] {
            when.time = invalid.into();
            assert!(when.next(0).is_err());
        }
    }
}
