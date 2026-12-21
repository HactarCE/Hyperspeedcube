use std::fmt;

use proc_macro2::{Span, TokenStream};
use quote::{ToTokens, quote};
use syn::Token;
use syn::spanned::Spanned;

use crate::fields::KdlFieldStyle;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum KdlFieldDefault {
    Argument,
    Property,
    Child,
    Skip,
}
impl fmt::Display for KdlFieldDefault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Argument => "argument",
            Self::Property => "property",
            Self::Child => "child",
            Self::Skip => "skip",
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct FieldDefaultAttr {
    pub style: KdlFieldDefault,
    pub span: Span,
}

pub(crate) struct PostprocessAttr {
    pub expr: syn::Expr,
    pub span: Span,
}

pub(crate) struct StructAttrs {
    pub node_name: Option<String>,
    pub field_default: Option<FieldDefaultAttr>,
    pub infer_default: Option<Span>,
    pub postprocess: Option<PostprocessAttr>,
}

pub(crate) fn parse_kdl_struct_attrs(attrs: &[syn::Attribute]) -> syn::Result<StructAttrs> {
    let mut node_name = None;
    let mut field_default = None;
    let mut infer_default = None;
    let mut postprocess = None;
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
            KdlAttr::FieldDefault(style) => {
                if field_default.is_some() {
                    return Err(syn::Error::new(
                        span,
                        "duplicate #[kdl(field_default = ...)] attribute",
                    ));
                }
                field_default = Some(FieldDefaultAttr { style, span });
            }
            KdlAttr::Default(None) => {
                if infer_default.is_some() {
                    return Err(syn::Error::new(span, "duplicate #[kdl(default)] attribute"));
                }
                infer_default = Some(span);
            }
            KdlAttr::Default(Some(_)) => {
                return Err(syn::Error::new(
                    span,
                    "#[kdl(default = ...)] is not allowed on structs; use #[kdl(default)]",
                ));
            }
            KdlAttr::Postprocess(expr) => {
                if postprocess.is_some() {
                    return Err(syn::Error::new(
                        span,
                        "duplicate #[kdl(postprocess = ...)] attribute",
                    ));
                }
                postprocess = Some(PostprocessAttr { expr, span });
            }
            other => {
                return Err(syn::Error::new(
                    span,
                    format!("invalid attribute {other} for struct"),
                ));
            }
        }
    }
    Ok(StructAttrs {
        node_name,
        field_default,
        infer_default,
        postprocess,
    })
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
    /// Function to call on the field value after deserializing.
    pub postprocess: Option<PostprocessAttr>,
}

pub(crate) fn parse_kdl_field_attrs(
    arg_index: &mut usize,
    field: &syn::Field,
    field_default: Option<FieldDefaultAttr>,
    infer_default: Option<Span>,
) -> syn::Result<KdlFieldAttrs> {
    let mut style = None;
    let mut optional_span = None;
    let mut default_value = None;
    let mut proxy = None;
    let mut proxy_span = None;
    let mut postprocess = None;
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
            KdlAttr::Skip => {
                set_style(&mut style, KdlFieldStyle::Skip, span)?;
            }
            KdlAttr::Optional => {
                if optional_span.is_some() {
                    return Err(syn::Error::new(
                        span,
                        "duplicate #[kdl(optional)] attribute",
                    ));
                }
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
                proxy_span = Some(span);
            }
            KdlAttr::Postprocess(expr) => {
                if postprocess.is_some() {
                    return Err(syn::Error::new(
                        span,
                        "duplicate #[kdl(postprocess = ...)] attribute",
                    ));
                }
                postprocess = Some(PostprocessAttr { expr, span });
            }
            KdlAttr::Name(_) => {
                return Err(syn::Error::new(
                    span,
                    "invalid attribute #[kdl(name = ...)] for field",
                ));
            }
            KdlAttr::FieldDefault(_) => {
                return Err(syn::Error::new(
                    span,
                    "invalid attribute #[kdl(field_default = ...)] for field",
                ));
            }
        }
    }

    if let Some(optional_span) = optional_span
        && default_value.is_some()
    {
        return Err(syn::Error::new(
            optional_span,
            "#[kdl(optional)] and #[kdl(default)] are mutually exclusive",
        ));
    }

    if infer_default.is_some() && default_value.is_none() && optional_span.is_none() {
        let ty = &field.ty;
        default_value = Some(quote!(<#ty as ::std::default::Default>::default()));
    }

    let (style, inferred_from_field_default) = match style {
        Some(style) => (style, false),
        None => {
            let field_default = field_default.ok_or_else(|| {
                syn::Error::new_spanned(
                    field,
                    "field is missing #[kdl(...)] attribute specifying how to serialize it",
                )
            })?;
            let style = match field_default.style {
                KdlFieldDefault::Argument => {
                    let index = *arg_index;
                    *arg_index += 1;
                    KdlFieldStyle::Argument(index)
                }
                KdlFieldDefault::Property => {
                    KdlFieldStyle::Property(field_name(field).ok_or_else(|| {
                        syn::Error::new_spanned(
                            field,
                            "cannot infer property name for unnamed field",
                        )
                    })?)
                }
                KdlFieldDefault::Child => {
                    KdlFieldStyle::ChildNode(field_name(field).ok_or_else(|| {
                        syn::Error::new_spanned(
                            field,
                            "cannot infer child node name for unnamed field",
                        )
                    })?)
                }
                KdlFieldDefault::Skip => KdlFieldStyle::Skip,
            };
            (style, true)
        }
    };

    if let Some(optional_span) = optional_span
        && matches!(style, KdlFieldStyle::Argument(_))
    {
        return Err(syn::Error::new(
            optional_span,
            if inferred_from_field_default {
                "#[kdl(optional)] is not compatible with #[kdl(field_default = argument)]"
            } else {
                "#[kdl(optional)] is not compatible with #[kdl(argument)]"
            },
        ));
    }

    if matches!(style, KdlFieldStyle::Skip) {
        if let Some(optional_span) = optional_span {
            return Err(syn::Error::new(
                optional_span,
                if inferred_from_field_default {
                    "#[kdl(optional)] is not compatible with #[kdl(field_default = skip)]"
                } else {
                    "#[kdl(optional)] is not compatible with #[kdl(skip)]"
                },
            ));
        }
        if let Some(proxy_span) = proxy_span {
            return Err(syn::Error::new(
                proxy_span,
                if inferred_from_field_default {
                    "#[kdl(proxy = ...)] is not compatible with #[kdl(field_default = skip)]"
                } else {
                    "#[kdl(proxy = ...)] is not compatible with #[kdl(skip)]"
                },
            ));
        }
        if let Some(postprocess) = &postprocess {
            return Err(syn::Error::new(
                postprocess.span,
                if inferred_from_field_default {
                    "#[kdl(postprocess = ...)] is not compatible with #[kdl(field_default = skip)]"
                } else {
                    "#[kdl(postprocess = ...)] is not compatible with #[kdl(skip)]"
                },
            ));
        }
        if default_value.is_none() {
            let ty = &field.ty;
            default_value = Some(quote!(<#ty as ::std::default::Default>::default()));
        }
    }

    Ok(KdlFieldAttrs {
        style,
        optional: optional_span.is_some(),
        default_value,
        proxy,
        postprocess,
    })
}

fn field_name(field: &syn::Field) -> Option<String> {
    let name = field.ident.as_ref()?.to_string();
    Some(name.strip_prefix("r#").unwrap_or(&name).to_owned())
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
                "skip" => {
                    parse_path_only(&meta, "skip")?;
                    KdlAttr::Skip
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
                "postprocess" => {
                    let value = meta.value()?;
                    let expr: syn::Expr = value.parse()?;
                    if !is_end_of_attr(&value) {
                        return Err(value.error("#[kdl(postprocess = ...)] requires an expression"));
                    }
                    KdlAttr::Postprocess(expr)
                }
                "field_default" => KdlAttr::FieldDefault(parse_field_default(&meta)?),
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

fn parse_field_default(meta: &syn::meta::ParseNestedMeta<'_>) -> syn::Result<KdlFieldDefault> {
    let value = meta.value()?;
    let ident: syn::Ident = value.parse()?;
    if !is_end_of_attr(&value) {
        return Err(value.error("#[kdl(field_default = ...)] requires an identifier"));
    }
    match ident.to_string().as_str() {
        "argument" => Ok(KdlFieldDefault::Argument),
        "property" => Ok(KdlFieldDefault::Property),
        "child" => Ok(KdlFieldDefault::Child),
        "skip" => Ok(KdlFieldDefault::Skip),
        other => Err(syn::Error::new(
            ident.span(),
            format!(
                "invalid #[kdl(field_default = ...)] value {other:?}; expected `argument`, `property`, `child`, or `skip`"
            ),
        )),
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
    Skip,

    Optional,
    Default(Option<syn::Expr>),
    Proxy(syn::Type),
    Postprocess(syn::Expr),

    FieldDefault(KdlFieldDefault),
}
impl fmt::Display for KdlAttr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            KdlAttr::Name(name) => write!(f, "#[kdl(name = {name:?})]"),
            KdlAttr::Argument => write!(f, "#[kdl(argument)]"),
            KdlAttr::Property(name) => write!(f, "#[kdl(property({name:?}))]"),
            KdlAttr::Child(name) => write!(f, "#[kdl(child({name:?}))]"),
            KdlAttr::Children => write!(f, "#[kdl(children)]"),
            KdlAttr::Skip => write!(f, "#[kdl(skip)]"),
            KdlAttr::Optional => write!(f, "#[kdl(optional)]"),
            KdlAttr::Default(None) => write!(f, "#[kdl(default)]"),
            KdlAttr::Default(Some(expr)) => {
                write!(f, "#[kdl(default = {})]", expr.to_token_stream())
            }
            KdlAttr::Proxy(ty) => write!(f, "#[kdl(proxy = {})]", ty.to_token_stream()),
            KdlAttr::Postprocess(expr) => {
                write!(f, "#[kdl(postprocess = {})]", expr.to_token_stream())
            }
            KdlAttr::FieldDefault(style) => write!(f, "#[kdl(field_default = {style})]"),
        }
    }
}
