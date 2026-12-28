// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Joe Pearson
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! Derive macros for ARINC 424 record types.
//!
//! This crate allows to `derive` a `Record` implementation and implements
//! `TryFrom` on the record too.
//!
//! # Example
//!
//! Deriving an implementation on the waypoint record, of which the columns 1 to
//! 87 are shown:
//!
//! ```ignore
//! #[derive(Record)]
//! pub struct Waypoint<'a> {
//!     pub record_type: RecordType,
//!     pub cust_area: CustArea<'a>,
//!     pub sec_code: SecCode,
//!     sub_code_6: Option<SubCode<'a>>,
//!     pub regn_code: RegnCode<'a>,
//!     icao_code_11: Option<IcaoCode<'a>>,
//!     sub_code_13: Option<SubCode<'a>>,
//!     pub fix_ident: FixIdent<'a>,
//!     #[arinc424(field = 20)]   // Jump to column 20
//!     icao_code_20: Option<IcaoCode<'a>>,
//!     #[arinc424(field = 22)]
//!     pub cont_nr: ContNr<'a>,
//!     #[arinc424(skip(4))]      // Skip the 4 blank columns before this field
//!     pub waypoint_type: WaypointType<'a>,
//!     #[arinc424(until = V18)]  // Read up to ARINC 424-18, else `None`
//!     pub rnav: Option<RNAV>,
//!     pub waypoint_usage: WaypointUsage,
//!     #[arinc424(skip(1))]
//!     pub latitude: Latitude<'a>,
//!     pub longitude: Longitude<'a>,
//!     #[arinc424(skip(23))]
//!     pub mag_var: Option<MagVar>,
//!     #[arinc424(since = V23)]  // Read from ARINC 424-23 on, else `None`
//!     pub vfr_checkpoint: Option<VFRCheckpoint>,
//!     #[arinc424(field = 85)]
//!     pub datum: Datum,
//!     // ...
//! }
//! ```

use proc_macro::TokenStream;
use quote::quote;
use syn::{parse_macro_input, Data, DeriveInput, Expr, ExprLit, Fields, Lit, Meta, MetaNameValue};

enum FieldAttribute {
    Skip(usize),
    Position(usize),
}

fn parse_field_attributes(field: &syn::Field) -> Option<FieldAttribute> {
    for attr in &field.attrs {
        if !attr.path().is_ident("arinc424") {
            continue;
        }

        if let Ok(meta) = attr.parse_args::<Meta>() {
            match meta {
                // Handle #[arinc424(skip(n))]
                Meta::List(list) if list.path.is_ident("skip") => {
                    for token in list.tokens {
                        if let Ok(Expr::Lit(ExprLit {
                            lit: Lit::Int(int_lit),
                            ..
                        })) = syn::parse2::<Expr>(token.into())
                        {
                            if let Ok(n) = int_lit.base10_parse::<usize>() {
                                return Some(FieldAttribute::Skip(n));
                            }
                        }
                    }
                }
                // Handle #[arinc424(field = n)]
                Meta::NameValue(nv) if nv.path.is_ident("field") => {
                    if let Expr::Lit(ExprLit {
                        lit: Lit::Int(int_lit),
                        ..
                    }) = nv.value
                    {
                        if let Ok(n) = int_lit.base10_parse::<usize>() {
                            return Some(FieldAttribute::Position(n));
                        }
                    }
                }
                _ => {}
            }
        }
    }
    None
}

/// Returns the versions of `since = V23` or `until = V18` as range.
fn parse_versions_attribute(field: &syn::Field) -> Option<proc_macro2::TokenStream> {
    field
        .attrs
        .iter()
        .filter(|attr| attr.path().is_ident("arinc424"))
        .find_map(|attr| match attr.parse_args::<Meta>() {
            Ok(Meta::NameValue(MetaNameValue { path, value, .. })) => {
                if path.is_ident("since") {
                    Some(quote! { crate::Version::#value.. })
                } else if path.is_ident("until") {
                    Some(quote! { ..=crate::Version::#value })
                } else {
                    None
                }
            }
            _ => None,
        })
}

/// Derive macro for implementing the `Record` trait.
///
/// Generates both the `Record` trait implementation and `TryFrom<RawRecord>` implementation.
#[proc_macro_derive(Record, attributes(arinc424))]
pub fn derive_record(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);

    let name = &input.ident;
    let generics = &input.generics;
    let (impl_generics, ty_generics, where_clause) = generics.split_for_impl();

    // Extract lifetime parameter (should be 'a)
    let lifetime = generics
        .lifetimes()
        .next()
        .expect("Record types must have a lifetime parameter (e.g., 'a)");

    let fields = match &input.data {
        Data::Struct(data) => match &data.fields {
            Fields::Named(fields) => &fields.named,
            _ => panic!("Record derive only supports structs with named fields"),
        },
        _ => panic!("Record derive only supports structs"),
    };

    // Generate field parsing code
    let mut field_parsers = Vec::new();

    for field in fields {
        let field_name = field.ident.as_ref().unwrap();

        // Parse attributes
        let fields_at_position = match parse_field_attributes(field) {
            Some(FieldAttribute::Position(pos)) => quote! { fields.seek(#pos) },
            Some(FieldAttribute::Skip(n)) => quote! { fields.skip(#n) },
            None => quote! { fields },
        };
        let next_field = match parse_versions_attribute(field) {
            Some(versions) => quote! { next_in(#versions) },
            None => quote! { next() },
        };

        field_parsers.push(quote! {
            #field_name: #fields_at_position.#next_field?
        });
    }

    let expanded = quote! {
        impl #impl_generics crate::record::Record<#lifetime> for #name #ty_generics #where_clause {
            fn parse(mut fields: crate::record::Fields<#lifetime>) -> Result<Self, crate::Error> {
                Ok(Self {
                    #(#field_parsers),*
                })
            }
        }

        impl #impl_generics ::core::convert::TryFrom<crate::record::RawRecord<#lifetime>> for #name #ty_generics #where_clause {
            type Error = crate::Error;

            fn try_from(raw: crate::record::RawRecord<#lifetime>) -> Result<Self, crate::Error> {
                <Self as crate::record::Record>::from_raw(raw)
            }
        }
    };

    TokenStream::from(expanded)
}
