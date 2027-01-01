//! Which characters a person cannot see. Every text is read without them, by
//! the rules that recognise details too, so a change here can change what
//! they find: see `RECOGNISERS`.

/// A text without the characters a person cannot see, and with every line
/// ending as a line feed. Unseen characters can hide instructions from the
/// user, who would not find them in the preview, or split an address or a
/// number so that it is not recognised. Joiners and selectors stay only where
/// a script or an emoji needs them.
///
/// It is the first step of `for_agent`, and of every request. A text that an
/// agent wrote is compared with it, so that a draft holds nothing the person
/// would not find when reading it.
pub fn visible(text: &str) -> String {
    let text = text.replace("\r\n", "\n");
    let mut result = String::with_capacity(text.len());
    let mut characters = text.chars().peekable();
    while let Some(c) = characters.next() {
        let last = result.chars().next_back();
        let next = characters.peek().copied();
        match c {
            '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}' => result.push('\n'),
            '\n' | '\t' => result.push(c),
            '\u{200c}' | '\u{200d}' => {
                if last.is_some_and(joins) && next.is_some_and(|c| joins(c) && !selector(c)) {
                    result.push(c);
                }
            }
            // A selector chooses how the character before it is drawn. After
            // a letter or digit of ASCII, a space, a dash or a quotation mark
            // it changes nothing, except in a key cap such as "4" in a box.
            '\u{fe00}'..='\u{fe0f}' => {
                let key_cap = next == Some('\u{20e3}')
                    && last.is_some_and(|c| c.is_ascii_digit() || c == '#' || c == '*');
                if key_cap || last.is_some_and(|c| !selector(c) && joins(c)) {
                    result.push(c);
                }
            }
            '\u{ad}'
            | '\u{34f}'
            | '\u{61c}'
            | '\u{115f}'
            | '\u{1160}'
            | '\u{17b4}'
            | '\u{17b5}'
            | '\u{180b}'..='\u{180f}'
            | '\u{200b}'
            | '\u{200e}'
            | '\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{3164}'
            | '\u{feff}'
            | '\u{ffa0}'
            | '\u{fff9}'..='\u{fffb}'
            | '\u{1bca0}'..='\u{1bca3}'
            | '\u{1d173}'..='\u{1d17a}'
            | '\u{e0000}'..='\u{e0fff}' => {}
            c if c.is_control() => {}
            c => result.push(c),
        }
    }
    result
}

fn selector(c: char) -> bool {
    matches!(c, '\u{fe00}'..='\u{fe0f}')
}

/// A letter, a digit, a mark on one or an emoji outside ASCII: what a joiner
/// can join and a selector can change. Spaces, dashes and quotation marks are
/// none of these, so nothing unseen stays between a name and its value.
fn joins(c: char) -> bool {
    !c.is_ascii() && (c.is_alphanumeric() || mark(c) || emoji(c) || selector(c))
}

/// Accents and vowel points, and the blocks of the scripts of South and
/// South-East Asia, whose signs that end a syllable take a joiner.
fn mark(c: char) -> bool {
    matches!(c,
        '\u{300}'..='\u{36f}'
        | '\u{483}'..='\u{489}'
        | '\u{591}'..='\u{5c7}'
        | '\u{610}'..='\u{61a}'
        | '\u{64b}'..='\u{65f}'
        | '\u{670}'
        | '\u{6d6}'..='\u{6ed}'
        | '\u{730}'..='\u{74a}'
        | '\u{7a6}'..='\u{7b0}'
        | '\u{7eb}'..='\u{7f3}'
        | '\u{816}'..='\u{82d}'
        | '\u{859}'..='\u{85b}'
        | '\u{898}'..='\u{109f}'
        | '\u{1700}'..='\u{17b3}'
        | '\u{17b6}'..='\u{17d3}'
        | '\u{1a00}'..='\u{1cff}'
        | '\u{1dc0}'..='\u{1dff}'
        | '\u{20d0}'..='\u{20ff}'
        | '\u{a800}'..='\u{aaff}'
        | '\u{abc0}'..='\u{abff}'
        | '\u{fe20}'..='\u{fe2f}'
        | '\u{10a00}'..='\u{10a5f}'
        | '\u{11000}'..='\u{11fff}')
}

/// The signs that are emoji or become one with a selector, by their blocks:
/// arrows, mathematical and technical signs, shapes, dingbats and pictures.
fn emoji(c: char) -> bool {
    matches!(c,
        '\u{a9}'
        | '\u{ae}'
        | '\u{203c}'
        | '\u{2049}'
        | '\u{2122}'
        | '\u{2190}'..='\u{23ff}'
        | '\u{2460}'..='\u{27bf}'
        | '\u{2900}'..='\u{297f}'
        | '\u{2b00}'..='\u{2bff}'
        | '\u{3030}'
        | '\u{303d}'
        | '\u{3297}'
        | '\u{3299}'
        | '\u{1f000}'..='\u{1faff}')
}
