use std::sync::Arc;

use arcstr::Substr;

#[macro_use]
mod type_of;
#[macro_use]
mod from_value;
#[macro_use]
mod to_value;
mod notation;

pub use from_value::{FromValue, FromValueRef};
pub use type_of::{TypeOf, hps_ty};

use crate::{FnValue, Map, Result, Span, Type, Value, ValueData};

impl Value {
    /// Takes ownership of the value and returns `T` or a type error.
    ///
    /// Use this for non-`Copy` types that are contained directly in [`Value`].
    pub fn to<T: FromValue>(self) -> Result<T> {
        T::from_value(self)
    }
    /// Takes a reference to the value and returns `T` or a type error.
    ///
    /// Use this for `Copy` types. For references, see [`Value::as_ref()`].
    pub fn ref_to<'a, T: FromValueRef<'a>>(&'a self) -> Result<T> {
        T::from_value_ref(self)
    }
    /// Takes a reference to the value and returns `&T` or a type error.
    ///
    /// Use this for references to non-`Copy` types.
    /// [`Value::as_ref::<T>()`][Self::as_ref] is equivalent to
    /// [`Value::ref_to::<&T>()`][Self::ref_to].
    pub fn as_ref<'a, T: ?Sized>(&'a self) -> Result<&'a T>
    where
        &'a T: FromValueRef<'a>,
    {
        self.ref_to()
    }
    /// Takes a reference to `&T` from the value and clones it, returning `T` or
    /// a type error.
    ///
    /// Use this for non-`Copy` types that you want to clone without taking
    /// ownership of the original value.
    pub fn clone_to<'a, T: 'a + Clone>(&'a self) -> Result<T>
    where
        &'a T: FromValueRef<'a>,
    {
        self.as_ref::<T>().cloned()
    }

    /// Takes ownership of the value, gets `Arc<T>`, and unwraps or clones the
    /// containing value. Returns `T` or a type error.
    ///
    /// Use this for types contained in an [`Arc`] inside [`Value`] when you
    /// need ownership of the contents.
    pub fn unwrap_or_clone_arc<T: Clone>(self) -> Result<T>
    where
        Arc<T>: FromValue,
    {
        self.to::<Arc<T>>().map(Arc::unwrap_or_clone)
    }

    /// Returns the function. If the value was `null`, replaces it with a new
    /// function with the given name. If the value was anything else, returns an
    /// error.
    pub fn as_func_mut(&mut self, span: Span, name: Option<Substr>) -> Result<&mut FnValue> {
        if self.is_null() {
            *self = ValueData::Fn(Arc::new(FnValue::new(name))).at(span);
        } else if !self.is::<FnValue>() {
            return Err(self.type_error(Type::Fn.optional()));
        }
        match &mut self.data {
            ValueData::Fn(f) => Ok(Arc::make_mut(f)),
            _ => unreachable!(),
        }
    }

    /// Returns the map. If the value was `null`, replaces it with a new map
    /// from the given span. If the value was anything else, returns an error.
    pub(crate) fn as_map_mut(&mut self, span: Span) -> Result<&mut Map> {
        if self.is_null() {
            *self = ValueData::Map(Arc::new(Map::new())).at(span);
        } else if !self.is::<Map>() {
            return Err(self.type_error(Type::Map.optional()));
        }
        match &mut self.data {
            ValueData::Map(m) => Ok(Arc::make_mut(m)),
            _ => unreachable!(),
        }
    }

    /// Takes ownership of the value and returns an array from a List, or an
    /// error if the value is not an array of the correct length,.
    pub fn to_array<const N: usize>(self) -> Result<[Value; N]> {
        self.to()
    }

    /// Returns whether the value is the given type.
    pub fn is<T: ?Sized>(&self) -> bool
    where
        for<'a> &'a T: FromValueRef<'a>,
    {
        self.as_ref::<T>().is_ok()
    }
}

/// Type union of `List[T] | T | Null` stored as `Vec<T>`.
pub struct ListOrVal<T>(pub Vec<T>);

impl<T: TypeOf> TypeOf for ListOrVal<T> {
    fn hps_ty() -> Type {
        Type::List(Some(Box::new(T::hps_ty()))) | T::hps_ty()
    }
}

impl<'a, T: FromValueRef<'a>> FromValueRef<'a> for ListOrVal<T> {
    fn from_value_ref(value: &'a Value) -> Result<Self> {
        if value.is_null() {
            Ok(Self(vec![]))
        } else if let Ok(list) = value.ref_to::<Vec<T>>() {
            Ok(Self(list))
        } else if let Ok(v) = value.ref_to() {
            Ok(Self(vec![v]))
        } else {
            Err(value.type_error(Self::hps_ty()))
        }
    }
}

impl<T: FromValue> FromValue for ListOrVal<T> {
    fn from_value(value: Value) -> Result<Self> {
        if value.is_null() {
            Ok(Self(vec![]))
        } else if value.is::<[_]>() {
            Ok(Self(value.to()?))
        } else if let Ok(v) = value.clone().to() {
            Ok(Self(vec![v]))
        } else {
            Err(value.type_error(Self::hps_ty()))
        }
    }
}

impl<T> From<Vec<T>> for ListOrVal<T> {
    fn from(value: Vec<T>) -> Self {
        Self(value)
    }
}
