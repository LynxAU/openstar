//! The client's own sort, `std::sort` of the library it was built with (seen as `FUN_1405a3db0`): an introsort that leaves
//! runs of up to 16 to a last insertion sort. It is not stable, so where a list's order leaves entries equal, which comes
//! first is the sort's doing, and a list that is to match the client's needs the same one.
//!
//! `FUN_1405a3db0` counts `log2(n)` and hands on to `FUN_1405a3f80`, then sorts the first 16 by insertion
//! (`FUN_1405a4130`) and the rest the same way without looking for the start (`FUN_1405a4340`). **PROVISIONAL**:
//! `FUN_1405a3f80` was not read; it is taken to be the well-known loop of that shape, which splits by the median of the
//! first, middle and last entries. With it the Cooking list of `CraftingLib.GetSchematicList` starts with schematic 1847, one of
//! four equal ones, as in the real client on 2026-12-29.

/// Runs this long or shorter are left to the insertion sort.
const THRESHOLD: usize = 16;

/// Sorts `v` as the client does, `less` telling whether its first argument goes before its second.
pub(crate) fn sort_by_less<T: Clone>(v: &mut [T], less: impl Fn(&T, &T) -> bool) {
    if v.is_empty() {
        return;
    }
    if !split(v, 2 * v.len().ilog2(), &less) {
        return v.sort_by(|a, b| less(b, a).cmp(&less(a, b)));
    }
    for i in 1..v.len() {
        let mut k = i;
        while k > 0 && less(&v[k], &v[k - 1]) {
            v.swap(k, k - 1);
            k -= 1;
        }
    }
}

/// Splits `v` until its runs are short enough; false when it takes more than `depth` steps, where the client goes over to a
/// heap sort, which is not modelled (its order of equal entries is then ours).
fn split<T: Clone>(mut v: &mut [T], mut depth: u32, less: &impl Fn(&T, &T) -> bool) -> bool {
    while v.len() > THRESHOLD {
        if depth == 0 {
            return false;
        }
        depth -= 1;
        let pivot = median(&v[0], &v[v.len() / 2], &v[v.len() - 1], less).clone();
        let (mut i, mut j) = (0, v.len());
        loop {
            while less(&v[i], &pivot) {
                i += 1;
            }
            j -= 1;
            while less(&pivot, &v[j]) {
                j -= 1;
            }
            if i >= j {
                break;
            }
            v.swap(i, j);
            i += 1;
        }
        let (low, high) = v.split_at_mut(i);
        if !split(high, depth, less) {
            return false;
        }
        v = low;
    }
    true
}

fn median<'a, T>(a: &'a T, b: &'a T, c: &'a T, less: &impl Fn(&T, &T) -> bool) -> &'a T {
    match (less(a, b), less(b, c), less(a, c)) {
        (true, true, _) | (false, false, false) => b,
        (true, false, true) | (false, true, false) => c,
        _ => a,
    }
}

#[cfg(test)]
mod tests {
    use super::sort_by_less;

    #[test]
    fn long_lists_are_sorted_and_equal_entries_move() {
        // 103 entries of 7 keys, scattered.
        let mut v: Vec<(u32, u32)> = (0..103).map(|i| (i * 37 % 7, i)).collect();
        sort_by_less(&mut v, |a, b| a.0 < b.0);
        assert!(v.windows(2).all(|w| w[0].0 <= w[1].0));
        assert!(v.windows(2).any(|w| w[0].0 == w[1].0 && w[0].1 > w[1].1));
        let mut all: Vec<u32> = v.iter().map(|e| e.1).collect();
        all.sort_unstable();
        assert!(all.into_iter().eq(0..103));
    }

    #[test]
    fn short_lists_keep_equal_entries_in_order() {
        let mut v = vec![(2, 0), (1, 1), (2, 2), (1, 3), (0, 4)];
        sort_by_less(&mut v, |a, b| a.0 < b.0);
        assert_eq!(v, [(0, 4), (1, 1), (1, 3), (2, 0), (2, 2)]);
        sort_by_less(&mut [0; 0], |a, b| a < b);
    }
}
