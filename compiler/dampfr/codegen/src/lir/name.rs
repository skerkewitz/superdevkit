//! Names of the LIR (mnemonics, symbols, owners) as small values: every different text exists once,
//! so two names are compared and hashed by their number, not their text.

use std::sync::{LazyLock, Mutex};

use dampfr_frontend::collections::HashMap;

/// A text that is kept once for the whole run. Copying one is free; the number is the order in
/// which the texts were first used and only says which texts are equal.
#[derive(Clone, Copy)]
pub struct Name {
    text: &'static str,
    id: u32,
}

static NAMES: LazyLock<Mutex<HashMap<&'static str, u32>>> = LazyLock::new(Mutex::default);

impl Name {
    pub fn new(text: &str) -> Self {
        // (a panic elsewhere leaves the map whole, and the compiler catches some)
        let mut names = NAMES.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((&text, &id)) = names.get_key_value(text) {
            return Name { text, id };
        }
        let id = u32::try_from(names.len()).expect("fewer than 2^32 names");
        let text: &'static str = Box::leak(text.into());
        names.insert(text, id);
        Name { text, id }
    }

    #[inline]
    pub fn as_str(&self) -> &'static str {
        self.text
    }
}

impl std::ops::Deref for Name {
    type Target = str;
    #[inline]
    fn deref(&self) -> &str {
        self.text
    }
}

impl PartialEq for Name {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}
impl Eq for Name {}

impl std::hash::Hash for Name {
    #[inline]
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        h.write_u32(self.id);
    }
}

impl PartialOrd for Name {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
/// The order of the texts.
impl Ord for Name {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.text.cmp(other.text)
    }
}

impl PartialEq<str> for Name {
    #[inline]
    fn eq(&self, other: &str) -> bool {
        self.text == other
    }
}
impl PartialEq<&str> for Name {
    #[inline]
    fn eq(&self, other: &&str) -> bool {
        self.text == *other
    }
}

impl From<&str> for Name {
    fn from(text: &str) -> Self {
        Name::new(text)
    }
}
impl From<String> for Name {
    fn from(text: String) -> Self {
        Name::new(&text)
    }
}
impl From<&String> for Name {
    fn from(text: &String) -> Self {
        Name::new(text)
    }
}

impl std::fmt::Display for Name {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.pad(self.text)
    }
}
impl std::fmt::Debug for Name {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(self.text, f)
    }
}

#[cfg(test)]
mod tests {
    use super::Name;

    #[test]
    fn equal_texts_are_one_name_and_the_order_is_the_texts() {
        let (b, a) = (Name::new("name_b"), Name::new("name_a"));
        assert_eq!(b, Name::from("name_b".to_string()));
        assert!(a < b && a != b && a == "name_a");
        assert_eq!(format!("{a:8}|{a:?}"), "name_a  |\"name_a\"");
    }
}
