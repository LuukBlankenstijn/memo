use std::time::Duration;

use jiff::Timestamp;
use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;

const MAX_LINE: usize = 75;
const UTC: &str = "%Y%m%dT%H%M%SZ";
const DAY: &str = "%Y%m%d";

pub struct Deadline<'a> {
    pub id: &'a str,
    pub text: &'a str,
    pub workspace: &'a str,
    pub due: &'a str,
}

pub struct Timing<'a> {
    pub time_zone: &'a TimeZone,
    pub timed_duration: Duration,
}

pub struct Event {
    pub body: String,
    pub hash: String,
}

pub fn event(deadline: &Deadline, timing: &Timing, stamp: Timestamp) -> Result<Event, String> {
    let invalid =
        |error: jiff::Error| format!("due {:?} of todo {}: {error}", deadline.due, deadline.id);
    let (start, end) = if deadline.due.len() == 10 {
        let date: Date = deadline.due.parse().map_err(invalid)?;
        let next = date.tomorrow().map_err(invalid)?;
        (
            format!("DTSTART;VALUE=DATE:{}", date.strftime(DAY)),
            format!("DTEND;VALUE=DATE:{}", next.strftime(DAY)),
        )
    } else {
        let local: DateTime = deadline.due.parse().map_err(invalid)?;
        let start = local
            .to_zoned_datetime(timing.time_zone.clone())
            .map_err(invalid)?
            .timestamp();
        let end = start.checked_add(timing.timed_duration).map_err(invalid)?;
        (
            format!("DTSTART:{}", start.strftime(UTC)),
            format!("DTEND:{}", end.strftime(UTC)),
        )
    };
    let fields = [
        format!("UID:{}@memo", deadline.id),
        format!("SUMMARY:{}", escape(deadline.text)),
        start,
        end,
        format!("CATEGORIES:{}", escape(deadline.workspace)),
        "TRANSP:TRANSPARENT".to_string(),
    ];
    let hash = fingerprint(&fields.join("\r\n"));
    let mut body = String::new();
    for line in [
        "BEGIN:VCALENDAR",
        "VERSION:2.0",
        "PRODID:-//memo//calendar//EN",
        "BEGIN:VEVENT",
    ] {
        push_line(&mut body, line);
    }
    push_line(&mut body, &format!("DTSTAMP:{}", stamp.strftime(UTC)));
    for field in &fields {
        push_line(&mut body, field);
    }
    push_line(&mut body, &format!("X-MEMO-HASH:{hash}"));
    push_line(&mut body, "END:VEVENT");
    push_line(&mut body, "END:VCALENDAR");
    Ok(Event { body, hash })
}

fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '\\' | ';' | ',' => {
                escaped.push('\\');
                escaped.push(character);
            }
            '\n' => escaped.push_str("\\n"),
            '\r' => {}
            _ => escaped.push(character),
        }
    }
    escaped
}

fn push_line(body: &mut String, line: &str) {
    let mut width = 0;
    for character in line.chars() {
        let size = character.len_utf8();
        if width + size > MAX_LINE {
            body.push_str("\r\n ");
            width = 1;
        }
        body.push(character);
        width += size;
    }
    body.push_str("\r\n");
}

fn fingerprint(text: &str) -> String {
    let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
    });
    format!("{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_lines_fold_at_75_octets_without_splitting_characters() {
        let mut body = String::new();
        push_line(&mut body, &format!("SUMMARY:{}", "é".repeat(80)));
        let lines: Vec<&str> = body.trim_end_matches("\r\n").split("\r\n").collect();
        assert!(lines.len() > 1, "{body:?}");
        assert!(lines.iter().all(|line| line.len() <= MAX_LINE), "{lines:?}");
        assert!(lines[1..].iter().all(|line| line.starts_with(' ')));
        let unfolded: String = lines
            .iter()
            .enumerate()
            .map(|(index, line)| if index == 0 { *line } else { &line[1..] })
            .collect();
        assert_eq!(unfolded, format!("SUMMARY:{}", "é".repeat(80)));
    }

    #[test]
    fn text_values_are_escaped() {
        assert_eq!(escape("a,b;c\\d\nnext"), "a\\,b\\;c\\\\d\\nnext");
    }
}
