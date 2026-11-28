use finance_query::__InitFields;
use finance_query_derive::Init;

type Fields<T> = <T as __InitFields>::Fields;
type KindFields = Fields<Kind>;

#[derive(Init, Debug, PartialEq)]
#[non_exhaustive]
struct Plain {
    symbol: String,
    price: Option<f64>,
}

#[derive(Init, Debug, PartialEq)]
struct Generic<T: Clone, U = u8>
where
    U: Copy,
{
    value: T,
    tag: U,
}

#[derive(Init, Debug, PartialEq)]
struct Cfgd {
    always: u8,
    #[cfg(test)]
    only_test: u8,
    #[cfg(any())]
    never: NotCompiled,
}

#[derive(Init, Debug, PartialEq)]
#[allow(dead_code)]
enum Kind {
    Unit,
    #[non_exhaustive]
    Wide {
        a: u8,
        #[cfg(test)]
        b: u8,
    },
    Plain {
        c: u8,
    },
    #[non_exhaustive]
    Narrow {
        d: Option<String>,
    },
}

#[test]
fn struct_from_fields_moves_every_field() {
    let built: Plain = Fields::<Plain> {
        symbol: "AAPL".into(),
        price: Some(1.5),
    }
    .into();
    assert_eq!(
        built,
        Plain {
            symbol: "AAPL".into(),
            price: Some(1.5)
        }
    );
}

#[test]
fn generic_struct_keeps_params_and_bounds() {
    let built: Generic<String, u8> = Fields::<Generic<String>> {
        value: "x".into(),
        tag: 3,
    }
    .into();
    assert_eq!(
        built,
        Generic {
            value: "x".into(),
            tag: 3
        }
    );
}

#[test]
fn field_cfgs_are_kept() {
    let built: Cfgd = Fields::<Cfgd> {
        always: 1,
        only_test: 2,
    }
    .into();
    assert_eq!(built.only_test, 2);
}

#[test]
fn enum_companion_covers_non_exhaustive_variants_only() {
    let wide: Kind = KindFields::Wide { a: 1, b: 2 }.into();
    assert_eq!(wide, Kind::Wide { a: 1, b: 2 });
    let narrow: Kind = KindFields::Narrow { d: None }.into();
    assert_eq!(narrow, Kind::Narrow { d: None });
}

#[derive(Init, Debug, PartialEq)]
#[allow(dead_code)]
enum Holder<'a, T, const N: usize> {
    Plain(&'a T),
    #[non_exhaustive]
    Only {
        n: [u8; N],
    },
}

#[test]
fn generic_enum_with_params_unused_by_companion_variants() {
    let built: Holder<'static, String, 2> =
        Fields::<Holder<'static, String, 2>>::Only { n: [1, 2] }.into();
    assert_eq!(built, Holder::Only { n: [1, 2] });
}
