//! The licence of this program and of everything linked into it, carried in
//! the binary so that every download includes the notices.

pub const PROJECT: &str = include_str!("../LICENSE");
pub const THIRD_PARTY: &str = include_str!("../THIRD_PARTY_LICENSES.txt");

/// Both texts, broken into lines of at most `width` characters where there is
/// a space to break at.
pub fn lines(width: usize) -> Vec<String> {
    let mut out = Vec::new();
    for line in PROJECT.lines().chain([""]).chain(THIRD_PARTY.lines()) {
        let mut rest = line;
        while rest.chars().count() > width {
            let limit = rest
                .char_indices()
                .nth(width)
                .map_or(rest.len(), |(i, _)| i);
            match rest[..limit].rfind(' ').filter(|&i| i > 0) {
                Some(space) => {
                    out.push(rest[..space].to_string());
                    rest = &rest[space + 1..];
                }
                None => break,
            }
        }
        out.push(rest.to_string());
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn wrapping_keeps_every_word() {
        let words = |lines: &[String]| {
            lines
                .iter()
                .flat_map(|l| l.split_whitespace().map(str::to_string))
                .collect::<Vec<_>>()
        };
        let wrapped = super::lines(60);
        assert_eq!(words(&wrapped), words(&super::lines(usize::MAX)));
        assert!(wrapped.len() > super::lines(usize::MAX).len());
    }
}
