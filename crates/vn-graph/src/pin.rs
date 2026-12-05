//! A pin's type, side and label.
//!
//! The type is the wire contract: [`PinType::accepts`] is the one rule `Graph::connect`
//! applies, and it is deliberately small. A wire is the same type on both ends, or either end
//! is `Any`, or an `Int` output widens into a `Float` or `Number` input. There is no implicit
//! narrowing and no implicit text conversion: a graph that needs one writes a node for it.

use crate::ids::PinId;
use crate::value::Value;

pub use crate::ids::PinKind;

/// The logical type a pin carries.
///
/// `Any` is the wildcard on either end of a wire. `Number` is an input type that accepts an
/// `Int` or a `Float`; an output should name the concrete type it produces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PinType {
    /// Accepts any value.
    Any,
    /// A trigger with no payload.
    Bang,
    /// A boolean.
    Bool,
    /// A signed integer.
    Int,
    /// A floating-point number.
    Float,
    /// An integer or a float; an input type.
    Number,
    /// Text.
    Text,
    /// An ordered list of values.
    List,
}

impl PinType {
    /// Whether an input of this type accepts an output of `output`'s type.
    ///
    /// The rule is exact types, `Any` on either end, and the lossless widening of an `Int`
    /// into a `Float` or a `Number`. Everything else is refused, so a wire cannot silently
    /// turn text into a number.
    #[must_use]
    pub const fn accepts(self, output: Self) -> bool {
        matches!(
            (self, output),
            (Self::Any, _)
                | (_, Self::Any)
                | (Self::Bang, Self::Bang)
                | (Self::Bool, Self::Bool)
                | (Self::Int, Self::Int)
                | (Self::Float, Self::Float)
                | (Self::Number, Self::Number)
                | (Self::Text, Self::Text)
                | (Self::List, Self::List)
                | (Self::Float, Self::Int)
                | (Self::Number, Self::Int)
                | (Self::Number, Self::Float)
        )
    }
}

/// One connection point on a node.
///
/// The id carries the side and the port, so `pin.kind()` is `pin.id.kind()` and there is no
/// second source of truth. The label is what a canvas draws; it is created as `in0`, `out0`
/// and can be replaced by [`Graph::set_pin_label`](crate::Graph::set_pin_label).
#[derive(Clone, Debug, PartialEq)]
pub struct Pin {
    /// The stable address of the pin.
    pub id: PinId,
    /// The label a canvas draws.
    pub label: String,
    /// The type a wire must satisfy.
    pub ty: PinType,
    /// The value an unconnected input gets, if it has one.
    pub default: Option<Value>,
}

impl Pin {
    pub(crate) fn new(id: PinId, label: String, ty: PinType, default: Option<Value>) -> Self {
        Self {
            id,
            label,
            ty,
            default,
        }
    }

    /// The value an unconnected input gets, if it has one.
    #[must_use]
    pub fn default(&self) -> Option<&Value> {
        self.default.as_ref()
    }

    /// Which side of the node the pin is on.
    #[must_use]
    pub const fn kind(&self) -> PinKind {
        self.id.kind()
    }

    /// Whether this is an input.
    #[must_use]
    pub const fn is_input(&self) -> bool {
        matches!(self.id.kind(), PinKind::Input)
    }

    /// Whether this is an output.
    #[must_use]
    pub const fn is_output(&self) -> bool {
        matches!(self.id.kind(), PinKind::Output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_type_connects() {
        assert!(PinType::Float.accepts(PinType::Float));
        assert!(PinType::Text.accepts(PinType::Text));
    }

    #[test]
    fn any_is_a_wildcard_on_either_end() {
        assert!(PinType::Any.accepts(PinType::Text));
        assert!(PinType::Text.accepts(PinType::Any));
    }

    #[test]
    fn an_int_widens_into_a_float_or_a_number() {
        assert!(PinType::Float.accepts(PinType::Int));
        assert!(PinType::Number.accepts(PinType::Int));
        assert!(PinType::Number.accepts(PinType::Float));
    }

    #[test]
    fn a_float_does_not_narrow_into_an_int() {
        assert!(!PinType::Int.accepts(PinType::Float));
    }

    #[test]
    fn text_does_not_become_a_number() {
        assert!(!PinType::Float.accepts(PinType::Text));
        assert!(!PinType::Text.accepts(PinType::Float));
    }
}
