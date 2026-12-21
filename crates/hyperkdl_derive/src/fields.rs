use std::collections::HashSet;

use proc_macro2::{Span, TokenStream};
use quote::{format_ident, quote};

/// Field of a struct or enum variant.
pub(crate) struct KdlField<'a> {
    /// Identifier for use in generated code.
    pub ident: syn::Ident,
    /// Parsed field from the struct or enum variant.
    pub field: &'a syn::Field,
    /// Field attributes.
    pub attrs: crate::attrs::KdlFieldAttrs,
}
impl KdlField<'_> {
    pub fn human_string(&self) -> String {
        match &self.attrs.style {
            KdlFieldStyle::Argument(i) => format!("argument #{}", i + 1),
            KdlFieldStyle::Property(k) => format!("property {k:?}"),
            KdlFieldStyle::ChildNode(k) => format!("child node {k:?}"),
            KdlFieldStyle::Children => "children".to_string(),
            KdlFieldStyle::Skip => "skipped field".to_string(),
        }
    }

    pub fn proxy_fn(&self, trait_name: &str, fn_name: &str) -> TokenStream {
        match &self.attrs.proxy {
            Some(proxy_type) => {
                let proxy_trait_name = format_ident!("{trait_name}Proxy");
                let proxy_fn_name = format_ident!("proxy_{fn_name}");
                let ty = self.proxy_target_ty();
                quote!(<#proxy_type as ::hyperkdl::#proxy_trait_name<#ty>>::#proxy_fn_name)
            }
            None => {
                let trait_name = format_ident!("{trait_name}");
                let fn_name = format_ident!("{fn_name}");
                quote!(::hyperkdl::#trait_name::#fn_name)
            }
        }
    }

    /// Type parameter of the schema/proxy trait for this field.
    fn proxy_target_ty(&self) -> TokenStream {
        // For `Option<T>` (`optional`) and `Vec<T>` (`children`), the schema
        // trait is implemented for the inner type `T`, not the wrapper.
        if self.attrs.optional || matches!(self.attrs.style, KdlFieldStyle::Children) {
            single_type_arg(&self.field.ty)
        } else {
            Some(&self.field.ty)
        }
        .map(|ty| quote!(#ty))
        .unwrap_or(quote!(_)) // infer type
    }
}

/// Returns `T` if `ty` is a path with a single generic type argument; e.g.,
/// `Option<T>` or `Vec<T>`.
fn single_type_arg(ty: &syn::Type) -> Option<&syn::Type> {
    if let syn::Type::Path(type_path) = ty
        && type_path.qself.is_none()
        && let syn::PathArguments::AngleBracketed(args) = &type_path.path.segments.last()?.arguments
    {
        let mut type_args = args.args.iter().filter_map(|arg| match arg {
            syn::GenericArgument::Type(ty) => Some(ty),
            _ => None,
        });
        let inner = type_args.next()?;
        if type_args.next().is_some() {
            return None;
        }
        Some(inner)
    } else {
        None
    }
}

/// How to represent a field of a struct or enum variant in KDL.
pub(crate) enum KdlFieldStyle {
    /// Argument with an index
    Argument(usize),
    /// Property with a name
    Property(String),
    /// Child node with a name
    ChildNode(String),
    /// Multiple children
    Children,
    /// Do not represent in KDL
    Skip,
}

pub(crate) fn parse_fields(
    fields: &syn::Fields,
    field_default: Option<crate::attrs::FieldDefaultAttr>,
    infer_default: Option<Span>,
) -> syn::Result<Vec<KdlField<'_>>> {
    let mut arg_index = 0;
    let ret = fields
        .iter()
        .enumerate()
        .map(|(i, field)| {
            let ident = syn::Ident::new(&format!("prop_{i}"), Span::call_site());
            let attrs = crate::attrs::parse_kdl_field_attrs(
                &mut arg_index,
                field,
                field_default,
                infer_default,
            )?;
            Ok(KdlField {
                ident,
                field,
                attrs,
            })
        })
        .collect::<syn::Result<Vec<_>>>()?;

    let mut property_names = HashSet::new();
    let mut child_names = HashSet::new();
    let mut children_field = None;
    for field in &ret {
        match &field.attrs.style {
            KdlFieldStyle::Property(name) => {
                if !property_names.insert(name) {
                    return Err(syn::Error::new_spanned(
                        field.field,
                        format!("duplicate property name {name:?}"),
                    ));
                }
            }
            KdlFieldStyle::ChildNode(name) => {
                if !child_names.insert(name) {
                    return Err(syn::Error::new_spanned(
                        field.field,
                        format!("duplicate child node name {name:?}"),
                    ));
                }
            }
            KdlFieldStyle::Children => {
                if children_field.is_some() {
                    return Err(syn::Error::new_spanned(
                        field.field,
                        "multiple #[kdl(children)] is not allowed",
                    ));
                }
                children_field = Some(field);
            }
            KdlFieldStyle::Argument(_) | KdlFieldStyle::Skip => (),
        }
    }

    Ok(ret)
}

pub(crate) fn assert_only_children(fields: &[KdlField<'_>]) -> syn::Result<()> {
    for field in fields {
        if !matches!(
            field.attrs.style,
            KdlFieldStyle::ChildNode(_) | KdlFieldStyle::Children | KdlFieldStyle::Skip
        ) {
            return Err(syn::Error::new_spanned(
                field.field,
                "only #[kdl(child(...))], #[kdl(children)], and #[kdl(skip)] are allowed with #[derive(Doc)]",
            ));
        }
    }
    Ok(())
}

pub(crate) fn find_overflow_children_field<'a, 'b>(
    fields: &'a [KdlField<'b>],
) -> Option<&'a KdlField<'b>> {
    fields
        .iter()
        .find(|field| matches!(field.attrs.style, KdlFieldStyle::Children))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_struct_fields(src: &str) -> syn::Result<Vec<String>> {
        let input: syn::DeriveInput = syn::parse_str(src).unwrap();
        let syn::Data::Struct(data) = input.data else {
            panic!("expected struct");
        };
        let struct_attrs = crate::attrs::parse_kdl_struct_attrs(&input.attrs)?;
        let fields = parse_fields(
            &data.fields,
            struct_attrs.field_default,
            struct_attrs.infer_default,
        )?;
        Ok(fields.iter().map(KdlField::human_string).collect())
    }

    #[test]
    fn single_type_arg_unwraps_single_generic_argument() {
        use quote::ToTokens;

        let token_string = |ty: syn::Type| {
            single_type_arg(&ty)
                .map(ToTokens::to_token_stream)
                .map(|t| t.to_string())
        };
        assert_eq!(
            token_string(syn::parse_quote!(Option<i64>)),
            Some("i64".to_string()),
        );
        assert_eq!(
            token_string(syn::parse_quote!(Vec<MyType>)),
            Some("MyType".to_string()),
        );
        assert_eq!(
            token_string(syn::parse_quote!(Option<&'a MyType>)),
            Some("& 'a MyType".to_string()),
        );

        assert_eq!(token_string(syn::parse_quote!(i64)), None);
        assert_eq!(token_string(syn::parse_quote!(Result<i64, String>)), None);
        assert_eq!(token_string(syn::parse_quote!(<T as Trait>::Assoc)), None);
    }

    #[test]
    fn duplicate_property_names_are_rejected() {
        let err = parse_struct_fields(
            "struct S {
                #[kdl(property(\"x\"))]
                a: i64,
                #[kdl(property(\"x\"))]
                b: i64,
            }",
        )
        .unwrap_err();
        assert_eq!(err.to_string(), "duplicate property name \"x\"");
    }

    #[test]
    fn duplicate_child_names_are_rejected() {
        let err = parse_struct_fields(
            "struct S {
                #[kdl(child(\"x\"))]
                a: i64,
                #[kdl(child(\"x\"))]
                b: i64,
            }",
        )
        .unwrap_err();
        assert_eq!(err.to_string(), "duplicate child node name \"x\"");
    }

    #[test]
    fn same_name_for_property_and_child_is_allowed() {
        let fields = parse_struct_fields(
            "struct S {
                #[kdl(property(\"x\"))]
                a: i64,
                #[kdl(child(\"x\"))]
                b: i64,
            }",
        )
        .unwrap();
        assert_eq!(fields.len(), 2);
    }

    #[test]
    fn field_default_child_infers_names_and_allows_overrides() {
        let fields = parse_struct_fields(
            "#[kdl(field_default = child)]
            struct S {
                foo: i64,
                #[kdl(optional)]
                bar: Option<i64>,
                #[kdl(property(\"qux\"))]
                baz: i64,
                r#type: i64,
            }",
        )
        .unwrap();
        assert_eq!(
            fields,
            [
                "child node \"foo\"",
                "child node \"bar\"",
                "property \"qux\"",
                "child node \"type\"",
            ],
        );
    }

    #[test]
    fn field_default_property_infers_names() {
        let fields = parse_struct_fields(
            "#[kdl(field_default = property)]
            struct S {
                foo: i64,
                r#type: i64,
            }",
        )
        .unwrap();
        assert_eq!(fields, ["property \"foo\"", "property \"type\""]);
    }

    #[test]
    fn field_default_argument_assigns_indices_in_order() {
        let fields = parse_struct_fields(
            "#[kdl(field_default = argument)]
            struct S {
                a: i64,
                #[kdl(child(\"b\"))]
                b: i64,
                c: i64,
                #[kdl(argument)]
                d: i64,
            }",
        )
        .unwrap();
        assert_eq!(
            fields,
            [
                "argument #1",
                "child node \"b\"",
                "argument #2",
                "argument #3",
            ],
        );
    }

    #[test]
    fn inferred_raw_ident_conflicts_with_explicit_name() {
        let err = parse_struct_fields(
            "#[kdl(field_default = child)]
            struct S {
                r#type: i64,
                #[kdl(child(\"type\"))]
                ty: i64,
            }",
        )
        .unwrap_err();
        assert_eq!(err.to_string(), "duplicate child node name \"type\"");
    }

    #[test]
    fn optional_is_incompatible_with_inferred_argument() {
        let err = parse_struct_fields(
            "#[kdl(field_default = argument)]
            struct S {
                #[kdl(optional)]
                a: Option<i64>,
            }",
        )
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            "#[kdl(optional)] is not compatible with #[kdl(field_default = argument)]",
        );
    }

    #[test]
    fn field_default_is_rejected_on_fields() {
        let err = parse_struct_fields(
            "struct S {
                #[kdl(field_default = child)]
                a: i64,
            }",
        )
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            "invalid attribute #[kdl(field_default = ...)] for field",
        );
    }

    #[test]
    fn invalid_field_default_value_is_rejected() {
        let err = parse_struct_fields(
            "#[kdl(field_default = children)]
            struct S {
                a: i64,
            }",
        )
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            "invalid #[kdl(field_default = ...)] value \"children\"; expected `argument`, `property`, `child`, or `skip`",
        );
    }

    #[test]
    fn struct_default_applies_except_to_optional_fields() {
        let input: syn::DeriveInput = syn::parse_str(
            "#[kdl(field_default = property, default)]
            struct S {
                a: i64,
                #[kdl(optional)]
                b: Option<i64>,
                #[kdl(default = 7)]
                c: i64,
                #[kdl(skip)]
                d: String,
            }",
        )
        .unwrap();
        let syn::Data::Struct(data) = input.data else {
            panic!("expected struct");
        };
        let struct_attrs = crate::attrs::parse_kdl_struct_attrs(&input.attrs).unwrap();
        let fields = parse_fields(
            &data.fields,
            struct_attrs.field_default,
            struct_attrs.infer_default,
        )
        .unwrap();
        let a_default = fields[0].attrs.default_value.as_ref().unwrap().to_string();
        assert!(a_default.contains("Default"), "{a_default}");
        assert!(fields[1].attrs.optional);
        assert!(fields[1].attrs.default_value.is_none());
        let c_default = fields[2].attrs.default_value.as_ref().unwrap().to_string();
        assert_eq!(c_default, "7");
        let d_default = fields[3].attrs.default_value.as_ref().unwrap().to_string();
        assert!(d_default.contains("Default"), "{d_default}");
    }

    #[test]
    fn struct_default_does_not_allow_explicit_optional_default() {
        let err = parse_struct_fields(
            "#[kdl(field_default = property, default)]
            struct S {
                #[kdl(optional, default = None)]
                a: Option<i64>,
            }",
        )
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            "#[kdl(optional)] and #[kdl(default)] are mutually exclusive",
        );
    }

    #[test]
    fn skip_is_parsed_and_infers_default() {
        let input: syn::DeriveInput = syn::parse_str(
            "struct S {
                #[kdl(skip)]
                a: String,
                #[kdl(skip, default = 42)]
                b: i64,
            }",
        )
        .unwrap();
        let syn::Data::Struct(data) = input.data else {
            panic!("expected struct");
        };
        let fields = parse_fields(&data.fields, None, None).unwrap();
        assert_eq!(
            fields
                .iter()
                .map(KdlField::human_string)
                .collect::<Vec<_>>(),
            ["skipped field", "skipped field"],
        );
        let a_default = fields[0].attrs.default_value.as_ref().unwrap().to_string();
        assert!(a_default.contains("Default"), "{a_default}");
        let b_default = fields[1].attrs.default_value.as_ref().unwrap().to_string();
        assert_eq!(b_default, "42");
    }

    #[test]
    fn skip_does_not_consume_argument_index() {
        let fields = parse_struct_fields(
            "#[kdl(field_default = argument)]
            struct S {
                #[kdl(skip)]
                a: i64,
                b: i64,
            }",
        )
        .unwrap();
        assert_eq!(fields, ["skipped field", "argument #1"]);
    }

    #[test]
    fn field_default_skip_applies_to_fields() {
        let fields = parse_struct_fields(
            "#[kdl(field_default = skip)]
            struct S {
                a: i64,
                #[kdl(argument)]
                b: i64,
            }",
        )
        .unwrap();
        assert_eq!(fields, ["skipped field", "argument #1"]);
    }

    #[test]
    fn skip_is_rejected_on_structs() {
        let err = parse_struct_fields(
            "#[kdl(skip)]
            struct S {
                #[kdl(skip)]
                a: i64,
            }",
        )
        .unwrap_err();
        assert_eq!(err.to_string(), "invalid attribute #[kdl(skip)] for struct");
    }

    #[test]
    fn skip_is_incompatible_with_optional() {
        let err = parse_struct_fields(
            "struct S {
                #[kdl(skip, optional)]
                a: Option<i64>,
            }",
        )
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            "#[kdl(optional)] is not compatible with #[kdl(skip)]",
        );

        let err = parse_struct_fields(
            "#[kdl(field_default = skip)]
            struct S {
                #[kdl(optional)]
                a: Option<i64>,
            }",
        )
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            "#[kdl(optional)] is not compatible with #[kdl(field_default = skip)]",
        );
    }

    #[test]
    fn skip_is_incompatible_with_proxy() {
        let err = parse_struct_fields(
            "struct S {
                #[kdl(skip, proxy = MyProxy)]
                a: i64,
            }",
        )
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            "#[kdl(proxy = ...)] is not compatible with #[kdl(skip)]",
        );

        let err = parse_struct_fields(
            "#[kdl(field_default = skip)]
            struct S {
                #[kdl(proxy = MyProxy)]
                a: i64,
            }",
        )
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            "#[kdl(proxy = ...)] is not compatible with #[kdl(field_default = skip)]",
        );
    }

    #[test]
    fn field_postprocess_is_parsed() {
        use quote::ToTokens;

        let input: syn::DeriveInput = syn::parse_str(
            "struct S {
                #[kdl(argument, postprocess = fix_up)]
                a: i64,
                #[kdl(argument, postprocess = |v, _span, _ctx| Some(v))]
                b: i64,
            }",
        )
        .unwrap();
        let syn::Data::Struct(data) = input.data else {
            panic!("expected struct");
        };
        let fields = parse_fields(&data.fields, None, None).unwrap();
        let a = fields[0].attrs.postprocess.as_ref().unwrap();
        assert_eq!(a.expr.to_token_stream().to_string(), "fix_up");
        let b = fields[1].attrs.postprocess.as_ref().unwrap();
        assert!(b.expr.to_token_stream().to_string().contains('|'));
    }

    #[test]
    fn duplicate_field_postprocess_is_rejected() {
        let err = parse_struct_fields(
            "struct S {
                #[kdl(argument, postprocess = a, postprocess = b)]
                x: i64,
            }",
        )
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            "duplicate #[kdl(postprocess = ...)] attribute",
        );
    }

    #[test]
    fn postprocess_is_incompatible_with_skip() {
        let err = parse_struct_fields(
            "struct S {
                #[kdl(skip, postprocess = fix_up)]
                a: i64,
            }",
        )
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            "#[kdl(postprocess = ...)] is not compatible with #[kdl(skip)]",
        );

        let err = parse_struct_fields(
            "#[kdl(field_default = skip)]
            struct S {
                #[kdl(postprocess = fix_up)]
                a: i64,
            }",
        )
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            "#[kdl(postprocess = ...)] is not compatible with #[kdl(field_default = skip)]",
        );
    }

    #[test]
    fn duplicate_field_default_is_rejected() {
        let err = parse_struct_fields(
            "#[kdl(field_default = child)]
            #[kdl(field_default = property)]
            struct S {
                a: i64,
            }",
        )
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            "duplicate #[kdl(field_default = ...)] attribute",
        );
    }
}
