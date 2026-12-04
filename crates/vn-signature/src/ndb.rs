//! The `.ndb` line: `Name:Target:Offset:Hex[:MinSize[:MaxSize]]`.
//!
//! One line is one signature, and the parser's job is to refuse everything that is not exactly
//! that — with the reason and the line number. A body signature can be malformed in a dozen
//! ways, and the honest response to each is a refusal that names it, never a guess at what the
//! author meant. A rule that silently matches nothing is worse than one that is refused,
//! because it looks like coverage.
//!
//! The format is documented by ClamAV and implemented here clean-room: no ClamAV code is
//! linked, which is what lets this crate read the format the ecosystem writes without
//! inheriting its licence.

use std::fmt;

use vn_core::Problems;

use crate::pattern::{Limits, Pattern, PatternError};

/// The longest name a signature may carry.
pub const MAX_NAME: usize = 128;

/// What kind of file a signature applies to.
///
/// The numbers are the format's own, and the names are what a person reads. An unknown number
/// is a refusal rather than a wildcard: a signature aimed at a format this build does not know
/// would match nothing, and pretending otherwise is the failure the parser exists to prevent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// Any file.
    Any,
    /// A Windows executable.
    Pe,
    /// An OLE2 compound document.
    Ole,
    /// HTML.
    Html,
    /// A mail message.
    Mail,
    /// A graphic.
    Graphics,
    /// An ELF binary.
    Elf,
    /// Plain text.
    Text,
    /// A Mach-O binary.
    MachO,
}

impl Target {
    /// The target for a number, or `None` when the format does not define it.
    #[must_use]
    pub fn from_number(value: u8) -> Option<Self> {
        Some(match value {
            0 => Self::Any,
            1 => Self::Pe,
            2 => Self::Ole,
            3 => Self::Html,
            4 => Self::Mail,
            5 => Self::Graphics,
            6 => Self::Elf,
            7 => Self::Text,
            8 => Self::MachO,
            _ => return None,
        })
    }
}

/// One parsed body signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signature {
    /// The name the database gave it.
    pub name: String,
    /// The format it applies to.
    pub target: Target,
    /// A fixed offset the pattern starts at, or `None` for "anywhere".
    pub offset: Option<u32>,
    /// The smallest file the signature may fire on.
    pub min_file_size: Option<u32>,
    /// The largest file the signature may fire on.
    pub max_file_size: Option<u32>,
    /// The compiled pattern.
    pub pattern: Pattern,
}

/// Why a line could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignatureError {
    /// The line does not have four to six fields.
    FieldCount {
        /// How many fields it has.
        found: usize,
    },
    /// The name is empty.
    EmptyName,
    /// The name is longer than [`MAX_NAME`].
    NameTooLong,
    /// The name holds a control character, so it cannot be shown.
    NameHasControl,
    /// The target is not a number the format defines.
    InvalidTarget,
    /// The offset is neither `*` nor a number.
    InvalidOffset,
    /// A size field is not a number.
    InvalidSize,
    /// The hex pattern did not compile.
    Pattern(PatternError),
}

impl fmt::Display for SignatureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FieldCount { found } => {
                write!(f, "a signature needs 4 to 6 fields, this line has {found}")
            }
            Self::EmptyName => f.write_str("the signature has no name"),
            Self::NameTooLong => write!(f, "the name is longer than {MAX_NAME} characters"),
            Self::NameHasControl => f.write_str("the name holds a control character"),
            Self::InvalidTarget => f.write_str("the target is not a number the format defines"),
            Self::InvalidOffset => f.write_str("the offset is neither `*` nor a number"),
            Self::InvalidSize => f.write_str("a size field is not a number"),
            Self::Pattern(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for SignatureError {}

/// Parse one line.
///
/// The name may not hold a colon, which is one of the dozen ways a database can be malformed and
/// the reason the field count is checked rather than guessed: a colon in the name makes the
/// target the rest of the name, and the line is refused at the target.
pub fn parse_line(line: &str, limits: &Limits) -> Result<Signature, SignatureError> {
    let mut fields = line.split(':');
    let name = fields.next().unwrap_or_default();
    let target = fields.next().ok_or(SignatureError::FieldCount { found: 1 })?;
    let offset = fields.next().ok_or(SignatureError::FieldCount { found: 2 })?;
    let hex = fields.next().ok_or(SignatureError::FieldCount { found: 3 })?;
    let min_size = fields.next();
    let max_size = fields.next();
    if fields.next().is_some() {
        return Err(SignatureError::FieldCount { found: 7 });
    }

    if name.is_empty() {
        return Err(SignatureError::EmptyName);
    }
    if name.chars().count() > MAX_NAME {
        return Err(SignatureError::NameTooLong);
    }
    if name.chars().any(char::is_control) {
        return Err(SignatureError::NameHasControl);
    }

    let target = target
        .trim()
        .parse::<u8>()
        .ok()
        .and_then(Target::from_number)
        .ok_or(SignatureError::InvalidTarget)?;

    let offset = match offset.trim() {
        "*" => None,
        number => Some(number.parse::<u32>().map_err(|_| SignatureError::InvalidOffset)?),
    };

    let pattern = Pattern::compile(hex, limits).map_err(SignatureError::Pattern)?;

    Ok(Signature {
        name: name.to_owned(),
        target,
        offset,
        min_file_size: size(min_size)?,
        max_file_size: size(max_size)?,
        pattern,
    })
}

/// An optional size field.
fn size(field: Option<&str>) -> Result<Option<u32>, SignatureError> {
    match field.map(str::trim) {
        None | Some("") => Ok(None),
        Some(text) => text
            .parse::<u32>()
            .map(Some)
            .map_err(|_| SignatureError::InvalidSize),
    }
}

/// Parse a whole database, reporting each unreadable line instead of refusing the file.
///
/// A database with one malformed line is still nine hundred usable signatures, and a scanner
/// that refuses the file because of the one is a scanner that stops working the day somebody
/// ships a typo. Every refusal is a problem the caller can show.
#[must_use]
pub fn parse_library(text: &str, limits: &Limits, problems: &mut Problems) -> Vec<Signature> {
    let mut signatures = Vec::new();
    for (number, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        match parse_line(line, limits) {
            Ok(signature) => signatures.push(signature),
            Err(error) => {
                let line_number = number + 1;
                problems.push("signature line", format!("line {line_number}: {error}"));
            }
        }
    }
    signatures
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limits() -> Limits {
        Limits::default()
    }

    #[test]
    fn a_complete_line_is_read() {
        let signature = parse_line("Eicar-Test:0:*:58354f2150254041505b", &limits()).expect("a line");
        assert_eq!(signature.name, "Eicar-Test");
        assert_eq!(signature.target, Target::Any);
        assert_eq!(signature.offset, None);
        assert_eq!(signature.min_file_size, None);
        assert_eq!(signature.max_file_size, None);
        assert_eq!(signature.pattern.anchor()[..4], [0x58, 0x35, 0x4f, 0x21]);
    }

    #[test]
    fn every_field_takes_its_place() {
        let signature = parse_line("MZ-PE:1:0:4d5a:1024:1048576", &limits()).expect("a line");
        assert_eq!(signature.name, "MZ-PE");
        assert_eq!(signature.target, Target::Pe);
        assert_eq!(signature.offset, Some(0));
        assert_eq!(signature.min_file_size, Some(1_024));
        assert_eq!(signature.max_file_size, Some(1_048_576));
    }

    #[test]
    fn an_empty_optional_field_is_absent() {
        let signature = parse_line("Name:6:*:7f454c46::", &limits()).expect("a line");
        assert_eq!(signature.target, Target::Elf);
        assert_eq!(signature.min_file_size, None);
        assert_eq!(signature.max_file_size, None);
    }

    #[test]
    fn every_target_number_is_named() {
        for (number, target) in [
            (0, Target::Any),
            (1, Target::Pe),
            (2, Target::Ole),
            (3, Target::Html),
            (4, Target::Mail),
            (5, Target::Graphics),
            (6, Target::Elf),
            (7, Target::Text),
            (8, Target::MachO),
        ] {
            assert_eq!(Target::from_number(number), Some(target));
        }
        assert_eq!(Target::from_number(9), None);
        assert_eq!(Target::from_number(255), None);
    }

    #[test]
    fn a_line_with_the_wrong_number_of_fields_is_refused() {
        assert_eq!(
            parse_line("Name:0:*", &limits()),
            Err(SignatureError::FieldCount { found: 3 })
        );
        assert_eq!(
            parse_line("Name:0:*:4d5a:1:2:3", &limits()),
            Err(SignatureError::FieldCount { found: 7 })
        );
    }

    #[test]
    fn a_name_is_checked() {
        assert_eq!(parse_line(":0:*:4d5a", &limits()), Err(SignatureError::EmptyName));
        let long = "n".repeat(MAX_NAME + 1);
        assert_eq!(
            parse_line(&format!("{long}:0:*:4d5a"), &limits()),
            Err(SignatureError::NameTooLong)
        );
        assert_eq!(
            parse_line("na\u{7}me:0:*:4d5a", &limits()),
            Err(SignatureError::NameHasControl)
        );
    }

    #[test]
    fn a_target_the_format_does_not_define_is_refused() {
        assert_eq!(
            parse_line("Name:9:*:4d5a", &limits()),
            Err(SignatureError::InvalidTarget)
        );
        assert_eq!(
            parse_line("Name:pe:*:4d5a", &limits()),
            Err(SignatureError::InvalidTarget)
        );
    }

    #[test]
    fn an_offset_is_a_number_or_a_star() {
        assert_eq!(
            parse_line("Name:0:here:4d5a", &limits()),
            Err(SignatureError::InvalidOffset)
        );
    }

    #[test]
    fn a_size_that_is_not_a_number_is_refused() {
        assert_eq!(
            parse_line("Name:0:*:4d5a:big", &limits()),
            Err(SignatureError::InvalidSize)
        );
    }

    #[test]
    fn a_bad_pattern_carries_its_own_reason() {
        let error = parse_line("Name:0:*:4d5", &limits()).expect_err("a refusal");
        assert_eq!(error, SignatureError::Pattern(PatternError::OddHex { at: 2 }));
        assert_eq!(error.to_string(), "the hex byte at 2 has an odd number of digits");
    }

    #[test]
    fn a_library_keeps_the_good_lines_and_reports_the_bad_one() {
        let text = "\
# a comment, and a blank line after it

Good-One:0:*:4d5a
Broken:0:*:4d5
Good-Two:6:*:7f454c46
";
        let mut problems = Problems::new(8);
        let signatures = parse_library(text, &limits(), &mut problems);
        assert_eq!(signatures.len(), 2);
        assert_eq!(signatures[0].name, "Good-One");
        assert_eq!(signatures[1].name, "Good-Two");
        assert_eq!(problems.len(), 1);
        assert!(problems.has("signature line"));
        assert!(
            problems.to_string().contains("line 4"),
            "{}",
            problems.to_string()
        );
    }

    #[test]
    fn an_empty_library_is_an_empty_list() {
        let mut problems = Problems::new(8);
        assert!(parse_library("", &limits(), &mut problems).is_empty());
        assert!(problems.is_empty());
    }
}
