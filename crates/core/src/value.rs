//! Enums whose values are the lower-case snake-case strings listed in
//! `docs/dataset.md`. One macro keeps the Rust variant, the schema string,
//! parsing and serde in one place.
//!
//! A later version of the app may write values that this one does not know.
//! They must not make a file unreadable, so an enum can only be read from a
//! file if it has a variant for them.

use std::collections::BTreeSet;
use std::sync::{Mutex, PoisonError};

/// A string that is not one of an enum's values.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("unknown {kind} `{value}`")]
pub struct UnknownValue {
    /// What was being parsed, for example "step kind".
    pub kind: &'static str,
    /// The string that did not match.
    pub value: String,
}

/// The text of a value that this version does not know, for as long as the app
/// runs. There are a few of them, in the files of a later version.
pub(crate) fn kept(value: &str) -> &'static str {
    static KEPT: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(known) = kept.get(value) {
        return known;
    }
    let new: &'static str = Box::leak(value.into());
    kept.insert(new);
    new
}

/// Declares an enum whose values are schema strings. Generates `ALL`,
/// `as_str`, `Display`, `FromStr` and `Serialize` as that string. With `Later`
/// after the label also a variant of this name, `read` and `Deserialize`: a
/// string that this version does not know is read as `Later` and written as it
/// was.
macro_rules! value_enum {
    (
        $(#[$meta:meta])*
        $vis:vis enum $name:ident ($label:literal $(, $later:ident)?) {
            $( $(#[$vmeta:meta])* $variant:ident = $value:literal, )+
        }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        $vis enum $name {
            $( $(#[$vmeta])* $variant, )+
            $(
                /// A value of a later version of the app, as it is in the file.
                $later(&'static str),
            )?
        }

        impl $name {
            /// Every value, in the order of `docs/dataset.md`.
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];

            /// The value as written in `docs/dataset.md`.
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $value,)+
                    $(Self::$later(own) => own,)?
                }
            }
        }

        impl ::std::fmt::Display for $name {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl ::std::str::FromStr for $name {
            type Err = $crate::value::UnknownValue;

            fn from_str(s: &str) -> Result<Self, Self::Err> {
                match s {
                    $($value => Ok(Self::$variant),)+
                    _ => Err($crate::value::UnknownValue {
                        kind: $label,
                        value: s.to_owned(),
                    }),
                }
            }
        }

        impl ::serde::Serialize for $name {
            fn serialize<S: ::serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.serialize_str(self.as_str())
            }
        }

        $(
            impl $name {
                /// The value as a file has it, known or not.
                pub fn read(text: &str) -> Self {
                    let later = |_| Self::$later($crate::value::kept(text));
                    text.parse().unwrap_or_else(later)
                }
            }

            impl<'de> ::serde::Deserialize<'de> for $name {
                fn deserialize<D: ::serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                    let text = <String as ::serde::Deserialize>::deserialize(d)?;
                    Ok(Self::read(&text))
                }
            }
        )?
    };
}

pub(crate) use value_enum;
