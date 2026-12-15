//! Indices joined into sets pair by pair, each set named by its smallest
//! member: a disjoint set.
//!
//! The passes that group things by chains of pairs alike group them here:
//! an album's covers by their design, a song's audio sources by their
//! recording, a field's offers by the value they mean, songs by their
//! prints. A chain of pairs joins its ends, so the sets are the same
//! whatever order the pairs come in, and a set's name, its smallest
//! member, is too.
//!
//! A join hangs the larger of the two sets' names under the smaller, and
//! finding a set halves the path walked to its name, so `n` indices
//! joined by `m` pairs take about `m log n` steps. Renaming every member
//! of a set at each join instead takes `n` steps a join, and grouping
//! pair by pair joins as often as there are pairs: grouping so the covers
//! of 2,000 songs that show one design took 49 s in a debug build,
//! against 0.24 s with these sets.
//!
//! [`Sets::by_pairs`] asks how two compare only of two in two sets, as a
//! pair in one set already stays in it whatever the answer: `n` things
//! all alike are compared `n - 1` times, and no pair is compared twice.

/// Indices `0..n` in sets, each set named by its smallest member.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sets {
    /// Each index's parent, smaller than it, or itself for a set's name.
    parent: Vec<usize>,
}

impl Sets {
    /// `count` indices, each in a set of its own.
    #[must_use]
    pub fn new(count: usize) -> Self {
        Self {
            parent: (0..count).collect(),
        }
    }

    /// `count` indices, two joined wherever `related` holds of them, asked
    /// of `i` and `j`, `i` first, only while the two are in two sets.
    #[must_use]
    pub fn by_pairs(count: usize, mut related: impl FnMut(usize, usize) -> bool) -> Self {
        let mut sets = Self::new(count);
        for i in 0..count {
            for j in i + 1..count {
                if sets.of(i) != sets.of(j) && related(i, j) {
                    sets.join(i, j);
                }
            }
        }
        sets
    }

    /// The set `i` is in, by its name.
    pub fn of(&mut self, mut i: usize) -> usize {
        while self.parent[i] != i {
            self.parent[i] = self.parent[self.parent[i]];
            i = self.parent[i];
        }
        i
    }

    /// Joins the set `a` is in and the one `b` is in.
    pub fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.of(a), self.of(b));
        self.parent[a.max(b)] = a.min(b);
    }

    /// The set each index is in, by its name, in the indices' order.
    #[must_use]
    pub fn of_each(mut self) -> Vec<usize> {
        (0..self.parent.len()).map(|i| self.of(i)).collect()
    }

    /// The sets, each in order, in the order of their names.
    #[must_use]
    pub fn sets(self) -> Vec<Vec<usize>> {
        let names = self.of_each();
        let mut place = vec![0; names.len()];
        let mut sets: Vec<Vec<usize>> = Vec::new();
        for (i, &name) in names.iter().enumerate() {
            if name == i {
                place[i] = sets.len();
                sets.push(Vec::new());
            }
            sets[place[name]].push(i);
        }
        sets
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// xorshift64*: the same cases on every run, with no crate of its own.
    struct Cases(u64);

    impl Cases {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
        }
    }

    /// The sets `related` makes of `count` indices by renaming every member
    /// of two sets at each join, as the sets are defined: each index named
    /// by the smallest member of its set.
    fn renamed(count: usize, related: impl Fn(usize, usize) -> bool) -> Vec<usize> {
        let mut name: Vec<usize> = (0..count).collect();
        for i in 0..count {
            for j in i + 1..count {
                if related(i, j) {
                    let (a, b) = (name[i], name[j]);
                    let low = a.min(b);
                    for n in &mut name {
                        if *n == a || *n == b {
                            *n = low;
                        }
                    }
                }
            }
        }
        name
    }

    #[test]
    fn sets_are_what_chains_of_pairs_join_whatever_the_relation() {
        let mut cases = Cases(0x9e37_79b9_7f4a_7c15);
        for _ in 0..500 {
            let count = (cases.next() % 40) as usize;
            let odds = 1 + cases.next() % 60;
            let related: Vec<Vec<bool>> = (0..count)
                .map(|_| {
                    (0..count)
                        .map(|_| cases.next().is_multiple_of(odds))
                        .collect()
                })
                .collect();
            let related = |i: usize, j: usize| related[i][j];
            assert_eq!(
                Sets::by_pairs(count, related).of_each(),
                renamed(count, related)
            );
        }
    }

    #[test]
    fn a_pair_already_in_one_set_is_never_compared() {
        let mut asked = 0;
        let all = Sets::by_pairs(1_000, |_, _| {
            asked += 1;
            true
        });
        assert_eq!(asked, 999);
        assert_eq!(all.sets(), vec![(0..1_000).collect::<Vec<_>>()]);
        let mut asked = 0;
        let none = Sets::by_pairs(100, |_, _| {
            asked += 1;
            false
        });
        assert_eq!(asked, 100 * 99 / 2, "each pair once");
        assert_eq!(none.of_each(), (0..100).collect::<Vec<_>>());
    }

    #[test]
    fn sets_are_listed_in_order_by_their_smallest_member() {
        let mut sets = Sets::new(6);
        for (a, b) in [(4, 1), (1, 3), (2, 5)] {
            sets.join(a, b);
        }
        assert_eq!(sets.of(3), 1);
        assert_eq!(sets.clone().of_each(), [0, 1, 2, 1, 1, 2]);
        assert_eq!(sets.sets(), vec![vec![0], vec![1, 3, 4], vec![2, 5]]);
        assert_eq!(Sets::new(0).sets(), Vec::<Vec<usize>>::new());
    }
}
