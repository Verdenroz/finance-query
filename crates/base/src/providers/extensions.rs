//! [`Extensions`]: typed values a provider factory shares with its [`ProviderSet`](super::ProviderSet).

use std::any::{Any, TypeId};
use std::sync::Arc;

/// Values keyed by type, one per type. Not part of the stable public API.
#[doc(hidden)]
#[derive(Default, Clone)]
pub struct Extensions {
    entries: Vec<(TypeId, Arc<dyn Any + Send + Sync>)>,
}

impl std::fmt::Debug for Extensions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Extensions")
            .field("len", &self.entries.len())
            .finish()
    }
}

impl Extensions {
    /// An empty slot.
    pub fn new() -> Self {
        Self::default()
    }

    /// Store `value`, replacing any existing value of the same type.
    pub fn insert<T: Send + Sync + 'static>(&mut self, value: Arc<T>) {
        let id = TypeId::of::<T>();
        match self.entries.iter_mut().find(|(k, _)| *k == id) {
            Some(entry) => entry.1 = value,
            None => self.entries.push((id, value)),
        }
    }

    /// The stored value of type `T`, if any.
    #[inline]
    pub fn get<T: Send + Sync + 'static>(&self) -> Option<Arc<T>> {
        let id = TypeId::of::<T>();
        self.entries
            .iter()
            .find(|(k, _)| *k == id)
            .and_then(|(_, v)| Arc::clone(v).downcast::<T>().ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn get_returns_inserted_value() {
        let mut ext = Extensions::new();
        ext.insert(Arc::new(7u32));
        assert_eq!(ext.get::<u32>().as_deref(), Some(&7));
    }

    #[test]
    fn insert_replaces_same_type() {
        let mut ext = Extensions::new();
        ext.insert(Arc::new(1u32));
        ext.insert(Arc::new(2u32));
        assert_eq!(ext.get::<u32>().as_deref(), Some(&2));
        assert_eq!(format!("{ext:?}"), "Extensions { len: 1 }");
    }

    #[test]
    fn get_missing_type_is_none() {
        let mut ext = Extensions::new();
        ext.insert(Arc::new(1u32));
        assert!(ext.get::<String>().is_none());
    }

    #[test]
    fn distinct_types_coexist() {
        let mut ext = Extensions::new();
        ext.insert(Arc::new(1u32));
        ext.insert(Arc::new("a".to_string()));
        assert_eq!(ext.get::<u32>().as_deref(), Some(&1));
        assert_eq!(
            ext.get::<String>().as_deref().map(String::as_str),
            Some("a")
        );
    }
}
