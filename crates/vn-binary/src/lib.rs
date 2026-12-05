//! The shape of an executable, read from its own header.
//!
//! A hash says "this is a file we know". A header says what the file *is*: which container it
//! uses, how many sections it declares, whether any of them are both writable and executable,
//! how much of it is high-entropy data, what it imports, and whether something was appended
//! after the last section. Those are the facts a packer, a dropper and an ordinary installer
//! differ in — and each one is checkable by a person with a hex editor, which is the standard
//! this crate holds itself to.
//!
//! Nothing here decides anything. Every number it reports is a count of something in the file
//! rather than an opinion about it.
//!
//! The parsing itself is `object`, the maintained Rust reader for the three container formats.
//! This crate is the bounded *summary* of what that reader found: a fixed set of counts, a cap
//! on how many sections and imports it will report, and an entropy figure computed over the
//! section bytes the reader hands back — never over the whole file, and never over more than
//! [`Limits::max_entropy_bytes`] of one section.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

use std::fmt;

use object::Object as _;
use object::ObjectSection as _;

/// How much of a file this crate will describe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// The most sections to keep, in file order.
    pub max_sections: usize,
    /// The most imports to count.
    pub max_imports: usize,
    /// The longest section name to keep, in characters.
    pub max_name: usize,
    /// The most bytes of one section to read for the entropy figure.
    pub max_entropy_bytes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_sections: 512,
            max_imports: 4_096,
            max_name: 64,
            max_entropy_bytes: 1 << 20,
        }
    }
}

/// The container format, as the header spells it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// A Windows portable executable.
    Pe,
    /// A COFF object.
    Coff,
    /// A Unix ELF image.
    Elf,
    /// A Mach-O image.
    MachO,
    /// A WebAssembly module.
    Wasm,
    /// Something the reader recognised but this crate does not name.
    Other,
}

impl fmt::Display for Format {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Pe => "pe",
            Self::Coff => "coff",
            Self::Elf => "elf",
            Self::MachO => "macho",
            Self::Wasm => "wasm",
            Self::Other => "other",
        })
    }
}

/// One section of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    /// The name, truncated to [`Limits::max_name`] characters.
    pub name: String,
    /// The size the section declares, in bytes.
    pub size: u64,
    /// Whether the section is writable.
    pub writable: bool,
    /// Whether the section is executable.
    pub executable: bool,
}

/// The facts a person can check against the file with a hex editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Structure {
    /// The container format.
    pub format: Format,
    /// The architecture, as the header spells it.
    pub machine: String,
    /// 32 or 64, as the header declares.
    pub bits: u8,
    /// The entry point, when the header names one.
    pub entry: Option<u64>,
    /// The sections, in file order, up to [`Limits::max_sections`].
    pub sections: Vec<Section>,
    /// How many kept sections are both writable and executable.
    pub writable_executable: usize,
    /// How many imported symbols the file names, up to [`Limits::max_imports`].
    pub imports: usize,
    /// The import names, in the order the header lists them.
    ///
    /// Kept because two files of one family list the same imports in the same order even when
    /// their bytes differ, which is what [`import_hash`] turns into a value. Bounded by
    /// [`Limits::max_imports`] and each name by [`Limits::max_name`].
    pub import_names: Vec<String>,
    /// The highest Shannon entropy of any kept section, in hundredths of a bit per byte.
    ///
    /// 800 is 8.0, the ceiling; a section near it is compressed or encrypted data inside an
    /// executable, which is a fact about bytes and not about intent.
    pub max_entropy_x100: u16,
    /// Bytes after the last section, which no header describes.
    pub appended_bytes: Option<u64>,
    /// Whether the section list was cut short by the limits.
    pub truncated: bool,
}

/// Why a file could not be described.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryError {
    /// The bytes are not a container this reader knows.
    NotAnExecutable,
}

impl fmt::Display for BinaryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the bytes are not an executable this reader knows")
    }
}

impl std::error::Error for BinaryError {}

/// Describe an executable from its bytes.
///
/// `Err(BinaryError::NotAnExecutable)` means the header is not one the reader knows; a container
/// it knows but cannot fully walk is still described, with the sections it could read. The
/// function never panics on hostile input: every offset comes from the reader, and every count
/// is capped by the limits.
pub fn read(bytes: &[u8], limits: &Limits) -> Result<Structure, BinaryError> {
    let file = object::File::parse(bytes).map_err(|_| BinaryError::NotAnExecutable)?;

    let format = match file.format() {
        object::BinaryFormat::Pe => Format::Pe,
        object::BinaryFormat::Coff => Format::Coff,
        object::BinaryFormat::Elf => Format::Elf,
        object::BinaryFormat::MachO => Format::MachO,
        object::BinaryFormat::Wasm => Format::Wasm,
        _ => Format::Other,
    };

    let mut sections = Vec::new();
    let mut writable_executable = 0;
    let mut max_entropy_x100 = 0;
    let mut end_of_sections: Option<u64> = None;
    let mut truncated = false;

    for section in file.sections() {
        if sections.len() >= limits.max_sections {
            truncated = true;
            break;
        }
        let (executable, writable) = flags_of(&section);
        if executable && writable {
            writable_executable += 1;
        }
        if let Some((start, size)) = section.file_range() {
            let end = start.saturating_add(size);
            end_of_sections = Some(end_of_sections.map_or(end, |current: u64| current.max(end)));
        }
        if let Ok(data) = section.data() {
            let window = &data[..data.len().min(limits.max_entropy_bytes)];
            max_entropy_x100 = max_entropy_x100.max(entropy_x100(window));
        }
        sections.push(Section {
            name: short_name(section.name().unwrap_or_default(), limits.max_name),
            size: section.size(),
            writable,
            executable,
        });
    }

    let mut import_names = Vec::new();
    if let Ok(imports) = file.imports() {
        for import in imports.take(limits.max_imports) {
            let Ok(import) = import else {
                continue;
            };
            let name = match &import.name() {
                object::read::NameOrOrdinal::Name(name) => String::from_utf8_lossy(name).into_owned(),
                // An ordinal is a number, and naming it as one is what the header does.
                object::read::NameOrOrdinal::Ordinal(ordinal) => format!("#{ordinal}"),
            };
            import_names.push(short_name(&name, limits.max_name));
        }
    }
    let imports = import_names.len();

    let appended_bytes = end_of_sections
        .filter(|end| (*end as usize) < bytes.len())
        .map(|end| bytes.len() as u64 - end);

    Ok(Structure {
        format,
        machine: format!("{:?}", file.architecture()),
        bits: if file.is_64() { 64 } else { 32 },
        entry: Some(file.entry()).filter(|entry| *entry != 0),
        sections,
        writable_executable,
        imports,
        import_names,
        max_entropy_x100,
        appended_bytes,
        truncated,
    })
}

/// The import hash: a value two files of one family share even when their bytes differ.
///
/// SHA-256 over each import name, lowercased, in the order the header lists them, each followed
/// by a NUL so that `ab` + `c` and `a` + `bc` cannot collide. `None` when the file imports
/// nothing — an empty set is not a family.
///
/// This is a fact about the header, not a verdict: installers, packers and runtime shims all
/// import what their toolchain gave them, and a shared value says the two files were built the
/// same way, not that either is safe.
#[must_use]
pub fn import_hash(structure: &Structure) -> Option<String> {
    if structure.import_names.is_empty() {
        return None;
    }
    use sha2::Digest as _;
    let mut hasher = sha2::Sha256::new();
    for name in &structure.import_names {
        hasher.update(name.to_lowercase().as_bytes());
        hasher.update([0_u8]);
    }
    Some(vn_core::hex::encode(hasher.finalize().as_slice()))
}

/// Whether a section is executable and writable, per the container's own flags.
fn flags_of(section: &object::Section<'_, '_>) -> (bool, bool) {
    match section.flags() {
        object::SectionFlags::Coff { characteristics } => (
            characteristics.0 & object::pe::IMAGE_SCN_MEM_EXECUTE.0 != 0,
            characteristics.0 & object::pe::IMAGE_SCN_MEM_WRITE.0 != 0,
        ),
        object::SectionFlags::Elf { sh_flags, .. } => (
            sh_flags.0 & object::elf::SHF_EXECINSTR.0 != 0,
            sh_flags.0 & object::elf::SHF_WRITE.0 != 0,
        ),
        // A Mach-O section's flags describe its *kind*, not its protection: the protection
        // lives in the segment, so this crate reports a Mach-O section as executable when it
        // holds code and does not claim to know whether it is writable.
        _ => (section.kind() == object::SectionKind::Text, false),
    }
}

/// A section name, cut to a character budget.
fn short_name(name: &str, max: usize) -> String {
    if name.chars().count() <= max {
        return name.to_owned();
    }
    name.chars().take(max).collect()
}

/// Shannon entropy of a byte slice, in hundredths of a bit per byte.
///
/// 0 for empty or single-valued data, up to 800 when every byte value appears equally often.
/// The counts are a fixed 256-entry table, so this allocates nothing and is bounded by the
/// slice it is given.
#[must_use]
pub fn entropy_x100(data: &[u8]) -> u16 {
    if data.len() < 2 {
        return 0;
    }
    let mut counts = [0_u32; 256];
    for byte in data {
        counts[*byte as usize] += 1;
    }
    let total = data.len() as f64;
    let mut entropy = 0.0_f64;
    for count in counts {
        if count > 0 {
            let share = f64::from(count) / total;
            entropy -= share * share.log2();
        }
    }
    (entropy * 100.0).round().clamp(0.0, 800.0) as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A minimal 64-bit ELF image, built by hand so the test owns every byte.
    ///
    /// Header (64 bytes) → null section, `.text`, `.shstrtab` (3 × 64) → the names → four bytes
    /// of code, and an optional tail that no header describes. The string table is not optional:
    /// a reader refuses an ELF whose `e_shstrndx` is missing, which is a fact worth encoding in
    /// a fixture rather than discovering in production.
    fn elf(section_flags: u64, tail: usize) -> Vec<u8> {
        const NAMES_AT: usize = 256;
        const CODE_AT: usize = NAMES_AT + 7;
        let mut image = vec![0_u8; CODE_AT + 4 + tail];
        image[0..4].copy_from_slice(b"\x7fELF");
        image[4] = 2; // 64-bit
        image[5] = 1; // little endian
        image[6] = 1; // version
        // e_type = ET_EXEC, e_machine = EM_X86_64, e_version = 1
        image[16..18].copy_from_slice(&2_u16.to_le_bytes());
        image[18..20].copy_from_slice(&0x3e_u16.to_le_bytes());
        image[20..24].copy_from_slice(&1_u32.to_le_bytes());
        // e_entry
        image[24..32].copy_from_slice(&0x40_10_00_u64.to_le_bytes());
        // e_shoff = 64, e_ehsize = 64, e_shentsize = 64, e_shnum = 3, e_shstrndx = 2
        image[40..48].copy_from_slice(&64_u64.to_le_bytes());
        image[52..54].copy_from_slice(&64_u16.to_le_bytes());
        image[58..60].copy_from_slice(&64_u16.to_le_bytes());
        image[60..62].copy_from_slice(&3_u16.to_le_bytes());
        image[62..64].copy_from_slice(&2_u16.to_le_bytes());
        // Section 1, `.text`, header at 64 + 64.
        let text = 128;
        image[text..text + 4].copy_from_slice(&1_u32.to_le_bytes()); // sh_name = ".text"
        image[text + 4..text + 8].copy_from_slice(&1_u32.to_le_bytes()); // sh_type = PROGBITS
        image[text + 8..text + 16].copy_from_slice(&section_flags.to_le_bytes());
        image[text + 24..text + 32].copy_from_slice(&(CODE_AT as u64).to_le_bytes());
        image[text + 32..text + 40].copy_from_slice(&4_u64.to_le_bytes());
        // Section 2, `.shstrtab`, header at 64 + 128.
        let names = 192;
        image[names + 4..names + 8].copy_from_slice(&3_u32.to_le_bytes()); // sh_type = STRTAB
        image[names + 24..names + 32].copy_from_slice(&(NAMES_AT as u64).to_le_bytes());
        image[names + 32..names + 40].copy_from_slice(&7_u64.to_le_bytes());
        // The names, and four bytes of code.
        image[NAMES_AT..NAMES_AT + 7].copy_from_slice(b"\0.text\0");
        image[CODE_AT..CODE_AT + 4].copy_from_slice(&[0x90, 0x90, 0xc3, 0x00]);
        image
    }

    const SHF_WRITE: u64 = 0x1;
    const SHF_ALLOC: u64 = 0x2;
    const SHF_EXECINSTR: u64 = 0x4;

    #[test]
    fn an_elf_image_is_described_from_its_header() {
        let image = elf(SHF_ALLOC | SHF_EXECINSTR, 0);
        let structure = read(&image, &Limits::default()).expect("an executable");
        assert_eq!(structure.format, Format::Elf);
        assert_eq!(structure.machine, "X86_64");
        assert_eq!(structure.bits, 64);
        assert_eq!(structure.entry, Some(0x40_10_00));
        assert_eq!(structure.sections.len(), 2, ".text and .shstrtab");
        let text = &structure.sections[0];
        assert_eq!(text.name, ".text");
        assert_eq!(text.size, 4);
        assert!(text.executable);
        assert!(!text.writable);
        assert_eq!(structure.writable_executable, 0);
        assert_eq!(structure.appended_bytes, None);
    }

    #[test]
    fn a_writable_and_executable_section_is_counted() {
        let structure =
            read(&elf(SHF_ALLOC | SHF_WRITE | SHF_EXECINSTR, 0), &Limits::default()).expect("an executable");
        assert_eq!(structure.writable_executable, 1);
        assert!(structure.sections[0].writable);
    }

    #[test]
    fn bytes_after_the_last_section_are_reported() {
        let structure = read(&elf(SHF_ALLOC | SHF_EXECINSTR, 4), &Limits::default()).expect("an executable");
        assert_eq!(structure.appended_bytes, Some(4));
    }

    #[test]
    fn the_section_list_is_capped() {
        let limits = Limits {
            max_sections: 1,
            ..Limits::default()
        };
        let structure = read(&elf(SHF_ALLOC, 0), &limits).expect("an executable");
        assert_eq!(structure.sections.len(), 1);
        assert!(structure.truncated);
    }

    #[test]
    fn something_that_is_not_an_executable_is_refused() {
        for bytes in [&b""[..], b"hello, this is a text file", &[0xff; 128]] {
            assert_eq!(read(bytes, &Limits::default()), Err(BinaryError::NotAnExecutable));
        }
    }

    #[test]
    fn a_truncated_header_is_refused_rather_than_described() {
        let image = elf(SHF_ALLOC, 0);
        assert!(read(&image[..16], &Limits::default()).is_err());
    }

    #[test]
    fn entropy_is_zero_for_uniform_data_and_the_ceiling_for_every_value() {
        assert_eq!(entropy_x100(&[]), 0);
        assert_eq!(entropy_x100(&[7]), 0);
        assert_eq!(entropy_x100(&[0; 4_096]), 0);
        let all: Vec<u8> = (0..=255).collect();
        assert_eq!(entropy_x100(&all), 800);
        let repeated: Vec<u8> = (0..=255).cycle().take(4_096).collect();
        assert_eq!(entropy_x100(&repeated), 800);
    }

    #[test]
    fn a_compressed_section_reads_as_high_entropy() {
        let mut pseudorandom = vec![0_u8; 4_096];
        let mut state = 0x1234_5678_u32;
        for byte in &mut pseudorandom {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            *byte = (state >> 24) as u8;
        }
        assert!(entropy_x100(&pseudorandom) > 700);
    }

    #[test]
    fn a_long_section_name_is_cut_to_the_limit() {
        assert_eq!(short_name("short", 10), "short");
        assert_eq!(short_name("a-long-section-name", 6), "a-long");
        assert_eq!(short_name("ação", 3), "açã");
    }

    #[test]
    fn an_import_hash_is_a_stable_name_for_a_family() {
        let mut structure = read(&elf(SHF_ALLOC, 0), &Limits::default()).expect("an executable");
        structure.import_names = vec![String::from("KERNEL32.dll"), String::from("ExitProcess")];
        let hash = import_hash(&structure).expect("a hash");
        assert_eq!(hash.len(), 64, "a SHA-256 in lowercase hex");
        assert!(vn_core::hex::is_hex(&hash));
        assert_eq!(import_hash(&structure).as_deref(), Some(hash.as_str()));
    }

    #[test]
    fn the_import_hash_folds_case_and_respects_order() {
        let mut structure = read(&elf(SHF_ALLOC, 0), &Limits::default()).expect("an executable");
        structure.import_names = vec![String::from("KERNEL32.dll"), String::from("ExitProcess")];
        let first = import_hash(&structure).expect("a hash");

        structure.import_names = vec![String::from("kernel32.DLL"), String::from("exitprocess")];
        assert_eq!(import_hash(&structure).as_deref(), Some(first.as_str()));

        structure.import_names = vec![String::from("ExitProcess"), String::from("KERNEL32.dll")];
        assert_ne!(import_hash(&structure).as_deref(), Some(first.as_str()));
    }

    #[test]
    fn a_file_that_imports_nothing_has_no_import_hash() {
        let structure = read(&elf(SHF_ALLOC, 0), &Limits::default()).expect("an executable");
        assert_eq!(structure.imports, 0);
        assert_eq!(import_hash(&structure), None);
    }

    #[test]
    fn the_name_join_cannot_collide() {
        // `ab`+`c` and `a`+`bc` must not produce one hash: the NUL is load-bearing.
        let mut left = read(&elf(SHF_ALLOC, 0), &Limits::default()).expect("an executable");
        left.import_names = vec![String::from("ab"), String::from("c")];
        let mut right = read(&elf(SHF_ALLOC, 0), &Limits::default()).expect("an executable");
        right.import_names = vec![String::from("a"), String::from("bc")];
        assert_ne!(import_hash(&left), import_hash(&right));
    }
}
