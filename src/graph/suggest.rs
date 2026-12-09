//! Did-you-mean candidates for unresolved names.

/// Up to three candidates within edit distance `max(1, len / 3)`, closest first,
/// compared case-insensitively.
pub fn did_you_mean(name: &str, candidates: &[String]) -> Vec<String> {
    let needle = name.to_lowercase();
    let limit = (needle.chars().count() / 3).max(1);
    let mut scored: Vec<(usize, &String)> = candidates
        .iter()
        .filter(|c| c.as_str() != name)
        .map(|c| (levenshtein(&needle, &c.to_lowercase()), c))
        .filter(|(d, _)| *d <= limit)
        .collect();
    scored.sort();
    scored.into_iter().take(3).map(|(_, c)| c.clone()).collect()
}

fn levenshtein(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut cur = vec![i + 1; b.len() + 1];
        for (j, cb) in b.iter().enumerate() {
            let sub = prev[j] + usize::from(ca != *cb);
            cur[j + 1] = sub.min(prev[j + 1] + 1).min(cur[j] + 1);
        }
        prev = cur;
    }
    prev[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggests_close_names() {
        let c = vec!["deploy".to_string(), "review".into(), "Explore".into()];
        assert_eq!(did_you_mean("deplyo", &c), vec!["deploy"]);
        assert_eq!(did_you_mean("explore", &c), vec!["Explore"]);
        assert_eq!(did_you_mean("explor", &c), vec!["Explore"]);
        assert!(did_you_mean("zzz", &c).is_empty());
    }
}
