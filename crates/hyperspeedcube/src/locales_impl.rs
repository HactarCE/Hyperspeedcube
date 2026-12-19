use std::borrow::Cow;

impl crate::locales::Count {
    pub fn with(self, n: usize) -> Cow<'static, str> {
        match n {
            0 => self.zero.into(),
            1 => self.one.into(),
            _ => self.many.with(&n.to_string()).into(),
        }
    }
}
