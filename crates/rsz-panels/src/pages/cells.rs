// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/editoruipanels.cpp (memcells_panel)
//! Memory cells table with cached name index, search filter and interactive cell editor.

use rsz_core::MemCellId;
use rsz_sim::Simulation;

use crate::model::{
    CellField, CommandItem, Context, ControlKind, Page, PageKind, PanelCommand, Row, Section, State, Table,
    TableRow, Value,
};
use crate::pages::word;
use crate::text::{Language, number};

/// Maximum rows emitted into the memory cells table per frame.
pub const MAX_CELL_ROWS: usize = 200;

/// Persistent filter, cache and editor draft state for [`PageKind::Cells`].
#[derive(Clone, Debug, PartialEq)]
pub struct CellsState {
    /// Substring search query (clamped to 128 bytes).
    pub search: String,
    /// Whether search also inspects cell text values.
    pub search_in_texts: bool,
    /// Currently selected memory cell.
    pub selected: Option<MemCellId>,
    /// Draft editor: write text checkbox.
    pub set_text: bool,
    /// Draft editor: write value 1 checkbox.
    pub set_value1: bool,
    /// Draft editor: write value 2 checkbox.
    pub set_value2: bool,
    /// Draft editor: add to existing values instead of replacing.
    pub add_mode: bool,
    /// Draft text value.
    pub edit_text: String,
    /// Draft numeric values.
    pub edit_values: [f64; 2],
    /// Cached sorted list of `(MemCellId, lower_name)` keyed by scenery fingerprint & cell count.
    cached_fingerprint: u64,
    cached_count: usize,
    sorted: Vec<(MemCellId, String)>,
}

impl Default for CellsState {
    fn default() -> Self {
        Self {
            search: String::new(),
            search_in_texts: false,
            selected: None,
            set_text: true,
            set_value1: true,
            set_value2: true,
            add_mode: false,
            edit_text: String::new(),
            edit_values: [0.0; 2],
            cached_fingerprint: 0,
            cached_count: 0,
            sorted: Vec::new(),
        }
    }
}

impl CellsState {
    /// Selects a cell and loads its current contents into the draft editor.
    pub fn select(&mut self, sim: &Simulation, cell: Option<MemCellId>) {
        self.selected = cell;
        self.reload(sim);
    }

    /// Reloads the draft editor fields from the currently selected cell.
    pub fn reload(&mut self, sim: &Simulation) {
        let Some(id) = self.selected else {
            return;
        };
        if let Some(contents) = sim.events().cell(id) {
            self.edit_text = contents.text.to_string();
            self.edit_values = contents.values;
        }
    }

    fn ensure_sorted(&mut self, sim: &Simulation) {
        let program = sim.events().program();
        let fp = program.fingerprint();
        let count = program.cell_count();
        if self.cached_fingerprint == fp && self.cached_count == count && !self.sorted.is_empty() {
            return;
        }
        self.sorted.clear();
        self.sorted.reserve(count);
        for index in 0..count {
            let id = MemCellId(index as u32);
            let lower = program
                .cell_name(id)
                .map_or_else(String::new, |n| n.to_ascii_lowercase());
            self.sorted.push((id, lower));
        }
        self.sorted.sort_by(|a, b| a.1.cmp(&b.1));
        self.cached_fingerprint = fp;
        self.cached_count = count;
    }
}

/// A number of a cell without the zeros at its end.
fn short(value: f64, context: &Context) -> String {
    let text = number(value, 6, Language::English);
    let text = text.trim_end_matches('0').trim_end_matches('.').to_owned();
    match context.language {
        Language::English => text,
        Language::Polish => text.replace('.', ","),
    }
}

fn origin_key(is_made: bool) -> &'static str {
    if is_made {
        "panels.cells.origin_sim"
    } else {
        "panels.cells.origin_scenery"
    }
}

/// The name of the track a cell belongs to.
fn track_of(sim: &Simulation, cell: MemCellId) -> Option<String> {
    let track = sim.events().program().cell_track(cell)?;
    Some(sim.network().track(track)?.name.as_ref()?.to_string())
}

/// Builds the [`PageKind::Cells`] page.
pub fn build(sim: &Simulation, context: &Context, state: &mut CellsState) -> Page {
    state.ensure_sorted(sim);
    let events = sim.events();
    let program = events.program();
    let total = state.sorted.len();
    let unnamed = word(context, "panels.common.unnamed");
    let filter = state.search.trim().to_ascii_lowercase();
    let search_texts = state.search_in_texts && !filter.is_empty();

    let mut matched_count = 0usize;
    let mut rows = Vec::with_capacity(total.min(MAX_CELL_ROWS));
    for (id, lower_name) in &state.sorted {
        let Some(contents) = events.cell(*id) else {
            continue;
        };
        let matches = filter.is_empty()
            || lower_name.contains(&filter)
            || (search_texts && contents.text.to_ascii_lowercase().contains(&filter));
        if !matches {
            continue;
        }
        matched_count += 1;
        if rows.len() < MAX_CELL_ROWS {
            let name = program.cell_name(*id).map_or(unnamed, |n| &**n).to_owned();
            let origin = word(context, origin_key(program.is_made(*id)));
            rows.push(TableRow {
                cells: vec![
                    name,
                    contents.text.to_string(),
                    short(contents.values[0], context),
                    short(contents.values[1], context),
                    track_of(sim, *id).unwrap_or_default(),
                    origin.to_owned(),
                ],
                state: if state.selected == Some(*id) {
                    State::Warning
                } else {
                    State::Fine
                },
                id: Some(u64::from(id.0)),
            });
        }
    }

    let mut list_sec = Section::new("panels.cells.list_section");
    list_sec.rows.push(Row::new(
        "panels.cells.count",
        Value::Pair([matched_count as f64, total as f64], 0),
        "",
    ));
    list_sec.commands.push(CommandItem {
        key: "panels.cells.search",
        detail: None,
        kind: ControlKind::TextInput {
            value: state.search.clone(),
            placeholder_key: "panels.cells.search_placeholder",
        },
        command: PanelCommand::SetCellSearch(state.search.clone()),
        enabled: true,
    });
    list_sec.commands.push(CommandItem {
        key: "panels.cells.search_texts",
        detail: None,
        kind: ControlKind::Toggle {
            value: state.search_in_texts,
        },
        command: PanelCommand::SetCellSearchInTexts(!state.search_in_texts),
        enabled: true,
    });
    list_sec.commands.push(CommandItem {
        key: "panels.cells.log_all",
        detail: None,
        kind: ControlKind::Button,
        command: PanelCommand::LogAllCells,
        enabled: true,
    });
    list_sec.tables.push(Table {
        key: "panels.cells.list_section",
        columns: vec![
            "panels.cells.col_name",
            "panels.cells.col_text",
            "panels.cells.col_v1",
            "panels.cells.col_v2",
            "panels.cells.col_track",
            "panels.cells.col_origin",
        ],
        rows,
    });

    // Editor section
    let mut edit_sec = Section::new("panels.cells.editor_section");
    if let Some(id) = state.selected
        && let Some(contents) = events.cell(id)
    {
        let name: &str = program.cell_name(id).map_or(unnamed, |n| &**n);
        edit_sec.rows.push(Row::text("panels.cells.col_name", name, ""));
        edit_sec
            .rows
            .push(Row::text("panels.cells.col_text", &*contents.text, ""));
        edit_sec
            .rows
            .push(Row::number("panels.cells.col_v1", contents.values[0], 3, ""));
        edit_sec
            .rows
            .push(Row::number("panels.cells.col_v2", contents.values[1], 3, ""));
        if let Some(pos) = program.cell_position(id) {
            edit_sec.rows.push(Row::new(
                "panels.cells.position",
                Value::Vec3(pos.to_array(), 1),
                "m",
            ));
        }
        if let Some(track) = track_of(sim, id) {
            edit_sec.rows.push(Row::text("panels.cells.col_track", track, ""));
        }
        edit_sec.rows.push(Row::translated(
            "panels.cells.col_origin",
            origin_key(program.is_made(id)),
            State::Fine,
        ));

        let editable = !context.is_client;
        edit_sec.commands.push(CommandItem {
            key: "panels.cells.edit_text_flag",
            detail: None,
            kind: ControlKind::Toggle {
                value: state.set_text,
            },
            command: PanelCommand::SetCellEditFlag {
                field: CellField::Text,
                enabled: !state.set_text,
            },
            enabled: editable,
        });
        edit_sec.commands.push(CommandItem {
            key: "panels.cells.edit_text",
            detail: None,
            kind: ControlKind::TextInput {
                value: state.edit_text.clone(),
                placeholder_key: "panels.cells.edit_text",
            },
            command: PanelCommand::SetCellEditText(state.edit_text.clone()),
            enabled: editable,
        });
        edit_sec.commands.push(CommandItem {
            key: "panels.cells.edit_v1_flag",
            detail: None,
            kind: ControlKind::Toggle {
                value: state.set_value1,
            },
            command: PanelCommand::SetCellEditFlag {
                field: CellField::Value1,
                enabled: !state.set_value1,
            },
            enabled: editable,
        });
        edit_sec.commands.push(CommandItem {
            key: "panels.cells.edit_v1",
            detail: None,
            kind: ControlKind::NumberInput {
                value: state.edit_values[0],
                unit: "",
            },
            command: PanelCommand::SetCellEditValue {
                index: 0,
                value: state.edit_values[0],
            },
            enabled: editable,
        });
        edit_sec.commands.push(CommandItem {
            key: "panels.cells.edit_v2_flag",
            detail: None,
            kind: ControlKind::Toggle {
                value: state.set_value2,
            },
            command: PanelCommand::SetCellEditFlag {
                field: CellField::Value2,
                enabled: !state.set_value2,
            },
            enabled: editable,
        });
        edit_sec.commands.push(CommandItem {
            key: "panels.cells.edit_v2",
            detail: None,
            kind: ControlKind::NumberInput {
                value: state.edit_values[1],
                unit: "",
            },
            command: PanelCommand::SetCellEditValue {
                index: 1,
                value: state.edit_values[1],
            },
            enabled: editable,
        });
        edit_sec.commands.push(CommandItem {
            key: "panels.cells.add_mode",
            detail: None,
            kind: ControlKind::Toggle {
                value: state.add_mode,
            },
            command: PanelCommand::SetCellAddMode(!state.add_mode),
            enabled: editable,
        });
        let any_field = state.set_text || state.set_value1 || state.set_value2;
        edit_sec.commands.push(CommandItem {
            key: "panels.cells.apply",
            detail: None,
            kind: ControlKind::Button,
            command: PanelCommand::ApplyCellEdit,
            enabled: editable && any_field,
        });
        edit_sec.commands.push(CommandItem {
            key: "panels.cells.reload",
            detail: None,
            kind: ControlKind::Button,
            command: PanelCommand::ReloadSelectedCell,
            enabled: true,
        });
    } else {
        edit_sec.notice = Some("panels.cells.pick_notice");
    }

    Page {
        kind: PageKind::Cells,
        title_key: PageKind::Cells.title_key(),
        subtitle: None,
        sections: vec![list_sec, edit_sec],
    }
}
