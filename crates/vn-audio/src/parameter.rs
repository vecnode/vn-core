//! Engine-owned parameter metadata.
//!
//! A processor describes its controls once, at compile time: a stable id, the name a page
//! should show, its unit and range, its default and, for a choice or a switch, the labels of
//! the values that are valid. A host can therefore draw a generic parameter surface and an
//! automation editor without duplicating each node's numbers. The descriptor is data; the
//! audio thread never reads it while rendering.

use crate::event::{NodeKey, ParameterId};

/// How a numeric control moves through its range.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParameterScale {
    /// Equal increments of the value.
    Linear,
    /// Equal increments of the value's logarithm; the useful range for frequency.
    Logarithmic,
}

/// Which control shape a parameter expects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParameterKind {
    /// A numeric value, edited with a slider or a number field.
    Number,
    /// One of [`ParameterDescriptor::choices`], edited with a dropdown.
    Choice,
    /// A binary setting, edited with a switch.
    Switch,
}

/// A formatting hint for a numeric parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParameterFormat {
    /// A plain number followed by its unit.
    Plain,
    /// A balance value: `-100` is hard left, `0` is centre and `+100` is hard right.
    Pan,
}

/// One labelled value of a choice or switch parameter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParameterChoice {
    /// The value an event carries for this choice.
    pub value: f64,
    /// The text a page shows for it.
    pub label: &'static str,
}

/// One parameter as the engine declares it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParameterDescriptor {
    /// The node-local event id of the parameter.
    pub id: ParameterId,
    /// The human-readable name a page shows.
    pub name: &'static str,
    /// The display unit, or an empty string when the value has none.
    pub unit: &'static str,
    /// The value a new node starts with.
    pub default: f64,
    /// The lowest value the editor should offer.
    pub min: f64,
    /// The highest value the editor should offer.
    pub max: f64,
    /// The control shape.
    pub kind: ParameterKind,
    /// How a numeric control maps its range to a slider.
    pub scale: ParameterScale,
    /// How many digits a numeric display shows after the decimal point.
    pub precision: u8,
    /// A formatting hint for the page.
    pub format: ParameterFormat,
    /// The labelled values of a choice or switch; empty for a number.
    pub choices: &'static [ParameterChoice],
}

impl ParameterDescriptor {
    /// The label of `value` when this is a choice or switch and the value maps to one of its
    /// choices. Fractions are compared after rounding to the nearest choice.
    #[must_use]
    pub fn choice_label(&self, value: f64) -> Option<&'static str> {
        if !value.is_finite() {
            return None;
        }
        let rounded = value.round();
        self.choices
            .iter()
            .find(|choice| choice.value == rounded)
            .map(|choice| choice.label)
    }
}

/// One parameter address and its descriptor in a built graph.
///
/// The engine keeps these sorted by stable node key and parameter. A control adapter uses the
/// list to build its target table; a host uses it to enumerate the parameter surface without
/// depending on the graph's insertion order.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParameterInfo {
    /// The stable key of the node that owns the parameter.
    pub node: NodeKey,
    /// The parameter's metadata, including its node-local id.
    pub descriptor: ParameterDescriptor,
}

impl ParameterInfo {
    /// The node-local parameter id.
    #[must_use]
    pub const fn parameter(self) -> ParameterId {
        self.descriptor.id
    }
}
