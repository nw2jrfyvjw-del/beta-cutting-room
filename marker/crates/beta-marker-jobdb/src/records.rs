//! fix15a (C15-04, C15-05): the records of a job database, shared between versions of the
//! project.
//!
//! A command works on a copy of the project. With 200 orders, 2,000 rolls and 50,000 bundles a
//! deep copy, a field-by-field diff and a full serialization cost seconds per change. Here each
//! record sits behind an `Arc`: copying the project copies pointers, a change copies only the
//! record it changes (`get_mut` uses `Arc::make_mut`), and two versions are compared by pointer
//! first (`same`), so the changed records of a command are found without serializing the rest.
//! The API is the part of `BTreeMap<String, Record>` the engine uses; the JSON form is the
//! same plain object as before.
use crate::model::Record;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::borrow::Borrow;
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Debug, Clone, Default)]
pub struct Records(BTreeMap<String, Arc<Record>>);

/// One key whose record is not the very same in two versions: (key, record now, record before).
pub type PointerChange<'a> = (&'a str, Option<&'a Arc<Record>>, Option<&'a Arc<Record>>);

impl Records {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn get<Q>(&self, key: &Q) -> Option<&Record>
    where
        String: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        self.0.get(key).map(|r| &**r)
    }
    /// A record to change. Only this record is copied when another version shares it.
    pub fn get_mut<Q>(&mut self, key: &Q) -> Option<&mut Record>
    where
        String: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        self.0.get_mut(key).map(Arc::make_mut)
    }
    pub fn insert(&mut self, key: String, record: Record) -> Option<Record> {
        self.0
            .insert(key, Arc::new(record))
            .map(Arc::unwrap_or_clone)
    }
    pub fn remove<Q>(&mut self, key: &Q) -> Option<Record>
    where
        String: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        self.0.remove(key).map(Arc::unwrap_or_clone)
    }
    pub fn contains_key<Q>(&self, key: &Q) -> bool
    where
        String: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        self.0.contains_key(key)
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn keys(&self) -> std::collections::btree_map::Keys<'_, String, Arc<Record>> {
        self.0.keys()
    }
    pub fn values(&self) -> impl DoubleEndedIterator<Item = &Record> + ExactSizeIterator + Clone {
        self.0.values().map(|r| &**r)
    }
    /// Every record, to change: each one shared with another version is copied.
    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut Record> {
        self.0.values_mut().map(Arc::make_mut)
    }
    pub fn iter(
        &self,
    ) -> impl DoubleEndedIterator<Item = (&String, &Record)> + ExactSizeIterator + Clone {
        self.0.iter().map(|(k, r)| (k, &**r))
    }
    pub fn retain(&mut self, mut keep: impl FnMut(&String, &Record) -> bool) {
        self.0.retain(|k, r| keep(k, r));
    }
    pub fn into_values(self) -> impl Iterator<Item = Record> {
        self.0.into_values().map(Arc::unwrap_or_clone)
    }
    /// True when both versions hold the very same record for `key` (or neither has it): it was
    /// not touched between them. A touched record that ends up equal may answer false.
    pub fn same(&self, other: &Records, key: &str) -> bool {
        match (self.0.get(key), other.0.get(key)) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }
    /// The shared form of one record (for caches keyed by the record's identity).
    pub fn shared(&self, key: &str) -> Option<&Arc<Record>> {
        self.0.get(key)
    }
    /// Records added, removed or touched between `before` and `self`: (id, new record or None).
    /// Pointer comparison; touched records are compared by value so an unchanged one is left out.
    pub fn changed_since<'a>(&'a self, before: &'a Records) -> Vec<(&'a str, Option<&'a Record>)> {
        let mut out = Vec::new();
        let mut removed = Vec::new();
        for (k, now, then) in self.pointer_changes(before) {
            match (now, then) {
                (Some(a), Some(b)) if crate::records::equal(a, b) => {}
                (Some(a), _) => out.push((k, Some(&**a))),
                (None, _) => removed.push((k, None)),
            }
        }
        out.extend(removed);
        out
    }
    /// int15: the keys whose record is not the very same one in both versions (added, removed
    /// or touched), in key order: (key, record now, record before). Both maps are sorted, so one
    /// walk through both finds them without a lookup per record (53,802 records: well under a
    /// millisecond).
    pub fn pointer_changes<'a>(&'a self, before: &'a Records) -> Vec<PointerChange<'a>> {
        let mut out = Vec::new();
        let mut now = self.0.iter().peekable();
        let mut then = before.0.iter().peekable();
        loop {
            match (now.peek(), then.peek()) {
                (Some((ka, a)), Some((kb, b))) => match ka.cmp(kb) {
                    std::cmp::Ordering::Equal => {
                        if !Arc::ptr_eq(a, b) {
                            out.push((ka.as_str(), Some(*a), Some(*b)));
                        }
                        now.next();
                        then.next();
                    }
                    std::cmp::Ordering::Less => {
                        out.push((ka.as_str(), Some(*a), None));
                        now.next();
                    }
                    std::cmp::Ordering::Greater => {
                        out.push((kb.as_str(), None, Some(*b)));
                        then.next();
                    }
                },
                (Some((ka, a)), None) => {
                    out.push((ka.as_str(), Some(*a), None));
                    now.next();
                }
                (None, Some((kb, b))) => {
                    out.push((kb.as_str(), None, Some(*b)));
                    then.next();
                }
                (None, None) => break,
            }
        }
        out
    }
}

/// Value equality of two records (their JSON form).
pub fn equal(a: &Record, b: &Record) -> bool {
    a.id == b.id
        && a.status == b.status
        && a.updated_at == b.updated_at
        && a.created_at == b.created_at
        && a.user == b.user
        && a.history.len() == b.history.len()
        && serde_json::to_vec(a).ok() == serde_json::to_vec(b).ok()
}

impl<Q> std::ops::Index<&Q> for Records
where
    String: Borrow<Q>,
    Q: Ord + ?Sized,
{
    type Output = Record;
    fn index(&self, key: &Q) -> &Record {
        self.get(key).expect("no record with this id")
    }
}
impl<'a> IntoIterator for &'a Records {
    type Item = (&'a String, &'a Record);
    type IntoIter = std::iter::Map<
        std::collections::btree_map::Iter<'a, String, Arc<Record>>,
        fn((&'a String, &'a Arc<Record>)) -> (&'a String, &'a Record),
    >;
    fn into_iter(self) -> Self::IntoIter {
        fn plain<'b>((k, r): (&'b String, &'b Arc<Record>)) -> (&'b String, &'b Record) {
            (k, &**r)
        }
        self.0.iter().map(plain)
    }
}
impl FromIterator<(String, Record)> for Records {
    fn from_iter<I: IntoIterator<Item = (String, Record)>>(iter: I) -> Self {
        Self(iter.into_iter().map(|(k, r)| (k, Arc::new(r))).collect())
    }
}
impl From<BTreeMap<String, Record>> for Records {
    fn from(map: BTreeMap<String, Record>) -> Self {
        map.into_iter().collect()
    }
}
impl Serialize for Records {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_map(self.0.iter().map(|(k, r)| (k, &**r)))
    }
}
impl<'de> Deserialize<'de> for Records {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(BTreeMap::<String, Record>::deserialize(d)?.into())
    }
}
