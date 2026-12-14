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
}

pub(crate) fn parse_fields(fields: &syn::Fields) -> syn::Result<Vec<KdlField<'_>>> {
    let mut arg_index = 0;
    let ret = fields
        .iter()
        .enumerate()
        .map(|(i, field)| {
            let ident = syn::Ident::new(&format!("prop_{i}"), Span::call_site());
            let attrs = crate::attrs::parse_kdl_field_attrs(&mut arg_index, field)?;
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
            KdlFieldStyle::Argument(_) => (),
        }
    }

    Ok(ret)
}

pub(crate) fn assert_only_children(fields: &[KdlField<'_>]) -> syn::Result<()> {
    for field in fields {
        if !matches!(
            field.attrs.style,
            KdlFieldStyle::ChildNode(_) | KdlFieldStyle::Children
        ) {
            return Err(syn::Error::new_spanned(
                field.field,
                "only #[kdl(child(...))] and #[kdl(children)] are allowed with #[derive(Doc)]",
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
        let fields = parse_fields(&data.fields)?;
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
}
