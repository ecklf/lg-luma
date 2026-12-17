//! Minimal right-to-left support for Hebrew interface text.
//!
//! The renderer places glyphs left to right. A line that contains Hebrew is
//! treated as a right-to-left paragraph: Hebrew runs read right to left,
//! embedded Latin words and numbers keep their own order, spaces and
//! punctuation take the direction around them, and brackets are mirrored.
//! This is enough for the bundled catalog and user names, not full UAX #9.

/// Hebrew letters, points and punctuation, plus presentation forms.
/// Keep in sync with is_hebrew() in tools/font-weights.py, which builds font-he.
pub fn is_hebrew(c: char) -> bool {
    matches!(c, '\u{0590}'..='\u{05FF}' | '\u{FB1D}'..='\u{FB4F}')
}

/// Points and cantillation marks that stay attached to the letter before them.
fn is_hebrew_mark(c: char) -> bool {
    matches!(
        c,
        '\u{0591}'..='\u{05BD}'
            | '\u{05BF}'
            | '\u{05C1}'..='\u{05C2}'
            | '\u{05C4}'..='\u{05C5}'
            | '\u{05C7}'
    )
}

/// Text with any Hebrew is laid out as a right-to-left paragraph.
pub fn is_rtl(text: &str) -> bool {
    text.chars().any(is_hebrew)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Direction {
    Left,
    Right,
    Neutral,
}

fn direction(c: char) -> Direction {
    if is_hebrew(c) {
        Direction::Right
    } else if c.is_alphanumeric() {
        Direction::Left
    } else {
        Direction::Neutral
    }
}

fn mirror(c: char) -> char {
    match c {
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        '{' => '}',
        '}' => '{',
        '<' => '>',
        '>' => '<',
        '«' => '»',
        '»' => '«',
        '‹' => '›',
        '›' => '‹',
        other => other,
    }
}

/// Reorders one already wrapped line of a right-to-left paragraph from logical
/// to visual (left to right) order.
pub fn visual_line(line: &str) -> String {
    // Group each base character with the marks that follow it.
    let mut clusters: Vec<(Vec<char>, Direction)> = Vec::new();
    for c in line.chars() {
        match clusters.last_mut() {
            Some((chars, _)) if is_hebrew_mark(c) => chars.push(c),
            _ => clusters.push((vec![c], direction(c))),
        }
    }
    // Neutrals between two runs of the same direction join them; anything
    // else, including the line edges, falls back to right to left.
    let mut index = 0;
    while index < clusters.len() {
        if clusters[index].1 != Direction::Neutral {
            index += 1;
            continue;
        }
        let start = index;
        while index < clusters.len() && clusters[index].1 == Direction::Neutral {
            index += 1;
        }
        let before = start
            .checked_sub(1)
            .map_or(Direction::Right, |i| clusters[i].1);
        let after = clusters.get(index).map_or(Direction::Right, |c| c.1);
        let resolved = if before == after {
            before
        } else {
            Direction::Right
        };
        for cluster in &mut clusters[start..index] {
            cluster.1 = resolved;
        }
    }
    // Reverse the whole line, then restore the order inside left-to-right runs.
    clusters.reverse();
    let mut index = 0;
    while index < clusters.len() {
        if clusters[index].1 == Direction::Left {
            let start = index;
            while index < clusters.len() && clusters[index].1 == Direction::Left {
                index += 1;
            }
            clusters[start..index].reverse();
        } else {
            index += 1;
        }
    }
    clusters
        .into_iter()
        .flat_map(|(chars, direction)| {
            chars.into_iter().map(move |c| {
                if direction == Direction::Right {
                    mirror(c)
                } else {
                    c
                }
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hebrew_runs_reverse_and_latin_words_and_numbers_keep_their_order() {
        assert_eq!(visual_line("בוקר טוב."), ".בוט רקוב");
        assert_eq!(
            visual_line("Netflix נוסף למועדפים."),
            ".םיפדעומל ףסונ Netflix"
        );
        assert_eq!(visual_line("עדיין ערים, Ana?"), "?Ana ,םירע ןיידע");
        assert_eq!(visual_line("8:41:00 אחה״צ"), "צ״החא 8:41:00");
        assert_eq!(visual_line("לפני 12 ד׳"), "׳ד 12 ינפל");
        assert_eq!(visual_line("גרסה נוכחית: 3.14.0"), "3.14.0 :תיחכונ הסרג");
        assert_eq!(visual_line("New York Times"), "New York Times");
    }

    #[test]
    fn brackets_mirror_only_inside_right_to_left_text() {
        assert_eq!(visual_line("MSAA (ברירת מחדל)"), "(לדחמ תרירב) MSAA");
        assert_eq!(visual_line("מוסתרות (3)"), "(3) תורתסומ");
        assert_eq!(visual_line("שלום (Ana)"), "(Ana) םולש");
    }

    #[test]
    fn points_stay_on_their_letter() {
        assert_eq!(visual_line("שָׁלוֹם"), "םוֹלשָׁ");
    }

    #[test]
    fn only_hebrew_text_is_right_to_left() {
        assert!(is_rtl("Netflix נוסף"));
        assert!(!is_rtl("Netflix added"));
        assert!(!is_rtl("简体中文"));
    }
}
