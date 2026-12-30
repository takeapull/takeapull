//! The report on the screen, before anything of it is sent. One that is longer than the screen has pages.
use super::fold::fold_within;

/// A line of a column.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub column: usize,
    pub row: usize,
    /// What it is about, with its colon. Nothing if it does not say so.
    pub key: String,
    pub text: String,
    /// It belongs to the line before it, which was too long.
    pub goes_on: bool,
}

/// How much room there is for it on a page.
#[derive(Clone, Copy, Debug)]
pub struct Room {
    pub columns: usize,
    /// So many lines has a column.
    pub lines: usize,
    /// How long a line may be, and what goes on in the next one, in sizes of the font.
    pub most: [f32; 2],
}

/// A line of the report as it is folded. It is never in two columns.
type Entry = Vec<String>;

/// The report on its pages, as few as there can be.
pub fn pages(report: &str, room: Room) -> Vec<Vec<Line>> {
    let mut pages: Vec<Vec<Line>> = Vec::new();
    for line in columns(report, room) {
        let page = line.column / room.columns;
        while pages.len() <= page {
            pages.push(Vec::new());
        }
        pages[page].push(Line {
            column: line.column % room.columns,
            ..line
        });
    }
    pages
}

/// The report in columns, one after the other, over all pages. What stands between two empty lines is a group: it stays
/// together and goes to the next column for that, as long as there is room for all of it. No empty line is where a column begins.
fn columns(report: &str, room: Room) -> Vec<Line> {
    let mut groups: Vec<Vec<Entry>> = vec![Vec::new()];
    for own in report.lines() {
        if own.is_empty() {
            groups.push(Vec::new());
        } else if let Some(group) = groups.last_mut() {
            group.push(fold_within(own, false, room.most));
        }
    }
    groups.retain(|own| !own.is_empty());

    // without any room left free it is as short as it can be
    let dense = place(&groups, u32::MAX, room.lines);
    let last = dense.last().map_or(0, |own| own.column);
    let most = (last / room.columns + 1) * room.columns;
    // a group that would leave no room for the last ones is split after all, and as few of them as it can be
    let all = 0..1_u32 << groups.len().min(12);
    let mut ways: Vec<_> = all.collect();
    ways.sort_by_key(|own| own.count_ones());
    let fits = |lines: &Vec<Line>| lines.iter().all(|own| own.column < most);
    let mut placed = ways.into_iter().map(|own| place(&groups, own, room.lines));
    let first = placed.find(fits);
    first.unwrap_or(dense)
}

/// `split`: the groups that begin where the one before them ends, by their bits, though they do not fit there whole.
fn place(groups: &[Vec<Entry>], split: u32, lines: usize) -> Vec<Line> {
    let mut out = Vec::new();
    let (mut column, mut row) = (0, 0);
    for (i, group) in groups.iter().enumerate() {
        // the empty line between them
        row += usize::from(row > 0);
        let long: usize = group.iter().map(Vec::len).sum();
        let stays = split.checked_shr(i as u32).is_some_and(|own| own & 1 == 1);
        if row + long > lines && long <= lines && !stays {
            (column, row) = (column + 1, 0);
        }
        for entry in group {
            if row > 0 && row + entry.len() > lines {
                (column, row) = (column + 1, 0);
            }
            for (i, text) in entry.iter().enumerate() {
                let split = text.split_once(": ").filter(|_| i == 0);
                let (key, text) = match split {
                    Some((key, rest)) => (format!("{key}:"), rest),
                    None => (String::new(), text.as_str()),
                };
                out.push(Line {
                    column,
                    row,
                    key,
                    text: text.into(),
                    goes_on: i > 0,
                });
                row += 1;
            }
        }
    }
    out
}
