use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::{Attribute, Data, DataEnum, DataStruct, DeriveInput, Fields, FieldsNamed, Variant};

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
    let decls = field_decls(named, quote!(pub));
    let moves = named.named.iter().map(|f| {
        let cfgs = cfg_attrs(&f.attrs);
        let ident = &f.ident;
        quote! { #(#cfgs)* #ident: init.#ident }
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
        .map(|v| match &v.fields {
            Fields::Named(named) => Ok((v, named)),
            _ => Err(syn::Error::new_spanned(
                v,
                "Init requires a #[non_exhaustive] variant to have named fields",
            )),
        })
        .collect::<syn::Result<_>>()?;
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

    let decls = variants.iter().map(|(v, named)| {
        let cfgs = cfg_attrs(&v.attrs);
        let ident = &v.ident;
        let fields = field_decls(named, quote!());
        quote! { #(#cfgs)* #ident { #(#fields,)* } }
    });
    let arms = variants.iter().map(|(v, named)| {
        let cfgs = cfg_attrs(&v.attrs);
        let ident = &v.ident;
        let fields = named.named.iter().map(|f| {
            let cfgs = cfg_attrs(&f.attrs);
            let ident = &f.ident;
            quote! { #(#cfgs)* #ident }
        });
        let moved = fields.clone();
        quote! {
            #(#cfgs)*
            #init::#ident { #(#fields,)* } => Self::#ident { #(#moved,)* }
        }
    });

    Ok(quote! {
        #[doc(hidden)]
        pub enum #init #generics #where_clause {
            #(#decls,)*
        }

        impl #impl_generics ::core::convert::From<#init #ty_generics> for #name #ty_generics #where_clause {
            fn from(init: #init #ty_generics) -> Self {
                match init {
                    #(#arms,)*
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

fn field_decls(named: &FieldsNamed, vis: TokenStream) -> Vec<TokenStream> {
    named
        .named
        .iter()
        .map(|f| {
            let cfgs = cfg_attrs(&f.attrs);
            let ident = &f.ident;
            let ty = &f.ty;
            quote! { #(#cfgs)* #vis #ident: #ty }
        })
        .collect()
}
