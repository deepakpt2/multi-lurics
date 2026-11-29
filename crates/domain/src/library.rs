//! The Library: how a chapter's text is divided into verses, and who may change it.
//!
//! A chapter is edited as one piece of text. A line that starts with `[12]` (or `[3-4]` for verses printed
//! together) begins a verse; whatever comes before the first marker is the chapter's opening lines.

use crate::{DomainError, Principal, Role};
use serde::{Deserialize, Serialize};

/// Verse numbers above this are taken to be a mistake.
pub const MAX_VERSE: u32 = 100_000;
/// The most levels a work can have (for example testament, book, part, chapter).
pub const MAX_LEVELS: usize = 4;
/// The most names in other languages a work can have.
pub const MAX_NAMES: usize = 40;
/// What kind of long work it is.
pub const CATEGORIES: [&str; 7] = ["scripture", "epic", "purana", "hymns", "poetry", "commentary", "other"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Verse {
    pub from: u32,
    /// The same as `from`, except for verses printed together.
    pub to: u32,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Chapter {
    pub preamble: Option<String>,
    pub verses: Vec<Verse>,
}

/// What is wrong with a chapter's verses; the number is the verse it was found at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerseError {
    NoVerses,
    /// A number that is not above the one before it, or a range that runs backwards.
    Order(u32),
    Empty(u32),
    OutOfRange,
}

impl VerseError {
    pub fn code(self) -> &'static str {
        match self {
            Self::NoVerses => "no_verses",
            Self::Order(_) => "verse_order",
            Self::Empty(_) => "empty_verse",
            Self::OutOfRange => "verse_out_of_range",
        }
    }

    pub fn verse(self) -> Option<u32> {
        match self {
            Self::Order(n) | Self::Empty(n) => Some(n),
            Self::NoVerses | Self::OutOfRange => None,
        }
    }
}

impl From<VerseError> for DomainError {
    fn from(e: VerseError) -> Self {
        DomainError::invalid("body", e.code())
    }
}

fn digits(s: &str) -> Option<Result<u32, VerseError>> {
    let s = s.trim();
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(match s.parse::<u32>() {
        Ok(n) if (1..=MAX_VERSE).contains(&n) => Ok(n),
        _ => Err(VerseError::OutOfRange),
    })
}

/// `[12] rest` or `[3-4] rest` at the start of a line. Anything else in brackets is ordinary text.
#[allow(clippy::type_complexity)]
fn marker(line: &str) -> Option<Result<(u32, u32, &str), VerseError>> {
    let (inside, rest) = line.trim_start().strip_prefix('[')?.split_once(']')?;
    let (a, b) = match inside.split_once(['-', '–']) {
        Some((a, b)) => (digits(a)?, digits(b)?),
        None => (digits(inside)?, digits(inside)?),
    };
    Some(a.and_then(|a| b.map(|b| (a, b, rest.trim_start()))))
}

/// Blank lines around a block are layout, not text.
fn trimmed(lines: &[&str]) -> String {
    let start = lines.iter().position(|l| !l.trim().is_empty());
    let end = lines.iter().rposition(|l| !l.trim().is_empty());
    match (start, end) {
        (Some(a), Some(b)) => lines[a..=b].iter().map(|l| l.trim_end()).collect::<Vec<_>>().join("\n"),
        _ => String::new(),
    }
}

/// The verses of a chapter's text (line endings already normalised to `\n`).
pub fn parse(body: &str) -> Result<Chapter, VerseError> {
    let mut chapter = Chapter::default();
    let mut open: Option<(u32, u32)> = None;
    let mut lines: Vec<&str> = Vec::new();
    let mut close = |open: Option<(u32, u32)>, lines: &mut Vec<&str>| {
        let text = trimmed(lines);
        lines.clear();
        match open {
            None => chapter.preamble = (!text.is_empty()).then_some(text),
            Some((from, _)) if text.is_empty() => return Err(VerseError::Empty(from)),
            Some((from, to)) => chapter.verses.push(Verse { from, to, text }),
        }
        Ok(())
    };
    let mut last = 0;
    for line in body.split('\n') {
        match marker(line) {
            Some(m) => {
                let (from, to, rest) = m?;
                close(open, &mut lines)?;
                if from <= last || to < from {
                    return Err(VerseError::Order(from));
                }
                last = to;
                open = Some((from, to));
                if !rest.is_empty() {
                    lines.push(rest);
                }
            }
            None => lines.push(line),
        }
    }
    close(open, &mut lines)?;
    if chapter.verses.is_empty() {
        return Err(VerseError::NoVerses);
    }
    Ok(chapter)
}

/// The text of a chapter from its parts, as an import writes it. A part that would itself read as a verse
/// marker is refused, because it would silently split the chapter differently.
pub fn compose(c: &Chapter) -> Result<String, VerseError> {
    let marked = |s: &str| s.split('\n').any(|l| marker(l).is_some());
    let mut out = Vec::with_capacity(c.verses.len() + 1);
    if let Some(p) = c.preamble.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
        if marked(p) {
            return Err(VerseError::NoVerses);
        }
        out.push(p.to_owned());
    }
    for v in &c.verses {
        let text = v.text.trim();
        if text.is_empty() {
            return Err(VerseError::Empty(v.from));
        }
        if marked(text) {
            return Err(VerseError::Order(v.from));
        }
        let number = if v.to == v.from {
            v.from.to_string()
        } else {
            format!("{}-{}", v.from, v.to)
        };
        out.push(format!("[{number}]\n{text}"));
    }
    let body = out.join("\n\n");
    // The same rules as typed text: numbers rise and stay in range.
    parse(&body)?;
    Ok(body)
}

/// `"12"` or `"3-4"`, as a spreadsheet gives a verse number.
pub fn verse_number(raw: &str) -> Option<(u32, u32)> {
    let raw = raw.trim();
    match marker(&format!("[{raw}]")) {
        Some(Ok((from, to, ""))) if to >= from => Some((from, to)),
        _ => None,
    }
}

/// Who may send chapter text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Submitters {
    Moderators,
    /// Every signed-in member.
    Members,
}

/// Loaded from the `settings` table, never hardcoded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Policy {
    pub submit: Submitters,
    /// Role names (`moderator`, `admin`) whose holders publish without review.
    pub auto_publish_roles: Vec<String>,
}

impl Policy {
    pub fn may_submit(&self, p: &Principal) -> bool {
        self.submit == Submitters::Members || p.has_role(Role::Moderator)
    }

    pub fn auto_publishes(&self, p: &Principal) -> bool {
        self.auto_publish_roles.iter().any(|r| match r.as_str() {
            "moderator" => p.has_role(Role::Moderator),
            "admin" => p.has_role(Role::Admin),
            _ => false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn verse(from: u32, to: u32, text: &str) -> Verse {
        Verse {
            from,
            to,
            text: text.into(),
        }
    }

    #[test]
    fn markers_divide_the_text_and_blank_lines_around_a_verse_are_dropped() {
        let c = parse("अथ प्रथमोऽध्यायः\n\n[1]\nधृतराष्ट्र उवाच\nधर्मक्षेत्रे\n\n[2] सञ्जय उवाच\n\n  [3-4]\nthree and four\n")
            .unwrap();
        assert_eq!(c.preamble.as_deref(), Some("अथ प्रथमोऽध्यायः"));
        assert_eq!(
            c.verses,
            vec![
                verse(1, 1, "धृतराष्ट्र उवाच\nधर्मक्षेत्रे"),
                verse(2, 2, "सञ्जय उवाच"),
                verse(3, 4, "three and four")
            ]
        );
    }

    #[test]
    fn other_brackets_are_text() {
        let c = parse("[1]\n[refrain] sung twice\n[see 2]\n[1a] no").unwrap();
        assert_eq!(c.verses, vec![verse(1, 1, "[refrain] sung twice\n[see 2]\n[1a] no")]);
        assert_eq!(c.preamble, None);
    }

    #[test]
    fn numbers_must_rise_and_every_verse_needs_text() {
        assert_eq!(parse("no markers here"), Err(VerseError::NoVerses));
        assert_eq!(parse("[2]\nb\n[1]\na"), Err(VerseError::Order(1)));
        assert_eq!(parse("[1-3]\na\n[3]\nb"), Err(VerseError::Order(3)));
        assert_eq!(parse("[4-2]\na"), Err(VerseError::Order(4)));
        assert_eq!(parse("[1]\n\n[2]\nb"), Err(VerseError::Empty(1)));
        assert_eq!(parse("[1]\na\n[2]"), Err(VerseError::Empty(2)));
        assert_eq!(parse("[0]\na"), Err(VerseError::OutOfRange));
        assert_eq!(parse("[99999999999]\na"), Err(VerseError::OutOfRange));
        // Gaps are allowed: some editions leave verses out.
        assert!(parse("[1]\na\n[5]\nb").is_ok());
    }

    #[test]
    fn composing_gives_text_that_parses_back() {
        let c = Chapter {
            preamble: Some("Opening".into()),
            verses: vec![verse(1, 1, "a\nb"), verse(2, 3, "c")],
        };
        let body = compose(&c).unwrap();
        assert_eq!(body, "Opening\n\n[1]\na\nb\n\n[2-3]\nc");
        assert_eq!(parse(&body).unwrap(), c);
        let sneaky = Chapter {
            preamble: None,
            verses: vec![verse(1, 1, "a\n[2] b")],
        };
        assert_eq!(compose(&sneaky), Err(VerseError::Order(1)));
        assert_eq!(
            compose(&Chapter {
                preamble: None,
                verses: vec![verse(1, 1, " ")]
            }),
            Err(VerseError::Empty(1))
        );
    }

    #[test]
    fn spreadsheet_verse_numbers() {
        assert_eq!(verse_number(" 12 "), Some((12, 12)));
        assert_eq!(verse_number("3-4"), Some((3, 4)));
        for bad in ["", "0", "a", "4-3", "1.2", "1] x"] {
            assert_eq!(verse_number(bad), None, "{bad}");
        }
    }

    #[test]
    fn policy_says_who_may_send_text_and_who_skips_review() {
        let who = |roles: Vec<Role>| Principal {
            user_id: uuid::Uuid::nil(),
            session_id: uuid::Uuid::nil(),
            roles,
            must_change_password: false,
        };
        let mut policy = Policy {
            submit: Submitters::Moderators,
            auto_publish_roles: vec!["moderator".into()],
        };
        assert!(!policy.may_submit(&who(vec![])));
        assert!(policy.may_submit(&who(vec![Role::Moderator])));
        policy.submit = Submitters::Members;
        assert!(policy.may_submit(&who(vec![])));
        assert!(!policy.auto_publishes(&who(vec![])));
        assert!(policy.auto_publishes(&who(vec![Role::Moderator])));
    }
}
