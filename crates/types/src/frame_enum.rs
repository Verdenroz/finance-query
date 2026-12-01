/// A closed set that DataFrames render as a Polars `Enum` column.
///
/// `VARIANTS` lists every value in a stable order and does not depend on Cargo
/// features, so the column's dtype is the same in every build. Values are
/// lowercase snake_case. A field of a type implementing this trait, or an
/// `Option` of one, becomes an `Enum` column under `#[derive(ToDataFrame)]`.
pub trait FrameEnum {
    /// Every value a column of this type can hold.
    const VARIANTS: &'static [&'static str];

    /// The value this variant takes in a frame. A value outside `VARIANTS` becomes null.
    fn frame_value(&self) -> &'static str;
}

/// Implements [`FrameEnum`] from a variant-to-value table, so `VARIANTS` and the mapping cannot drift.
#[doc(hidden)]
#[macro_export]
macro_rules! impl_frame_enum {
    ($ty:ty { $($variant:ident => $value:literal),+ $(,)? }) => {
        impl $crate::FrameEnum for $ty {
            const VARIANTS: &'static [&'static str] = &[$($value),+];

            fn frame_value(&self) -> &'static str {
                match self {
                    $(Self::$variant => $value),+
                }
            }
        }
    };
}
