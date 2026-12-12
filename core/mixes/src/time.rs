//! Local calendar maths without a time zone database: listens carry their UTC offset, and the
//! device's current offset stands in for "today".

pub const DAY: i64 = 86_400;

/// Days since 1970-01-01 of a civil date.
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The civil date (year, month, day) of a day number.
pub fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// A moment in local time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Local {
    /// Day number (days since 1970-01-01, local).
    pub day: i64,
    pub year: i64,
    pub month: i64,
    pub dom: i64,
    pub hour: i64,
    pub minute: i64,
    /// 0 = Monday ... 6 = Sunday.
    pub weekday: i64,
}

impl Local {
    pub fn at(utc: i64, offset_min: i32) -> Local {
        let t = utc + i64::from(offset_min) * 60;
        let day = t.div_euclid(DAY);
        let secs = t.rem_euclid(DAY);
        let (year, month, dom) = civil_from_days(day);
        Local {
            day,
            year,
            month,
            dom,
            hour: secs / 3600,
            minute: secs % 3600 / 60,
            // 1970-01-01 was a Thursday.
            weekday: (day + 3).rem_euclid(7),
        }
    }

    pub fn weekend(&self) -> bool {
        self.weekday >= 5
    }

    /// "2026-12-12"
    pub fn date(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.dom)
    }

    /// ISO week, "2026-W50".
    pub fn iso_week(&self) -> String {
        // The week's Thursday decides its year.
        let thursday = self.day - self.weekday + 3;
        let (y, _, _) = civil_from_days(thursday);
        let jan1 = days_from_civil(y, 1, 1);
        format!("{y:04}-W{:02}", (thursday - jan1) / 7 + 1)
    }

    /// "2026-12"
    pub fn month_id(&self) -> String {
        format!("{:04}-{:02}", self.year, self.month)
    }
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const LONG_MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// "Dec 11, 2023"
pub fn short_date(l: &Local) -> String {
    format!(
        "{} {}, {}",
        MONTHS[(l.month - 1).clamp(0, 11) as usize],
        l.dom,
        l.year
    )
}

/// "December"
pub fn month_name(month: i64) -> &'static str {
    LONG_MONTHS[(month - 1).clamp(0, 11) as usize]
}

/// Whether local `hour` is in a window that may wrap past midnight (`start` inclusive, `end`
/// exclusive).
pub fn in_window(hour: i64, (start, end): (u32, u32)) -> bool {
    let (s, e) = (i64::from(start), i64::from(end));
    if s <= e {
        (s..e).contains(&hour)
    } else {
        hour >= s || hour < e
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_round_trip() {
        for day in [-1000, 0, 19_702, 20_434, 30_000] {
            let (y, m, d) = civil_from_days(day);
            assert_eq!(days_from_civil(y, m, d), day);
        }
        // 2026-12-12 10:30 UTC is 05:30 in New York (UTC−5), a Saturday.
        let l = Local::at(1_797_071_400, -300);
        assert_eq!(l.date(), "2026-12-12");
        assert_eq!((l.hour, l.minute), (5, 30));
        assert!(l.weekend());
        assert_eq!(l.iso_week(), "2026-W50");
        assert_eq!(l.month_id(), "2026-12");
        assert_eq!(short_date(&l), "Dec 12, 2026");
        assert!(in_window(23, (22, 3)));
        assert!(in_window(2, (22, 3)));
        assert!(!in_window(3, (22, 3)));
        assert!(in_window(5, (5, 11)));
    }
}
