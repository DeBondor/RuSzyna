// SPDX-License-Identifier: MPL-2.0
//! `goto` of LuaJIT for Lua 5.1, which has none: the statements between a jump and its label become a loop which runs once and is left.
//!
//! A jump forwards leaves `repeat ... until true`. One backwards leaves it too, and the loop around it begins anew. Where other loops lie
//! between, each of them is left in turn, by a variable which says so.

use super::source::{NotLua, Parsed};

/// Where something is in the text: its start and its end.
type Range = (usize, usize);
/// An edit of the text: its start, its place among those which start there, its end, and what comes in its place.
type Edit = (usize, u8, usize, String);

const CLOSING: u8 = 1;
const OPENING: u8 = 2;
const REPLACING: u8 = 4;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sort {
    Function,
    Plain,
    Loop,
    /// `repeat`, whose condition sees the variables of the block.
    Repeat,
}

struct Block {
    sort: Sort,
    /// The block this one is in, and the statement of it.
    parent: Option<(usize, usize)>,
    statements: Vec<Statement>,
    /// The name, and before which statement it is.
    labels: Vec<(Range, usize)>,
    loops: Vec<Made>,
}

struct Statement {
    range: Range,
    is_local: bool,
}

/// A loop made for a label: from a statement up to another one.
struct Made {
    from: usize,
    to: usize,
    is_backwards: bool,
    label: usize,
}

/// A jump or a `break`.
struct Leaving {
    /// The label it goes to. None: `break`.
    name: Option<Range>,
    range: Range,
    block: usize,
    statement: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Loop {
    /// One of those made in a block.
    Made(usize, usize),
    /// The loop which has this block.
    Real(usize),
}

/// The blocks of a script with their statements, labels and jumps.
pub(super) struct Blocks {
    all: Vec<Block>,
    open: Vec<usize>,
    leavings: Vec<Leaving>,
    /// What has no place in Lua 5.1.
    dropped: Vec<Range>,
}

/// What stands before and after a loop once all jumps are known.
struct Shape {
    range: Range,
    which: Loop,
    before: String,
    after: String,
}

impl Blocks {
    /// The script itself is a function.
    pub fn new() -> Self {
        let mut blocks = Self {
            all: Vec::new(),
            open: Vec::new(),
            leavings: Vec::new(),
            dropped: Vec::new(),
        };
        blocks.add(Sort::Function);
        blocks
    }

    fn add(&mut self, sort: Sort) {
        let parent = self.open.last().map(|open| {
            // the statement this block is in has begun already
            (*open, self.all[*open].statements.len().saturating_sub(1))
        });
        self.open.push(self.all.len());
        self.all.push(Block {
            sort,
            parent,
            statements: Vec::new(),
            labels: Vec::new(),
            loops: Vec::new(),
        });
    }

    pub fn open(&mut self) {
        self.add(Sort::Plain);
    }

    pub fn open_loop(&mut self, is_repeat: bool) {
        self.add(if is_repeat { Sort::Repeat } else { Sort::Loop });
    }

    pub fn open_function(&mut self) {
        self.add(Sort::Function);
    }

    pub fn close(&mut self) {
        self.open.pop();
    }

    fn here(&mut self) -> &mut Block {
        // the block of the script is never closed
        let at = self.open.last().copied().unwrap_or(0);
        &mut self.all[at]
    }

    /// A statement begins.
    pub fn begin(&mut self, start: usize, is_local: bool) {
        self.here().statements.push(Statement {
            range: (start, start),
            is_local,
        });
    }

    /// The last statement which began in this block ends.
    pub fn end(&mut self, end: usize) {
        if let Some(statement) = self.here().statements.last_mut() {
            statement.range.1 = end;
        }
    }

    /// A label: where it is with its colons, and its name.
    pub fn label(&mut self, [whole, name]: [Range; 2]) {
        self.dropped.push(whole);
        let block = self.here();
        block.labels.push((name, block.statements.len()));
    }

    /// Something which is nothing in Lua 5.1.
    pub fn drop(&mut self, range: Range) {
        self.dropped.push(range);
    }

    /// A jump to a label, or a `break`.
    pub fn leave(&mut self, name: Option<Range>, range: Range) {
        let block = self.open.last().copied().unwrap_or(0);
        self.leavings.push(Leaving {
            name,
            range,
            block,
            statement: self.all[block].statements.len().saturating_sub(1),
        });
    }

    /// What to change so that Lua 5.1 does the same. An error: a jump goes nowhere, or in a way which can't be put so.
    pub fn edits(mut self, text: &str) -> Parsed<Vec<Edit>> {
        if self.dropped.is_empty() && self.leavings.iter().all(|one| one.name.is_none()) {
            return Ok(Vec::new());
        }
        let word = |range: Range| &text[range.0..range.1];
        for block in &self.all {
            for (index, (name, _)) in block.labels.iter().enumerate() {
                if block.labels[..index]
                    .iter()
                    .any(|(other, _)| word(*other) == word(*name))
                {
                    return Err(NotLua);
                }
            }
        }
        let mut targets = Vec::new();
        for leaving in &self.leavings {
            let Some(name) = leaving.name else {
                targets.push(None);
                continue;
            };
            let (mut block, mut statement) = (leaving.block, leaving.statement);
            let label = loop {
                let labels = &self.all[block].labels;
                if let Some(found) = labels.iter().position(|(other, _)| word(*other) == word(name)) {
                    break found;
                }
                // nobody jumps out of a function
                let inside = self.all[block].sort != Sort::Function;
                (block, statement) = self.all[block].parent.filter(|_| inside).ok_or(NotLua)?;
            };
            let is_backwards = self.all[block].labels[label].1 <= statement;
            self.all[block].make(label, statement, is_backwards);
            targets.push(Some((block, label, is_backwards)));
        }
        for block in &self.all {
            block.check()?;
        }
        let mut free = "rsz_go".to_owned();
        while text.contains(&free) {
            free.push('_');
        }
        let mut shapes = self.shapes(&free);
        let mut edits: Vec<Edit> = Vec::new();
        for (count, (leaving, target)) in self.leavings.iter().zip(targets).enumerate() {
            let around = self.loops_around(leaving);
            let goal = around.iter().position(|one| match (*one, target) {
                (Loop::Real(_), None) => true,
                (Loop::Made(block, index), Some((wanted, label, is_backwards))) => {
                    let made = &self.all[block].loops[index];
                    block == wanted && made.label == label && made.is_backwards == is_backwards
                }
                _ => false,
            });
            // a `break` outside of a loop: the library says so
            let goal = goal.ok_or(NotLua)?;
            let mut left = String::new();
            if let (Loop::Made(block, index), Some((_, _, true))) = (around[goal], target) {
                left += &format!("{free}_{block}_{index}=true ");
            }
            if let Some(outermost) = goal.checked_sub(1) {
                let flag = format!("{free}{count}");
                left += &format!("{flag}=true ");
                for (index, crossed) in around[..goal].iter().enumerate() {
                    let shape = shapes.iter_mut().find(|shape| shape.which == *crossed);
                    let shape = shape.ok_or(NotLua)?;
                    shape.after += &format!(" if {flag} then break end");
                    if index == outermost {
                        shape.before.insert_str(0, &format!("local {flag}=false "));
                    }
                }
            } else if target.is_none() {
                // nothing between it and its loop
                continue;
            }
            edits.push((
                leaving.range.0,
                REPLACING,
                leaving.range.1,
                format!("do {left}break end"),
            ));
        }
        for (start, end) in self.dropped {
            edits.push((start, REPLACING, end, String::new()));
        }
        // the outer ones begin before the inner ones and end after them
        shapes.sort_by_key(|shape| (shape.range.0, std::cmp::Reverse(shape.range.1)));
        for shape in &shapes {
            edits.push((shape.range.0, OPENING, shape.range.0, shape.before.clone()));
        }
        for shape in shapes.iter().rev() {
            edits.push((shape.range.1, CLOSING, shape.range.1, shape.after.clone()));
        }
        Ok(edits)
    }

    /// The loops, those made and those which are there, the made ones of a block first and the outer ones before the inner ones.
    fn shapes(&self, free: &str) -> Vec<Shape> {
        let mut shapes = Vec::new();
        for (at, block) in self.all.iter().enumerate() {
            for index in block.outer_first() {
                let made = &block.loops[index];
                let (before, after) = if made.is_backwards {
                    let again = format!("{free}_{at}_{index}");
                    (
                        format!("repeat local {again}=false repeat "),
                        format!(" until true until not {again}"),
                    )
                } else {
                    ("repeat ".to_owned(), " until true".to_owned())
                };
                shapes.push(Shape {
                    range: (
                        block.statements[made.from].range.0,
                        block.statements[made.to - 1].range.1,
                    ),
                    which: Loop::Made(at, index),
                    before,
                    after,
                });
            }
        }
        for (at, block) in self.all.iter().enumerate() {
            if matches!(block.sort, Sort::Loop | Sort::Repeat)
                && let Some((parent, statement)) = block.parent
            {
                shapes.push(Shape {
                    range: self.all[parent].statements[statement].range,
                    which: Loop::Real(at),
                    before: String::new(),
                    after: String::new(),
                });
            }
        }
        shapes
    }

    /// The loops a jump is in, from the innermost one up to those of its function.
    fn loops_around(&self, leaving: &Leaving) -> Vec<Loop> {
        let (mut at, mut statement) = (leaving.block, leaving.statement);
        let mut around = Vec::new();
        loop {
            let block = &self.all[at];
            for index in block.outer_first().into_iter().rev() {
                if (block.loops[index].from..block.loops[index].to).contains(&statement) {
                    around.push(Loop::Made(at, index));
                }
            }
            if matches!(block.sort, Sort::Loop | Sort::Repeat) {
                around.push(Loop::Real(at));
            }
            match block.parent.filter(|_| block.sort != Sort::Function) {
                Some(parent) => (at, statement) = parent,
                None => return around,
            }
        }
    }
}

impl Block {
    /// Makes the loop of a jump from a statement to a label, or makes it longer for one more.
    fn make(&mut self, label: usize, statement: usize, is_backwards: bool) {
        let place = self.labels[label].1;
        let known =
            (self.loops.iter_mut()).find(|made| made.label == label && made.is_backwards == is_backwards);
        match known {
            // one backwards goes on to the end of the block, so that its variables stay known
            Some(made) if !is_backwards => made.from = made.from.min(statement),
            Some(_) => {}
            None => self.loops.push(Made {
                from: if is_backwards { place } else { statement },
                to: if is_backwards {
                    self.statements.len()
                } else {
                    place
                },
                is_backwards,
                label,
            }),
        }
    }

    /// The numbers of the loops made here, each before those within it.
    fn outer_first(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.loops.len()).collect();
        order.sort_by_key(|index| {
            let made = &self.loops[*index];
            (made.from, std::cmp::Reverse(made.to))
        });
        order
    }

    /// Whether the loops made here lie within each other or apart, and hide no variable from what comes after them.
    fn check(&self) -> Parsed {
        for (index, one) in self.loops.iter().enumerate() {
            let others = self.loops[..index].iter();
            let crosses = |a: &Made, b: &Made| a.from < b.from && b.from < a.to && a.to < b.to;
            if others
                .clone()
                .any(|other| crosses(one, other) || crosses(other, one))
            {
                return Err(NotLua);
            }
            let is_seen = one.to < self.statements.len() || self.sort == Sort::Repeat;
            if is_seen && self.statements[one.from..one.to].iter().any(|one| one.is_local) {
                return Err(NotLua);
            }
        }
        Ok(())
    }
}
