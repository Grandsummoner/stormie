//! Sorting the short lists that we have. The standard library's sort is built again for
//! every kind of list, several KB each, and a build loaded over USB has no room for that.

/// Put the items in the order in which `before` says that one comes before another. By
/// insertion, which is quick enough for the hundreds that are the most here.
pub fn by<T: Copy>(items: &mut [T], mut before: impl FnMut(&T, &T) -> bool) {
    for n in 1..items.len() {
        let item = items[n];
        let mut at = n;
        while at > 0 && before(&item, &items[at - 1]) {
            items[at] = items[at - 1];
            at -= 1;
        }
        items[at] = item;
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn sorts() {
        let mut items = [5, 3, 9, 1, 3];
        super::by(&mut items, |left, right| left < right);
        assert_eq!(items, [1, 3, 3, 5, 9]);
    }
}
