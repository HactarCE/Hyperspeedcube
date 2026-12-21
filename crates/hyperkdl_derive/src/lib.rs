//! `#[derive]` macros for KDL serialization/deserialization built specifically
//! for [Hyperspeedcube](https://ajfarkas.dev/projects/hyperspeedcube/).
//!
//! # Attributes
//!
//! ## Struct attributes
//!
//! - `#[kdl(name = "...")]` specifies the node name for a struct or enum
//!   variant (required for `#[derive(Node)]`).
//! - `#[kdl(field_default = ...)]` specifies the default field style for fields
//!   without an explicit field style attribute. The value may be `argument`,
//!   `property`, `child`, or `skip`. For `property` and `child`, the property
//!   key or child node name is the field name with any `r#` prefix removed.
//!   Explicit field styles override the default. This attribute is only allowed
//!   on structs, not enum variants, and `property` and `child` are not allowed
//!   on tuple structs.
//! - `#[kdl(default)]` infers `#[kdl(default)]` on every field of the struct,
//!   except fields marked `#[kdl(optional)]`, which opt out. An explicit
//!   field-level `#[kdl(default = ...)]` overrides the inferred default. This
//!   attribute is only allowed on structs (including tuple and unit structs),
//!   not on enums or enum variants. Only the bare form is accepted at struct
//!   level. It is independent of `#[kdl(field_default = ...)]`.
//! - `#[kdl(postprocess = ...)]` specifies an expression to call after
//!   deserializing the struct or enum. See the Postprocessing section below.
//!
//! ## Field Style
//!
//! Each field of a struct or enum must have a `#[kdl(...)]` attribute
//! specifying the field style, unless the enclosing struct has a
//! `#[kdl(field_default = ...)]` attribute.
//!
//! At most one of the following attributes are allowed on fields containing
//! simple values (numbers, strings, or other types that implement
//! [`hyperkdl::ValueSchema`]):
//!
//! - `#[kdl(argument)]` specifies that the field should be serialized as an
//!   argument.
//! - `#[kdl(property("..."))]` specifies the property key for a field that
//!   should be serialized as a property.
//! - `#[kdl(child("..."))]` specifies the node name for a field that should be
//!   serialized as a value on a child node.
//!
//! The following attributes are allowed on fields containing node content
//! values (types that implement [`hyperkdl::NodeContentsSchema`]):
//!
//! - `#[kdl(child("..."))]` specifies the node name for a field that should be
//!   serialized as a value on a child node.
//!
//! The following attributes are allowed on fields containing a [`Vec`] of node
//! values (types that implement [`hyperkdl::NodeContents`]):
//!
//! - `#[kdl(children)]` specifies that the field should be serialized as a list
//!   of child nodes.
//!
//! The following attribute is allowed on fields of any type:
//!
//! - `#[kdl(skip)]` specifies that the field should not be serialized or
//!   deserialized. On deserialization it is initialized from its default value.
//!   Skipped fields do not need to implement any hyperkdl schema trait.
//!
//! Every field must specify a field style attribute (`argument`, `property`,
//! `child`, `children`, or `skip`).
//!
//! Within one struct or enum variant, no two fields may have the same property
//! name or child node name. Only one field may have the `#[kdl(children)]`
//! attribute. `#[kdl(child("..."))]` fields are matched first, and any
//! remaining fields are parsed into `#[kdl(children)]`.
//!
//! ## Other field attributes
//!
//! - `#[kdl(optional)]` specifies that the field has type [`Option<T>`] and
//!   should be skipped when serializing [`None`] and assumed to be [`None`] if
//!   it is missing.
//! - `#[kdl(default = ...)]` specifies the default value for the field that
//!   should be assumed if it is missing.
//! - `#[kdl(default)]` is equivalent to `#[kdl(default =
//!   ::std::default::Default::default())]`
//! - `#[kdl(proxy = ...)]` specifies a proxy type, which can be used to
//!   implement serialization and deserialization for external types.
//! - `#[kdl(postprocess = ...)]` specifies an expression to call on the
//!   deserialized field value. See the Postprocessing section below.
//!
//! For `#[kdl(skip)]` fields, the default value is used to initialize the field
//! on deserialization. If no `#[kdl(default = ...)]` attribute is provided,
//! `#[kdl(default)]` is inferred.
//!
//! `#[kdl(optional)]` is incompatible with explicit `#[kdl(default)]` and
//! `#[kdl(default = ...)]`, and with argument fields (whether declared with
//! `#[kdl(argument)]` or inferred from `#[kdl(field_default = argument)]`).
//! Struct-level `#[kdl(default)]` does not apply to fields marked
//! `#[kdl(optional)]`. `#[kdl(skip)]` is incompatible with `#[kdl(optional)]`,
//! `#[kdl(proxy = ...)]`, and `#[kdl(postprocess = ...)]`.
//!
//! # Postprocessing
//!
//! `#[kdl(postprocess = ...)]` may be placed on a struct, enum, or field. The
//! expression must evaluate to a function or closure with the signature:
//!
//! ```text
//! fn(value: T, span: hyperkdl::miette::SourceSpan, ctx: hyperkdl::DeserCtx<'_>) -> Option<T>
//! ```
//!
//! It is called after deserialization with `T` being the struct/enum type or
//! the field's declared type (after any `proxy`). Warnings may be emitted using
//! `ctx` and `span`, which is the node/document span. Returning `None` fails
//! deserialization.
//!
//! Field postprocesses run in field order during construction, including for
//! defaulted and `None`/empty values, but are not allowed on `#[kdl(skip)]`
//! fields. They run before the struct/enum-level postprocess.
//!
//! ```
//! use hyperkdl::{DeserCtx, NodeContentsSchema, NodeSchema};
//!
//! fn struct_postprocess(
//!     mut value: Doubled,
//!     span: hyperkdl::miette::SourceSpan,
//!     mut ctx: DeserCtx<'_>,
//! ) -> Option<Doubled> {
//!     if value.x < 0 {
//!         ctx.warn(span, "x must be non-negative");
//!         return None;
//!     }
//!     value.x *= 2;
//!     Some(value)
//! }
//!
//! fn optional_field_postprocess(
//!     value: Option<i64>,
//!     _span: hyperkdl::miette::SourceSpan,
//!     _ctx: DeserCtx<'_>,
//! ) -> Option<Option<i64>> {
//!     Some(Some(value.unwrap_or(5)))
//! }
//!
//! #[derive(Debug, PartialEq, hyperkdl_derive::NodeContents)]
//! #[kdl(field_default = property, postprocess = struct_postprocess)]
//! struct Doubled {
//!     #[kdl(postprocess = |v, _span: hyperkdl::miette::SourceSpan, _ctx: DeserCtx<'_>| Some(v + 1))]
//!     x: i64,
//!     #[kdl(optional, postprocess = optional_field_postprocess)]
//!     y: Option<i64>,
//! }
//!
//! let mut warnings = vec![];
//! let doc = hyperkdl::kdl::KdlDocument::parse("doubled x=2").unwrap();
//! let node = &doc.nodes()[0];
//! let value = Doubled::from_kdl_node_contents(node, DeserCtx::new(&mut warnings)).unwrap();
//! assert_eq!(value, Doubled { x: 6, y: Some(5) });
//! assert!(warnings.is_empty());
//!
//! let mut warnings = vec![];
//! let doc = hyperkdl::kdl::KdlDocument::parse("doubled x=-2").unwrap();
//! let node = &doc.nodes()[0];
//! assert!(Doubled::from_kdl_node_contents(node, DeserCtx::new(&mut warnings)).is_none());
//! assert_eq!(warnings.len(), 1);
//!
//! fn enum_postprocess(
//!     value: EnumWithPostprocess,
//!     _span: hyperkdl::miette::SourceSpan,
//!     _ctx: DeserCtx<'_>,
//! ) -> Option<EnumWithPostprocess> {
//!     Some(value)
//! }
//!
//! #[derive(Debug, PartialEq, hyperkdl_derive::Node)]
//! #[kdl(postprocess = enum_postprocess)]
//! enum EnumWithPostprocess {
//!     #[kdl(name = "a")]
//!     A { #[kdl(argument)] x: i64 },
//!     #[kdl(name = "b")]
//!     B,
//! }
//!
//! let mut warnings = vec![];
//! let doc = hyperkdl::kdl::KdlDocument::parse("a 5").unwrap();
//! assert_eq!(
//!     EnumWithPostprocess::from_kdl_node(&doc.nodes()[0], DeserCtx::new(&mut warnings)).unwrap(),
//!     EnumWithPostprocess::A { x: 5 },
//! );
//! let doc = hyperkdl::kdl::KdlDocument::parse("b").unwrap();
//! assert_eq!(
//!     EnumWithPostprocess::from_kdl_node(&doc.nodes()[0], DeserCtx::new(&mut warnings)).unwrap(),
//!     EnumWithPostprocess::B,
//! );
//! assert!(warnings.is_empty());
//! ```
//!
//! # Generics
//!
//! Generic structs and enums are supported. The generated `impl` reuses the
//! generic bounds declared on the type, so any bounds required by derived impls
//! (e.g., `T: NodeContentsSchema` for a field of type `T`) must be declared on
//! the type.
//!
//! # Example
//!
//! ```
//! use hyperkdl::DocSchema;
//!
//! #[derive(Debug, PartialEq, hyperkdl_derive::Doc)]
//! struct RootStruct {
//!     #[kdl(child("thing"))]
//!     some_thing: i64,
//!     #[kdl(child("some-struct"))]
//!     some_struct: MyStruct,
//! }
//!
//! #[derive(Debug, PartialEq, hyperkdl_derive::NodeContents)]
//! struct MyStruct {
//!     #[kdl(argument)]
//!     some_argument: String,
//!     #[kdl(property("property-key"))]
//!     some_property: i64,
//!     #[kdl(child("child-key"))]
//!     some_child: i64,
//!     #[kdl(children)]
//!     other_children: Vec<MyEnum>,
//! }
//!
//! #[derive(Debug, PartialEq, hyperkdl_derive::NodeContents)]
//! #[kdl(field_default = property)]
//! struct UvStruct {
//!     u: i64,
//!     v: i64,
//!     #[kdl(skip)]
//!     scratch: String,
//! }
//!
//! // `name` is only used for `Node`; ignored for `NodeContents`
//! #[derive(Debug, PartialEq, hyperkdl_derive::Node, hyperkdl_derive::NodeContents)]
//! #[kdl(name = "named-struct", field_default = argument)]
//! struct NamedStruct(i64);
//!
//! #[derive(Debug, PartialEq, hyperkdl_derive::Node)]
//! enum MyEnum {
//!     #[kdl(name = "variant-a")]
//!     A,
//!     #[kdl(name = "variant-b")]
//!     B(#[kdl(argument)] i64, #[kdl(argument)] i64),
//!     #[kdl(name = "variant-c")]
//!     C {
//!         #[kdl(argument)]
//!         field1: i64,
//!         #[kdl(property("field2"))]
//!         field2: String,
//!         #[kdl(child("field3"))]
//!         field3: String,
//!         #[kdl(child("field4"))]
//!         field4: UvStruct,
//!         #[kdl(children)]
//!         remaining_children: Vec<NamedStruct>,
//!     },
//! }
//!
//! let expected = RootStruct {
//!     some_thing: 0,
//!     some_struct: MyStruct {
//!         some_argument: "a string here".to_string(),
//!         some_property: 42,
//!         some_child: 16,
//!         other_children: vec![
//!             MyEnum::A,
//!             MyEnum::C {
//!                 field1: 12,
//!                 field2: "another string".to_string(),
//!                 field3: "this field is a child".to_string(),
//!                 field4: UvStruct {
//!                     u: 1920,
//!                     v: 1080,
//!                     scratch: String::new(),
//!                 },
//!                 remaining_children: vec![
//!                     NamedStruct(10),
//!                     NamedStruct(20),
//!                 ],
//!             },
//!             MyEnum::B(2, 16),
//!             MyEnum::B(-3, -6),
//!         ]
//!     }
//! };
//!
//! let mut warnings = vec![];
//! let deserialized = RootStruct::from_kdl_doc(
//!     &kdl::KdlDocument::parse(
//!         r#"
//!             thing 0
//!             some-struct "a string here" property-key=42 {
//!                 variant-a
//!                 variant-c 12 field2="another string" {
//!                     named-struct 10
//!                     field4 u=1920 v=1080
//!                     field3 "this field is a child"
//!                     named-struct 20
//!                 }
//!                 variant-b 2 16
//!                 child-key 16
//!                 variant-b -3 -6
//!             }
//!         "#,
//!     )
//!     .unwrap(),
//!     hyperkdl::DeserCtx::new(&mut warnings)
//! )
//! .unwrap();
//!
//! assert_eq!(expected, deserialized);
//! assert!(warnings.is_empty());
//! ```
//!
//! Skipped fields do not need to implement any hyperkdl schema traits or
//! `Default` when an explicit default is provided:
//!
//! ```
//! use hyperkdl::NodeContentsSchema;
//!
//! struct NotSerializable(i32);
//!
//! #[derive(hyperkdl_derive::NodeContents)]
//! struct Holder {
//!     #[kdl(skip)]
//!     inferred: Option<i32>,
//!     #[kdl(skip, default = NotSerializable(5))]
//!     hidden: NotSerializable,
//! }
//!
//! let mut warnings = vec![];
//! let holder = Holder::from_kdl_node_contents(
//!     &hyperkdl::kdl::KdlNode::new("holder"),
//!     hyperkdl::DeserCtx::new(&mut warnings),
//! )
//! .unwrap();
//! assert_eq!(holder.inferred, None);
//! assert_eq!(holder.hidden.0, 5);
//! assert!(holder.to_kdl_node_with_name("holder").entries().is_empty());
//! assert!(warnings.is_empty());
//!
//! // Input matching a skipped field is reported as unknown.
//! let doc = hyperkdl::kdl::KdlDocument::parse("holder hidden=3").unwrap();
//! let mut warnings = vec![];
//! let holder = Holder::from_kdl_node_contents(
//!     &doc.nodes()[0],
//!     hyperkdl::DeserCtx::new(&mut warnings),
//! )
//! .unwrap();
//! assert_eq!(holder.hidden.0, 5);
//! assert!(!warnings.is_empty());
//! ```
//!
//! `#[kdl(field_default = skip)]` works on tuple structs and with
//! `#[derive(Doc)]`:
//!
//! ```
//! use hyperkdl::{DocSchema, NodeContentsSchema};
//!
//! #[derive(hyperkdl_derive::NodeContents)]
//! #[kdl(field_default = skip)]
//! struct TupleStruct(#[kdl(argument)] i64, Option<i32>);
//!
//! #[derive(hyperkdl_derive::Doc)]
//! #[kdl(field_default = skip)]
//! struct Root {
//!     #[kdl(child("thing"))]
//!     thing: i64,
//!     cache: String,
//! }
//!
//! let mut warnings = vec![];
//! let node = hyperkdl::kdl::KdlNode::new("tuple");
//! assert!(TupleStruct::from_kdl_node_contents(&node, hyperkdl::DeserCtx::new(&mut warnings)).is_none());
//! assert_eq!(warnings.len(), 1);
//!
//! let mut warnings = vec![];
//! let doc = hyperkdl::kdl::KdlDocument::parse("thing 4").unwrap();
//! let root = Root::from_kdl_doc(&doc, hyperkdl::DeserCtx::new(&mut warnings)).unwrap();
//! assert_eq!(root.thing, 4);
//! assert_eq!(root.cache, "");
//! assert!(root.to_kdl_doc().nodes().len() == 1);
//! assert!(warnings.is_empty());
//! ```
//!
//! Struct-level `#[kdl(default)]` applies to all fields except `optional`
//! fields, and explicit field defaults override it. Defaults only affect
//! deserialization:
//!
//! ```
//! use hyperkdl::NodeContentsSchema;
//!
//! #[derive(Debug, PartialEq, hyperkdl_derive::NodeContents)]
//! #[kdl(field_default = property, default)]
//! struct WithDefaults {
//!     count: i64,
//!     #[kdl(default = 7)]
//!     retries: i64,
//!     #[kdl(optional)]
//!     note: Option<String>,
//! }
//!
//! let mut warnings = vec![];
//! let doc = hyperkdl::kdl::KdlDocument::parse("with-defaults").unwrap();
//! let value = WithDefaults::from_kdl_node_contents(
//!     &doc.nodes()[0],
//!     hyperkdl::DeserCtx::new(&mut warnings),
//! )
//! .unwrap();
//! assert_eq!(
//!     value,
//!     WithDefaults {
//!         count: 0,
//!         retries: 7,
//!         note: None,
//!     },
//! );
//! assert!(warnings.is_empty());
//! assert_eq!(
//!     value.to_kdl_node_with_name("with-defaults").to_string().trim(),
//!     "with-defaults count=0 retries=7",
//! );
//! ```
//!
//! # Possible future features
//!
//! - Tuples of values with `#[kdl(child("..."))]`
//! - Repeated values as separate fields or as a list
//! - Loosen name overlap restrictions

#![allow(clippy::unwrap_used)]

#[cfg(test)]
use hyperkdl as _; // used in doctests
#[cfg(test)]
use kdl as _;
use proc_macro2::TokenStream;
use quote::{ToTokens, TokenStreamExt, quote};
use syn::{DeriveInput, parse_macro_input}; // used in doctests

mod attrs;
mod fields;
mod from_kdl;
mod to_kdl;

use fields::KdlField;

/// Derive macro that implements [`hyperkdl::DocSchema`] for a struct.
///
/// Only `#[kdl(child("..."))]` and `#[kdl(children)]` attributes are allowed on
/// fields.
///
/// See crate documentation for field attributes and examples.
#[proc_macro_derive(Doc, attributes(kdl))]
pub fn derive_kdl_doc(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    match gen_kdl_doc(input) {
        Ok(tokens) => tokens.into(),
        Err(err) => err.to_compile_error().into(),
    }
}

fn gen_kdl_doc(input: DeriveInput) -> syn::Result<TokenStream> {
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();
    match input.data {
        syn::Data::Struct(data_struct) => {
            let type_name = &input.ident;

            // Parse struct and field attributes
            let struct_attrs = crate::attrs::parse_kdl_struct_attrs(&input.attrs)?;
            validate_field_default(struct_attrs.field_default, &data_struct.fields)?;
            if let Some(field_default) = struct_attrs.field_default
                && !matches!(
                    field_default.style,
                    crate::attrs::KdlFieldDefault::Child | crate::attrs::KdlFieldDefault::Skip
                )
            {
                return Err(syn::Error::new(
                    field_default.span,
                    "only #[kdl(field_default = child)] and #[kdl(field_default = skip)] are allowed with #[derive(Doc)]",
                ));
            }
            let kdl_fields: Vec<KdlField<'_>> = crate::fields::parse_fields(
                &data_struct.fields,
                struct_attrs.field_default,
                struct_attrs.infer_default,
            )?;

            // Ignore node name

            crate::fields::assert_only_children(&kdl_fields)?;

            let from_kdl_impl = TokenStream::from_iter([
                crate::from_kdl::gen_field_variables(&kdl_fields),
                crate::from_kdl::gen_unpack_children(quote!(doc), &kdl_fields),
                crate::from_kdl::gen_construct_struct(
                    &type_name,
                    quote!(doc.span()),
                    &data_struct.fields,
                    &kdl_fields,
                    struct_attrs.postprocess.as_ref(),
                ),
            ]);

            let to_kdl_impl = TokenStream::from_iter([
                {
                    let destructuring_pattern = crate::to_kdl::gen_destructure_struct_pattern(
                        &type_name,
                        &data_struct.fields,
                        &kdl_fields,
                    );
                    quote! { let #destructuring_pattern = self; }
                },
                crate::to_kdl::gen_pack_node_children(&kdl_fields),
                quote! { children },
            ]);

            Ok(gen_impl_doc_schema(
                type_name,
                impl_generics,
                ty_generics,
                where_clause,
                &from_kdl_impl,
                &to_kdl_impl,
            ))
        }
        syn::Data::Enum(_) => Err(syn::Error::new_spanned(
            input.ident,
            "#[derive(Doc)] does not support enums",
        )),
        syn::Data::Union(_) => Err(syn::Error::new_spanned(
            input.ident,
            "#[derive(Doc)] does not support unions",
        )),
    }
}

/// Derive macro that implements [`hyperkdl::NodeContentsSchema`] for a struct.
///
/// See crate documentation for field attributes and examples.
#[proc_macro_derive(NodeContents, attributes(kdl))]
pub fn derive_kdl_node_contents(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    match gen_kdl_node_contents(input) {
        Ok(tokens) => tokens.into(),
        Err(err) => err.to_compile_error().into(),
    }
}

fn gen_kdl_node_contents(input: DeriveInput) -> syn::Result<TokenStream> {
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();
    match input.data {
        syn::Data::Struct(data_struct) => {
            let type_name = &input.ident;

            // Parse struct and field attributes
            let struct_attrs = crate::attrs::parse_kdl_struct_attrs(&input.attrs)?;
            validate_field_default(struct_attrs.field_default, &data_struct.fields)?;
            let kdl_fields: Vec<KdlField<'_>> = crate::fields::parse_fields(
                &data_struct.fields,
                struct_attrs.field_default,
                struct_attrs.infer_default,
            )?;

            // Ignore node name

            let from_kdl_impl = TokenStream::from_iter([
                crate::from_kdl::gen_field_variables(&kdl_fields),
                crate::from_kdl::gen_unpack_node_contents(&kdl_fields),
                crate::from_kdl::gen_construct_struct(
                    &type_name,
                    quote!(node.span()),
                    &data_struct.fields,
                    &kdl_fields,
                    struct_attrs.postprocess.as_ref(),
                ),
            ]);

            let to_kdl_impl = TokenStream::from_iter([
                {
                    let destructuring_pattern = crate::to_kdl::gen_destructure_struct_pattern(
                        &type_name,
                        &data_struct.fields,
                        &kdl_fields,
                    );
                    quote! { let #destructuring_pattern = self; }
                },
                crate::to_kdl::gen_construct_node(quote!(node_name), &kdl_fields),
                quote! { node },
            ]);

            Ok(gen_impl_node_contents_schema(
                type_name,
                impl_generics,
                ty_generics,
                where_clause,
                &from_kdl_impl,
                &to_kdl_impl,
            ))
        }
        syn::Data::Enum(_) => Err(syn::Error::new_spanned(
            input.ident,
            "#[derive(NodeContents)] does not support enums",
        )),
        syn::Data::Union(_) => Err(syn::Error::new_spanned(
            input.ident,
            "#[derive(NodeContents)] does not support unions",
        )),
    }
}

/// Derive macro that implements [`hyperkdl::NodeSchema`] for a struct or enum.
///
/// Every struct and enum variant must have a `#[kdl(name = "...")]` attribute
/// specifying the node name.
///
/// See crate documentation for field attributes and examples.
#[proc_macro_derive(Node, attributes(kdl))]
pub fn derive_kdl_node(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    match gen_kdl_node(input) {
        Ok(tokens) => tokens.into(),
        Err(err) => err.to_compile_error().into(),
    }
}

fn gen_kdl_node(input: DeriveInput) -> syn::Result<TokenStream> {
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();
    match input.data {
        syn::Data::Struct(data_struct) => {
            let type_name = &input.ident;

            // Parse struct and field attributes
            let struct_attrs = crate::attrs::parse_kdl_struct_attrs(&input.attrs)?;
            validate_field_default(struct_attrs.field_default, &data_struct.fields)?;
            let kdl_fields = crate::fields::parse_fields(
                &data_struct.fields,
                struct_attrs.field_default,
                struct_attrs.infer_default,
            )?;

            let expected_node_name = struct_attrs.node_name.ok_or_else(|| {
                syn::Error::new_spanned(
                    type_name,
                    "missing #[kdl(name = ...)] attribute (required for #[derive(Node)])",
                )
            })?;

            let from_kdl_impl = TokenStream::from_iter([
                // Check node name and add it to `ctx`
                quote! {
                    if #expected_node_name != node.name().value() {
                        ctx.warn_wrong_node_name(#expected_node_name, node.name().value(), node.span());
                        return None;
                    }
                    let mut ctx = ctx.with(::hyperkdl::KeyPathElem::Node(node.name()));
                },
                crate::from_kdl::gen_field_variables(&kdl_fields),
                crate::from_kdl::gen_unpack_node_contents(&kdl_fields),
                crate::from_kdl::gen_construct_struct(
                    &type_name,
                    quote!(node.span()),
                    &data_struct.fields,
                    &kdl_fields,
                    struct_attrs.postprocess.as_ref(),
                ),
            ]);

            let to_kdl_impl = TokenStream::from_iter([
                {
                    let destructuring_pattern = crate::to_kdl::gen_destructure_struct_pattern(
                        &type_name,
                        &data_struct.fields,
                        &kdl_fields,
                    );
                    quote! { let #destructuring_pattern = self; }
                },
                crate::to_kdl::gen_construct_node(&expected_node_name, &kdl_fields),
                quote!(node),
            ]);

            Ok(gen_impl_node_schema(
                type_name,
                impl_generics,
                ty_generics,
                where_clause,
                &from_kdl_impl,
                &to_kdl_impl,
            ))
        }
        syn::Data::Enum(data_enum) => {
            let type_name = &input.ident;
            let enum_attrs = crate::attrs::parse_kdl_struct_attrs(&input.attrs)?;
            if let Some(default_span) = enum_attrs.infer_default {
                return Err(syn::Error::new(
                    default_span,
                    "#[kdl(default)] is only allowed on structs",
                ));
            }
            if let Some(field_default) = enum_attrs.field_default {
                return Err(syn::Error::new(
                    field_default.span,
                    "#[kdl(field_default = ...)] is only allowed on structs",
                ));
            }
            let mut from_kdl_match_arms = TokenStream::new();
            let mut to_kdl_match_arms = TokenStream::new();
            for variant in &data_enum.variants {
                // Parse variant and field attributes
                let variant_attrs = crate::attrs::parse_kdl_struct_attrs(&variant.attrs)?;
                if let Some(default_span) = variant_attrs.infer_default {
                    return Err(syn::Error::new(
                        default_span,
                        "#[kdl(default)] is only allowed on structs",
                    ));
                }
                if let Some(field_default) = variant_attrs.field_default {
                    return Err(syn::Error::new(
                        field_default.span,
                        "#[kdl(field_default = ...)] is only allowed on structs",
                    ));
                }
                if let Some(postprocess) = variant_attrs.postprocess {
                    return Err(syn::Error::new(
                        postprocess.span,
                        "#[kdl(postprocess = ...)] is not allowed on enum variants",
                    ));
                }
                let kdl_fields = crate::fields::parse_fields(&variant.fields, None, None)?;

                let node_name = variant_attrs.node_name.ok_or_else(|| {
                    syn::Error::new_spanned(
                        variant,
                        "missing #[kdl(name = ...)] attribute (required for enum variant)",
                    )
                })?;

                let variant_ident = &variant.ident;
                let self_tokens = quote!(#type_name::#variant_ident);

                // from KDL
                let match_arm_contents = TokenStream::from_iter([
                    crate::from_kdl::gen_field_variables(&kdl_fields),
                    crate::from_kdl::gen_unpack_node_contents(&kdl_fields),
                    crate::from_kdl::gen_construct_struct(
                        &self_tokens,
                        quote!(node.span()),
                        &variant.fields,
                        &kdl_fields,
                        None,
                    ),
                ]);
                from_kdl_match_arms.append_all(quote! { #node_name => { #match_arm_contents }, });

                // to KDL
                let destructuring_pattern = crate::to_kdl::gen_destructure_struct_pattern(
                    &self_tokens,
                    &variant.fields,
                    &kdl_fields,
                );
                let match_arm_contents = TokenStream::from_iter([
                    crate::to_kdl::gen_construct_node(&node_name, &kdl_fields),
                    quote! { node },
                ]);
                to_kdl_match_arms
                    .append_all(quote! { #destructuring_pattern => { #match_arm_contents }, });
            }

            let from_kdl_impl = if let Some(postprocess) = &enum_attrs.postprocess {
                let span = quote!(node.span());
                let value = quote!(value);
                let call = crate::from_kdl::gen_postprocess_call(postprocess, &value, &span);
                quote!({
                    let mut ctx = ctx.with(::hyperkdl::KeyPathElem::Node(node.name()));
                    let value = match node.name().value() {
                        #from_kdl_match_arms
                        node_name => {
                            ctx.warn_unknown_node_name(node_name, node.span());
                            None
                        }
                    };
                    match value {
                        Some(value) => #call,
                        None => None,
                    }
                })
            } else {
                quote!({
                    let mut ctx = ctx.with(::hyperkdl::KeyPathElem::Node(node.name()));
                    match node.name().value() {
                        #from_kdl_match_arms
                        node_name => {
                            ctx.warn_unknown_node_name(node_name, node.span());
                            None
                        }
                    }
                })
            };
            let to_kdl_impl = quote!(match self { #to_kdl_match_arms });

            Ok(gen_impl_node_schema(
                type_name,
                impl_generics,
                ty_generics,
                where_clause,
                &from_kdl_impl,
                &to_kdl_impl,
            ))
        }
        syn::Data::Union(_) => Err(syn::Error::new_spanned(
            input.ident,
            "#[derive(Node)] does not support unions",
        )),
    }
}

#[must_use]
fn gen_impl_doc_schema(
    type_name: impl ToTokens,
    impl_generics: impl ToTokens,
    ty_generics: impl ToTokens,
    where_clause: impl ToTokens,
    from_kdl_impl: impl ToTokens,
    to_kdl_impl: impl ToTokens,
) -> TokenStream {
    quote! {
        #[automatically_derived]
        impl #impl_generics ::hyperkdl::DocSchema for #type_name #ty_generics #where_clause {
            fn from_kdl_doc(
                doc: &::hyperkdl::kdl::KdlDocument,
                mut ctx: ::hyperkdl::DeserCtx<'_>,
            ) -> ::std::option::Option<Self> {
                #from_kdl_impl
            }

            fn to_kdl_doc(&self) -> ::hyperkdl::kdl::KdlDocument {
                #to_kdl_impl
            }
        }
    }
}

#[must_use]
fn gen_impl_node_contents_schema(
    type_name: impl ToTokens,
    impl_generics: impl ToTokens,
    ty_generics: impl ToTokens,
    where_clause: impl ToTokens,
    from_kdl_impl: impl ToTokens,
    to_kdl_impl: impl ToTokens,
) -> TokenStream {
    quote! {
        #[automatically_derived]
        impl #impl_generics ::hyperkdl::NodeContentsSchema for #type_name #ty_generics #where_clause {
            fn from_kdl_node_contents(
                node: &::hyperkdl::kdl::KdlNode,
                mut ctx: ::hyperkdl::DeserCtx<'_>,
            ) -> ::std::option::Option<Self> {
                #from_kdl_impl
            }

            fn to_kdl_node_with_name(&self, node_name: &str) -> ::hyperkdl::kdl::KdlNode {
                #to_kdl_impl
            }
        }
    }
}

#[must_use]
fn gen_impl_node_schema(
    type_name: impl ToTokens,
    impl_generics: impl ToTokens,
    ty_generics: impl ToTokens,
    where_clause: impl ToTokens,
    from_kdl_impl: impl ToTokens,
    to_kdl_impl: impl ToTokens,
) -> TokenStream {
    quote! {
        #[automatically_derived]
        impl #impl_generics ::hyperkdl::NodeSchema for #type_name #ty_generics #where_clause {
            fn from_kdl_node(
                node: &::hyperkdl::kdl::KdlNode,
                mut ctx: ::hyperkdl::DeserCtx<'_>,
            ) -> ::std::option::Option<Self> {
                #from_kdl_impl
            }

            fn to_kdl_node(&self) -> ::hyperkdl::kdl::KdlNode {
                #to_kdl_impl
            }
        }
    }
}

fn validate_field_default(
    field_default: Option<crate::attrs::FieldDefaultAttr>,
    fields: &syn::Fields,
) -> syn::Result<()> {
    if let Some(field_default) = field_default
        && matches!(fields, syn::Fields::Unnamed(_))
        && !matches!(
            field_default.style,
            crate::attrs::KdlFieldDefault::Argument | crate::attrs::KdlFieldDefault::Skip
        )
    {
        return Err(syn::Error::new(
            field_default.span,
            format!(
                "#[kdl(field_default = {})] is not allowed on tuple structs",
                field_default.style
            ),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_input(src: &str) -> DeriveInput {
        syn::parse_str(src).unwrap()
    }

    #[test]
    fn field_default_is_struct_only() {
        let err = gen_kdl_node(parse_input(
            "#[kdl(field_default = child)]
            enum E {
                #[kdl(name = \"a\")]
                A { #[kdl(argument)] x: i64 },
            }",
        ))
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            "#[kdl(field_default = ...)] is only allowed on structs",
        );

        let err = gen_kdl_node(parse_input(
            "enum E {
                #[kdl(name = \"a\", field_default = child)]
                A { x: i64 },
            }",
        ))
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            "#[kdl(field_default = ...)] is only allowed on structs",
        );
    }

    #[test]
    fn default_is_struct_only() {
        let err = gen_kdl_node(parse_input(
            "#[kdl(default)]
            enum E {
                #[kdl(name = \"a\")]
                A { #[kdl(argument)] x: i64 },
            }",
        ))
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            "#[kdl(default)] is only allowed on structs",
        );

        let err = gen_kdl_node(parse_input(
            "enum E {
                #[kdl(name = \"a\", default)]
                A { #[kdl(argument)] x: i64 },
            }",
        ))
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            "#[kdl(default)] is only allowed on structs",
        );
    }

    #[test]
    fn default_value_form_and_duplicate_are_rejected_on_structs() {
        let err = gen_kdl_node_contents(parse_input(
            "#[kdl(default = 1)]
            struct S { #[kdl(argument)] x: i64 }",
        ))
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            "#[kdl(default = ...)] is not allowed on structs; use #[kdl(default)]",
        );

        let err = gen_kdl_node_contents(parse_input(
            "#[kdl(default)]
            #[kdl(default)]
            struct S { #[kdl(argument)] x: i64 }",
        ))
        .unwrap_err();
        assert_eq!(err.to_string(), "duplicate #[kdl(default)] attribute",);
    }

    #[test]
    fn struct_default_works_on_tuple_and_doc_structs() {
        gen_kdl_node_contents(parse_input(
            "#[kdl(default)]
            struct S;",
        ))
        .unwrap();

        gen_kdl_node_contents(parse_input(
            "#[kdl(field_default = argument, default)]
            struct S(i64);",
        ))
        .unwrap();

        gen_kdl_node(parse_input(
            "#[kdl(name = \"s\", field_default = argument, default)]
            struct S(i64);",
        ))
        .unwrap();

        gen_kdl_doc(parse_input(
            "#[kdl(field_default = child, default)]
            struct S { a: i64 }",
        ))
        .unwrap();
    }

    #[test]
    fn named_field_defaults_are_rejected_on_tuple_structs() {
        let err = gen_kdl_node_contents(parse_input(
            "#[kdl(field_default = child)]
            struct S(i64);",
        ))
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            "#[kdl(field_default = child)] is not allowed on tuple structs",
        );

        let err = gen_kdl_node_contents(parse_input(
            "#[kdl(field_default = property)]
            struct S(i64);",
        ))
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            "#[kdl(field_default = property)] is not allowed on tuple structs",
        );

        gen_kdl_node_contents(parse_input(
            "#[kdl(field_default = argument)]
            struct S(i64);",
        ))
        .unwrap();

        gen_kdl_node_contents(parse_input(
            "#[kdl(field_default = skip)]
            struct S(#[kdl(argument)] i64);",
        ))
        .unwrap();
    }

    #[test]
    fn doc_field_default_allows_child_and_skip() {
        for style in ["argument", "property"] {
            let err = gen_kdl_doc(parse_input(&format!(
                "#[kdl(field_default = {style})]
                struct S {{ a: i64 }}"
            )))
            .unwrap_err();
            assert_eq!(
                err.to_string(),
                "only #[kdl(field_default = child)] and #[kdl(field_default = skip)] are allowed with #[derive(Doc)]",
            );
        }

        gen_kdl_doc(parse_input(
            "#[kdl(field_default = child)]
            struct S { a: i64, #[kdl(skip)] b: i64 }",
        ))
        .unwrap();

        gen_kdl_doc(parse_input(
            "#[kdl(field_default = skip)]
            struct S { #[kdl(child(\"a\"))] a: i64, b: i64 }",
        ))
        .unwrap();
    }

    #[test]
    fn postprocess_is_accepted_on_structs_and_enums() {
        gen_kdl_node_contents(parse_input(
            "#[kdl(postprocess = fix_up)]
            struct S { #[kdl(argument)] a: i64 }",
        ))
        .unwrap();

        gen_kdl_node(parse_input(
            "#[kdl(postprocess = fix_up)]
            enum E {
                #[kdl(name = \"a\")]
                A { #[kdl(argument)] x: i64 },
                #[kdl(name = \"b\")]
                B,
            }",
        ))
        .unwrap();
    }

    #[test]
    fn duplicate_postprocess_is_rejected() {
        let err = gen_kdl_node_contents(parse_input(
            "#[kdl(postprocess = a, postprocess = b)]
            struct S { #[kdl(argument)] x: i64 }",
        ))
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            "duplicate #[kdl(postprocess = ...)] attribute",
        );
    }

    #[test]
    fn postprocess_is_rejected_on_enum_variants() {
        let err = gen_kdl_node(parse_input(
            "enum E {
                #[kdl(name = \"a\", postprocess = fix_up)]
                A { #[kdl(argument)] x: i64 },
            }",
        ))
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            "#[kdl(postprocess = ...)] is not allowed on enum variants",
        );
    }
}
