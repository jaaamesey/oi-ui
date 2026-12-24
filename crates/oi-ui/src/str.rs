//! Text that is cheap to clone.
use alloc::{rc::Rc, string::String};
use core::{
    fmt,
    ops::{AddAssign, Deref},
};

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Str(Rc<str>);

impl Str {
    /// This, or something else if it's empty.
    pub fn or(&self, other: impl Into<Str>) -> Str {
        if self.is_empty() { other.into() } else { self.clone() }
    }
}
impl Default for Str {
    fn default() -> Self {
        "".into()
    }
}
impl Deref for Str {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0
    }
}
impl AsRef<str> for Str {
    fn as_ref(&self) -> &str {
        &self.0
    }
}
impl fmt::Debug for Str {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        fmt::Debug::fmt(&**self, f)
    }
}
impl fmt::Display for Str {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.pad(self)
    }
}
impl From<&str> for Str {
    fn from(s: &str) -> Self {
        Str(s.into())
    }
}
impl From<String> for Str {
    fn from(s: String) -> Self {
        Str(s.into())
    }
}
impl From<fmt::Arguments<'_>> for Str {
    fn from(a: fmt::Arguments) -> Self {
        alloc::fmt::format(a).into()
    }
}
impl PartialEq<str> for Str {
    fn eq(&self, o: &str) -> bool {
        **self == *o
    }
}
impl PartialEq<&str> for Str {
    fn eq(&self, o: &&str) -> bool {
        **self == **o
    }
}
impl AddAssign<&str> for Str {
    fn add_assign(&mut self, o: &str) {
        *self = alloc::format!("{self}{o}").into()
    }
}
impl AddAssign<Str> for Str {
    fn add_assign(&mut self, o: Str) {
        *self += &*o
    }
}
