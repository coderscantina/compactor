//! A small fuzzy matcher for the command palette and find: the query's characters must appear in
//! the candidate in order. Matches at word starts and runs of consecutive characters score
//! higher, gaps between matched characters cost a little.
//!
//! Both sides are compared lowercased. [`Matcher`] keeps its buffers between calls, so scoring a
//! million names allocates nothing per name.

const MATCH: i32 = 16;
/// The first character of the candidate.
const START: i32 = 12;
/// A character after a separator such as `_`, `-`, `.`, `/` or a space.
const WORD_START: i32 = 10;
/// A character right after the previous matched one.
const CONSECUTIVE: i32 = 12;
/// Per skipped character between two matched ones.
const GAP: i32 = 1;
/// The candidate is the query.
const EXACT: i32 = 30;

const NONE: i32 = i32::MIN / 2;

pub struct Matcher {
    query: Vec<char>,
    name: Vec<char>,
    previous: Vec<i32>,
    current: Vec<i32>,
}

impl Matcher {
    /// A matcher for `query`, compared case-insensitively. Whitespace in the query is ignored.
    pub fn new(query: &str) -> Matcher {
        Matcher {
            query: query
                .chars()
                .filter(|c| !c.is_whitespace())
                .flat_map(char::to_lowercase)
                .collect(),
            name: Vec::new(),
            previous: Vec::new(),
            current: Vec::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.query.is_empty()
    }

    /// The score of `candidate`, or `None` when it doesn't contain the query in order. An empty
    /// query matches everything with 0.
    pub fn score(&mut self, candidate: &str) -> Option<i32> {
        if self.query.is_empty() {
            return Some(0);
        }
        self.name.clear();
        if candidate.is_ascii() {
            // Most names are ASCII and most don't match: reject those on bytes, before any
            // lowercasing into the buffer.
            let bytes = candidate.as_bytes();
            let mut rest = bytes.iter();
            let found = self
                .query
                .iter()
                .all(|q| rest.any(|b| char::from(b.to_ascii_lowercase()) == *q));
            if !found {
                return None;
            }
            self.name
                .extend(bytes.iter().map(|b| char::from(b.to_ascii_lowercase())));
        } else {
            self.name
                .extend(candidate.chars().flat_map(char::to_lowercase));
            if !is_subsequence(&self.query, &self.name) {
                return None;
            }
        }
        let n = self.name.len();
        self.previous.clear();
        self.previous.resize(n, NONE);
        self.current.clear();
        self.current.resize(n, NONE);
        // `previous[j]`: the best score with the last query character so far matched at `j`.
        for (i, &q) in self.query.iter().enumerate() {
            // The best `previous[k] + k * GAP` for `k < j - 1`, so a gap costs `GAP` per skipped
            // character without a search over every `k`.
            let mut gapped = NONE;
            for j in 0..n {
                if j >= 2 {
                    gapped = gapped.max(self.previous[j - 2].saturating_add(GAP * (j - 2) as i32));
                }
                self.current[j] = if self.name[j] != q {
                    NONE
                } else if i == 0 {
                    MATCH + bonus(&self.name, j)
                } else if j == 0 {
                    NONE
                } else {
                    let after = self.previous[j - 1].saturating_add(CONSECUTIVE);
                    let jumped = gapped.saturating_sub(GAP * (j - 1) as i32);
                    after.max(jumped) + MATCH + bonus(&self.name, j)
                };
            }
            std::mem::swap(&mut self.previous, &mut self.current);
        }
        let best = self.previous.iter().copied().max().unwrap_or(NONE);
        (best > NONE / 2).then(|| best + if n == self.query.len() { EXACT } else { 0 })
    }
}

fn bonus(name: &[char], j: usize) -> i32 {
    match j.checked_sub(1).map(|before| name[before]) {
        None => START,
        Some('_' | '-' | '.' | '/' | ' ') => WORD_START,
        Some(_) => 0,
    }
}

fn is_subsequence(query: &[char], name: &[char]) -> bool {
    let mut rest = name.iter();
    query.iter().all(|q| rest.any(|c| c == q))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ranked<'a>(query: &str, names: &[&'a str]) -> Vec<&'a str> {
        let mut matcher = Matcher::new(query);
        let mut scored: Vec<(i32, &str)> = names
            .iter()
            .filter_map(|name| matcher.score(name).map(|score| (score, *name)))
            .collect();
        scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        scored.into_iter().map(|(_, name)| name).collect()
    }

    #[test]
    fn needs_every_character_in_order() {
        let mut matcher = Matcher::new("nm");
        assert!(matcher.score("node_modules").is_some());
        assert!(matcher.score("Nm").is_some());
        assert_eq!(matcher.score("mn"), None);
        assert_eq!(matcher.score("n"), None);
    }

    #[test]
    fn word_starts_beat_letters_inside_words() {
        assert_eq!(
            ranked("nm", &["names", "node_modules"]),
            ["node_modules", "names"]
        );
    }

    #[test]
    fn consecutive_runs_beat_scattered_letters() {
        assert_eq!(ranked("abc", &["a_b_c", "abc.txt"]), ["abc.txt", "a_b_c"]);
        assert_eq!(
            ranked("target", &["tar-get-out", "my-target"]),
            ["my-target", "tar-get-out"]
        );
    }

    #[test]
    fn the_best_alignment_wins_not_the_first() {
        // A greedy match takes the first `a` and `b`; the run at the end scores higher.
        let mut matcher = Matcher::new("ab");
        let spread = matcher.score("axxxxb").unwrap();
        let run = matcher.score("axxxxab").unwrap();
        assert!(run > spread, "{run} <= {spread}");
    }

    #[test]
    fn an_exact_name_comes_first_and_case_does_not_matter() {
        assert_eq!(
            ranked("Rescan", &["Rescan the whole window", "rescan"]),
            ["rescan", "Rescan the whole window"]
        );
    }

    #[test]
    fn names_beyond_ascii_match_too() {
        let mut matcher = Matcher::new("über");
        assert!(matcher.score("Übersicht.pdf").is_some());
        assert_eq!(matcher.score("uber"), None);
        let mut matcher = Matcher::new("ue");
        assert!(matcher.score("Übersicht").is_none());
        assert!(matcher.score("Blue").is_some());
    }

    #[test]
    fn an_empty_query_matches_everything_equally() {
        let mut matcher = Matcher::new(" ");
        assert!(matcher.is_empty());
        assert_eq!(matcher.score("anything"), Some(0));
    }
}
