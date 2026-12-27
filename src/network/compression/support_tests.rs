//! Shared test-only adversarial-iterator scaffolding (single source of truth for the unit-test
//! and proptest modules).

/// An iterator wrapper that reports an arbitrary (possibly false)
/// `size_hint` upper bound while yielding the underlying items unchanged.
pub(super) struct LyingHint<'a> {
    inner: std::slice::Iter<'a, Vec<u8>>,
    fake_upper: Option<usize>,
}

impl<'a> Iterator for LyingHint<'a> {
    type Item = &'a Vec<u8>;

    fn next(&mut self) -> Option<Self::Item> {
        self.inner.next()
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        // Lower bound stays 0 (always valid); the upper bound is the lie.
        (0, self.fake_upper)
    }
}

/// Build a [`LyingHint`] over `items` that reports `fake_upper` as its
/// `size_hint` upper bound.
pub(super) fn lying(items: &[Vec<u8>], fake_upper: Option<usize>) -> LyingHint<'_> {
    LyingHint {
        inner: items.iter(),
        fake_upper,
    }
}
