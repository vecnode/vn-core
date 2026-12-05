//! The values that travel along a wire.
//!
//! A value is deliberately small and cloneable: text and lists are `Arc`-backed, so passing
//! a value to every consumer of a fan-out is a refcount bump rather than a deep copy. The
//! type and the value are separate: [`PinType`] is the contract, [`Value`] is
//! what a node actually produced.

use std::fmt;
use std::sync::Arc;

use crate::pin::PinType;

/// A value on a wire.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// A trigger with no payload.
    Bang,
    /// A boolean.
    Bool(bool),
    /// A signed integer.
    Int(i64),
    /// A floating-point number.
    Float(f64),
    /// Text.
    Text(Arc<str>),
    /// An ordered list of values.
    List(Arc<[Value]>),
}

impl Value {
    /// The runtime type of the value.
    #[must_use]
    pub fn ty(&self) -> PinType {
        match self {
            Self::Bang => PinType::Bang,
            Self::Bool(_) => PinType::Bool,
            Self::Int(_) => PinType::Int,
            Self::Float(_) => PinType::Float,
            Self::Text(_) => PinType::Text,
            Self::List(_) => PinType::List,
        }
    }

    /// The boolean, if this is one.
    #[must_use]
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(value) => Some(*value),
            _ => None,
        }
    }

    /// The value as a float; an integer widens, nothing else converts.
    #[must_use]
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Float(value) => Some(*value),
            Self::Int(value) => Some(*value as f64),
            _ => None,
        }
    }

    /// The value as an integer, when it is one.
    #[must_use]
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(value) => Some(*value),
            _ => None,
        }
    }

    /// The text, when this is text.
    #[must_use]
    pub fn as_text(&self) -> Option<&str> {
        match self {
            Self::Text(value) => Some(value),
            _ => None,
        }
    }

    /// A short human-readable form, appended to `out`.
    ///
    /// This is the value a canvas draws next to an output pin. It never panics and never
    /// recurses without a bound: a list is rendered up to eight items, then counted.
    pub fn write_display(&self, out: &mut String) {
        match self {
            Self::Bang => out.push('!'),
            Self::Bool(value) => out.push_str(if *value { "true" } else { "false" }),
            Self::Int(value) => out.push_str(&value.to_string()),
            Self::Float(value) => {
                if value.is_finite() {
                    out.push_str(format!("{value:.3}").trim_end_matches('0').trim_end_matches('.'));
                } else if value.is_nan() {
                    out.push_str("NaN");
                } else if value.is_sign_positive() {
                    out.push_str("inf");
                } else {
                    out.push_str("-inf");
                }
            }
            Self::Text(value) => out.push_str(value),
            Self::List(values) => {
                out.push('[');
                for (index, value) in values.iter().take(8).enumerate() {
                    if index > 0 {
                        out.push_str(", ");
                    }
                    value.write_display(out);
                }
                if values.len() > 8 {
                    out.push_str(", …");
                }
                out.push(']');
            }
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut text = String::new();
        self.write_display(&mut text);
        formatter.write_str(&text)
    }
}

/// A node's parameters, sorted by key so a save and a test are deterministic.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Params(Vec<(String, Value)>);

impl Params {
    /// The value of `key`, if the node has it.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.0
            .binary_search_by(|(name, _)| name.as_str().cmp(key))
            .ok()
            .map(|index| &self.0[index].1)
    }

    /// Set `key` to `value`, replacing or inserting in sorted order.
    pub fn set(&mut self, key: &str, value: Value) {
        match self.0.binary_search_by(|(name, _)| name.as_str().cmp(key)) {
            Ok(index) => self.0[index].1 = value,
            Err(index) => self.0.insert(index, (key.to_owned(), value)),
        }
    }

    /// Remove `key`, returning the value it held.
    ///
    /// The inverse of [`Params::set`], which the undo of a parameter edit needs.
    pub fn remove(&mut self, key: &str) -> Option<Value> {
        match self.0.binary_search_by(|(name, _)| name.as_str().cmp(key)) {
            Ok(index) => Some(self.0.remove(index).1),
            Err(_) => None,
        }
    }

    /// The parameters in key order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.0.iter().map(|(key, value)| (key.as_str(), value))
    }

    /// Whether there are no parameters.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The number of parameters.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_reports_its_type() {
        assert_eq!(Value::Bang.ty(), PinType::Bang);
        assert_eq!(Value::Int(1).ty(), PinType::Int);
        assert_eq!(Value::Float(1.0).ty(), PinType::Float);
        assert_eq!(Value::Bool(true).ty(), PinType::Bool);
        assert_eq!(Value::Text(Arc::from("x")).ty(), PinType::Text);
        assert_eq!(Value::List(Arc::from([])).ty(), PinType::List);
    }

    #[test]
    fn an_int_widens_to_a_float() {
        assert_eq!(Value::Int(3).as_f64(), Some(3.0));
        assert_eq!(Value::Float(2.5).as_f64(), Some(2.5));
        assert_eq!(Value::Text(Arc::from("3")).as_f64(), None);
    }

    #[test]
    fn the_display_form_is_bounded_and_stable() {
        let mut out = String::new();
        Value::Float(2.500).write_display(&mut out);
        assert_eq!(out, "2.5");
        out.clear();
        Value::List(Arc::from([
            Value::Int(1),
            Value::Text(Arc::from("two")),
            Value::Float(3.0),
        ]))
        .write_display(&mut out);
        assert_eq!(out, "[1, two, 3]");
        out.clear();
        Value::List(Arc::from(
            (0..12).map(Value::Int).collect::<Vec<_>>().into_boxed_slice(),
        ))
        .write_display(&mut out);
        assert!(out.ends_with(", …]"));
    }

    #[test]
    fn params_are_sorted_and_replace_in_place() {
        let mut params = Params::default();
        params.set("b", Value::Int(2));
        params.set("a", Value::Int(1));
        params.set("b", Value::Int(3));
        assert_eq!(
            params.iter().collect::<Vec<_>>(),
            [("a", &Value::Int(1)), ("b", &Value::Int(3))]
        );
        assert_eq!(params.get("b"), Some(&Value::Int(3)));
        assert_eq!(params.get("missing"), None);
    }
}
