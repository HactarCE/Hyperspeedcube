use std::fmt;

use proc_macro2::{Span, TokenStream};
use quote::{ToTokens, quote};
use syn::Token;
use syn::spanned::Spanned;

use crate::fields::KdlFieldStyle;

pub(crate) struct StructAttrs {
    pub node_name: Option<String>,
}

pub(crate) fn parse_kdl_struct_attrs(attrs: &[syn::Attribute]) -> syn::Result<StructAttrs> {
    let mut node_name = None;
    for SpannedKdlAttr { attr, span } in find_kdl_attrs(attrs)? {
        match attr {
            KdlAttr::Name(name) => {
                if node_name.is_some() {
                    return Err(syn::Error::new(
                        span,
                        "duplicate #[kdl(name = ...)] attribute",
                    ));
                }
                node_name = Some(name);
            }
            other => {
                return Err(syn::Error::new(
                    span,
                    format!("invalid attribute {other} for struct"),
                ));
            }
        }
    }
    Ok(StructAttrs { node_name })
}

pub(crate) struct KdlFieldAttrs {
    /// How to represent the field in KDL.
    pub style: KdlFieldStyle,
    /// Whether the field is optional.
    pub optional: bool,
    /// Default value (skip serializing if equal).
    ///
    /// Not allowed with `optional = true`.
    pub default_value: Option<TokenStream>,
    /// Proxy type to use.
    pub proxy: Option<syn::Type>,
}

pub(crate) fn parse_kdl_field_attrs(
    arg_index: &mut usize,
    field: &syn::Field,
) -> syn::Result<KdlFieldAttrs> {
    let mut style = None;
    let mut optional = false;
    let mut optional_span = None;
    let mut default_value = None;
    let mut proxy = None;
    for SpannedKdlAttr { attr, span } in find_kdl_attrs(&field.attrs)? {
        match attr {
            KdlAttr::Argument => {
                set_style(&mut style, KdlFieldStyle::Argument(*arg_index), span)?;
                *arg_index += 1;
            }
            KdlAttr::Property(name) => {
                set_style(&mut style, KdlFieldStyle::Property(name), span)?;
            }
            KdlAttr::Child(name) => {
                set_style(&mut style, KdlFieldStyle::ChildNode(name), span)?;
            }
            KdlAttr::Children => {
                set_style(&mut style, KdlFieldStyle::Children, span)?;
            }
            KdlAttr::Optional => {
                if optional {
                    return Err(syn::Error::new(
                        span,
                        "duplicate #[kdl(optional)] attribute",
                    ));
                }
                optional = true;
                optional_span = Some(span);
            }
            KdlAttr::Default(expr) => {
                if default_value.is_some() {
                    return Err(syn::Error::new(
                        span,
                        "duplicate #[kdl(default = ...)] attribute",
                    ));
                }
                let ty = &field.ty;
                default_value = Some(match expr {
                    Some(expr) => expr.to_token_stream(),
                    None => quote!(<#ty as ::std::default::Default>::default()),
                });
            }
            KdlAttr::Proxy(ty) => {
                if proxy.is_some() {
                    return Err(syn::Error::new(
                        span,
                        "duplicate #[kdl(proxy = ...)] attribute",
                    ));
                }
                proxy = Some(ty);
            }
            KdlAttr::Name(_) => {
                return Err(syn::Error::new(
                    span,
                    "invalid attribute #[kdl(name = ...)] for field",
                ));
            }
        }
    }

    if optional && default_value.is_some() {
        return Err(syn::Error::new(
            optional_span.unwrap_or_else(Span::call_site),
            "#[kdl(optional)] and #[kdl(default)] are mutually exclusive",
        ));
    }

    if optional && matches!(style, Some(KdlFieldStyle::Argument(_))) {
        return Err(syn::Error::new(
            optional_span.unwrap_or_else(Span::call_site),
            "#[kdl(optional)] is not compatible with #[kdl(argument)]",
        ));
    }

    Ok(KdlFieldAttrs {
        style: style.ok_or_else(|| {
            syn::Error::new_spanned(
                field,
                "field is missing #[kdl(...)] attribute specifying how to serialize it",
            )
        })?,
        optional,
        default_value,
        proxy,
    })
}

fn set_style(
    style: &mut Option<KdlFieldStyle>,
    new_style: KdlFieldStyle,
    span: Span,
) -> syn::Result<()> {
    if style.is_some() {
        return Err(syn::Error::new(span, "conflicting #[kdl] attributes"));
    }
    *style = Some(new_style);
    Ok(())
}

struct SpannedKdlAttr {
    attr: KdlAttr,
    span: Span,
}

fn find_kdl_attrs(attrs: &[syn::Attribute]) -> syn::Result<Vec<SpannedKdlAttr>> {
    let mut ret = vec![];
    for attr in attrs {
        if !attr.meta.path().is_ident("kdl") {
            continue;
        }
        attr.parse_nested_meta(|meta| {
            let span = meta.path.span();
            let key = meta
                .path
                .get_ident()
                .ok_or_else(|| meta.error("invalid #[kdl(...)] attribute"))?
                .to_string();
            let attr = match key.as_str() {
                "name" => KdlAttr::Name(parse_lit_str_value(&meta, "name")?),
                "argument" => {
                    parse_path_only(&meta, "argument")?;
                    KdlAttr::Argument
                }
                "property" => KdlAttr::Property(parse_parenthesized_lit_str(&meta, "property")?),
                "child" => KdlAttr::Child(parse_parenthesized_lit_str(&meta, "child")?),
                "children" => {
                    parse_path_only(&meta, "children")?;
                    KdlAttr::Children
                }
                "optional" => {
                    parse_path_only(&meta, "optional")?;
                    KdlAttr::Optional
                }
                "default" => {
                    if meta.input.peek(Token![=]) {
                        KdlAttr::Default(Some(meta.value()?.parse()?))
                    } else if is_end_of_attr(&meta.input) {
                        KdlAttr::Default(None)
                    } else {
                        return Err(meta.error("invalid form of #[kdl(default)]"));
                    }
                }
                "proxy" => KdlAttr::Proxy(meta.value()?.parse()?),
                key => {
                    return Err(meta.error(format!("unknown #[kdl(...)] attribute {key:?}")));
                }
            };
            ret.push(SpannedKdlAttr { attr, span });
            Ok(())
        })?;
    }
    Ok(ret)
}

fn is_end_of_attr(input: &syn::parse::ParseStream<'_>) -> bool {
    input.is_empty() || input.peek(Token![,])
}

fn parse_path_only(meta: &syn::meta::ParseNestedMeta<'_>, attr_name: &str) -> syn::Result<()> {
    if is_end_of_attr(&meta.input) {
        Ok(())
    } else {
        Err(meta.error(format!("invalid form of #[kdl({attr_name})]")))
    }
}

fn parse_lit_str_value(
    meta: &syn::meta::ParseNestedMeta<'_>,
    attr_name: &str,
) -> syn::Result<String> {
    let value = meta.value()?;
    let lit: syn::LitStr = value.parse()?;
    if is_end_of_attr(&value) {
        Ok(lit.value())
    } else {
        Err(value.error(format!(
            "#[kdl({attr_name} = ...)] requires a string literal"
        )))
    }
}

fn parse_parenthesized_lit_str(
    meta: &syn::meta::ParseNestedMeta<'_>,
    attr_name: &str,
) -> syn::Result<String> {
    let content;
    syn::parenthesized!(content in meta.input);
    let lit: syn::LitStr = content.parse()?;
    if !content.is_empty() {
        return Err(content.error(format!(
            "#[kdl({attr_name}(...))] requires a string literal"
        )));
    }
    Ok(lit.value())
}

enum KdlAttr {
    Name(String),

    Argument,
    Property(String),
    Child(String),
    Children,

    Optional,
    Default(Option<syn::Expr>),
    Proxy(syn::Type),
}
impl fmt::Display for KdlAttr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            KdlAttr::Name(name) => write!(f, "#[kdl(name = {name:?})]"),
            KdlAttr::Argument => write!(f, "#[kdl(argument)]"),
            KdlAttr::Property(name) => write!(f, "#[kdl(property({name:?}))]"),
            KdlAttr::Child(name) => write!(f, "#[kdl(child({name:?}))]"),
            KdlAttr::Children => write!(f, "#[kdl(children)]"),
            KdlAttr::Optional => write!(f, "#[kdl(optional)]"),
            KdlAttr::Default(None) => write!(f, "#[kdl(default)]"),
            KdlAttr::Default(Some(expr)) => {
                write!(f, "#[kdl(default = {})]", expr.to_token_stream())
            }
            KdlAttr::Proxy(ty) => write!(f, "#[kdl(proxy = {})]", ty.to_token_stream()),
        }
    }
}
