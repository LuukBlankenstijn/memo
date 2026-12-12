use std::fmt;
use std::str::FromStr;

use jiff::civil::{Date, DateTime, Time};
use jiff::{Timestamp, ToSpan};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::frontmatter::{self, FrontMatter};
use crate::{folders, rank};

#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Todo,
    Note,
}

impl Kind {
    pub fn dir(self) -> &'static str {
        match self {
            Kind::Todo => "todo",
            Kind::Note => "notes",
        }
    }

    fn fields(self) -> &'static [&'static str] {
        match self {
            Kind::Todo => &[
                "id",
                "done",
                "due",
                "priority",
                "order",
                "snoozed_until",
                "show_from",
                "created",
                "updated",
            ],
            Kind::Note => &["id", "folder", "created", "updated"],
        }
    }
}

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "snake_case")]
pub enum Priority {
    Low,
    #[default]
    Medium,
    High,
}

impl Priority {
    fn as_str(self) -> &'static str {
        match self {
            Priority::Low => "low",
            Priority::Medium => "medium",
            Priority::High => "high",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Due {
    Date(Date),
    DateTime(DateTime),
}

impl Due {
    pub fn date(self) -> Date {
        match self {
            Due::Date(date) => date,
            Due::DateTime(datetime) => datetime.date(),
        }
    }

    pub fn moment(self, reminder_time: Time) -> DateTime {
        match self {
            Due::Date(date) => date.to_datetime(reminder_time),
            Due::DateTime(datetime) => datetime,
        }
    }
}

impl fmt::Display for Due {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Due::Date(date) => write!(f, "{date}"),
            Due::DateTime(datetime) => f.write_str(&format_local(*datetime)),
        }
    }
}

impl FromStr for Due {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        if value.len() == 10 {
            return value
                .parse()
                .map(Due::Date)
                .map_err(|_| format!("invalid date {value:?}"));
        }
        parse_local(value).map(Due::DateTime)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeadUnit {
    Days,
    Weeks,
    Months,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShowFrom {
    Before(u16, LeadUnit),
    On(Date),
}

pub const MAX_LEAD: u16 = 999;

impl ShowFrom {
    pub fn date(self, due: Option<Due>) -> Option<Date> {
        match self {
            ShowFrom::On(date) => Some(date),
            ShowFrom::Before(amount, unit) => {
                let amount = i64::from(amount);
                let span = match unit {
                    LeadUnit::Days => amount.days(),
                    LeadUnit::Weeks => amount.weeks(),
                    LeadUnit::Months => amount.months(),
                };
                due?.date().checked_sub(span).ok()
            }
        }
    }
}

impl fmt::Display for ShowFrom {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ShowFrom::On(date) => write!(f, "{date}"),
            ShowFrom::Before(amount, unit) => {
                let unit = match unit {
                    LeadUnit::Days => "d",
                    LeadUnit::Weeks => "w",
                    LeadUnit::Months => "mo",
                };
                write!(f, "{amount}{unit}")
            }
        }
    }
}

impl FromStr for ShowFrom {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let invalid = || format!("invalid show_from {value:?}: use 3d, 2w, 1mo or YYYY-MM-DD");
        if value.len() == 10 {
            return value.parse().map(ShowFrom::On).map_err(|_| invalid());
        }
        let split = value
            .find(|c: char| !c.is_ascii_digit())
            .ok_or_else(invalid)?;
        let (amount, unit) = value.split_at(split);
        let unit = match unit {
            "d" => LeadUnit::Days,
            "w" => LeadUnit::Weeks,
            "mo" => LeadUnit::Months,
            _ => return Err(invalid()),
        };
        match amount.parse::<u16>() {
            Ok(amount @ 1..=MAX_LEAD) if !value.starts_with('0') => {
                Ok(ShowFrom::Before(amount, unit))
            }
            _ => Err(invalid()),
        }
    }
}

pub fn parse_local(value: &str) -> Result<DateTime, String> {
    let invalid = || format!("invalid local date-time {value:?}");
    if value.len() < 16 {
        return Err(invalid());
    }
    let datetime: DateTime = value.parse().map_err(|_| invalid())?;
    datetime
        .with()
        .second(0)
        .subsec_nanosecond(0)
        .build()
        .map_err(|_| invalid())
}

pub fn format_local(datetime: DateTime) -> String {
    datetime.strftime("%Y-%m-%dT%H:%M").to_string()
}

pub fn format_timestamp(timestamp: Timestamp) -> String {
    Timestamp::from_second(timestamp.as_second())
        .expect("whole seconds of a valid timestamp are valid")
        .to_string()
}

#[derive(Clone, Debug)]
pub struct Item {
    pub kind: Kind,
    pub id: String,
    pub body: String,
    pub done: bool,
    pub due: Option<Due>,
    pub priority: Option<Priority>,
    pub order: Option<String>,
    pub snoozed_until: Option<DateTime>,
    pub show_from: Option<ShowFrom>,
    pub folder: Option<String>,
    pub created: Option<Timestamp>,
    pub updated: Option<Timestamp>,
    pub issues: Vec<String>,
    front: FrontMatter,
}

impl Item {
    pub fn new(kind: Kind, id: String, now: Timestamp) -> Item {
        let mut item = Item::parse(kind, id, "");
        item.set_created(now);
        item.touch(now);
        item
    }

    pub fn parse(kind: Kind, id: String, text: &str) -> Item {
        let document = frontmatter::split(text);
        let front = document.front;
        let mut issues = Vec::new();
        if document.unterminated {
            issues.push("front matter has no closing ---".to_string());
        }
        for key in front.duplicates(kind.fields()) {
            issues.push(format!("duplicate field {key}"));
        }
        if let Some(stored) = front.get("id")
            && stored != id
        {
            issues.push(format!("id field {stored:?} does not match file name"));
        }
        let todo = kind == Kind::Todo;
        let mut field = |key: &str, parse: &dyn Fn(&str) -> Option<()>| {
            if let Some(value) = front.get(key)
                && parse(&value).is_none()
            {
                issues.push(format!("invalid {key} {value:?}"));
            }
        };
        field("created", &|v| v.parse::<Timestamp>().ok().map(drop));
        field("updated", &|v| v.parse::<Timestamp>().ok().map(drop));
        if todo {
            field("done", &|v| parse_bool(v).map(drop));
            field("due", &|v| v.parse::<Due>().ok().map(drop));
            field("priority", &|v| parse_priority(v).map(drop));
            field("order", &|v| rank::normalize(v).map(drop));
            field("snoozed_until", &|v| parse_local(v).ok().map(drop));
            field("show_from", &|v| v.parse::<ShowFrom>().ok().map(drop));
        } else {
            field("folder", &|v| folders::is_valid(v).then_some(()));
        }
        let get = |key: &str| if todo { front.get(key) } else { None };
        Item {
            kind,
            body: document.body,
            done: get("done").and_then(|v| parse_bool(&v)).unwrap_or(false),
            due: get("due").and_then(|v| v.parse().ok()),
            priority: get("priority").and_then(|v| parse_priority(&v)),
            order: get("order").and_then(|v| rank::normalize(&v).map(str::to_string)),
            snoozed_until: get("snoozed_until").and_then(|v| parse_local(&v).ok()),
            show_from: get("show_from").and_then(|v| v.parse().ok()),
            folder: (!todo)
                .then(|| front.get("folder"))
                .flatten()
                .filter(|v| folders::is_valid(v)),
            created: front.get("created").and_then(|v| v.parse().ok()),
            updated: front.get("updated").and_then(|v| v.parse().ok()),
            issues,
            id,
            front,
        }
    }

    pub fn render(&self) -> String {
        let mut front = self.front.clone();
        front.set_text("id", &self.id);
        if self.kind == Kind::Todo {
            front.set("done", Some(self.done.to_string()));
        }
        let mut text = front.render(self.kind.fields());
        text.push_str(&self.body);
        text
    }

    pub fn text(&self) -> &str {
        self.body
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .unwrap_or("")
    }

    pub fn details(&self) -> &str {
        let mut lines = self.body.split_inclusive('\n');
        let mut offset = 0;
        for line in lines.by_ref() {
            offset += line.len();
            if !line.trim().is_empty() {
                break;
            }
        }
        self.body[offset..].trim()
    }

    pub fn set_todo_body(&mut self, text: &str, details: &str) {
        let details = details.trim();
        self.body = if details.is_empty() {
            format!("{}\n", text.trim())
        } else {
            format!("{}\n\n{details}\n", text.trim())
        };
    }

    pub fn set_note_body(&mut self, body: &str) {
        let trimmed = body.trim_end();
        self.body = if trimmed.is_empty() {
            String::new()
        } else {
            format!("{trimmed}\n")
        };
    }

    pub fn set_done(&mut self, done: bool) {
        self.done = done;
        self.front.set("done", Some(done.to_string()));
    }

    pub fn set_due(&mut self, due: Option<Due>) {
        self.due = due;
        self.front.set("due", due.map(|d| d.to_string()));
    }

    pub fn set_priority(&mut self, priority: Priority) {
        self.priority = Some(priority);
        self.front
            .set("priority", Some(priority.as_str().to_string()));
    }

    pub fn set_order(&mut self, order: String) {
        self.front.set("order", Some(order.clone()));
        self.order = Some(order);
    }

    pub fn set_snoozed_until(&mut self, until: Option<DateTime>) {
        self.snoozed_until = until;
        self.front.set("snoozed_until", until.map(format_local));
    }

    pub fn set_show_from(&mut self, show_from: Option<ShowFrom>) {
        self.show_from = show_from;
        self.front
            .set("show_from", show_from.map(|value| value.to_string()));
    }

    pub fn shown_from(&self) -> Option<Date> {
        let from = self.show_from?.date(self.due)?;
        Some(match self.due {
            Some(due) => from.min(due.date()),
            None => from,
        })
    }

    pub fn set_folder(&mut self, folder: Option<String>) {
        match &folder {
            Some(path) => self.front.set_text("folder", path),
            None => self.front.set("folder", None),
        }
        self.folder = folder;
    }

    fn set_created(&mut self, now: Timestamp) {
        self.created = Some(now);
        self.front.set("created", Some(format_timestamp(now)));
    }

    pub fn touch(&mut self, now: Timestamp) {
        self.updated = Some(now);
        self.front.set("updated", Some(format_timestamp(now)));
    }
}

fn parse_bool(value: &str) -> Option<bool> {
    match value.to_ascii_lowercase().as_str() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

fn parse_priority(value: &str) -> Option<Priority> {
    match value {
        "low" => Some(Priority::Low),
        "medium" => Some(Priority::Medium),
        "high" => Some(Priority::High),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn show_from_parses_leads_and_dates() {
        let parse = |value: &str| value.parse::<ShowFrom>();
        assert_eq!(parse("3w"), Ok(ShowFrom::Before(3, LeadUnit::Weeks)));
        assert_eq!(parse("1mo"), Ok(ShowFrom::Before(1, LeadUnit::Months)));
        assert_eq!(parse("10d").unwrap().to_string(), "10d");
        assert_eq!(parse("2026-12-28").unwrap().to_string(), "2026-12-28");
        for invalid in [
            "0d",
            "03w",
            "3",
            "w",
            "3m",
            "3 w",
            "1000d",
            "2026-13-01",
            "-3d",
        ] {
            assert!(parse(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn shown_from_counts_back_from_the_due_date_and_never_passes_it() {
        let todo =
            |front: &str| Item::parse(Kind::Todo, "A".into(), &format!("---\n{front}---\nx\n"));
        let shown = |front: &str| todo(front).shown_from().map(|date| date.to_string());
        assert_eq!(
            shown("due: 2027-01-07T23:59\nshow_from: 3w\n").as_deref(),
            Some("2026-12-17")
        );
        assert_eq!(
            shown("due: 2027-03-31\nshow_from: 1mo\n").as_deref(),
            Some("2027-02-28")
        );
        assert_eq!(
            shown("due: 2027-01-07\nshow_from: 2027-02-01\n").as_deref(),
            Some("2027-01-07")
        );
        assert_eq!(
            shown("show_from: 2027-02-01\n").as_deref(),
            Some("2027-02-01")
        );
        assert_eq!(shown("show_from: 3w\n"), None);
        assert_eq!(
            todo("show_from: soon\n").issues,
            ["invalid show_from \"soon\""]
        );
    }

    #[test]
    fn due_accepts_space_separator_and_drops_seconds() {
        let parse = |value: &str| value.parse::<Due>().map(|due| due.to_string());
        assert_eq!(parse("2026-12-09").as_deref(), Ok("2026-12-09"));
        assert_eq!(parse("2026-12-09 14:00").as_deref(), Ok("2026-12-09T14:00"));
        assert_eq!(
            parse("2026-12-09T14:00:30").as_deref(),
            Ok("2026-12-09T14:00")
        );
        assert!(parse("2026-12-09T14").is_err());
        assert!(parse("2026-12-09T14:00Z").is_err());
        assert!(parse("tomorrow").is_err());
    }

    #[test]
    fn round_trips_a_todo_and_keeps_invalid_values() {
        let text =
            "---\nid: A\ndone: false\npriority: urgent\nextra: 1\n---\nBuy milk\n\n\nfull fat\n";
        let mut item = Item::parse(Kind::Todo, "A".into(), text);
        assert_eq!(item.priority, None);
        assert_eq!(item.issues, ["invalid priority \"urgent\""]);
        assert_eq!(item.text(), "Buy milk");
        assert_eq!(item.details(), "full fat");
        assert_eq!(item.render(), text);
        item.set_due(Some("2026-12-09T14:00:59".parse().unwrap()));
        assert_eq!(
            item.render(),
            "---\nid: A\ndone: false\ndue: 2026-12-09T14:00\npriority: urgent\nextra: 1\n---\nBuy milk\n\n\nfull fat\n"
        );
    }

    #[test]
    fn todo_fields_in_notes_are_unknown_fields() {
        let item = Item::parse(
            Kind::Note,
            "N".into(),
            "---\npriority: nonsense\n---\n# Hi\n",
        );
        assert!(item.issues.is_empty());
        assert_eq!(item.priority, None);
        assert_eq!(item.render(), "---\nid: N\npriority: nonsense\n---\n# Hi\n");
    }

    #[test]
    fn files_without_front_matter_are_whole_body() {
        let item = Item::parse(Kind::Todo, "groceries".into(), "\n  Eggs  \nsix\n");
        assert_eq!(item.text(), "Eggs");
        assert_eq!(item.details(), "six");
        assert_eq!(
            item.render(),
            "---\nid: groceries\ndone: false\n---\n\n  Eggs  \nsix\n"
        );
    }
}
