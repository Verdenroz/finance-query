//! The `wire_enum!` macro for closed string vocabularies.

/// Defines an enum that reads its wire string in any case, with or without
/// underscores or hyphens, and writes the canonical spelling. A string outside
/// the table reads as `Unknown`, so a new upstream value never fails a response.
macro_rules! wire_enum {
    (
        $(#[$meta:meta])*
        $name:ident, unknown = $unknown:literal { $($(#[$vmeta:meta])* $variant:ident => $wire:literal / $frame:literal),+ $(,)? }
    ) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
        #[non_exhaustive]
        pub enum $name {
            $($(#[$vmeta])* $variant,)+
            /// A value this version of the library does not know.
            #[default]
            Unknown,
        }

        impl $name {
            /// The spelling this value has on the wire.
            pub fn as_str(&self) -> &'static str {
                match self {
                    $(Self::$variant => $wire,)+
                    Self::Unknown => $unknown,
                }
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl std::str::FromStr for $name {
            type Err = std::convert::Infallible;

            fn from_str(s: &str) -> Result<Self, Self::Err> {
                match s {
                    $($wire => return Ok(Self::$variant),)+
                    _ => {}
                }
                $(if $crate::models::wire_enum::same_word(s, $wire) {
                    return Ok(Self::$variant);
                })+
                Ok(Self::Unknown)
            }
        }

        impl serde::Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(self.as_str())
            }
        }

        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                struct WireVisitor;

                impl serde::de::Visitor<'_> for WireVisitor {
                    type Value = $name;

                    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        f.write_str("a string")
                    }

                    fn visit_str<E: serde::de::Error>(self, s: &str) -> Result<$name, E> {
                        Ok(s.parse().unwrap_or($name::Unknown))
                    }
                }

                deserializer.deserialize_str(WireVisitor)
            }
        }

        finance_query_types::impl_frame_enum!($name {
            $($variant => $frame,)+
            Unknown => "unknown",
        });
    };
}

pub(crate) fn same_word(a: &str, b: &str) -> bool {
    let mut a = a.bytes().filter(|c| !matches!(c, b'_' | b'-'));
    let mut b = b.bytes().filter(|c| !matches!(c, b'_' | b'-'));
    loop {
        match (a.next(), b.next()) {
            (None, None) => return true,
            (Some(x), Some(y)) if x.eq_ignore_ascii_case(&y) => {}
            _ => return false,
        }
    }
}

pub(crate) use wire_enum;
