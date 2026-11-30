/// Builds a `#[non_exhaustive]` struct or enum variant from another crate with
/// struct-literal syntax.
///
/// Outside the defining crate, `Model { .. }` is rejected for a
/// `#[non_exhaustive]` struct or variant (E0639). `init!` takes the same field
/// list and checks it as strictly as a struct literal would.
///
/// - `init!(Model { a: x, b })` lists every field. A bare field name is
///   shorthand for `field: field`. A missing, unknown or repeated field is a
///   compile error, so a field added to the model later fails the build at
///   every call site instead of being silently defaulted.
/// - `init!(Model { a: x, b, ..base })` starts from `base` and sets the listed
///   fields, like functional record update. `base` is evaluated first, so a
///   field value cannot use a value that `base` moves. Pass
///   `..Default::default()` to opt into defaults for the rest; a `Default` that
///   allocates still pays for the full value, so on hot paths prefer a base
///   that already exists.
///
/// A field behind `#[cfg]` is not part of the strict list: the model fills it with
/// `Default::default()` when its cfg holds, so callers in other crates never name a
/// feature they do not own. Naming one in `init!` is E0560; set it with the `..base`
/// form or assign it afterwards.
///
/// An enum variant takes the same two forms with the enum written in angle
/// brackets: `init!(<CalendarDetail>::Earnings { all fields })` is strict, and
/// `init!(<CalendarDetail>::Earnings { eps: Some(1.2), ..CalendarDetail::earnings() })`
/// starts from a base of that variant, such as the blank value from
/// `CalendarDetail::earnings()`. The bare `CalendarDetail::Earnings { .., ..base }`
/// spelling is accepted for the base form. A base of another variant leaves the
/// value unchanged and trips a `debug_assert!`. A generic enum needs a space
/// before the closing bracket, `<Slot<T> >::Full`, because `>>` is one token.
///
/// ```
/// # use finance_query_core as finance_query;
/// use finance_query::{ForexQuote, init};
///
/// let quote = init!(ForexQuote {
///     symbol: "EURUSD".to_string(),
///     base_currency: Some("EUR".to_string()),
///     quote_currency: Some("USD".to_string()),
///     bid: Some(1.08),
///     ask: Some(1.09),
///     price: None,
///     change: None,
///     change_percent: None,
///     timestamp: None,
/// });
/// assert_eq!(quote.bid, Some(1.08));
///
/// let updated = init!(ForexQuote { price: Some(1.085), ..quote });
/// assert_eq!(updated.symbol, "EURUSD");
/// ```
///
/// A field left out fails to compile:
///
/// ```compile_fail,E0063
/// # use finance_query_core as finance_query;
/// use finance_query::{ForexQuote, init};
///
/// let _ = init!(ForexQuote { symbol: "EURUSD".to_string() });
/// ```
///
/// A repeated field fails to compile:
///
/// ```compile_fail,E0062
/// # use finance_query_core as finance_query;
/// use finance_query::{ForexQuote, init};
///
/// let _ = init!(ForexQuote { bid: Some(1.0), bid: Some(2.0) });
/// ```
///
/// So does a field the model does not have:
///
/// ```compile_fail,E0560
/// # use finance_query_core as finance_query;
/// use finance_query::{ForexQuote, init};
///
/// let _ = init!(ForexQuote { prcie: Some(1.0) });
/// ```
///
/// The same checks apply to a variant:
///
/// ```compile_fail,E0063
/// # use finance_query_core as finance_query;
/// use finance_query::{CalendarDetail, init};
///
/// let _ = init!(<CalendarDetail>::Earnings { eps: Some(1.0) });
/// ```
///
/// ```compile_fail,E0025
/// # use finance_query_core as finance_query;
/// use finance_query::{CalendarDetail, init};
///
/// let _ = init!(<CalendarDetail>::Earnings {
///     eps: Some(1.0),
///     eps: Some(2.0),
///     ..CalendarDetail::earnings()
/// });
/// ```
///
/// ```compile_fail,E0026
/// # use finance_query_core as finance_query;
/// use finance_query::{CalendarDetail, init};
///
/// let _ = init!(<CalendarDetail>::Earnings {
///     epz: Some(1.0),
///     ..CalendarDetail::earnings()
/// });
/// ```
#[macro_export]
macro_rules! init {
    (<$e:ty>::$v:ident { $( $(#[$m:meta])* $f:ident $(: $val:expr)? , )* .. $base:expr $(,)? }) => {{
        type __E<__M> = __M;
        let mut __v = $base;
        $crate::__init_set!(__v, __E::<$e>::$v { $( $(#[$m])* $f $(: $val)? ),* });
        __v
    }};
    (<$e:ty>::$v:ident { $( $(#[$m:meta])* $f:ident $(: $val:expr)? ),* $(,)? }) => {{
        type __F<__M> = <__M as $crate::__InitFields>::Fields;
        <$e as ::core::convert::From<_>>::from(__F::<$e>::$v { $( $(#[$m])* $f $(: $val)? ),* })
    }};
    ($ty:path { $( $(#[$m:meta])* $f:ident $(: $v:expr)? , )* .. $base:expr $(,)? }) => {{
        let mut __v = $base;
        $crate::__init_set!(__v, $ty { $( $(#[$m])* $f $(: $v)? ),* });
        __v
    }};
    ($ty:path { $( $(#[$m:meta])* $f:ident $(: $v:expr)? ),* $(,)? }) => {{
        type __F<__M> = <__M as $crate::__InitFields>::Fields;
        <$ty as ::core::convert::From<_>>::from(__F::<$ty> { $( $(#[$m])* $f $(: $v)? ),* })
    }};
}

#[doc(hidden)]
#[macro_export]
macro_rules! __init_set {
    ($v:ident, $ty:path { $( $(#[$m:meta])* $f:ident $(: $val:expr)? ),* }) => {
        #[allow(unreachable_patterns, clippy::unneeded_wildcard_pattern)]
        match &$v {
            $ty { $( $(#[$m])* $f: _, )* .. } => {}
            _ => ::core::debug_assert!(false, "init! base is not the named variant"),
        }
        $( $(#[$m])* {
            #[allow(unreachable_patterns)]
            match &mut $v {
                $ty { $f: __slot, .. } => *__slot = $crate::__init_val!($f $(, $val)?),
                _ => {}
            }
        } )*
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __init_val {
    ($f:ident) => {
        $f
    };
    ($f:ident, $v:expr) => {
        $v
    };
}

#[doc(hidden)]
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot be built by strict init!",
    note = "list every field, or add `..Default::default()` or another base"
)]
pub trait __InitFields {
    type Fields;
}
