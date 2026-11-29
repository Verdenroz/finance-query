use proc_macro2::{TokenStream, TokenTree};
use quote::{ToTokens, format_ident, quote, quote_spanned};
use syn::{
    Attribute, Data, DataEnum, DataStruct, DeriveInput, Field, Fields, FieldsNamed, GenericParam,
    Variant, spanned::Spanned,
};

pub(crate) fn expand(input: &DeriveInput) -> syn::Result<TokenStream> {
    match &input.data {
        Data::Struct(data) => expand_struct(input, data),
        Data::Enum(data) => expand_enum(input, data),
        Data::Union(_) => Err(syn::Error::new_spanned(
            input,
            "Init only supports structs and enums",
        )),
    }
}

fn expand_struct(input: &DeriveInput, data: &DataStruct) -> syn::Result<TokenStream> {
    let Fields::Named(named) = &data.fields else {
        return Err(syn::Error::new_spanned(
            input,
            "Init requires a struct with named fields",
        ));
    };

    let name = &input.ident;
    let init = format_ident!("__{}Init", name);
    let generics = &input.generics;
    let (impl_generics, ty_generics, where_clause) = generics.split_for_impl();
    let decls = field_decls(named, quote!(pub))?;
    let moves = named.named.iter().map(|f| {
        let ident = &f.ident;
        if is_gated(f) {
            gated_default(f)
        } else {
            quote! { #ident: init.#ident }
        }
    });

    Ok(quote! {
        #[doc(hidden)]
        pub struct #init #generics #where_clause {
            #(#decls,)*
        }

        impl #impl_generics ::core::convert::From<#init #ty_generics> for #name #ty_generics #where_clause {
            fn from(init: #init #ty_generics) -> Self {
                Self { #(#moves,)* }
            }
        }

        impl #impl_generics ::finance_query::__InitFields for #name #ty_generics #where_clause {
            type Fields = #init #ty_generics;
        }
    })
}

fn expand_enum(input: &DeriveInput, data: &DataEnum) -> syn::Result<TokenStream> {
    let variants: Vec<(&Variant, &FieldsNamed)> = data
        .variants
        .iter()
        .filter(|v| v.attrs.iter().any(|a| a.path().is_ident("non_exhaustive")))
        .filter_map(|v| match &v.fields {
            Fields::Named(named) => Some((v, named)),
            _ => None,
        })
        .collect();
    if variants.is_empty() {
        return Err(syn::Error::new_spanned(
            input,
            "Init on an enum needs a #[non_exhaustive] struct-like variant",
        ));
    }

    let name = &input.ident;
    let init = format_ident!("__{}Init", name);
    let generics = &input.generics;
    let (impl_generics, ty_generics, where_clause) = generics.split_for_impl();

    let decls = variants
        .iter()
        .map(|(v, named)| {
            let cfgs = cfg_attrs(&v.attrs);
            let ident = &v.ident;
            let fields = field_decls(named, quote!())?;
            Ok(quote! { #(#cfgs)* #ident { #(#fields,)* } })
        })
        .collect::<syn::Result<Vec<_>>>()?;
    let arms = variants.iter().map(|(v, named)| {
        let cfgs = cfg_attrs(&v.attrs);
        let ident = &v.ident;
        let fields = named
            .named
            .iter()
            .filter(|f| !is_gated(f))
            .map(|f| &f.ident);
        let moved = named.named.iter().map(|f| {
            let ident = &f.ident;
            if is_gated(f) {
                gated_default(f)
            } else {
                quote! { #ident }
            }
        });
        quote! {
            #(#cfgs)*
            #init::#ident { #(#fields,)* } => Self::#ident { #(#moved,)* }
        }
    });

    let markers: Vec<TokenStream> = generics
        .params
        .iter()
        .filter_map(|p| match p {
            GenericParam::Lifetime(l) => {
                let lt = &l.lifetime;
                Some(quote! { ::core::marker::PhantomData<&#lt ()> })
            }
            GenericParam::Type(t) => {
                let ty = &t.ident;
                Some(quote! { ::core::marker::PhantomData<*const #ty> })
            }
            GenericParam::Const(_) => None,
        })
        .collect();
    let (phantom_decl, phantom_arm) = if markers.is_empty() {
        (quote!(), quote!())
    } else {
        (
            quote! { #[doc(hidden)] __Phantom((#(#markers,)*), ::core::convert::Infallible), },
            quote! { #init::__Phantom(_, never) => match never {}, },
        )
    };

    Ok(quote! {
        #[doc(hidden)]
        pub enum #init #generics #where_clause {
            #(#decls,)*
            #phantom_decl
        }

        impl #impl_generics ::core::convert::From<#init #ty_generics> for #name #ty_generics #where_clause {
            fn from(init: #init #ty_generics) -> Self {
                match init {
                    #(#arms,)*
                    #phantom_arm
                }
            }
        }

        impl #impl_generics ::finance_query::__InitFields for #name #ty_generics #where_clause {
            type Fields = #init #ty_generics;
        }
    })
}

fn cfg_attrs(attrs: &[Attribute]) -> impl Iterator<Item = &Attribute> + Clone {
    attrs.iter().filter(|a| a.path().is_ident("cfg"))
}

fn is_gated(field: &Field) -> bool {
    cfg_attrs(&field.attrs).next().is_some()
}

fn gated_default(field: &Field) -> TokenStream {
    let cfgs = cfg_attrs(&field.attrs);
    let ident = &field.ident;
    let default = quote_spanned! { field.ty.span() => ::core::default::Default::default() };
    quote! { #(#cfgs)* #ident: #default }
}

fn field_decls(named: &FieldsNamed, vis: TokenStream) -> syn::Result<Vec<TokenStream>> {
    named
        .named
        .iter()
        .filter(|f| !is_gated(f))
        .map(|f| {
            let ident = &f.ident;
            let ty = &f.ty;
            if mentions_self(ty.to_token_stream()) {
                return Err(syn::Error::new_spanned(
                    ty,
                    "Init: field types may not mention `Self`; spell the type out",
                ));
            }
            Ok(quote! { #vis #ident: #ty })
        })
        .collect()
}

fn mentions_self(tokens: TokenStream) -> bool {
    tokens.into_iter().any(|t| match t {
        TokenTree::Ident(i) => i == "Self",
        TokenTree::Group(g) => mentions_self(g.stream()),
        _ => false,
    })
}
