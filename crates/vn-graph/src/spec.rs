//! Node kinds as data.
//!
//! The graph does not know what `math.add` means, but an application needs a palette of
//! kinds, their pins, their defaults and their parameters. [`NodeSpec`] is that description
//! — static, borrowed and cheap — and [`NodeRegistry`] is the list a palette and a
//! deserialiser consult. The evaluator that gives a kind its meaning lives one layer up; a
//! registry only says what a node *looks like*.

use crate::pin::PinType;
use crate::value::Value;

/// A default value written in a static spec.
///
/// `Value::Text` owns an `Arc<str>`, which cannot be constructed in a `const`; a spec stores
/// the borrowed constant and [`DefaultValue::to_value`] allocates only when a node is
/// created.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DefaultValue {
    /// A trigger.
    Bang,
    /// A boolean.
    Bool(bool),
    /// A signed integer.
    Int(i64),
    /// A floating-point number.
    Float(f64),
    /// A borrowed string.
    Text(&'static str),
}

impl DefaultValue {
    /// The runtime value.
    #[must_use]
    pub fn to_value(self) -> Value {
        match self {
            Self::Bang => Value::Bang,
            Self::Bool(value) => Value::Bool(value),
            Self::Int(value) => Value::Int(value),
            Self::Float(value) => Value::Float(value),
            Self::Text(value) => Value::Text(std::sync::Arc::from(value)),
        }
    }

    /// The type a pin for this default must carry.
    #[must_use]
    pub fn ty(self) -> PinType {
        match self {
            Self::Bang => PinType::Bang,
            Self::Bool(_) => PinType::Bool,
            Self::Int(_) => PinType::Int,
            Self::Float(_) => PinType::Float,
            Self::Text(_) => PinType::Text,
        }
    }
}

/// One pin a kind creates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PinSpec {
    /// The label drawn beside the pin.
    pub label: &'static str,
    /// The wire type.
    pub ty: PinType,
    /// The value an unconnected input gets, if any.
    pub default: Option<DefaultValue>,
}

impl PinSpec {
    /// A pin with no default.
    #[must_use]
    pub const fn new(label: &'static str, ty: PinType) -> Self {
        Self {
            label,
            ty,
            default: None,
        }
    }

    /// A pin with a default.
    #[must_use]
    pub const fn with_default(label: &'static str, ty: PinType, default: DefaultValue) -> Self {
        Self {
            label,
            ty,
            default: Some(default),
        }
    }
}

/// One parameter a kind creates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParamSpec {
    /// The stable key, such as `op`.
    pub key: &'static str,
    /// The label a canvas draws.
    pub label: &'static str,
    /// The type the value must have.
    pub ty: PinType,
    /// The initial value.
    pub default: DefaultValue,
}

impl ParamSpec {
    /// A parameter with its default.
    #[must_use]
    pub const fn new(key: &'static str, label: &'static str, ty: PinType, default: DefaultValue) -> Self {
        Self {
            key,
            label,
            ty,
            default,
        }
    }
}

/// One node kind: its key, its label, its category and the pins and parameters it creates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NodeSpec {
    /// The stable kind key, such as `math.add`.
    pub kind: &'static str,
    /// The label a palette and a canvas draw.
    pub label: &'static str,
    /// The palette group, such as `Math`.
    pub category: &'static str,
    /// The inputs, in port order.
    pub inputs: &'static [PinSpec],
    /// The outputs, in port order.
    pub outputs: &'static [PinSpec],
    /// The parameters, in the order a palette shows them.
    pub params: &'static [ParamSpec],
}

impl NodeSpec {
    /// A node kind.
    #[must_use]
    pub const fn new(
        kind: &'static str,
        label: &'static str,
        category: &'static str,
        inputs: &'static [PinSpec],
        outputs: &'static [PinSpec],
        params: &'static [ParamSpec],
    ) -> Self {
        Self {
            kind,
            label,
            category,
            inputs,
            outputs,
            params,
        }
    }
}

/// A borrowed list of node kinds.
#[derive(Clone, Copy, Debug)]
pub struct NodeRegistry {
    specs: &'static [NodeSpec],
}

impl NodeRegistry {
    /// A registry over `specs`.
    #[must_use]
    pub const fn new(specs: &'static [NodeSpec]) -> Self {
        Self { specs }
    }

    /// Every kind, in registration order.
    #[must_use]
    pub const fn all(self) -> &'static [NodeSpec] {
        self.specs
    }

    /// The kind with this key.
    #[must_use]
    pub fn get(self, kind: &str) -> Option<&'static NodeSpec> {
        self.specs.iter().find(|spec| spec.kind == kind)
    }

    /// Whether the registry is empty.
    #[must_use]
    pub fn is_empty(self) -> bool {
        self.specs.is_empty()
    }

    /// The number of kinds.
    #[must_use]
    pub fn len(self) -> usize {
        self.specs.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NO_PINS: &[PinSpec] = &[];
    const NUMBER_PARAMS: &[ParamSpec] = &[ParamSpec::new(
        "value",
        "Value",
        PinType::Float,
        DefaultValue::Float(0.0),
    )];
    const NUMBER: NodeSpec = NodeSpec::new(
        "value.number",
        "Number",
        "Value",
        NO_PINS,
        &[PinSpec::new("value", PinType::Float)],
        NUMBER_PARAMS,
    );
    const SPECS: &[NodeSpec] = &[NUMBER];

    #[test]
    fn a_default_becomes_a_value_of_its_type() {
        let value = DefaultValue::Float(1.5).to_value();
        assert_eq!(value.as_f64(), Some(1.5));
        assert_eq!(DefaultValue::Float(1.5).ty(), PinType::Float);
    }

    #[test]
    fn a_registry_finds_a_kind_by_key() {
        let registry = NodeRegistry::new(SPECS);
        assert_eq!(registry.len(), 1);
        assert_eq!(
            registry.get("value.number").map(|spec| spec.label),
            Some("Number")
        );
        assert!(registry.get("missing").is_none());
    }

    #[test]
    fn a_spec_names_its_pins_and_params() {
        assert_eq!(NUMBER.inputs.len(), 0);
        assert_eq!(NUMBER.outputs[0].label, "value");
        assert_eq!(NUMBER.params[0].key, "value");
    }
}
