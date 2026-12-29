//! Turns what the user typed into a safe FTS5 expression plus thread filters.
//! Every word is quoted, so no input can be read as FTS5 syntax.

const MAX_TERMS: usize = 24;
const MAX_TERM_CHARS: usize = 100;
/// The most characters of an agent's query, whatever they are.
const MAX_AGENT_QUERY_CHARS: usize = 4_096;

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Search {
    /// `None` when there is nothing to match in the text itself.
    pub fts: Option<String>,
    pub has_attachment: bool,
    pub unread: bool,
    pub favourite: bool,
    /// The user typed something, but none of it can match any mail.
    pub matches_nothing: bool,
}

impl Search {
    pub fn is_filtering(&self) -> bool {
        self.fts.is_some() || self.has_attachment || self.unread || self.favourite
    }
}

/// What the user typed into the search field. The last word also matches the
/// start of a word, because it may not be finished.
pub(crate) fn parse(input: &str) -> Search {
    read(input, true).0
}

/// What an agent asks for: every word matches whole words only, so that no
/// value can be spelled out one character at a time. `None` when it has more
/// words than a search takes or a word that is too long, since nothing of an
/// agent's search is dropped without saying so.
///
/// `None` as well when the whole is longer than 4,096 characters, before any
/// of it is read. The query is kept in the list of what agents did, and signs
/// that are no words would otherwise make it as long as the agent likes.
pub(crate) fn parse_whole(input: &str) -> Option<Search> {
    if input.chars().nth(MAX_AGENT_QUERY_CHARS).is_some() {
        return None;
    }
    let (search, dropped) = read(input, false);
    (!dropped).then_some(search)
}

/// The search, and whether part of the input was left out of it for its size.
fn read(input: &str, typing: bool) -> (Search, bool) {
    let mut search = Search::default();
    let mut terms: Vec<(Option<&'static str>, String)> = Vec::new();
    let mut unusable = false;
    let mut words = 0;
    let mut cut = false;

    for token in split(input) {
        let lower = token.to_lowercase();
        match lower.as_str() {
            "has:attachment" | "has:attachments" => {
                search.has_attachment = true;
                continue;
            }
            "is:unread" => {
                search.unread = true;
                continue;
            }
            "is:favourite" | "is:favorite" => {
                search.favourite = true;
                continue;
            }
            _ => {}
        }
        let (column, word) = match token.split_once(':') {
            Some((name, rest)) => match name.to_lowercase().as_str() {
                "from" => (Some("sender"), rest),
                "to" => (Some("recipients"), rest),
                "subject" => (Some("subject"), rest),
                _ => (None, token.as_str()),
            },
            None => (None, token.as_str()),
        };
        // "from:" on its own is an operator still being typed, not a word.
        if column.is_some() && word.trim().is_empty() {
            continue;
        }
        if !word.chars().any(char::is_alphanumeric) {
            unusable = true;
            continue;
        }
        // A quoted phrase counts as the words in it.
        words += word.split_whitespace().count();
        cut |= word.chars().count() > MAX_TERM_CHARS;
        if terms.len() < MAX_TERMS {
            terms.push((column, word.chars().take(MAX_TERM_CHARS).collect()));
        }
    }

    let last = terms.len().saturating_sub(1);
    let expression = terms
        .iter()
        .enumerate()
        .map(|(index, (column, word))| {
            let prefix = if typing && index == last { "*" } else { "" };
            match column {
                Some(column) => format!("{column} : \"{word}\"{prefix}"),
                None => format!("\"{word}\"{prefix}"),
            }
        })
        .collect::<Vec<_>>()
        .join(" AND ");
    search.fts = (!expression.is_empty()).then_some(expression);
    search.matches_nothing = unusable && !search.is_filtering();
    (search, words > MAX_TERMS || cut)
}

/// Splits on white space, keeping "quoted words" together. Quotes and control
/// characters never reach the expression.
fn split(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    for c in input.chars() {
        match c {
            '"' | '\u{201c}' | '\u{201d}' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            c if c.is_control() => {
                if !current.is_empty() {
                    current.push(' ');
                }
            }
            c => current.push(c),
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fts(input: &str) -> String {
        parse(input).fts.unwrap_or_default()
    }

    #[test]
    fn words_are_quoted_and_the_last_is_a_prefix() {
        assert_eq!(fts("quarterly rep"), r#""quarterly" AND "rep"*"#);
        assert_eq!(fts("NOT OR"), r#""NOT" AND "OR"*"#);
        assert_eq!(fts(r#"say "two words""#), r#""say" AND "two words"*"#);
        assert_eq!(fts(r#"un"closed"#), r#""unclosed"*"#);
    }

    #[test]
    fn operators_become_columns_and_filters() {
        let search = parse("from:anna subject:Lease has:attachment IS:UNREAD is:favourite");
        assert_eq!(
            search.fts.as_deref(),
            Some(r#"sender : "anna" AND subject : "Lease"*"#)
        );
        assert!(search.has_attachment && search.unread && search.favourite);
        assert_eq!(fts("to:sam@x.example"), r#"recipients : "sam@x.example"*"#);
        assert_eq!(fts("time:12:30"), r#""time:12:30"*"#);
    }

    #[test]
    fn unusable_input_matches_nothing_and_unfinished_operators_are_ignored() {
        assert!(parse("!!! ***").matches_nothing);
        assert!(!parse("").matches_nothing);
        let unfinished = parse("from:");
        assert!(!unfinished.matches_nothing && !unfinished.is_filtering());
        assert!(!parse("!!! is:unread").matches_nothing);
    }

    #[test]
    fn for_an_agent_every_word_is_whole() {
        let whole = |input: &str| {
            parse_whole(input)
                .expect("is taken")
                .fts
                .unwrap_or_default()
        };
        assert_eq!(whole("quarterly rep"), r#""quarterly" AND "rep""#);
        assert_eq!(whole("rep"), r#""rep""#);
        assert_eq!(whole("rep*"), r#""rep*""#);
        assert_eq!(whole(r#"say "two words""#), r#""say" AND "two words""#);
        assert_eq!(
            whole("from:anna subject:Lease"),
            r#"sender : "anna" AND subject : "Lease""#
        );
        let filters = parse_whole("has:attachment is:unread is:favourite").expect("is taken");
        assert!(filters.has_attachment && filters.unread && filters.favourite);
        assert!(parse_whole("!!!").expect("is taken").matches_nothing);
        assert_eq!(parse_whole(""), Some(Search::default()));
    }

    #[test]
    fn for_an_agent_nothing_is_dropped_without_saying_so() {
        let words = |n: usize| "w ".repeat(n);
        assert!(parse_whole(&words(MAX_TERMS)).is_some());
        assert!(parse_whole(&words(MAX_TERMS + 1)).is_none());
        // The words of a phrase count, and so do those behind an operator.
        assert!(parse_whole(&format!("\"{}\"", words(MAX_TERMS))).is_some());
        assert!(parse_whole(&format!("\"{}\"", words(MAX_TERMS + 1))).is_none());
        assert!(parse_whole(&format!("{}from:anna", words(MAX_TERMS))).is_none());
        // Operators that are no words do not.
        let operators = format!("{}has:attachment is:unread from: !!!", words(MAX_TERMS));
        assert!(parse_whole(&operators).is_some());
        assert!(parse_whole(&"x".repeat(MAX_TERM_CHARS)).is_some());
        assert!(parse_whole(&"x".repeat(MAX_TERM_CHARS + 1)).is_none());
    }

    #[test]
    fn for_an_agent_a_query_has_at_most_4096_characters() {
        // Signs are no words, so only the length of the whole stops them.
        let signs = |characters: usize| format!("lease {}", "¡".repeat(characters - 6));
        assert_eq!(signs(MAX_AGENT_QUERY_CHARS).chars().count(), 4_096);
        assert!(parse_whole(&signs(MAX_AGENT_QUERY_CHARS)).is_some());
        assert!(parse_whole(&signs(MAX_AGENT_QUERY_CHARS + 1)).is_none());
        assert!(parse_whole(&"!!! ".repeat(500_000)).is_none());
        assert!(parse_whole(&" ".repeat(MAX_AGENT_QUERY_CHARS + 1)).is_none());
    }

    #[test]
    fn long_input_is_bounded() {
        let expression = fts(&"word ".repeat(5_000));
        assert_eq!(expression.matches(" AND ").count(), MAX_TERMS - 1);
        assert!(fts(&"x".repeat(100_000)).len() < 200);
    }
}
