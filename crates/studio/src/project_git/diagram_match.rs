//! Which LD network of one version is which network of the other (Studio 0.999.280). A rung has
//! no stored id (the Ladder format refuses unknown fields, so an older Studio could not read one),
//! so the comparison pairs them by what they are instead of where they stand: an inserted,
//! removed or moved network no longer makes every network after it look changed.
//!
//! 1. The longest run of identical networks in the same order stays paired.
//! 2. Of the rest, a network with identical content elsewhere was moved.
//! 3. Then a name that only one remaining network has on each side pairs them (moved or changed).
//! 4. What is left between the same two paired networks pairs in order: changed where it stood.

/// A pair of indices, before and after, and whether the network moved past paired networks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Pair {
    pub(super) before: usize,
    pub(super) after: usize,
    pub(super) moved: bool,
}

pub(super) fn pair<T: PartialEq>(
    before: &[T],
    after: &[T],
    name: impl Fn(&T) -> &str,
) -> Vec<Pair> {
    let anchors = common_run(before, after);
    let mut taken_before = vec![false; before.len()];
    let mut taken_after = vec![false; after.len()];
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    for &(b, a) in &anchors {
        taken_before[b] = true;
        taken_after[a] = true;
        pairs.push((b, a));
    }
    // 2: identical content elsewhere.
    for b in 0..before.len() {
        if taken_before[b] {
            continue;
        }
        if let Some(a) = (0..after.len()).find(|&a| !taken_after[a] && after[a] == before[b]) {
            taken_before[b] = true;
            taken_after[a] = true;
            pairs.push((b, a));
        }
    }
    // 3: a name only one remaining network has on each side.
    let unique = |items: &[T], taken: &[bool], wanted: &str| {
        let mut found = (0..items.len())
            .filter(|&i| !taken[i] && name(&items[i]).trim().eq_ignore_ascii_case(wanted));
        match (found.next(), found.next()) {
            (Some(i), None) => Some(i),
            _ => None,
        }
    };
    for b in 0..before.len() {
        let wanted = name(&before[b]).trim();
        if taken_before[b] || wanted.is_empty() {
            continue;
        }
        if let (Some(_), Some(a)) = (
            unique(before, &taken_before, wanted),
            unique(after, &taken_after, wanted),
        ) {
            taken_before[b] = true;
            taken_after[a] = true;
            pairs.push((b, a));
        }
    }
    // 4: in order between the same anchors.
    let gap = |anchors: &[(usize, usize)], index: usize, after_side: bool| {
        anchors
            .iter()
            .filter(|(b, a)| if after_side { *a < index } else { *b < index })
            .count()
    };
    for b in (0..before.len())
        .filter(|&b| !taken_before[b])
        .collect::<Vec<_>>()
    {
        let here = gap(&anchors, b, false);
        if let Some(a) =
            (0..after.len()).find(|&a| !taken_after[a] && gap(&anchors, a, true) == here)
        {
            taken_before[b] = true;
            taken_after[a] = true;
            pairs.push((b, a));
        }
    }
    pairs.sort_by_key(|&(_, a)| a);
    pairs
        .into_iter()
        .map(|(b, a)| Pair {
            before: b,
            after: a,
            moved: !anchors.contains(&(b, a)) && gap(&anchors, b, false) != gap(&anchors, a, true),
        })
        .collect()
}

/// The longest common subsequence of equal items, as index pairs in order.
fn common_run<T: PartialEq>(before: &[T], after: &[T]) -> Vec<(usize, usize)> {
    let (n, m) = (before.len(), after.len());
    let mut table = vec![vec![0u16; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            table[i][j] = if before[i] == after[j] {
                table[i + 1][j + 1] + 1
            } else {
                table[i + 1][j].max(table[i][j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut run = Vec::new();
    while i < n && j < m {
        if before[i] == after[j] {
            run.push((i, j));
            i += 1;
            j += 1;
        } else if table[i + 1][j] >= table[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    run
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(PartialEq, Debug)]
    struct Net(&'static str, u32);

    fn pairs(before: &[Net], after: &[Net]) -> Vec<(usize, usize, bool)> {
        pair(before, after, |n| n.0)
            .into_iter()
            .map(|p| (p.before, p.after, p.moved))
            .collect()
    }

    #[test]
    fn an_inserted_network_leaves_the_others_paired_as_they_were() {
        let before = [Net("A", 1), Net("B", 2), Net("C", 3)];
        let after = [Net("A", 1), Net("New", 9), Net("B", 2), Net("C", 3)];
        assert_eq!(
            pairs(&before, &after),
            [(0, 0, false), (1, 2, false), (2, 3, false)]
        );
    }

    #[test]
    fn a_changed_network_pairs_where_it_stood_and_a_moved_one_is_marked() {
        let before = [Net("A", 1), Net("B", 2), Net("C", 3), Net("D", 4)];
        // B changed in place, D moved first.
        let after = [Net("D", 4), Net("A", 1), Net("B", 20), Net("C", 3)];
        let found = pairs(&before, &after);
        assert!(found.contains(&(1, 2, false)), "{found:?}");
        assert!(found.contains(&(3, 0, true)), "{found:?}");
        assert_eq!(found.len(), 4);
    }

    #[test]
    fn a_renamed_and_moved_network_pairs_by_its_content_and_a_moved_and_changed_by_its_name() {
        let before = [Net("A", 1), Net("B", 2), Net("C", 3)];
        let after = [Net("C", 30), Net("A", 1), Net("B", 2)];
        assert_eq!(
            pairs(&before, &after),
            [(2, 0, true), (0, 1, false), (1, 2, false)]
        );
    }

    #[test]
    fn removed_networks_stay_unpaired() {
        let before = [Net("A", 1), Net("B", 2), Net("C", 3)];
        let after = [Net("A", 1), Net("C", 3)];
        assert_eq!(pairs(&before, &after), [(0, 0, false), (2, 1, false)]);
    }
}
