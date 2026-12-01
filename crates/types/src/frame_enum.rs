/// A small set of values that DataFrames render as a Polars categorical column.
///
/// `VARIANTS` lists every known value in a stable order and does not depend on
/// Cargo features, so the column's dtype is the same in every build. Values are
/// lowercase snake_case. A field of a type implementing this trait, or an
/// `Option` of one, becomes an `Enum` column under `#[derive(ToDataFrame)]`.
///
/// A closed set holds at most 255 values and repeats none, both checked when
/// the column is built for the type. Set [`OPEN`](Self::OPEN) for a set that
/// can grow at runtime: its column is a `Categorical`, which also holds values
/// outside `VARIANTS`, and `VARIANTS` only documents the known ones.
pub trait FrameEnum {
    /// Every value a column of this type can hold, or every known value when [`OPEN`](Self::OPEN).
    const VARIANTS: &'static [&'static str];

    /// Whether values outside `VARIANTS` are valid and kept as they are.
    const OPEN: bool = false;

    #[doc(hidden)]
    const VALID: () = check_variants(Self::VARIANTS, Self::OPEN);

    /// The value this variant takes in a frame. In a closed set, a value outside `VARIANTS` becomes null.
    fn frame_value(&self) -> &'static str;
}

const fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

const fn check_variants(variants: &[&str], open: bool) {
    assert!(
        open || variants.len() <= 255,
        "a closed FrameEnum holds at most 255 variants"
    );
    let mut i = 0;
    while i < variants.len() {
        let mut j = i + 1;
        while j < variants.len() {
            assert!(
                !same(variants[i], variants[j]),
                "FrameEnum variants must be unique"
            );
            j += 1;
        }
        i += 1;
    }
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
