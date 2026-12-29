//! Clears what SQLite leaves behind when it moves rows.
//!
//! `secure_delete` overwrites a row when it is deleted. But when SQLite spreads the
//! rows of a page over its neighbours, it leaves copies of the moved ones in the
//! unused part of the old page. Deleting the row later does not reach them.

use std::ops::Range;

use rusqlite::{Transaction, params};

use super::{collect, first, run};
use crate::error::{Result, damaged};

/// Clears the unused part of the pages of all tables, or only of `tables`, and of
/// their indexes. To be called last, as any other change can leave copies again.
///
/// It reads each page but those that hold only the rest of a long row, which SQLite
/// clears itself. That takes about 0.2 s for 20,000 messages.
pub(super) fn clear_unused(tx: &Transaction<'_>, tables: Option<&[&str]>) -> Result<()> {
    if tables.is_none() {
        // The search index keeps its changes until the end, and would write them after this.
        run(
            tx,
            "INSERT INTO message_fts (message_fts) VALUES ('flush')",
            [],
        )?;
    }
    let tables = tables.map(serde_json::to_string).transpose()?;
    let mut waiting: Vec<u32> = collect(
        tx,
        // The list of tables is on the first page, and not in the list itself.
        "SELECT rootpage FROM sqlite_schema WHERE rootpage > 0
           AND (?1 IS NULL OR tbl_name IN (SELECT value FROM json_each(?1)))
         UNION SELECT 1 WHERE ?1 IS NULL",
        [&tables],
        |row| Ok(row.get(0)?),
    )?;
    let pages: u32 = tx.query_row("PRAGMA page_count", [], |row| row.get(0))?;
    let mut seen = 0;
    while let Some(number) = waiting.pop() {
        // In a damaged file, pages could lead back to each other.
        seen += 1;
        if seen > pages {
            return Err(damaged());
        }
        let (children, cleared) = first(
            tx,
            "SELECT data FROM sqlite_dbpage WHERE pgno = ?1",
            [number],
            |row| {
                let page = row.get_ref(0)?.as_blob().map_err(|_| damaged())?;
                let layout = Layout::of(page, number).ok_or_else(damaged)?;
                let unused = page.get(layout.unused.clone()).ok_or_else(damaged)?;
                let cleared = unused.iter().any(|byte| *byte != 0).then(|| {
                    let mut page = page.to_vec();
                    page[layout.unused].fill(0);
                    page
                });
                Ok((layout.children, cleared))
            },
        )?
        .ok_or_else(damaged)?;
        waiting.extend(children);
        if let Some(page) = cleared {
            run(
                tx,
                "UPDATE sqlite_dbpage SET data = ?2 WHERE pgno = ?1",
                params![number, page],
            )?;
        }
    }
    Ok(())
}

/// What a page of a table or an index says about itself. See "B-tree Pages" in
/// <https://www.sqlite.org/fileformat2.html>.
struct Layout {
    children: Vec<u32>,
    /// Between the list of cells and the first cell. SQLite never reads it.
    unused: Range<usize>,
}

impl Layout {
    fn of(page: &[u8], number: u32) -> Option<Self> {
        let short = |at: usize| {
            let bytes = page.get(at..at + 2)?.try_into().ok()?;
            Some(usize::from(u16::from_be_bytes(bytes)))
        };
        let long = |at: usize| {
            let bytes = page.get(at..at + 4)?.try_into().ok()?;
            Some(u32::from_be_bytes(bytes))
        };
        // The first page starts with the header of the file.
        let start = if number == 1 { 100 } else { 0 };
        let has_children = match page.get(start)? {
            2 | 5 => true,
            10 | 13 => false,
            _ => return None,
        };
        let cells = short(start + 3)?;
        let list = start + if has_children { 12 } else { 8 };
        let mut children = Vec::new();
        if has_children {
            children.push(long(start + 8)?);
            for cell in 0..cells {
                children.push(long(short(list + 2 * cell)?)?);
            }
        }
        let unused = list + 2 * cells..short(start + 5)?;
        (unused.start <= unused.end && unused.end <= page.len())
            .then_some(Self { children, unused })
    }
}
