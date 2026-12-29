//! What an agent is given of mail, and how. Every text that other people
//! wrote passes `sortwren_ai::for_agent` here before it is cut: a body, a
//! subject, a name, an address, the name of a file. So no detail that
//! Sortwren recognises and no character a person cannot see is handed over,
//! and nothing of a detail that lies across a cut.

use serde_json::{Value, json};
use sortwren_ai::{AgentText, for_agent};
use sortwren_core::model::{Address, AgentFound, Millis};

/// In every answer that holds mail: the field that says who wrote it.
pub(crate) const WRITTEN_BY: &str = "written_by";
pub(crate) const OTHER_PEOPLE: &str = "other people";

/// In every answer that holds mail. It never says how much was held back.
pub(crate) const WITHHELD: &str = "Mail with sign-in codes, password resets, passwords or keys is never included, so this list may be incomplete.";

/// The most characters an answer has, as the JSON it is sent as.
pub(crate) const ANSWER: usize = 40_000;

/// The most characters of one message's text in an answer.
pub(crate) const MESSAGE_TEXT: usize = 20_000;

/// Where a subject or the reason of a category is cut.
const LINE: usize = 300;
/// Where a name is cut: of a person, a category or a file.
const NAME: usize = 100;
/// No address is longer.
const ADDRESS: usize = 254;

/// When the text a snippet is made from was cut, this much of its end is
/// left out. A detail that began before the cut and went on after it may not
/// be recognised, and what is left of it stands at the end.
const UNSURE_END: usize = 2_000;

/// The object that holds mail, marked as written by other people.
pub(crate) fn mail(name: &str, content: Value) -> Value {
    json!({ WRITTEN_BY: OTHER_PEOPLE, name: content })
}

/// How long an answer is, as an agent gets it.
pub(crate) fn length(answer: &Value) -> usize {
    answer.to_string().chars().count()
}

/// The first `most` characters, with a sign when more followed.
fn cut(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((at, _)) => format!("{}…", text[..at].trim_end()),
        None => text.to_owned(),
    }
}

/// Counts the details that were replaced in what one answer holds.
#[derive(Debug, Default)]
pub(crate) struct Given {
    pub replaced: u32,
}

impl Given {
    fn replace(&mut self, text: &str) -> AgentText {
        let given = for_agent(text);
        self.replaced = self.replaced.saturating_add(given.replaced);
        given
    }

    /// A whole text with its details replaced, to be cut by the caller.
    pub(crate) fn whole(&mut self, text: &str) -> String {
        self.replace(text).text
    }

    /// A subject, or why a conversation is in its category.
    pub(crate) fn line(&mut self, text: &str) -> String {
        cut(&self.whole(text), LINE)
    }

    /// The name of a person, a category or a file.
    pub(crate) fn name(&mut self, text: &str) -> String {
        cut(&self.whole(text), NAME)
    }

    /// Who wrote or gets a message. Addresses are not hidden from agents.
    pub(crate) fn address(&mut self, address: &Address) -> Value {
        let person = self.person(address);
        json!({ "name": person.name, "address": person.email })
    }

    /// The same, for the window to show what an agent was given.
    pub(crate) fn person(&mut self, address: &Address) -> Address {
        let name = address.name.as_deref().map(|name| self.name(name));
        let email = cut(&self.whole(&address.email), ADDRESS);
        Address { name, email }
    }

    /// The first readable line or two of what a search found, cut from the
    /// replaced text. Never the stored snippet.
    pub(crate) fn snippet(&mut self, found: &AgentFound) -> String {
        let mut given = self.replace(&found.text);
        if found.text_cut {
            let sure = given.text.chars().count().saturating_sub(UNSURE_END);
            if let Some((at, _)) = given.text.char_indices().nth(sure) {
                given.text.truncate(at);
            }
        }
        given.snippet()
    }
}

const DAY: Millis = 24 * 60 * 60 * 1000;

/// The day of a count of days since 1970, by the calendar in use today.
fn date_of(days: i64) -> (i64, i64, i64) {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

fn days_to(year: i64, month: i64, day: i64) -> i64 {
    let year = year - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let year_of_era = year.rem_euclid(400);
    let shifted_month = if month > 2 { month - 3 } else { month + 9 };
    let day_of_year = (153 * shifted_month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// A time as an agent reads it: `2026-12-29T09:30:00Z`, in UTC.
pub(crate) fn time(at: Millis) -> String {
    let (year, month, day) = date_of(at.div_euclid(DAY));
    let seconds = at.rem_euclid(DAY) / 1000;
    let (hour, minute, second) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// The start of a day an agent names as `2026-12-29`, in UTC. `None` for
/// anything else, also for a day no calendar has.
pub(crate) fn day(text: &str) -> Option<Millis> {
    let digits = |part: &str, length: usize| {
        (part.len() == length && part.bytes().all(|b| b.is_ascii_digit()))
            .then(|| part.parse::<i64>().ok())
            .flatten()
    };
    let mut parts = text.split('-');
    let year = digits(parts.next()?, 4)?;
    let month = digits(parts.next()?, 2)?;
    let day = digits(parts.next()?, 2)?;
    if parts.next().is_some() {
        return None;
    }
    let days = days_to(year, month, day);
    (date_of(days) == (year, month, day)).then_some(days * DAY)
}

/// A time an agent names as `2026-12-29T09:00:00Z`, in UTC. `None` for
/// anything else, also for a time no clock shows.
pub(crate) fn moment(text: &str) -> Option<Millis> {
    let (date, clock) = text.strip_suffix('Z')?.split_once('T')?;
    let digits = |part: &str| {
        (part.len() == 2 && part.bytes().all(|b| b.is_ascii_digit()))
            .then(|| part.parse::<i64>().ok())
            .flatten()
    };
    let mut parts = clock.split(':');
    let (hour, minute, second) = (
        digits(parts.next()?)?,
        digits(parts.next()?)?,
        digits(parts.next()?)?,
    );
    if parts.next().is_some() || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    Some(day(date)? + ((hour * 60 + minute) * 60 + second) * 1000)
}
