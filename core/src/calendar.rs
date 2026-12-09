use jiff::civil::{Date, DateTime, Time, Weekday};
use jiff::{Timestamp, ToSpan, ZonedDateTime};
use schemars::JsonSchema;
use serde::Serialize;

use crate::item::{Due, format_local};

#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DueStatus {
    Overdue,
    Today,
    Tomorrow,
    Upcoming,
    Later,
}

pub fn due_status(due: Due, now: DateTime) -> DueStatus {
    let today = now.date();
    let overdue = match due {
        Due::Date(date) => date < today,
        Due::DateTime(datetime) => datetime < now,
    };
    match days_between(today, due.date()) {
        _ if overdue => DueStatus::Overdue,
        0 => DueStatus::Today,
        1 => DueStatus::Tomorrow,
        2..=7 => DueStatus::Upcoming,
        _ => DueStatus::Later,
    }
}

fn days_between(from: Date, to: Date) -> i64 {
    i64::from(from.until(to).expect("dates are in range").get_days())
}

pub fn date_label(date: Date, today: Date) -> String {
    match days_between(today, date) {
        -1 => "Yesterday".to_string(),
        0 => "Today".to_string(),
        1 => "Tomorrow".to_string(),
        2..=6 => weekday_name(date.weekday()).to_string(),
        _ if date.year() == today.year() => format!("{} {}", date.day(), month_name(date)),
        _ => format!("{} {} {}", date.day(), month_name(date), date.year()),
    }
}

pub fn due_label(due: Due, today: Date) -> String {
    match due {
        Due::Date(date) => date_label(date, today),
        Due::DateTime(datetime) => format!(
            "{} {}",
            date_label(datetime.date(), today),
            clock(datetime.time())
        ),
    }
}

pub fn local_label(datetime: DateTime, today: Date) -> String {
    due_label(Due::DateTime(datetime), today)
}

pub fn timestamp_label(timestamp: Timestamp, now: &ZonedDateTime) -> String {
    let local = timestamp
        .to_zoned_datetime(now.time_zone().clone())
        .datetime();
    if local.date() == now.date() {
        clock(local.time())
    } else {
        date_label(local.date(), now.date())
    }
}

fn clock(time: Time) -> String {
    format!("{:02}:{:02}", time.hour(), time.minute())
}

fn weekday_name(weekday: Weekday) -> &'static str {
    match weekday {
        Weekday::Monday => "Monday",
        Weekday::Tuesday => "Tuesday",
        Weekday::Wednesday => "Wednesday",
        Weekday::Thursday => "Thursday",
        Weekday::Friday => "Friday",
        Weekday::Saturday => "Saturday",
        Weekday::Sunday => "Sunday",
    }
}

fn month_name(date: Date) -> &'static str {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    MONTHS[usize::try_from(date.month() - 1).expect("months are 1-12")]
}

#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
pub struct SnoozeOption {
    pub label: String,
    pub until: String,
}

pub fn snooze_options(now: DateTime, reminder_time: Time) -> Vec<SnoozeOption> {
    let in_an_hour = now
        .checked_add(1.hour())
        .expect("now is in range")
        .with()
        .second(0)
        .subsec_nanosecond(0)
        .build()
        .expect("whole minutes are valid");
    let evening = now.date().to_datetime(Time::constant(18, 0, 0, 0));
    let tomorrow = now.date().tomorrow().expect("now is in range");
    let next_monday = now
        .date()
        .nth_weekday(1, Weekday::Monday)
        .expect("now is in range");
    let mut options = vec![("In 1 hour", in_an_hour)];
    if in_an_hour < evening {
        options.push(("This evening", evening));
    }
    options.push(("Tomorrow", tomorrow.to_datetime(reminder_time)));
    if next_monday != tomorrow {
        options.push(("Next week", next_monday.to_datetime(reminder_time)));
    }
    options
        .into_iter()
        .map(|(label, until)| SnoozeOption {
            label: label.to_string(),
            until: format_local(until),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    #[test]
    fn statuses_around_today() {
        let now = date(2026, 12, 7).at(10, 0, 0, 0);
        let status = |due: &str| due_status(due.parse().unwrap(), now);
        assert_eq!(status("2026-12-06"), DueStatus::Overdue);
        assert_eq!(status("2026-12-07"), DueStatus::Today);
        assert_eq!(status("2026-12-07T09:59"), DueStatus::Overdue);
        assert_eq!(status("2026-12-07T10:00"), DueStatus::Today);
        assert_eq!(status("2026-12-08T08:00"), DueStatus::Tomorrow);
        assert_eq!(status("2026-12-14"), DueStatus::Upcoming);
        assert_eq!(status("2026-12-15"), DueStatus::Later);
    }

    #[test]
    fn labels() {
        let today = date(2026, 12, 7);
        let label = |due: &str| due_label(due.parse().unwrap(), today);
        assert_eq!(label("2026-12-06"), "Yesterday");
        assert_eq!(label("2026-12-07T14:00"), "Today 14:00");
        assert_eq!(label("2026-12-08"), "Tomorrow");
        assert_eq!(label("2026-12-11"), "Friday");
        assert_eq!(label("2026-12-14"), "14 Dec");
        assert_eq!(label("2026-12-01"), "1 Dec");
        assert_eq!(label("2027-01-09T08:05"), "9 Jan 2027 08:05");
    }

    #[test]
    fn snooze_options_skip_the_past_evening() {
        let options = snooze_options(
            date(2026, 12, 7).at(17, 30, 12, 0),
            Time::constant(9, 0, 0, 0),
        );
        let labels: Vec<_> = options
            .iter()
            .map(|o| (o.label.as_str(), o.until.as_str()))
            .collect();
        assert_eq!(
            labels,
            [
                ("In 1 hour", "2026-12-07T18:30"),
                ("Tomorrow", "2026-12-08T09:00"),
                ("Next week", "2026-12-14T09:00"),
            ]
        );
    }
}
