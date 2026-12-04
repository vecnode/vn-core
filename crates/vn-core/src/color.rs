//! A colour as a value, and the one question a person asks of it: can I read that?
//!
//! The suite draws a tile from a brand colour and writes a label on it, so "is this text
//! readable on that background" is a decision the program has to make with arithmetic rather
//! than with an eye. Four applications answered it four times, in four `theme.rs` files, with
//! four thresholds — and a palette test in one application therefore proved nothing about the
//! same palette in another.
//!
//! This module is the arithmetic once: relative luminance, the WCAG contrast ratio, the ink
//! that wins, and a mix for a hover state. It is a `Copy` value of three bytes, so it belongs
//! in class F of the contract in `docs/UPSTREAM-CANDIDATES.md` §3: every function is
//! arithmetic, and the only formatting is a `Display` that writes into the caller's buffer.
//!
//! What it is **not** is a palette. An accent family, a near-black for ink and a surface
//! colour are a product's design decisions; this module answers *which of two extremes
//! contrasts more*, and the theme is free to substitute its own near-black once it has the
//! answer.

use std::fmt;

/// The sRGB threshold below which a channel is linear rather than gamma-encoded.
///
/// WCAG 2.1 states `0.03928`; the sRGB specification says `0.04045`. They differ for a
/// channel value of about 10/255, which moves a contrast ratio by less than a thousandth, and
/// WCAG is the document the assertion is made against — so this is WCAG's number.
const LINEAR_BELOW: f32 = 0.039_28;

/// An opaque sRGB colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgb {
    /// Red channel.
    pub r: u8,
    /// Green channel.
    pub g: u8,
    /// Blue channel.
    pub b: u8,
}

impl Rgb {
    /// Black, the darker end of the ink decision.
    pub const BLACK: Self = Self::new(0x00, 0x00, 0x00);

    /// White, the lighter end of the ink decision.
    pub const WHITE: Self = Self::new(0xff, 0xff, 0xff);

    /// A colour from its three channels.
    #[must_use]
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Parse `#rrggbb` or `#rgb`, with or without the leading `#`.
    ///
    /// The ASCII guard is load-bearing, not defensive style. The slices below are indexed by
    /// **byte**, and a `str` panics when an index falls inside a multi-byte character: `"€€"`
    /// is six bytes long, so it takes the six-digit branch and then slices at byte 2, inside
    /// the first `€`. The value comes from a catalogue file a person edits by hand, so that
    /// panic is reachable by typing. Rejecting non-ASCII first makes every later index a
    /// boundary by construction.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let trimmed = text.trim();
        let hex = trimmed.strip_prefix('#').unwrap_or(trimmed);
        if !hex.is_ascii() {
            return None;
        }
        let channel = |slice: &str| u8::from_str_radix(slice, 16).ok();
        match hex.len() {
            6 => Some(Self::new(
                channel(&hex[0..2])?,
                channel(&hex[2..4])?,
                channel(&hex[4..6])?,
            )),
            3 => {
                let expand = |slice: &str| u8::from_str_radix(slice, 16).ok().map(|digit| digit * 17);
                Some(Self::new(
                    expand(&hex[0..1])?,
                    expand(&hex[1..2])?,
                    expand(&hex[2..3])?,
                ))
            }
            _ => None,
        }
    }

    /// Relative luminance per WCAG 2.1 and ITU-R BT.709, in `0.0..=1.0`.
    #[must_use]
    pub fn luminance(self) -> f32 {
        fn linear(channel: u8) -> f32 {
            let value = f32::from(channel) / 255.0;
            if value <= LINEAR_BELOW {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * linear(self.r) + 0.7152 * linear(self.g) + 0.0722 * linear(self.b)
    }

    /// The contrast ratio with another colour, in `1.0..=21.0`.
    ///
    /// WCAG AA asks for 4.5 for body text and 3.0 for large text and for a boundary that
    /// carries meaning. The ratio is symmetric: it is a property of the pair, not of an order.
    #[must_use]
    pub fn contrast(self, other: Self) -> f32 {
        let (a, b) = (self.luminance(), other.luminance());
        let (lighter, darker) = if a > b { (a, b) } else { (b, a) };
        (lighter + 0.05) / (darker + 0.05)
    }

    /// Black or white, whichever is more readable on this colour.
    ///
    /// The answer is one of the two extremes on purpose. A theme that wants a softer ink —
    /// many dark themes use a near-black rather than `#000` — takes this decision and
    /// substitutes its own colour afterwards; what it must not do is make the decision itself,
    /// because then every theme makes it differently.
    #[must_use]
    pub fn ink(self) -> Self {
        if self.contrast(Self::BLACK) >= self.contrast(Self::WHITE) {
            Self::BLACK
        } else {
            Self::WHITE
        }
    }

    /// Blend towards `other`; `t` is clamped to `0.0..=1.0`.
    ///
    /// Blending happens in sRGB, which is what a hover state wants: the result looks like the
    /// two colours it came from. A perceptually uniform blend would be a different function
    /// with a different name, and no application in the suite has asked for one.
    #[must_use]
    pub fn mix(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let blend = |a: u8, b: u8| {
            let value = f32::from(a) + (f32::from(b) - f32::from(a)) * t;
            value.round().clamp(0.0, 255.0) as u8
        };
        Self::new(
            blend(self.r, other.r),
            blend(self.g, other.g),
            blend(self.b, other.b),
        )
    }
}

impl fmt::Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_spellings_a_catalogue_may_use() {
        assert_eq!(Rgb::parse("#3b82f6"), Some(Rgb::new(0x3b, 0x82, 0xf6)));
        assert_eq!(Rgb::parse("3b82f6"), Some(Rgb::new(0x3b, 0x82, 0xf6)));
        assert_eq!(Rgb::parse("#fff"), Some(Rgb::WHITE));
        assert_eq!(Rgb::parse(" #F00 "), Some(Rgb::new(0xff, 0x00, 0x00)));
    }

    #[test]
    fn refuses_anything_else() {
        for bad in ["", "#", "#12", "#12345", "#gggggg", "rebeccapurple"] {
            assert_eq!(Rgb::parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn multi_byte_input_is_rejected_rather_than_panicking() {
        // The regression the launcher carried: these are six and three *bytes* long, so they
        // took the six- and three-digit branches and then sliced mid-character. The value can
        // come from a catalogue file a person edits by hand.
        for hostile in [
            "€€",
            "€",
            "#€€",
            "日本語",
            "ffé",
            "#🎨",
            "\u{200B}\u{200B}\u{200B}",
        ] {
            assert_eq!(Rgb::parse(hostile), None, "{hostile:?}");
        }
    }

    #[test]
    fn round_trips_through_hex() {
        let colour = Rgb::new(0x12, 0xa5, 0x8a);
        assert_eq!(colour.to_string(), "#12a58a");
        assert_eq!(Rgb::parse(&colour.to_string()), Some(colour));
        assert_eq!(Rgb::WHITE.to_string(), "#ffffff");
    }

    #[test]
    fn luminance_is_ordered_as_expected() {
        assert!(Rgb::WHITE.luminance() > Rgb::new(0x80, 0x80, 0x80).luminance());
        assert!(Rgb::new(0x80, 0x80, 0x80).luminance() > Rgb::BLACK.luminance());
        assert_eq!(Rgb::BLACK.luminance(), 0.0);
        assert!((Rgb::WHITE.luminance() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn the_extremes_contrast_at_twenty_one() {
        let ratio = Rgb::BLACK.contrast(Rgb::WHITE);
        assert!((ratio - 21.0).abs() < 1e-4, "{ratio}");
        assert!((Rgb::new(0x12, 0x34, 0x56).contrast(Rgb::new(0x12, 0x34, 0x56)) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn contrast_is_symmetric() {
        let a = Rgb::new(0x0f, 0x76, 0x6e);
        let b = Rgb::new(0xec, 0xfd, 0xf5);
        assert!((a.contrast(b) - b.contrast(a)).abs() < 1e-6);
    }

    #[test]
    fn the_classic_minimum_grey_clears_aa_on_white() {
        // #767676 is the lightest grey that still clears 4.5:1 on white; it is the pair the
        // whole "readable text" question is calibrated against.
        let grey = Rgb::new(0x76, 0x76, 0x76);
        let ratio = grey.contrast(Rgb::WHITE);
        assert!(ratio >= 4.5, "{ratio}");
        assert!(ratio < 4.6, "{ratio}");
    }

    #[test]
    fn ink_is_readable_on_both_extremes() {
        assert_eq!(Rgb::new(0xf2, 0xa5, 0x16).ink(), Rgb::BLACK);
        assert_eq!(Rgb::new(0x0b, 0x0d, 0x10).ink(), Rgb::WHITE);
        assert_eq!(Rgb::BLACK.ink(), Rgb::WHITE);
        assert_eq!(Rgb::WHITE.ink(), Rgb::BLACK);
    }

    #[test]
    fn the_ink_chosen_is_the_one_with_more_contrast() {
        for colour in [
            Rgb::new(0x0f, 0x76, 0x6e),
            Rgb::new(0xc2, 0x41, 0x0c),
            Rgb::new(0x25, 0x63, 0xeb),
            Rgb::new(0x76, 0x76, 0x76),
        ] {
            let ink = colour.ink();
            let other = if ink == Rgb::BLACK { Rgb::WHITE } else { Rgb::BLACK };
            assert!(
                colour.contrast(ink) >= colour.contrast(other),
                "{colour} on {ink}"
            );
        }
    }

    #[test]
    fn mixing_reaches_both_ends_and_the_middle() {
        let a = Rgb::BLACK;
        let b = Rgb::WHITE;
        assert_eq!(a.mix(b, 0.0), a);
        assert_eq!(a.mix(b, 1.0), b);
        assert_eq!(a.mix(b, 0.5), Rgb::new(128, 128, 128));
        assert_eq!(a.mix(b, -1.0), a, "clamped below");
        assert_eq!(a.mix(b, 2.0), b, "clamped above");
    }

    #[test]
    fn a_hover_state_is_a_mix_of_the_brand_colour() {
        let base = Rgb::new(0x0f, 0x76, 0x6e);
        let hover = base.mix(Rgb::BLACK, 0.15);
        assert!(hover.luminance() < base.luminance());
        assert_eq!(base.mix(base, 0.4), base);
    }
}
