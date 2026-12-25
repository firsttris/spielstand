//! Whether a segment of a path with patterns could be a certain name.

/// `pattern` with placeholders as `*` and character classes as `?`, in lower case.
fn simple_glob(pattern: &str) -> String {
    let mut out = String::new();
    let mut chars = pattern.chars();
    while let Some(c) = chars.next() {
        match c {
            '<' => {
                chars.by_ref().find(|c| *c == '>');
                out.push('*');
            }
            '[' => {
                chars.by_ref().find(|c| *c == ']');
                out.push('?');
            }
            c => out.extend(c.to_lowercase()),
        }
    }
    out
}

/// `{a,b}` alternatives, one level deep.
fn alternatives(pattern: &str) -> Vec<String> {
    match (pattern.find('{'), pattern.find('}')) {
        (Some(open), Some(close)) if open < close => pattern[open + 1..close]
            .split(',')
            .map(|alt| format!("{}{alt}{}", &pattern[..open], &pattern[close + 1..]))
            .collect(),
        _ => vec![pattern.to_string()],
    }
}

/// `*` stands for any characters, `?` for one. Goes back only to the last `*`: a shorter match of
/// an earlier one leaves the later ones no less to choose from. So the time grows with the two
/// lengths multiplied, however many `*` there are.
pub fn glob_matches(pattern: &[char], name: &[char]) -> bool {
    let (mut p, mut n) = (0, 0);
    // Where the last `*` is, and where the name goes on after what it stands for.
    let mut star: Option<(usize, usize)> = None;
    while n < name.len() {
        match (pattern.get(p), star) {
            (Some('*'), _) => {
                star = Some((p, n));
                p += 1;
            }
            (Some(c), _) if *c == '?' || *c == name[n] => {
                p += 1;
                n += 1;
            }
            (_, Some((at, end))) => {
                star = Some((at, end + 1));
                p = at + 1;
                n = end + 1;
            }
            (_, None) => return false,
        }
    }
    pattern[p..].iter().all(|c| *c == '*')
}

/// Whether one path segment (a name, a glob or a placeholder) could be `name`.
pub fn may_match(segment: &str, name: &str) -> bool {
    let name: Vec<char> = name.to_lowercase().chars().collect();
    alternatives(segment).iter().any(|alt| {
        let glob: Vec<char> = simple_glob(alt).chars().collect();
        glob_matches(&glob, &name)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a glob means, tried in every way: right, but endless for many `*`.
    fn by_definition(pattern: &[char], name: &[char]) -> bool {
        match (pattern.first(), name.first()) {
            (None, None) => true,
            (Some('*'), _) => {
                by_definition(&pattern[1..], name) || (!name.is_empty() && by_definition(pattern, &name[1..]))
            }
            (Some('?'), Some(_)) => by_definition(&pattern[1..], &name[1..]),
            (Some(p), Some(n)) if p == n => by_definition(&pattern[1..], &name[1..]),
            _ => false,
        }
    }

    /// Every text of these characters up to `longest`.
    fn texts(chars: &[char], longest: usize) -> Vec<Vec<char>> {
        let mut all = vec![vec![]];
        let mut last = all.clone();
        for _ in 0..longest {
            last = last
                .iter()
                .flat_map(|text: &Vec<char>| chars.iter().map(|c| [text.as_slice(), &[*c]].concat()))
                .collect();
            all.extend(last.clone());
        }
        all
    }

    #[test]
    fn globs_match_what_they_mean() {
        let names = texts(&['a', 'b'], 5);
        for pattern in texts(&['a', 'b', '*', '?'], 5) {
            for name in &names {
                let expected = by_definition(&pattern, name);
                assert_eq!(glob_matches(&pattern, name), expected, "{pattern:?} {name:?}");
            }
        }
    }
}
