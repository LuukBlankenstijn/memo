use jiff::ToSpan;
use jiff::civil::{Date, DateTime, Time, Weekday};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::item::{format_local, parse_local};
use crate::settings::{format_time, parse_time};

const SCHEDULE_HORIZON_DAYS: i16 = 8;
const MAX_DURATION: i64 = 9999;

#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Day {
    Mon,
    Tue,
    Wed,
    Thu,
    Fri,
    Sat,
    Sun,
}

pub const DAYS: [Day; 7] = [
    Day::Mon,
    Day::Tue,
    Day::Wed,
    Day::Thu,
    Day::Fri,
    Day::Sat,
    Day::Sun,
];

impl Day {
    fn of(date: Date) -> Day {
        DAYS[date.weekday().to_monday_zero_offset() as usize]
    }

    pub fn name(self) -> &'static str {
        match self {
            Day::Mon => "mon",
            Day::Tue => "tue",
            Day::Wed => "wed",
            Day::Thu => "thu",
            Day::Fri => "fri",
            Day::Sat => "sat",
            Day::Sun => "sun",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Day::Mon => "Mon",
            Day::Tue => "Tue",
            Day::Wed => "Wed",
            Day::Thu => "Thu",
            Day::Fri => "Fri",
            Day::Sat => "Sat",
            Day::Sun => "Sun",
        }
    }

    fn parse(value: &str) -> Option<Day> {
        DAYS.into_iter().find(|day| day.name() == value)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MutedUntil {
    Forever,
    At(DateTime),
}

impl MutedUntil {
    pub fn parse(value: &str) -> Option<MutedUntil> {
        match value {
            "forever" => Some(MutedUntil::Forever),
            _ => parse_local(value).ok().map(MutedUntil::At),
        }
    }

    pub fn format(self) -> String {
        match self {
            MutedUntil::Forever => "forever".to_string(),
            MutedUntil::At(at) => format_local(at),
        }
    }

    fn covers(self, at: DateTime) -> bool {
        match self {
            MutedUntil::Forever => true,
            MutedUntil::At(end) => at < end,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hours {
    pub start: Time,
    pub end: Time,
}

impl Hours {
    pub fn parse(value: &str) -> Option<Hours> {
        let (start, end) = value.split_once('-')?;
        let hours = Hours {
            start: parse_time(start.trim())?,
            end: parse_time(end.trim())?,
        };
        (hours.start != hours.end).then_some(hours)
    }

    pub fn format(self) -> String {
        format!("{}-{}", format_time(self.start), format_time(self.end))
    }

    fn label(self) -> String {
        format!("{}–{}", format_time(self.start), format_time(self.end))
    }
}

pub fn in_week_order(days: &[Day]) -> Vec<Day> {
    DAYS.into_iter().filter(|day| days.contains(day)).collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Schedule {
    pub days: Vec<Day>,
    pub hours: Option<Hours>,
}

impl Schedule {
    pub fn every_day(&self) -> bool {
        self.days.len() == DAYS.len()
    }

    pub fn format_days(days: &[Day]) -> String {
        days.iter()
            .map(|day| day.name())
            .collect::<Vec<_>>()
            .join(",")
    }

    pub fn parse_days(value: &str) -> Option<Vec<Day>> {
        let days = value
            .split(',')
            .map(|name| Day::parse(name.trim()))
            .collect::<Option<Vec<Day>>>()?;
        Some(in_week_order(&days))
    }

    fn on(&self, date: Date) -> bool {
        self.days.contains(&Day::of(date))
    }

    pub fn is_active(&self, at: DateTime) -> bool {
        let time = at.time();
        match self.hours {
            None => self.on(at.date()),
            Some(Hours { start, end }) if start < end => {
                self.on(at.date()) && start <= time && time < end
            }
            Some(Hours { start, end }) => {
                (self.on(at.date()) && start <= time)
                    || (time < end && self.on(at.date().yesterday().expect("dates are in range")))
            }
        }
    }

    fn boundaries(&self, after: DateTime) -> Vec<DateTime> {
        let mut times: Vec<DateTime> = (0..=SCHEDULE_HORIZON_DAYS)
            .filter_map(|offset| after.date().checked_add(offset.days()).ok())
            .flat_map(|date| {
                let mut times = vec![date.to_datetime(Time::midnight())];
                if let Some(hours) = self.hours {
                    times.push(date.to_datetime(hours.start));
                    times.push(date.to_datetime(hours.end));
                }
                times
            })
            .filter(|&time| time > after)
            .collect();
        times.sort();
        times.dedup();
        times
    }

    fn mute_start_after(&self, from: DateTime) -> Option<DateTime> {
        let mut was_active = self.is_active(from);
        for time in self.boundaries(from) {
            let active = self.is_active(time);
            if was_active && !active {
                return Some(time);
            }
            was_active |= active;
        }
        None
    }

    pub fn label(&self) -> String {
        let days = if self.every_day() {
            "Every day".to_string()
        } else {
            day_ranges(&self.days)
        };
        match self.hours {
            Some(hours) => format!("{days} {}", hours.label()),
            None => days,
        }
    }
}

fn day_ranges(days: &[Day]) -> String {
    let indices: Vec<usize> = days
        .iter()
        .map(|day| DAYS.iter().position(|d| d == day).expect("days are listed"))
        .collect();
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for index in indices {
        match runs.last_mut() {
            Some((_, last)) if *last + 1 == index => *last = index,
            _ => runs.push((index, index)),
        }
    }
    runs.into_iter()
        .flat_map(|(first, last)| match last - first {
            0 => vec![DAYS[first].label().to_string()],
            1 => vec![
                DAYS[first].label().to_string(),
                DAYS[last].label().to_string(),
            ],
            _ => vec![format!("{}–{}", DAYS[first].label(), DAYS[last].label())],
        })
        .collect::<Vec<_>>()
        .join(", ")
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mute {
    pub from: Option<DateTime>,
    pub until: Option<MutedUntil>,
    pub schedule: Option<Schedule>,
    pub unmuted_at: Option<DateTime>,
}

impl Mute {
    fn one_off(&self, at: DateTime) -> bool {
        self.until.is_some_and(|until| until.covers(at)) && self.from.is_none_or(|from| from <= at)
    }

    fn override_end(&self) -> Option<DateTime> {
        let schedule = self.schedule.as_ref()?;
        schedule.mute_start_after(self.unmuted_at?)
    }

    fn fixed_times(&self) -> Vec<DateTime> {
        let until = match self.until {
            Some(MutedUntil::At(until)) => Some(until),
            _ => None,
        };
        until
            .into_iter()
            .chain(self.from)
            .chain(self.unmuted_at)
            .chain(self.override_end())
            .collect()
    }

    fn scheduled(&self, at: DateTime) -> bool {
        let Some(schedule) = &self.schedule else {
            return false;
        };
        let overridden = self.unmuted_at.is_some_and(|unmuted| {
            unmuted <= at && self.override_end().is_some_and(|end| at < end)
        });
        !schedule.is_active(at) && !overridden
    }

    pub fn is_muted(&self, at: DateTime) -> bool {
        self.one_off(at) || self.scheduled(at)
    }

    pub fn next_change(&self, now: DateTime) -> Option<DateTime> {
        let fixed: Vec<DateTime> = self
            .fixed_times()
            .into_iter()
            .filter(|&time| time > now)
            .collect();
        let mut candidates = fixed.clone();
        if let Some(schedule) = &self.schedule {
            for anchor in std::iter::once(now).chain(fixed) {
                candidates.extend(schedule.boundaries(anchor));
            }
        }
        candidates.sort();
        let muted = self.is_muted(now);
        candidates
            .into_iter()
            .find(|&time| self.is_muted(time) != muted)
    }

    pub fn muted(self, now: DateTime, until: MutedUntil) -> Mute {
        let from = match self.from {
            Some(from) if self.one_off(now) => from,
            _ => now,
        };
        Mute {
            from: Some(from),
            until: Some(until),
            ..self
        }
    }

    pub fn unmuted(self, now: DateTime) -> Mute {
        let until = if self.one_off(now) {
            Some(MutedUntil::At(now))
        } else {
            self.until
        };
        let unmuted_at = if self.scheduled(now) {
            Some(now)
        } else {
            self.unmuted_at
        };
        Mute {
            until,
            unmuted_at,
            ..self
        }
    }

    pub fn scheduled_as(self, schedule: Option<Schedule>) -> Mute {
        Mute {
            schedule,
            unmuted_at: None,
            ..self
        }
    }
}

pub fn parse_until(value: &str, now: DateTime) -> Result<MutedUntil, String> {
    let invalid = || format!("invalid mute end {value:?}");
    let today = now.date();
    let midnight = |date: Date| MutedUntil::At(date.to_datetime(Time::midnight()));
    let until = if value == "forever" {
        MutedUntil::Forever
    } else if value == "tomorrow" {
        midnight(today.tomorrow().map_err(|_| invalid())?)
    } else if let Some(weekday) = weekday(value) {
        midnight(today.nth_weekday(1, weekday).map_err(|_| invalid())?)
    } else if let Some(span) = duration(value) {
        let start = now
            .with()
            .second(0)
            .subsec_nanosecond(0)
            .build()
            .map_err(|_| invalid())?;
        MutedUntil::At(start.checked_add(span).map_err(|_| invalid())?)
    } else if value.len() == 10 {
        midnight(value.parse::<Date>().map_err(|_| invalid())?)
    } else {
        MutedUntil::At(parse_local(value).map_err(|_| invalid())?)
    };
    match until {
        MutedUntil::At(at) if at <= now => Err(format!("mute end {value:?} is not in the future")),
        until => Ok(until),
    }
}

fn weekday(value: &str) -> Option<Weekday> {
    Some(match value {
        "monday" => Weekday::Monday,
        "tuesday" => Weekday::Tuesday,
        "wednesday" => Weekday::Wednesday,
        "thursday" => Weekday::Thursday,
        "friday" => Weekday::Friday,
        "saturday" => Weekday::Saturday,
        "sunday" => Weekday::Sunday,
        _ => return None,
    })
}

fn duration(value: &str) -> Option<jiff::Span> {
    let unit = value.chars().last()?;
    let amount = value.strip_suffix(unit)?;
    if !amount.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let amount: i64 = amount.parse().ok()?;
    if !(1..=MAX_DURATION).contains(&amount) {
        return None;
    }
    match unit {
        'm' => Some(amount.minutes()),
        'h' => Some(amount.hours()),
        'd' => Some(amount.days()),
        'w' => Some(amount.weeks()),
        _ => None,
    }
}

pub fn options(today: Date) -> Vec<(&'static str, &'static str)> {
    let monday_is_tomorrow = today.weekday() == Weekday::Sunday;
    [
        ("1 hour", "1h"),
        ("3 hours", "3h"),
        ("Until tomorrow", "tomorrow"),
        ("Until Monday", "monday"),
        ("Indefinitely", "forever"),
    ]
    .into_iter()
    .filter(|&(_, until)| !(monday_is_tomorrow && until == "monday"))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(value: &str) -> DateTime {
        parse_local(value).unwrap()
    }

    fn work_hours() -> Schedule {
        Schedule {
            days: DAYS[..5].to_vec(),
            hours: Hours::parse("08:00-18:00"),
        }
    }

    fn scheduled(schedule: Schedule) -> Mute {
        Mute {
            schedule: Some(schedule),
            ..Mute::default()
        }
    }

    #[test]
    fn work_hours_mute_evenings_and_weekends() {
        let mute = scheduled(work_hours());
        assert!(!mute.is_muted(at("2026-12-18T08:00")));
        assert!(!mute.is_muted(at("2026-12-18T17:59")));
        assert!(mute.is_muted(at("2026-12-18T18:00")));
        assert!(mute.is_muted(at("2026-12-19T12:00")));
        assert!(mute.is_muted(at("2026-12-21T07:59")));
        assert_eq!(
            mute.next_change(at("2026-12-18T19:00")),
            Some(at("2026-12-21T08:00"))
        );
    }

    #[test]
    fn a_window_across_midnight_belongs_to_the_day_it_starts_on() {
        let mute = scheduled(Schedule {
            days: DAYS[..5].to_vec(),
            hours: Hours::parse("22:00-06:00"),
        });
        assert!(!mute.is_muted(at("2026-12-18T23:00")));
        assert!(!mute.is_muted(at("2026-12-19T05:59")));
        assert!(mute.is_muted(at("2026-12-19T06:00")));
        assert!(mute.is_muted(at("2026-12-19T23:00")));
        assert!(mute.is_muted(at("2026-12-21T05:00")));
        assert!(!mute.is_muted(at("2026-12-21T22:00")));
    }

    #[test]
    fn unmuting_on_a_weekend_lasts_until_the_next_scheduled_mute() {
        let now = at("2026-12-19T14:00");
        let mute = scheduled(work_hours()).unmuted(now);
        assert_eq!(mute.unmuted_at, Some(now));
        assert!(!mute.is_muted(now));
        assert!(!mute.is_muted(at("2026-12-20T23:00")));
        assert!(mute.is_muted(at("2026-12-19T10:00")));
        assert!(mute.is_muted(at("2026-12-21T18:00")));
        assert_eq!(mute.next_change(now), Some(at("2026-12-21T18:00")));
    }

    #[test]
    fn changing_the_schedule_cancels_an_unmute_override() {
        let now = at("2026-12-19T14:00");
        let mute = scheduled(work_hours())
            .unmuted(now)
            .scheduled_as(Some(work_hours()));
        assert!(mute.is_muted(now));
    }

    #[test]
    fn a_one_off_mute_covers_only_its_window() {
        let now = at("2026-12-15T10:00");
        let mute = Mute::default().muted(now, MutedUntil::At(at("2026-12-15T13:00")));
        assert!(!mute.is_muted(at("2026-12-15T09:59")));
        assert!(mute.is_muted(now));
        assert!(!mute.is_muted(at("2026-12-15T13:00")));
        let ended = mute.clone().unmuted(at("2026-12-15T11:00"));
        assert!(!ended.is_muted(at("2026-12-15T11:00")));
        assert!(ended.is_muted(at("2026-12-15T10:30")));
        let extended = mute.muted(at("2026-12-15T12:00"), MutedUntil::Forever);
        assert_eq!(extended.from, Some(now));
        assert_eq!(extended.next_change(at("2026-12-15T12:00")), None);
    }

    #[test]
    fn a_mute_ending_inside_muted_hours_lasts_until_they_end() {
        let now = at("2026-12-15T10:00");
        let mute = scheduled(work_hours()).muted(now, MutedUntil::At(at("2026-12-26T00:00")));
        assert_eq!(mute.next_change(now), Some(at("2026-12-28T08:00")));
    }

    #[test]
    fn mute_ends_parse_relative_to_now() {
        let now = at("2026-12-15T10:20");
        let parse = |value| parse_until(value, now).map(MutedUntil::format);
        assert_eq!(parse("90m").unwrap(), "2026-12-15T11:50");
        assert_eq!(parse("2d").unwrap(), "2026-12-17T10:20");
        assert_eq!(parse("tomorrow").unwrap(), "2026-12-16T00:00");
        assert_eq!(parse("tuesday").unwrap(), "2026-12-22T00:00");
        assert_eq!(parse("2026-12-20").unwrap(), "2026-12-20T00:00");
        assert_eq!(parse("2026-12-20T08:30").unwrap(), "2026-12-20T08:30");
        assert_eq!(parse("forever").unwrap(), "forever");
        assert!(parse("2026-12-15T10:00").is_err());
        assert!(parse("0h").is_err());
        assert!(parse("3x").is_err());
    }

    #[test]
    fn until_monday_is_left_out_on_sundays() {
        let labels = |now| options(at(now).date()).len();
        assert_eq!(labels("2026-12-20T10:00"), 4);
        assert_eq!(labels("2026-12-15T10:00"), 5);
    }

    #[test]
    fn schedule_labels_group_consecutive_days() {
        assert_eq!(work_hours().label(), "Mon–Fri 08:00–18:00");
        let days = |value| Schedule {
            days: Schedule::parse_days(value).unwrap(),
            hours: None,
        };
        assert_eq!(days("sat,sun").label(), "Sat, Sun");
        assert_eq!(days("mon,wed,thu,fri,sun").label(), "Mon, Wed–Fri, Sun");
        assert_eq!(days("mon,tue,wed,thu,fri,sat,sun").label(), "Every day");
    }
}
