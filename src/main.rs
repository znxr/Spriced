use iced::keyboard::{self, Key};
use iced::mouse;
use iced::widget::canvas::{self, Canvas};
use iced::widget::image::{FilterMethod, Handle};
use iced::widget::{
    button, checkbox, column, container, pick_list, row, scrollable, slider, text, text_input,
};
use iced::{
    Color, Element, Event, Length, Point, Rectangle, Size, Subscription, Task, Theme, Vector,
};
use image as image_rs;
use rfd::FileDialog;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::{Path, PathBuf};

const DEFAULT_TILE_WIDTH: u32 = 32;
const DEFAULT_TILE_HEIGHT: u32 = 32;
const DEFAULT_MAP_WIDTH: u32 = 64;
const DEFAULT_MAP_HEIGHT: u32 = 64;
const MAX_MAP_SIDE: u32 = 4096;
const MAX_MAP_CELLS: u64 = 20_000_000;
const MAX_LAYERS: usize = 256;
const HISTORY_LIMIT: usize = 128;
const MIN_MAP_ZOOM: f32 = 0.2;
const MAX_MAP_ZOOM: f32 = 8.0;
const MIN_PALETTE_ZOOM: f32 = 0.25;
const MAX_PALETTE_ZOOM: f32 = 8.0;
const PROJECT_FORMAT: &str = "spriced-project";
const PROJECT_VERSION: u32 = 1;
const EXPORT_FORMAT: &str = "spriced-map";
const EXPORT_VERSION: u32 = 2;

fn main() -> iced::Result {
    iced::application(Spriced::new, Spriced::update, Spriced::view)
        .title("Spriced")
        .subscription(Spriced::subscription)
        .window_size(Size::new(1760.0, 980.0))
        .antialiasing(true)
        .run()
}

#[derive(Debug)]
struct Spriced {
    map: TileMap,
    tilesets: Vec<Tileset>,
    tileset_lookup: HashMap<u32, usize>,
    next_tileset_id: u32,
    active_tileset_id: Option<u32>,
    palette_selection: Option<GridRect>,
    brush: Option<TileBrush>,
    tile_attributes: BTreeMap<TileRef, BTreeMap<String, AttributeValue>>,
    attribute_drafts: BTreeMap<TileRef, BTreeMap<String, String>>,
    active_layer: usize,
    layer_name_edits: Vec<String>,
    tool: Tool,
    camera: Camera,
    map_cache: canvas::Cache,
    palette_cache: canvas::Cache,
    map_selection: Option<GridRect>,
    hover_cell: Option<(u32, u32)>,
    clipboard: Option<ClipboardData>,
    tile_width_input: String,
    tile_height_input: String,
    map_width_input: String,
    map_height_input: String,
    palette_zoom: f32,
    new_attribute_key: String,
    new_attribute_kind: AttributeKind,
    new_attribute_value: String,
    new_attribute_bool: bool,
    undo_stack: Vec<EditorSnapshot>,
    redo_stack: Vec<EditorSnapshot>,
    map_edit_in_progress: bool,
    status: String,
}

#[derive(Debug, Clone)]
enum Message {
    ImportTilesets,
    SelectTileset(u32),
    RemoveTileset(u32),
    ExportJson,
    SaveProject,
    LoadProject,
    TileWidthInputChanged(String),
    TileHeightInputChanged(String),
    ApplyTileSize,
    MapWidthInputChanged(String),
    MapHeightInputChanged(String),
    ApplyMapSize,
    PaletteZoomChanged(f32),
    ToolChanged(Tool),
    Undo,
    Redo,
    CopySelection,
    CutSelection,
    PasteClipboard,
    AddLayer,
    SelectLayer(usize),
    LayerInlineNameChanged(usize, String),
    LayerInlineNameCommit(usize),
    RemoveLayer(usize),
    MapCanvasEvent(MapCanvasMessage),
    PaletteCanvasEvent(PaletteCanvasMessage),
    NewAttributeKeyChanged(String),
    NewAttributeKindChanged(AttributeKind),
    NewAttributeValueChanged(String),
    NewAttributeBoolChanged(bool),
    AddAttribute,
    AttributeDraftChanged(String, String),
    SaveAttributeDraft(String),
    RemoveAttribute(String),
    KeyboardEvent(keyboard::Event),
}

#[derive(Debug, Clone)]
enum MapCanvasMessage {
    PaintAt { x: u32, y: u32, begin: bool },
    EraseAt { x: u32, y: u32, begin: bool },
    Pan(f32, f32),
    Zoom { delta: f32, cursor: Point },
    HoverCell(Option<(u32, u32)>),
    SetSelection(Option<GridRect>),
    EndEdit,
}

#[derive(Debug, Clone)]
enum PaletteCanvasMessage {
    SelectRect(GridRect),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tool {
    Paint,
    Erase,
    Select,
}

#[derive(Debug, Clone, Copy)]
struct Camera {
    offset: Vector,
    zoom: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
struct TileRef {
    tileset_id: u32,
    tile_id: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Layer {
    name: String,
    cells: Vec<Option<TileRef>>,
}

#[derive(Debug, Clone)]
struct TileMap {
    width: u32,
    height: u32,
    cell_width: u32,
    cell_height: u32,
    layers: Vec<Layer>,
}

#[derive(Debug, Clone)]
struct Tileset {
    id: u32,
    name: String,
    path: PathBuf,
    handle: Handle,
    image_width: u32,
    image_height: u32,
    tile_width: u32,
    tile_height: u32,
    columns: u32,
    rows: u32,
}

#[derive(Debug, Clone)]
struct TileBrush {
    width: u32,
    height: u32,
    tiles: Vec<TileRef>,
}

#[derive(Debug, Clone)]
struct ClipboardData {
    width: u32,
    height: u32,
    cells: Vec<Option<TileRef>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct GridRect {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AttributeKind {
    Bool,
    Number,
    Text,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
enum AttributeValue {
    Bool(bool),
    Number(f64),
    Text(String),
}

#[derive(Debug, Serialize)]
struct ExportDocument {
    format: String,
    version: u32,
    map: ExportMap,
    tilesets: Vec<ExportTileset>,
    tiles: Vec<ExportTileAttributes>,
}

#[derive(Debug, Serialize)]
struct ExportMap {
    width: u32,
    height: u32,
    cell_width: u32,
    cell_height: u32,
    layers: Vec<ExportLayer>,
}

#[derive(Debug, Serialize)]
struct ExportLayer {
    name: String,
    cells: Vec<Option<TileRef>>,
}

#[derive(Debug, Serialize)]
struct ExportTileset {
    id: u32,
    name: String,
    image_path: String,
    image_width: u32,
    image_height: u32,
    tile_width: u32,
    tile_height: u32,
    columns: u32,
    rows: u32,
    tile_count: u32,
}

#[derive(Debug, Serialize)]
struct ExportTileAttributes {
    tile: TileRef,
    attributes: BTreeMap<String, AttributeValue>,
}

#[derive(Debug, Serialize, Deserialize)]
struct ProjectDocument {
    format: String,
    version: u32,
    map: ProjectMap,
    tilesets: Vec<ProjectTileset>,
    attributes: Vec<ProjectTileAttributes>,
    active_layer: usize,
    active_tileset_id: Option<u32>,
    palette_selection: Option<GridRect>,
}

#[derive(Debug, Serialize, Deserialize)]
struct ProjectMap {
    width: u32,
    height: u32,
    cell_width: u32,
    cell_height: u32,
    layers: Vec<Layer>,
}

#[derive(Debug, Serialize, Deserialize)]
struct ProjectTileset {
    id: u32,
    path: String,
    tile_width: u32,
    tile_height: u32,
}

#[derive(Debug, Serialize, Deserialize)]
struct ProjectTileAttributes {
    tile: TileRef,
    attributes: BTreeMap<String, AttributeValue>,
}

#[derive(Debug, Clone)]
struct EditorSnapshot {
    map: TileMap,
    tilesets: Vec<Tileset>,
    next_tileset_id: u32,
    active_tileset_id: Option<u32>,
    palette_selection: Option<GridRect>,
    brush: Option<TileBrush>,
    tile_attributes: BTreeMap<TileRef, BTreeMap<String, AttributeValue>>,
    attribute_drafts: BTreeMap<TileRef, BTreeMap<String, String>>,
    active_layer: usize,
    layer_name_edits: Vec<String>,
    map_selection: Option<GridRect>,
    hover_cell: Option<(u32, u32)>,
    clipboard: Option<ClipboardData>,
    tile_width_input: String,
    tile_height_input: String,
    map_width_input: String,
    map_height_input: String,
    palette_zoom: f32,
    new_attribute_key: String,
    new_attribute_kind: AttributeKind,
    new_attribute_value: String,
    new_attribute_bool: bool,
}

impl Spriced {
    fn new() -> Self {
        let map = TileMap::new(
            DEFAULT_MAP_WIDTH,
            DEFAULT_MAP_HEIGHT,
            DEFAULT_TILE_WIDTH,
            DEFAULT_TILE_HEIGHT,
        );

        Self {
            map,
            tilesets: Vec::new(),
            tileset_lookup: HashMap::new(),
            next_tileset_id: 1,
            active_tileset_id: None,
            palette_selection: None,
            brush: None,
            tile_attributes: BTreeMap::new(),
            attribute_drafts: BTreeMap::new(),
            active_layer: 0,
            layer_name_edits: vec![String::from("Layer 1")],
            tool: Tool::Paint,
            camera: Camera {
                offset: Vector::new(24.0, 24.0),
                zoom: 1.0,
            },
            map_cache: canvas::Cache::new(),
            palette_cache: canvas::Cache::new(),
            map_selection: None,
            hover_cell: None,
            clipboard: None,
            tile_width_input: DEFAULT_TILE_WIDTH.to_string(),
            tile_height_input: DEFAULT_TILE_HEIGHT.to_string(),
            map_width_input: DEFAULT_MAP_WIDTH.to_string(),
            map_height_input: DEFAULT_MAP_HEIGHT.to_string(),
            palette_zoom: 1.0,
            new_attribute_key: String::new(),
            new_attribute_kind: AttributeKind::Bool,
            new_attribute_value: String::new(),
            new_attribute_bool: false,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            map_edit_in_progress: false,
            status: String::from("Ready"),
        }
    }

    fn subscription(_state: &Self) -> Subscription<Message> {
        keyboard::listen().map(Message::KeyboardEvent)
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::ImportTilesets => {
                self.import_tilesets();
            }
            Message::SelectTileset(id) => {
                self.active_tileset_id = Some(id);
                self.ensure_active_tileset();
                self.ensure_palette_selection();
                self.palette_cache.clear();
            }
            Message::RemoveTileset(id) => {
                self.remove_tileset(id);
            }
            Message::ExportJson => {
                self.export_json();
            }
            Message::SaveProject => {
                self.save_project();
            }
            Message::LoadProject => {
                self.load_project();
            }
            Message::TileWidthInputChanged(value) => {
                self.tile_width_input = value;
            }
            Message::TileHeightInputChanged(value) => {
                self.tile_height_input = value;
            }
            Message::ApplyTileSize => {
                self.apply_tile_size();
            }
            Message::MapWidthInputChanged(value) => {
                self.map_width_input = value;
            }
            Message::MapHeightInputChanged(value) => {
                self.map_height_input = value;
            }
            Message::ApplyMapSize => {
                self.apply_map_size();
            }
            Message::PaletteZoomChanged(value) => {
                self.palette_zoom = value.clamp(MIN_PALETTE_ZOOM, MAX_PALETTE_ZOOM);
                self.palette_cache.clear();
            }
            Message::ToolChanged(tool) => {
                self.tool = tool;
            }
            Message::Undo => {
                self.undo();
            }
            Message::Redo => {
                self.redo();
            }
            Message::CopySelection => {
                self.copy_selection(false);
            }
            Message::CutSelection => {
                self.copy_selection(true);
            }
            Message::PasteClipboard => {
                self.paste_clipboard();
            }
            Message::AddLayer => {
                self.add_layer();
            }
            Message::SelectLayer(index) => {
                if index < self.map.layers.len() {
                    self.active_layer = index;
                }
            }
            Message::LayerInlineNameChanged(index, value) => {
                if let Some(name) = self.layer_name_edits.get_mut(index) {
                    *name = value;
                }
            }
            Message::LayerInlineNameCommit(index) => {
                self.rename_layer(index);
            }
            Message::RemoveLayer(index) => {
                self.remove_layer(index);
            }
            Message::MapCanvasEvent(event) => {
                self.handle_map_canvas_event(event);
            }
            Message::PaletteCanvasEvent(PaletteCanvasMessage::SelectRect(rect)) => {
                self.palette_selection = self.clamp_palette_rect(rect);
                self.rebuild_brush_from_palette_selection();
                if let Some(brush) = &self.brush {
                    self.status = format!(
                        "Brush selected: {}x{} ({} tile/s)",
                        brush.width,
                        brush.height,
                        brush.tiles.len()
                    );
                }
            }
            Message::NewAttributeKeyChanged(value) => {
                self.new_attribute_key = value;
            }
            Message::NewAttributeKindChanged(kind) => {
                self.new_attribute_kind = kind;
            }
            Message::NewAttributeValueChanged(value) => {
                self.new_attribute_value = value;
            }
            Message::NewAttributeBoolChanged(value) => {
                self.new_attribute_bool = value;
            }
            Message::AddAttribute => {
                self.add_attribute();
            }
            Message::AttributeDraftChanged(key, value) => {
                if let Some(target) = self.attribute_target() {
                    self.attribute_drafts
                        .entry(target)
                        .or_default()
                        .insert(key, value);
                }
            }
            Message::SaveAttributeDraft(key) => {
                self.save_attribute_draft(&key);
            }
            Message::RemoveAttribute(key) => {
                self.remove_attribute(&key);
            }
            Message::KeyboardEvent(event) => {
                self.handle_keyboard_event(event);
            }
        }

        Task::none()
    }

    fn view(&self) -> Element<'_, Message> {
        let toolbar_top = row![
            button("Import Tileset(s)").on_press(Message::ImportTilesets),
            button("Open Project").on_press(Message::LoadProject),
            button("Save Project").on_press(Message::SaveProject),
            button("Export JSON").on_press(Message::ExportJson),
            text(format!(
                "Tilesets: {} | Layers: {}",
                self.tilesets.len(),
                self.map.layers.len()
            )),
        ]
        .spacing(8)
        .height(Length::Shrink);

        let toolbar_bottom = row![
            button("Paint").on_press(Message::ToolChanged(Tool::Paint)),
            button("Erase").on_press(Message::ToolChanged(Tool::Erase)),
            button("Select").on_press(Message::ToolChanged(Tool::Select)),
            button("Undo").on_press(Message::Undo),
            button("Redo").on_press(Message::Redo),
            button("Copy").on_press(Message::CopySelection),
            button("Cut").on_press(Message::CutSelection),
            button("Paste").on_press(Message::PasteClipboard),
            text(format!("Tool: {}", self.tool)),
            text(self.brush_label()),
            text(self.status.clone()),
        ]
        .spacing(8)
        .height(Length::Shrink);

        let body = row![self.left_panel(), self.center_panel(), self.right_panel()]
            .spacing(10)
            .height(Length::Fill);

        container(column![toolbar_top, toolbar_bottom, body].spacing(10))
            .padding(10)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    fn left_panel(&self) -> Element<'_, Message> {
        let tile_controls = column![
            text("Grid / Slicing"),
            row![
                text_input("tile width", &self.tile_width_input)
                    .on_input(Message::TileWidthInputChanged)
                    .on_submit(Message::ApplyTileSize)
                    .width(Length::Fill),
                text_input("tile height", &self.tile_height_input)
                    .on_input(Message::TileHeightInputChanged)
                    .on_submit(Message::ApplyTileSize)
                    .width(Length::Fill),
                button("Apply").on_press(Message::ApplyTileSize),
            ]
            .spacing(6),
        ]
        .spacing(6);

        let map_controls = column![
            text("Map"),
            row![
                text_input("map width", &self.map_width_input)
                    .on_input(Message::MapWidthInputChanged)
                    .on_submit(Message::ApplyMapSize)
                    .width(Length::Fill),
                text_input("map height", &self.map_height_input)
                    .on_input(Message::MapHeightInputChanged)
                    .on_submit(Message::ApplyMapSize)
                    .width(Length::Fill),
                button("Resize").on_press(Message::ApplyMapSize),
            ]
            .spacing(6),
        ]
        .spacing(6);

        let tileset_tabs: Element<'_, Message> = if self.tilesets.is_empty() {
            container(text("No tilesets loaded"))
                .width(Length::Fill)
                .height(Length::Fixed(56.0))
                .into()
        } else {
            let mut tabs = row![].spacing(6);
            for tileset in &self.tilesets {
                let tab_title = if Some(tileset.id) == self.active_tileset_id {
                    format!("[{}]", tileset.name)
                } else {
                    tileset.name.clone()
                };

                tabs = tabs.push(
                    row![
                        button(text(tab_title).size(13))
                            .on_press(Message::SelectTileset(tileset.id)),
                        button("x").on_press(Message::RemoveTileset(tileset.id)),
                    ]
                    .spacing(4),
                );
            }

            scrollable(tabs)
                .direction(scrollable::Direction::Horizontal(
                    scrollable::Scrollbar::default(),
                ))
                .width(Length::Fill)
                .height(Length::Fixed(56.0))
                .into()
        };

        let palette_section: Element<'_, Message> = if let Some(tileset) = self.active_tileset() {
            let palette_size = Size::new(
                tileset.image_width as f32 * self.palette_zoom,
                tileset.image_height as f32 * self.palette_zoom,
            );

            let palette_canvas = Canvas::new(PaletteCanvasProgram {
                cache: &self.palette_cache,
                tileset,
                zoom: self.palette_zoom,
                selection: self.palette_selection,
            })
            .width(Length::Fixed(palette_size.width.max(1.0)))
            .height(Length::Fixed(palette_size.height.max(1.0)));

            column![
                row![
                    text("Zoom palette"),
                    slider(
                        MIN_PALETTE_ZOOM..=MAX_PALETTE_ZOOM,
                        self.palette_zoom,
                        Message::PaletteZoomChanged,
                    )
                    .step(0.05)
                    .width(Length::Fill),
                    text(format!("{:.2}x", self.palette_zoom)),
                ]
                .spacing(6),
                scrollable(palette_canvas)
                    .direction(scrollable::Direction::Both {
                        vertical: scrollable::Scrollbar::default(),
                        horizontal: scrollable::Scrollbar::default(),
                    })
                    .height(Length::Fill)
                    .width(Length::Fill),
            ]
            .spacing(6)
            .height(Length::Fill)
            .into()
        } else {
            container(text("Import one or more tilesets"))
                .height(Length::Fill)
                .width(Length::Fill)
                .into()
        };

        let info = column![
            text(format!(
                "Map: {}x{} | Cell: {}x{}",
                self.map.width, self.map.height, self.map.cell_width, self.map.cell_height
            )),
            text(self.active_tileset_label()),
        ]
        .spacing(4);

        container(
            column![
                tile_controls,
                map_controls,
                text("Tilesets"),
                tileset_tabs,
                info,
                palette_section,
            ]
            .spacing(10)
            .height(Length::Fill),
        )
        .width(Length::Fixed(460.0))
        .height(Length::Fill)
        .padding(8)
        .into()
    }

    fn center_panel(&self) -> Element<'_, Message> {
        let canvas = Canvas::new(MapCanvasProgram {
            cache: &self.map_cache,
            map: &self.map,
            tilesets: &self.tilesets,
            tileset_lookup: &self.tileset_lookup,
            camera: self.camera,
            tool: self.tool,
            brush: self.brush.as_ref(),
            selection: self.map_selection,
            hover_cell: self.hover_cell,
        })
        .width(Length::Fill)
        .height(Length::Fill);

        container(canvas)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(4)
            .into()
    }

    fn right_panel(&self) -> Element<'_, Message> {
        let mut layer_rows = column![];
        for (index, layer) in self.map.layers.iter().enumerate() {
            let marker = if index == self.active_layer { ">" } else { " " };
            let layer_name = self
                .layer_name_edits
                .get(index)
                .map_or(layer.name.as_str(), String::as_str);

            layer_rows = layer_rows.push(
                row![
                    button(marker).on_press(Message::SelectLayer(index)),
                    text_input("Layer name", layer_name)
                        .on_input(move |value| Message::LayerInlineNameChanged(index, value))
                        .on_submit(Message::LayerInlineNameCommit(index))
                        .width(Length::Fill),
                    button("Save").on_press(Message::LayerInlineNameCommit(index)),
                    button("x").on_press(Message::RemoveLayer(index)),
                ]
                .spacing(4),
            );
        }

        let layers_section = column![
            row![
                text("Layers"),
                button("New Layer").on_press(Message::AddLayer),
            ]
            .spacing(6),
            scrollable(layer_rows.spacing(6))
                .height(Length::Fixed(220.0))
                .width(Length::Fill),
            text(format!("Active layer: {}", self.active_layer + 1)),
        ]
        .spacing(8);

        let attributes_section: Element<'_, Message> = if let Some(tile) = self.attribute_target() {
            let mut attribute_rows = column![];
            let mut has_attributes = false;
            if let Some(attributes) = self.tile_attributes.get(&tile) {
                for (key, value) in attributes {
                    has_attributes = true;
                    let draft = self.attribute_draft_value(tile, key, value);
                    let key_for_input = key.clone();
                    let key_for_submit = key.clone();
                    let key_for_delete = key.clone();

                    attribute_rows = attribute_rows.push(
                        row![
                            text(key.clone()).width(Length::Fixed(96.0)),
                            text_input("value", &draft)
                                .on_input(move |value| {
                                    Message::AttributeDraftChanged(key_for_input.clone(), value)
                                })
                                .on_submit(Message::SaveAttributeDraft(key_for_submit.clone()))
                                .width(Length::Fill),
                            button("Save").on_press(Message::SaveAttributeDraft(key.clone())),
                            button("Delete").on_press(Message::RemoveAttribute(key_for_delete)),
                        ]
                        .spacing(6),
                    );
                }
            }

            if !has_attributes {
                attribute_rows = attribute_rows.push(text("No attributes on this tile"));
            }

            let value_input: Element<'_, Message> = match self.new_attribute_kind {
                AttributeKind::Bool => checkbox(self.new_attribute_bool)
                    .label("true")
                    .on_toggle(Message::NewAttributeBoolChanged)
                    .into(),
                AttributeKind::Number | AttributeKind::Text => {
                    text_input("value", &self.new_attribute_value)
                        .on_input(Message::NewAttributeValueChanged)
                        .width(Length::Fill)
                        .into()
                }
            };

            column![
                text("Attributes"),
                text(self.tile_ref_label(tile)),
                scrollable(attribute_rows.spacing(6))
                    .height(Length::Fixed(260.0))
                    .width(Length::Fill),
                text_input("key", &self.new_attribute_key)
                    .on_input(Message::NewAttributeKeyChanged)
                    .width(Length::Fill),
                pick_list(
                    &AttributeKind::ALL[..],
                    Some(self.new_attribute_kind),
                    Message::NewAttributeKindChanged,
                )
                .width(Length::Fill),
                value_input,
                button("Add Attribute").on_press(Message::AddAttribute),
            ]
            .spacing(8)
            .into()
        } else {
            container(text("Select a tile in the palette"))
                .width(Length::Fill)
                .height(Length::Shrink)
                .into()
        };

        container(
            column![layers_section, attributes_section]
                .spacing(12)
                .height(Length::Fill),
        )
        .width(Length::Fixed(360.0))
        .height(Length::Fill)
        .padding(8)
        .into()
    }

    fn snapshot(&self) -> EditorSnapshot {
        EditorSnapshot {
            map: self.map.clone(),
            tilesets: self.tilesets.clone(),
            next_tileset_id: self.next_tileset_id,
            active_tileset_id: self.active_tileset_id,
            palette_selection: self.palette_selection,
            brush: self.brush.clone(),
            tile_attributes: self.tile_attributes.clone(),
            attribute_drafts: self.attribute_drafts.clone(),
            active_layer: self.active_layer,
            layer_name_edits: self.layer_name_edits.clone(),
            map_selection: self.map_selection,
            hover_cell: self.hover_cell,
            clipboard: self.clipboard.clone(),
            tile_width_input: self.tile_width_input.clone(),
            tile_height_input: self.tile_height_input.clone(),
            map_width_input: self.map_width_input.clone(),
            map_height_input: self.map_height_input.clone(),
            palette_zoom: self.palette_zoom,
            new_attribute_key: self.new_attribute_key.clone(),
            new_attribute_kind: self.new_attribute_kind,
            new_attribute_value: self.new_attribute_value.clone(),
            new_attribute_bool: self.new_attribute_bool,
        }
    }

    fn restore_snapshot(&mut self, snapshot: EditorSnapshot) {
        self.map = snapshot.map;
        self.tilesets = snapshot.tilesets;
        self.next_tileset_id = snapshot.next_tileset_id;
        self.active_tileset_id = snapshot.active_tileset_id;
        self.palette_selection = snapshot.palette_selection;
        self.brush = snapshot.brush;
        self.tile_attributes = snapshot.tile_attributes;
        self.attribute_drafts = snapshot.attribute_drafts;
        self.active_layer = snapshot.active_layer;
        self.layer_name_edits = snapshot.layer_name_edits;
        self.map_selection = snapshot.map_selection;
        self.hover_cell = snapshot.hover_cell;
        self.clipboard = snapshot.clipboard;
        self.tile_width_input = snapshot.tile_width_input;
        self.tile_height_input = snapshot.tile_height_input;
        self.map_width_input = snapshot.map_width_input;
        self.map_height_input = snapshot.map_height_input;
        self.palette_zoom = snapshot.palette_zoom;
        self.new_attribute_key = snapshot.new_attribute_key;
        self.new_attribute_kind = snapshot.new_attribute_kind;
        self.new_attribute_value = snapshot.new_attribute_value;
        self.new_attribute_bool = snapshot.new_attribute_bool;
        self.map_edit_in_progress = false;

        self.rebuild_tileset_lookup();
        self.sanitize_references();
        self.map_cache.clear();
        self.palette_cache.clear();
    }

    fn push_undo_snapshot(&mut self) {
        if self.undo_stack.len() >= HISTORY_LIMIT {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.snapshot());
        self.redo_stack.clear();
    }

    fn undo(&mut self) {
        let Some(snapshot) = self.undo_stack.pop() else {
            self.status = String::from("Nothing to undo");
            return;
        };

        if self.redo_stack.len() >= HISTORY_LIMIT {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(self.snapshot());
        self.restore_snapshot(snapshot);
        self.status = String::from("Undo");
    }

    fn redo(&mut self) {
        let Some(snapshot) = self.redo_stack.pop() else {
            self.status = String::from("Nothing to redo");
            return;
        };

        if self.undo_stack.len() >= HISTORY_LIMIT {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.snapshot());
        self.restore_snapshot(snapshot);
        self.status = String::from("Redo");
    }

    fn import_tilesets(&mut self) {
        let Some(paths) = FileDialog::new()
            .add_filter("Image", &["png", "jpg", "jpeg", "bmp", "gif", "webp"])
            .pick_files()
        else {
            return;
        };

        let tile_width = match parse_u32(&self.tile_width_input, 1, 4096) {
            Ok(value) => value,
            Err(error) => {
                self.status = error;
                return;
            }
        };

        let tile_height = match parse_u32(&self.tile_height_input, 1, 4096) {
            Ok(value) => value,
            Err(error) => {
                self.status = error;
                return;
            }
        };

        let mut imported = 0usize;
        let mut snapshot_taken = false;
        let mut errors = Vec::new();

        for path in paths {
            let id = self.next_tileset_id;
            match Tileset::from_path_with_id(id, path, tile_width, tile_height) {
                Ok(tileset) => {
                    if !snapshot_taken {
                        self.push_undo_snapshot();
                        snapshot_taken = true;
                    }
                    self.tilesets.push(tileset);
                    self.next_tileset_id = self.next_tileset_id.saturating_add(1);
                    self.active_tileset_id = Some(id);
                    imported += 1;
                }
                Err(error) => {
                    errors.push(error);
                }
            }
        }

        self.rebuild_tileset_lookup();
        self.ensure_active_tileset();
        self.ensure_palette_selection();
        self.sanitize_references();
        self.map_cache.clear();
        self.palette_cache.clear();

        if imported > 0 && errors.is_empty() {
            self.status = format!("Imported tilesets: {imported}");
        } else if imported > 0 {
            self.status = format!(
                "Imported tilesets: {imported}. Errors: {}",
                errors.join(" | ")
            );
        } else if !errors.is_empty() {
            self.status = errors.join(" | ");
        }
    }

    fn remove_tileset(&mut self, tileset_id: u32) {
        let Some(index) = self.tileset_lookup.get(&tileset_id).copied() else {
            return;
        };

        self.push_undo_snapshot();
        let removed_name = self.tilesets[index].name.clone();
        self.tilesets.remove(index);
        self.rebuild_tileset_lookup();

        if self.active_tileset_id == Some(tileset_id) {
            self.active_tileset_id = None;
        }

        self.ensure_active_tileset();
        self.ensure_palette_selection();
        self.sanitize_references();
        self.map_cache.clear();
        self.palette_cache.clear();
        self.status = format!("Removed tileset: {removed_name}");
    }

    fn apply_tile_size(&mut self) {
        let tile_width = match parse_u32(&self.tile_width_input, 1, 4096) {
            Ok(value) => value,
            Err(error) => {
                self.status = error;
                return;
            }
        };

        let tile_height = match parse_u32(&self.tile_height_input, 1, 4096) {
            Ok(value) => value,
            Err(error) => {
                self.status = error;
                return;
            }
        };

        let mut changed = self.map.cell_width != tile_width || self.map.cell_height != tile_height;
        if !changed {
            changed = self.tilesets.iter().any(|tileset| {
                tileset.tile_width != tile_width || tileset.tile_height != tile_height
            });
        }

        if !changed {
            self.status = String::from("Grid already uses this tile size");
            return;
        }

        self.push_undo_snapshot();
        self.map.cell_width = tile_width;
        self.map.cell_height = tile_height;

        let mut errors = Vec::new();
        for tileset in &mut self.tilesets {
            if let Err(error) = tileset.reconfigure(tile_width, tile_height) {
                errors.push(format!("{}: {error}", tileset.name));
            }
        }

        self.sanitize_references();
        self.map_cache.clear();
        self.palette_cache.clear();

        if errors.is_empty() {
            self.status = format!(
                "Grid updated to {}x{} for all loaded tilesets",
                tile_width, tile_height
            );
        } else {
            self.status = format!(
                "Grid updated to {}x{} with errors: {}",
                tile_width,
                tile_height,
                errors.join(" | ")
            );
        }
    }

    fn apply_map_size(&mut self) {
        let map_width = match parse_u32(&self.map_width_input, 1, MAX_MAP_SIDE) {
            Ok(value) => value,
            Err(error) => {
                self.status = error;
                return;
            }
        };

        let map_height = match parse_u32(&self.map_height_input, 1, MAX_MAP_SIDE) {
            Ok(value) => value,
            Err(error) => {
                self.status = error;
                return;
            }
        };

        let total = map_width as u64 * map_height as u64;
        if total > MAX_MAP_CELLS {
            self.status = format!("Map is too large. Maximum allowed cells: {}", MAX_MAP_CELLS);
            return;
        }

        if self.map.width == map_width && self.map.height == map_height {
            self.status = String::from("Map already uses this size");
            return;
        }

        self.push_undo_snapshot();
        self.map.resize(map_width, map_height);
        self.hover_cell = self
            .hover_cell
            .filter(|(x, y)| *x < self.map.width && *y < self.map.height);
        self.map_selection = self
            .map_selection
            .and_then(|rect| clamp_rect_to_bounds(rect, self.map.width, self.map.height));
        self.map_cache.clear();
        self.status = format!("Map resized to {}x{}", map_width, map_height);
    }

    fn handle_map_canvas_event(&mut self, event: MapCanvasMessage) {
        match event {
            MapCanvasMessage::PaintAt { x, y, begin } => {
                if begin && !self.map_edit_in_progress {
                    self.push_undo_snapshot();
                    self.map_edit_in_progress = true;
                }
                self.hover_cell = Some((x, y));
                self.paint_at(x, y);
            }
            MapCanvasMessage::EraseAt { x, y, begin } => {
                if begin && !self.map_edit_in_progress {
                    self.push_undo_snapshot();
                    self.map_edit_in_progress = true;
                }
                self.hover_cell = Some((x, y));
                self.erase_at(x, y);
            }
            MapCanvasMessage::Pan(dx, dy) => {
                self.camera.offset.x += dx;
                self.camera.offset.y += dy;
                self.map_cache.clear();
            }
            MapCanvasMessage::Zoom { delta, cursor } => {
                let old_zoom = self.camera.zoom;
                let next_zoom = (old_zoom * (1.0 + delta)).clamp(MIN_MAP_ZOOM, MAX_MAP_ZOOM);
                if (next_zoom - old_zoom).abs() > f32::EPSILON {
                    let world_x = (cursor.x - self.camera.offset.x) / old_zoom;
                    let world_y = (cursor.y - self.camera.offset.y) / old_zoom;
                    self.camera.offset.x = cursor.x - world_x * next_zoom;
                    self.camera.offset.y = cursor.y - world_y * next_zoom;
                    self.camera.zoom = next_zoom;
                    self.map_cache.clear();
                }
            }
            MapCanvasMessage::HoverCell(cell) => {
                self.hover_cell = cell;
            }
            MapCanvasMessage::SetSelection(selection) => {
                self.map_selection = selection
                    .and_then(|rect| clamp_rect_to_bounds(rect, self.map.width, self.map.height));
            }
            MapCanvasMessage::EndEdit => {
                self.map_edit_in_progress = false;
            }
        }
    }

    fn paint_at(&mut self, anchor_x: u32, anchor_y: u32) {
        let Some(brush) = self.brush.clone() else {
            return;
        };

        if self.active_layer >= self.map.layers.len() {
            return;
        }

        let map_width = self.map.width;
        let map_height = self.map.height;
        let stride = map_width as usize;
        let layer = &mut self.map.layers[self.active_layer];
        let mut changed = false;

        for by in 0..brush.height {
            for bx in 0..brush.width {
                let x = anchor_x.saturating_add(bx);
                let y = anchor_y.saturating_add(by);
                if x >= map_width || y >= map_height {
                    continue;
                }

                let brush_index = (by as usize)
                    .saturating_mul(brush.width as usize)
                    .saturating_add(bx as usize);
                let value = Some(brush.tiles[brush_index]);

                let map_index = (y as usize)
                    .saturating_mul(stride)
                    .saturating_add(x as usize);
                if layer.cells[map_index] != value {
                    layer.cells[map_index] = value;
                    changed = true;
                }
            }
        }

        if changed {
            self.map_cache.clear();
        }
    }

    fn erase_at(&mut self, x: u32, y: u32) {
        if self.active_layer >= self.map.layers.len() {
            return;
        }

        let stride = self.map.width as usize;
        if x >= self.map.width || y >= self.map.height {
            return;
        }

        let index = (y as usize)
            .saturating_mul(stride)
            .saturating_add(x as usize);
        let layer = &mut self.map.layers[self.active_layer];
        if layer.cells[index].is_some() {
            layer.cells[index] = None;
            self.map_cache.clear();
        }
    }

    fn add_layer(&mut self) {
        if self.map.layers.len() >= MAX_LAYERS {
            self.status = format!("Maximum layer count reached: {MAX_LAYERS}");
            return;
        }

        self.push_undo_snapshot();
        let name = format!("Layer {}", self.map.layers.len() + 1);
        self.map.add_layer(name);
        self.active_layer = self.map.layers.len().saturating_sub(1);
        self.rebuild_layer_name_edits();
        self.map_cache.clear();
        self.status = String::from("New layer created");
    }

    fn rename_layer(&mut self, index: usize) {
        if index >= self.map.layers.len() {
            return;
        }

        let name = self.layer_name_edits[index].trim().to_string();
        if name.is_empty() {
            self.status = String::from("Layer name cannot be empty");
            return;
        }

        if self.map.layers[index].name == name {
            self.status = String::from("Layer name unchanged");
            return;
        }

        self.push_undo_snapshot();
        self.map.layers[index].name = name.clone();
        self.layer_name_edits[index] = name;
        self.status = String::from("Layer renamed");
    }

    fn remove_layer(&mut self, index: usize) {
        if self.map.layers.len() <= 1 {
            self.status = String::from("At least one layer must exist");
            return;
        }

        if index >= self.map.layers.len() {
            return;
        }

        self.push_undo_snapshot();
        let name = self.map.layers[index].name.clone();
        self.map.layers.remove(index);
        if index < self.layer_name_edits.len() {
            self.layer_name_edits.remove(index);
        }

        if self.active_layer >= self.map.layers.len() {
            self.active_layer = self.map.layers.len().saturating_sub(1);
        } else if self.active_layer > index {
            self.active_layer = self.active_layer.saturating_sub(1);
        }

        self.map_cache.clear();
        self.status = format!("Layer removed: {name}");
    }

    fn copy_selection(&mut self, cut: bool) {
        let Some(selection) = self.map_selection else {
            self.status = String::from("No map selection");
            return;
        };

        if self.active_layer >= self.map.layers.len() {
            self.status = String::from("No valid active layer");
            return;
        }

        let map_width = self.map.width as usize;
        let mut cells = Vec::with_capacity((selection.width * selection.height) as usize);

        if cut {
            self.push_undo_snapshot();
            let layer = &mut self.map.layers[self.active_layer];
            let mut changed = false;

            for y in 0..selection.height {
                for x in 0..selection.width {
                    let gx = selection.x + x;
                    let gy = selection.y + y;
                    let index = (gy as usize)
                        .saturating_mul(map_width)
                        .saturating_add(gx as usize);
                    let value = layer.cells[index];
                    cells.push(value);
                    if value.is_some() {
                        layer.cells[index] = None;
                        changed = true;
                    }
                }
            }

            if changed {
                self.map_cache.clear();
            }
        } else {
            let layer = &self.map.layers[self.active_layer];
            for y in 0..selection.height {
                for x in 0..selection.width {
                    let gx = selection.x + x;
                    let gy = selection.y + y;
                    let index = (gy as usize)
                        .saturating_mul(map_width)
                        .saturating_add(gx as usize);
                    cells.push(layer.cells[index]);
                }
            }
        }

        self.clipboard = Some(ClipboardData {
            width: selection.width,
            height: selection.height,
            cells,
        });

        self.status = if cut {
            String::from("Selection cut")
        } else {
            String::from("Selection copied")
        };
    }

    fn paste_clipboard(&mut self) {
        let Some(clipboard) = self.clipboard.clone() else {
            self.status = String::from("Clipboard is empty");
            return;
        };

        if self.active_layer >= self.map.layers.len() {
            self.status = String::from("No valid active layer");
            return;
        }

        let anchor = self
            .hover_cell
            .or_else(|| {
                self.map_selection
                    .map(|selection| (selection.x, selection.y))
            })
            .unwrap_or((0, 0));

        let map_width = self.map.width;
        let map_height = self.map.height;
        let stride = map_width as usize;
        self.push_undo_snapshot();
        let layer = &mut self.map.layers[self.active_layer];
        let mut changed = false;

        for y in 0..clipboard.height {
            for x in 0..clipboard.width {
                let gx = anchor.0.saturating_add(x);
                let gy = anchor.1.saturating_add(y);
                if gx >= map_width || gy >= map_height {
                    continue;
                }

                let source_index = (y as usize)
                    .saturating_mul(clipboard.width as usize)
                    .saturating_add(x as usize);
                let target_index = (gy as usize)
                    .saturating_mul(stride)
                    .saturating_add(gx as usize);
                let value = clipboard.cells[source_index];

                if layer.cells[target_index] != value {
                    layer.cells[target_index] = value;
                    changed = true;
                }
            }
        }

        if changed {
            self.map_cache.clear();
            self.status = String::from("Clipboard pasted");
        } else {
            self.status = String::from("Paste did not change anything");
        }
    }

    fn add_attribute(&mut self) {
        let Some(target) = self.attribute_target() else {
            self.status = String::from("No tile selected for attributes");
            return;
        };

        let key = self.new_attribute_key.trim().to_string();
        if key.is_empty() {
            self.status = String::from("Attribute key cannot be empty");
            return;
        }

        let value = match self.new_attribute_kind {
            AttributeKind::Bool => AttributeValue::Bool(self.new_attribute_bool),
            AttributeKind::Number => match self.new_attribute_value.trim().parse::<f64>() {
                Ok(number) => AttributeValue::Number(number),
                Err(_) => {
                    self.status = String::from("Invalid numeric value");
                    return;
                }
            },
            AttributeKind::Text => AttributeValue::Text(self.new_attribute_value.clone()),
        };

        self.push_undo_snapshot();
        self.tile_attributes
            .entry(target)
            .or_default()
            .insert(key, value);

        self.attribute_drafts.remove(&target);
        self.new_attribute_key.clear();
        self.new_attribute_value.clear();
        self.new_attribute_bool = false;
        self.status = String::from("Attribute added");
    }

    fn save_attribute_draft(&mut self, key: &str) {
        let Some(target) = self.attribute_target() else {
            self.status = String::from("No tile selected for attributes");
            return;
        };

        let Some(current) = self
            .tile_attributes
            .get(&target)
            .and_then(|attributes| attributes.get(key))
            .cloned()
        else {
            self.status = String::from("No attributes to update");
            return;
        };

        let draft = self
            .attribute_drafts
            .get(&target)
            .and_then(|drafts| drafts.get(key))
            .cloned()
            .unwrap_or_else(|| current.to_string());

        let updated_value = match current {
            AttributeValue::Bool(_) => {
                let normalized = draft.trim().to_lowercase();
                match normalized.as_str() {
                    "true" | "1" | "yes" | "on" => AttributeValue::Bool(true),
                    "false" | "0" | "no" | "off" => AttributeValue::Bool(false),
                    _ => {
                        self.status =
                            String::from("Invalid bool value. Use true/false, 1/0, yes/no, on/off");
                        return;
                    }
                }
            }
            AttributeValue::Number(_) => match draft.trim().parse::<f64>() {
                Ok(value) => AttributeValue::Number(value),
                Err(_) => {
                    self.status = String::from("Invalid numeric value");
                    return;
                }
            },
            AttributeValue::Text(_) => AttributeValue::Text(draft),
        };

        if updated_value == current {
            self.status = String::from("Attribute unchanged");
            return;
        }

        self.push_undo_snapshot();
        if let Some(attributes) = self.tile_attributes.get_mut(&target) {
            attributes.insert(key.to_string(), updated_value);
        }
        self.status = String::from("Attribute updated");
    }

    fn remove_attribute(&mut self, key: &str) {
        let Some(target) = self.attribute_target() else {
            return;
        };

        let exists = self
            .tile_attributes
            .get(&target)
            .is_some_and(|attributes| attributes.contains_key(key));

        if exists {
            self.push_undo_snapshot();
        }

        if let Some(attributes) = self.tile_attributes.get_mut(&target) {
            attributes.remove(key);
            if attributes.is_empty() {
                self.tile_attributes.remove(&target);
            }
            if let Some(drafts) = self.attribute_drafts.get_mut(&target) {
                drafts.remove(key);
                if drafts.is_empty() {
                    self.attribute_drafts.remove(&target);
                }
            }
            self.status = String::from("Attribute removed");
        }
    }

    fn handle_keyboard_event(&mut self, event: keyboard::Event) {
        let keyboard::Event::KeyPressed {
            key,
            modifiers,
            repeat,
            ..
        } = event
        else {
            return;
        };

        if repeat || !modifiers.command() {
            return;
        }

        match key.as_ref() {
            Key::Character(c) if c.eq_ignore_ascii_case("z") && modifiers.shift() => self.redo(),
            Key::Character(c) if c.eq_ignore_ascii_case("z") => self.undo(),
            Key::Character(c) if c.eq_ignore_ascii_case("c") => self.copy_selection(false),
            Key::Character(c) if c.eq_ignore_ascii_case("x") => self.copy_selection(true),
            Key::Character(c) if c.eq_ignore_ascii_case("v") => self.paste_clipboard(),
            Key::Character(c) if c.eq_ignore_ascii_case("y") => self.redo(),
            _ => {}
        }
    }

    fn save_project(&mut self) {
        let Some(path) = FileDialog::new()
            .add_filter("JSON", &["json"])
            .set_file_name("spriced_map01.json")
            .save_file()
        else {
            return;
        };

        let project = self.to_project_document();

        let result = File::create(&path)
            .map_err(|error| error.to_string())
            .and_then(|file| {
                serde_json::to_writer_pretty(BufWriter::new(file), &project)
                    .map_err(|error| error.to_string())
            });

        match result {
            Ok(()) => {
                self.status = format!("Project saved: {}", path.to_string_lossy());
            }
            Err(error) => {
                self.status = format!("Failed to save project: {error}");
            }
        }
    }

    fn load_project(&mut self) {
        let Some(path) = FileDialog::new().add_filter("JSON", &["json"]).pick_file() else {
            return;
        };

        match self.load_project_from_path(&path) {
            Ok(()) => {
                self.status = format!("Project loaded: {}", path.to_string_lossy());
            }
            Err(error) => {
                self.status = format!("Failed to load project: {error}");
            }
        }
    }

    fn load_project_from_path(&mut self, path: &Path) -> Result<(), String> {
        let file = File::open(path).map_err(|error| error.to_string())?;
        let project: ProjectDocument =
            serde_json::from_reader(BufReader::new(file)).map_err(|error| error.to_string())?;

        if project.format != PROJECT_FORMAT {
            return Err(format!("Invalid project format: {}", project.format));
        }

        if project.version > PROJECT_VERSION {
            return Err(format!("Unsupported project version: {}", project.version));
        }

        let mut tilesets = Vec::with_capacity(project.tilesets.len());
        let base_dir = path.parent().unwrap_or(Path::new("."));
        let mut max_id = 0u32;

        for descriptor in project.tilesets {
            let raw_path = PathBuf::from(&descriptor.path);
            let resolved_path = if raw_path.is_absolute() {
                raw_path
            } else {
                base_dir.join(raw_path)
            };

            let tileset = Tileset::from_path_with_id(
                descriptor.id,
                resolved_path,
                descriptor.tile_width,
                descriptor.tile_height,
            )?;

            max_id = max_id.max(descriptor.id);
            tilesets.push(tileset);
        }

        let mut map = TileMap::from_project(project.map)?;
        if map.layers.is_empty() {
            map.add_layer(String::from("Layer 1"));
        }

        let mut attributes = BTreeMap::new();
        for entry in project.attributes {
            if !entry.attributes.is_empty() {
                attributes.insert(entry.tile, entry.attributes);
            }
        }

        self.push_undo_snapshot();
        self.map = map;
        self.tilesets = tilesets;
        self.tileset_lookup.clear();
        self.rebuild_tileset_lookup();
        self.next_tileset_id = max_id.saturating_add(1).max(1);
        self.active_layer = project
            .active_layer
            .min(self.map.layers.len().saturating_sub(1));
        self.active_tileset_id = project.active_tileset_id;
        self.palette_selection = project.palette_selection;
        self.tile_attributes = attributes;
        self.attribute_drafts.clear();
        self.map_selection = None;
        self.hover_cell = None;
        self.clipboard = None;
        self.palette_zoom = self.palette_zoom.clamp(MIN_PALETTE_ZOOM, MAX_PALETTE_ZOOM);
        self.map_width_input = self.map.width.to_string();
        self.map_height_input = self.map.height.to_string();
        self.tile_width_input = self.map.cell_width.to_string();
        self.tile_height_input = self.map.cell_height.to_string();
        self.ensure_active_tileset();
        self.ensure_palette_selection();
        self.sanitize_references();
        self.rebuild_layer_name_edits();
        self.map_cache.clear();
        self.palette_cache.clear();

        Ok(())
    }

    fn export_json(&mut self) {
        let Some(path) = FileDialog::new()
            .add_filter("JSON", &["json"])
            .set_file_name("map_export.json")
            .save_file()
        else {
            return;
        };

        let document = self.to_export_document();

        let result = File::create(&path)
            .map_err(|error| error.to_string())
            .and_then(|file| {
                serde_json::to_writer_pretty(BufWriter::new(file), &document)
                    .map_err(|error| error.to_string())
            });

        match result {
            Ok(()) => {
                self.status = format!("JSON exported: {}", path.to_string_lossy());
            }
            Err(error) => {
                self.status = format!("Failed to export JSON: {error}");
            }
        }
    }

    fn to_project_document(&self) -> ProjectDocument {
        let tilesets = self
            .tilesets
            .iter()
            .map(|tileset| ProjectTileset {
                id: tileset.id,
                path: tileset.path.to_string_lossy().to_string(),
                tile_width: tileset.tile_width,
                tile_height: tileset.tile_height,
            })
            .collect();

        let attributes = self
            .tile_attributes
            .iter()
            .filter(|(_, attrs)| !attrs.is_empty())
            .map(|(tile, attrs)| ProjectTileAttributes {
                tile: *tile,
                attributes: attrs.clone(),
            })
            .collect();

        ProjectDocument {
            format: PROJECT_FORMAT.to_string(),
            version: PROJECT_VERSION,
            map: ProjectMap {
                width: self.map.width,
                height: self.map.height,
                cell_width: self.map.cell_width,
                cell_height: self.map.cell_height,
                layers: self.map.layers.clone(),
            },
            tilesets,
            attributes,
            active_layer: self.active_layer,
            active_tileset_id: self.active_tileset_id,
            palette_selection: self.palette_selection,
        }
    }

    fn to_export_document(&self) -> ExportDocument {
        let tilesets = self
            .tilesets
            .iter()
            .map(|tileset| ExportTileset {
                id: tileset.id,
                name: tileset.name.clone(),
                image_path: tileset.path.to_string_lossy().to_string(),
                image_width: tileset.image_width,
                image_height: tileset.image_height,
                tile_width: tileset.tile_width,
                tile_height: tileset.tile_height,
                columns: tileset.columns,
                rows: tileset.rows,
                tile_count: tileset.tile_count(),
            })
            .collect();

        let layers = self
            .map
            .layers
            .iter()
            .map(|layer| ExportLayer {
                name: layer.name.clone(),
                cells: layer.cells.clone(),
            })
            .collect();

        let tiles = self
            .tile_attributes
            .iter()
            .filter(|(_, attrs)| !attrs.is_empty())
            .map(|(tile, attrs)| ExportTileAttributes {
                tile: *tile,
                attributes: attrs.clone(),
            })
            .collect();

        ExportDocument {
            format: EXPORT_FORMAT.to_string(),
            version: EXPORT_VERSION,
            map: ExportMap {
                width: self.map.width,
                height: self.map.height,
                cell_width: self.map.cell_width,
                cell_height: self.map.cell_height,
                layers,
            },
            tilesets,
            tiles,
        }
    }

    fn active_tileset(&self) -> Option<&Tileset> {
        let id = self.active_tileset_id?;
        let index = self.tileset_lookup.get(&id)?;
        self.tilesets.get(*index)
    }

    fn ensure_active_tileset(&mut self) {
        if self
            .active_tileset_id
            .is_some_and(|id| self.tileset_lookup.contains_key(&id))
        {
            return;
        }

        self.active_tileset_id = self.tilesets.first().map(|tileset| tileset.id);
    }

    fn ensure_palette_selection(&mut self) {
        if self.active_tileset().is_none() {
            self.palette_selection = None;
            self.brush = None;
            return;
        }

        self.palette_selection = self
            .palette_selection
            .and_then(|selection| self.clamp_palette_rect(selection))
            .or_else(|| Some(GridRect::new(0, 0, 1, 1)));

        self.rebuild_brush_from_palette_selection();
    }

    fn clamp_palette_rect(&self, selection: GridRect) -> Option<GridRect> {
        let tileset = self.active_tileset()?;
        clamp_rect_to_bounds(selection, tileset.columns, tileset.rows)
    }

    fn rebuild_brush_from_palette_selection(&mut self) {
        let Some(active_tileset_id) = self.active_tileset_id else {
            self.brush = None;
            return;
        };

        let Some(selection) = self.palette_selection else {
            self.brush = None;
            return;
        };

        let Some(index) = self.tileset_lookup.get(&active_tileset_id).copied() else {
            self.brush = None;
            return;
        };

        let tileset = &self.tilesets[index];
        if selection.width == 0
            || selection.height == 0
            || selection.x + selection.width > tileset.columns
            || selection.y + selection.height > tileset.rows
        {
            self.brush = None;
            return;
        }

        let mut tiles = Vec::with_capacity((selection.width * selection.height) as usize);
        for y in 0..selection.height {
            for x in 0..selection.width {
                let col = selection.x + x;
                let row = selection.y + y;
                let tile_id = row.saturating_mul(tileset.columns).saturating_add(col);
                if tile_id >= tileset.tile_count() {
                    self.brush = None;
                    return;
                }

                tiles.push(TileRef {
                    tileset_id: active_tileset_id,
                    tile_id,
                });
            }
        }

        self.brush = Some(TileBrush {
            width: selection.width,
            height: selection.height,
            tiles,
        });
    }

    fn sanitize_references(&mut self) {
        let mut tile_counts = HashMap::new();
        for tileset in &self.tilesets {
            tile_counts.insert(tileset.id, tileset.tile_count());
        }

        self.map.sanitize_tiles(&tile_counts);
        self.tile_attributes.retain(|tile, _| {
            tile_counts
                .get(&tile.tileset_id)
                .is_some_and(|count| tile.tile_id < *count)
        });
        self.attribute_drafts.retain(|tile, drafts| {
            let valid_tile = tile_counts
                .get(&tile.tileset_id)
                .is_some_and(|count| tile.tile_id < *count);
            if !valid_tile {
                return false;
            }

            if let Some(attributes) = self.tile_attributes.get(tile) {
                drafts.retain(|key, _| attributes.contains_key(key));
            } else {
                drafts.clear();
            }

            !drafts.is_empty()
        });

        if self.active_layer >= self.map.layers.len() {
            self.active_layer = self.map.layers.len().saturating_sub(1);
        }

        self.rebuild_layer_name_edits();
        self.ensure_active_tileset();
        self.palette_selection = self
            .palette_selection
            .and_then(|selection| self.clamp_palette_rect(selection));
        self.ensure_palette_selection();

        self.map_selection = self
            .map_selection
            .and_then(|selection| clamp_rect_to_bounds(selection, self.map.width, self.map.height));

        self.hover_cell = self
            .hover_cell
            .filter(|(x, y)| *x < self.map.width && *y < self.map.height);
    }

    fn rebuild_tileset_lookup(&mut self) {
        self.tileset_lookup.clear();
        for (index, tileset) in self.tilesets.iter().enumerate() {
            self.tileset_lookup.insert(tileset.id, index);
        }
    }

    fn attribute_target(&self) -> Option<TileRef> {
        self.brush.as_ref().and_then(TileBrush::primary)
    }

    fn attribute_draft_value(&self, tile: TileRef, key: &str, value: &AttributeValue) -> String {
        self.attribute_drafts
            .get(&tile)
            .and_then(|drafts| drafts.get(key))
            .cloned()
            .unwrap_or_else(|| value.to_string())
    }

    fn brush_label(&self) -> String {
        match &self.brush {
            Some(brush) => format!("Brush: {}x{}", brush.width, brush.height),
            None => String::from("Brush: none"),
        }
    }

    fn active_tileset_label(&self) -> String {
        if let Some(tileset) = self.active_tileset() {
            format!(
                "Active: {} | Tile {}x{}",
                tileset.name, tileset.tile_width, tileset.tile_height
            )
        } else {
            String::from("Active: none")
        }
    }

    fn tile_ref_label(&self, tile: TileRef) -> String {
        if let Some(index) = self.tileset_lookup.get(&tile.tileset_id)
            && let Some(tileset) = self.tilesets.get(*index)
        {
            return format!("{} / tile {}", tileset.name, tile.tile_id);
        }

        format!("tileset {} / tile {}", tile.tileset_id, tile.tile_id)
    }

    fn rebuild_layer_name_edits(&mut self) {
        self.layer_name_edits = self
            .map
            .layers
            .iter()
            .map(|layer| layer.name.clone())
            .collect();
    }
}

fn parse_u32(value: &str, min: u32, max: u32) -> Result<u32, String> {
    let parsed = value
        .trim()
        .parse::<u32>()
        .map_err(|_| format!("Invalid value: {value}"))?;

    if parsed < min || parsed > max {
        return Err(format!("Value out of range: {parsed}"));
    }

    Ok(parsed)
}

fn clamp_rect_to_bounds(rect: GridRect, bound_width: u32, bound_height: u32) -> Option<GridRect> {
    if rect.width == 0 || rect.height == 0 || bound_width == 0 || bound_height == 0 {
        return None;
    }

    let max_x = bound_width.saturating_sub(1);
    let max_y = bound_height.saturating_sub(1);

    let x = rect.x.min(max_x);
    let y = rect.y.min(max_y);
    let end_x = rect.end_x().min(max_x);
    let end_y = rect.end_y().min(max_y);

    if end_x < x || end_y < y {
        return None;
    }

    Some(GridRect::new(
        x,
        y,
        end_x.saturating_sub(x).saturating_add(1),
        end_y.saturating_sub(y).saturating_add(1),
    ))
}

impl fmt::Display for Tool {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Tool::Paint => write!(f, "paint"),
            Tool::Erase => write!(f, "erase"),
            Tool::Select => write!(f, "select"),
        }
    }
}

impl Layer {
    fn new(name: String, cell_count: usize) -> Self {
        Self {
            name,
            cells: vec![None; cell_count],
        }
    }
}

impl TileMap {
    fn new(width: u32, height: u32, cell_width: u32, cell_height: u32) -> Self {
        let cell_count = (width as usize).saturating_mul(height as usize);
        Self {
            width,
            height,
            cell_width,
            cell_height,
            layers: vec![Layer::new(String::from("Layer 1"), cell_count)],
        }
    }

    fn from_project(project_map: ProjectMap) -> Result<Self, String> {
        if project_map.width == 0 || project_map.height == 0 {
            return Err(String::from("Invalid map dimensions"));
        }

        if project_map.cell_width == 0 || project_map.cell_height == 0 {
            return Err(String::from("Invalid cell size"));
        }

        let expected = (project_map.width as usize).saturating_mul(project_map.height as usize);
        for (index, layer) in project_map.layers.iter().enumerate() {
            if layer.cells.len() != expected {
                return Err(format!(
                    "Layer {} has {} cells but expected {}",
                    index + 1,
                    layer.cells.len(),
                    expected
                ));
            }
        }

        let layers = if project_map.layers.is_empty() {
            vec![Layer::new(String::from("Layer 1"), expected)]
        } else {
            project_map.layers
        };

        Ok(Self {
            width: project_map.width,
            height: project_map.height,
            cell_width: project_map.cell_width,
            cell_height: project_map.cell_height,
            layers,
        })
    }

    fn resize(&mut self, width: u32, height: u32) {
        let next_len = (width as usize).saturating_mul(height as usize);
        let copy_width = self.width.min(width);
        let copy_height = self.height.min(height);

        for layer in &mut self.layers {
            let mut next_cells = vec![None; next_len];

            for y in 0..copy_height {
                let old_row = (y as usize).saturating_mul(self.width as usize);
                let new_row = (y as usize).saturating_mul(width as usize);
                let count = copy_width as usize;

                let old_slice = &layer.cells[old_row..old_row + count];
                let new_slice = &mut next_cells[new_row..new_row + count];
                new_slice.copy_from_slice(old_slice);
            }

            layer.cells = next_cells;
        }

        self.width = width;
        self.height = height;
    }

    fn add_layer(&mut self, name: String) {
        let cell_count = (self.width as usize).saturating_mul(self.height as usize);
        self.layers.push(Layer::new(name, cell_count));
    }

    fn sanitize_tiles(&mut self, tile_counts: &HashMap<u32, u32>) {
        for layer in &mut self.layers {
            for cell in &mut layer.cells {
                if let Some(tile) = cell {
                    let valid = tile_counts
                        .get(&tile.tileset_id)
                        .is_some_and(|count| tile.tile_id < *count);
                    if !valid {
                        *cell = None;
                    }
                }
            }
        }
    }
}

impl Tileset {
    fn from_path_with_id(
        id: u32,
        path: PathBuf,
        tile_width: u32,
        tile_height: u32,
    ) -> Result<Self, String> {
        let image = image_rs::open(&path).map_err(|error| {
            format!("Failed to open tileset {}: {error}", path.to_string_lossy())
        })?;

        let image_width = image.width();
        let image_height = image.height();

        if tile_width == 0 || tile_height == 0 {
            return Err(String::from("Tile width/height must be greater than 0"));
        }

        let columns = image_width / tile_width;
        let rows = image_height / tile_height;

        if columns == 0 || rows == 0 {
            return Err(format!(
                "Tile slicing {}x{} does not fit image {}x{}",
                tile_width, tile_height, image_width, image_height
            ));
        }

        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .map(|name| name.to_string())
            .unwrap_or_else(|| format!("tileset_{id}"));

        Ok(Self {
            id,
            name,
            path: path.clone(),
            handle: Handle::from_path(path),
            image_width,
            image_height,
            tile_width,
            tile_height,
            columns,
            rows,
        })
    }

    fn reconfigure(&mut self, tile_width: u32, tile_height: u32) -> Result<(), String> {
        if tile_width == 0 || tile_height == 0 {
            return Err(String::from("Tile width/height must be greater than 0"));
        }

        let columns = self.image_width / tile_width;
        let rows = self.image_height / tile_height;

        if columns == 0 || rows == 0 {
            return Err(format!(
                "Tile slicing {}x{} does not fit image {}x{}",
                tile_width, tile_height, self.image_width, self.image_height
            ));
        }

        self.tile_width = tile_width;
        self.tile_height = tile_height;
        self.columns = columns;
        self.rows = rows;

        Ok(())
    }

    fn tile_count(&self) -> u32 {
        self.columns.saturating_mul(self.rows)
    }

    fn source_rect(&self, tile_id: u32) -> Option<Rectangle> {
        if tile_id >= self.tile_count() {
            return None;
        }

        let col = tile_id % self.columns;
        let row = tile_id / self.columns;

        Some(Rectangle {
            x: (col.saturating_mul(self.tile_width)) as f32,
            y: (row.saturating_mul(self.tile_height)) as f32,
            width: self.tile_width as f32,
            height: self.tile_height as f32,
        })
    }
}

impl TileBrush {
    fn primary(&self) -> Option<TileRef> {
        self.tiles.first().copied()
    }
}

impl GridRect {
    fn new(x: u32, y: u32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    fn from_points(a: (u32, u32), b: (u32, u32)) -> Self {
        let min_x = a.0.min(b.0);
        let min_y = a.1.min(b.1);
        let max_x = a.0.max(b.0);
        let max_y = a.1.max(b.1);

        Self {
            x: min_x,
            y: min_y,
            width: max_x.saturating_sub(min_x).saturating_add(1),
            height: max_y.saturating_sub(min_y).saturating_add(1),
        }
    }

    fn end_x(&self) -> u32 {
        self.x.saturating_add(self.width.saturating_sub(1))
    }

    fn end_y(&self) -> u32 {
        self.y.saturating_add(self.height.saturating_sub(1))
    }
}

impl AttributeKind {
    const ALL: [AttributeKind; 3] = [
        AttributeKind::Bool,
        AttributeKind::Number,
        AttributeKind::Text,
    ];
}

impl fmt::Display for AttributeKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AttributeKind::Bool => write!(f, "Bool"),
            AttributeKind::Number => write!(f, "Number"),
            AttributeKind::Text => write!(f, "Text"),
        }
    }
}

impl fmt::Display for AttributeValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AttributeValue::Bool(value) => write!(f, "{value}"),
            AttributeValue::Number(value) => write!(f, "{value}"),
            AttributeValue::Text(value) => write!(f, "{value}"),
        }
    }
}

struct MapCanvasProgram<'a> {
    cache: &'a canvas::Cache,
    map: &'a TileMap,
    tilesets: &'a [Tileset],
    tileset_lookup: &'a HashMap<u32, usize>,
    camera: Camera,
    tool: Tool,
    brush: Option<&'a TileBrush>,
    selection: Option<GridRect>,
    hover_cell: Option<(u32, u32)>,
}

#[derive(Debug, Default)]
struct MapCanvasState {
    painting: bool,
    erasing: bool,
    panning: bool,
    selecting: bool,
    selection_anchor: Option<(u32, u32)>,
    last_cell: Option<(u32, u32)>,
    last_cursor_position: Option<Point>,
    hover_cell: Option<(u32, u32)>,
}

impl<'a> MapCanvasProgram<'a> {
    fn cell_at(&self, local_position: Point) -> Option<(u32, u32)> {
        let world_x = (local_position.x - self.camera.offset.x) / self.camera.zoom;
        let world_y = (local_position.y - self.camera.offset.y) / self.camera.zoom;

        if world_x < 0.0 || world_y < 0.0 {
            return None;
        }

        let cell_x = (world_x / self.map.cell_width as f32).floor() as i32;
        let cell_y = (world_y / self.map.cell_height as f32).floor() as i32;

        if cell_x < 0
            || cell_y < 0
            || cell_x >= self.map.width as i32
            || cell_y >= self.map.height as i32
        {
            return None;
        }

        Some((cell_x as u32, cell_y as u32))
    }

    fn visible_region(&self, bounds: Size) -> (u32, u32, u32, u32) {
        let zoom = self.camera.zoom;
        let cell_w = self.map.cell_width as f32;
        let cell_h = self.map.cell_height as f32;

        let left = (-self.camera.offset.x) / zoom;
        let top = (-self.camera.offset.y) / zoom;
        let right = (bounds.width - self.camera.offset.x) / zoom;
        let bottom = (bounds.height - self.camera.offset.y) / zoom;

        let start_x = ((left / cell_w).floor().max(0.0)) as u32;
        let start_y = ((top / cell_h).floor().max(0.0)) as u32;
        let end_x = ((right / cell_w).ceil().max(0.0)) as u32;
        let end_y = ((bottom / cell_h).ceil().max(0.0)) as u32;

        (
            start_x.min(self.map.width),
            start_y.min(self.map.height),
            end_x.min(self.map.width),
            end_y.min(self.map.height),
        )
    }

    fn draw_base(&self, frame: &mut canvas::Frame) {
        frame.fill_rectangle(
            Point::new(0.0, 0.0),
            frame.size(),
            Color::from_rgb(0.07, 0.08, 0.10),
        );

        let zoom = self.camera.zoom;
        let cell_w = self.map.cell_width as f32 * zoom;
        let cell_h = self.map.cell_height as f32 * zoom;
        let (start_x, start_y, end_x, end_y) = self.visible_region(frame.size());

        let atlases: Vec<(canvas::Image, Size)> = self
            .tilesets
            .iter()
            .map(|tileset| {
                (
                    canvas::Image::new(tileset.handle.clone())
                        .filter_method(FilterMethod::Nearest)
                        .snap(true),
                    Size::new(tileset.image_width as f32, tileset.image_height as f32),
                )
            })
            .collect();

        for layer in &self.map.layers {
            for y in start_y..end_y {
                let row_offset = (y as usize).saturating_mul(self.map.width as usize);
                for x in start_x..end_x {
                    let index = row_offset.saturating_add(x as usize);
                    let Some(tile_ref) = layer.cells[index] else {
                        continue;
                    };

                    let Some(tileset_index) =
                        self.tileset_lookup.get(&tile_ref.tileset_id).copied()
                    else {
                        continue;
                    };

                    let tileset = &self.tilesets[tileset_index];
                    let Some(source) = tileset.source_rect(tile_ref.tile_id) else {
                        continue;
                    };

                    let destination = Rectangle {
                        x: self.camera.offset.x + x as f32 * cell_w,
                        y: self.camera.offset.y + y as f32 * cell_h,
                        width: cell_w,
                        height: cell_h,
                    };

                    let (atlas, image_size) = &atlases[tileset_index];
                    draw_sub_image(frame, atlas, *image_size, source, destination);
                }
            }
        }

        if zoom >= 0.35 {
            let grid_color = Color::from_rgba(0.70, 0.74, 0.78, 0.2);
            let region_width = (end_x.saturating_sub(start_x)) as f32 * cell_w;
            let region_height = (end_y.saturating_sub(start_y)) as f32 * cell_h;
            let origin_x = self.camera.offset.x + start_x as f32 * cell_w;
            let origin_y = self.camera.offset.y + start_y as f32 * cell_h;

            for x in start_x..=end_x {
                let px = self.camera.offset.x + x as f32 * cell_w;
                frame.fill_rectangle(
                    Point::new(px, origin_y),
                    Size::new(1.0, region_height.max(1.0)),
                    grid_color,
                );
            }

            for y in start_y..=end_y {
                let py = self.camera.offset.y + y as f32 * cell_h;
                frame.fill_rectangle(
                    Point::new(origin_x, py),
                    Size::new(region_width.max(1.0), 1.0),
                    grid_color,
                );
            }
        }

        frame.stroke_rectangle(
            Point::new(self.camera.offset.x, self.camera.offset.y),
            Size::new(
                self.map.width as f32 * cell_w,
                self.map.height as f32 * cell_h,
            ),
            canvas::Stroke::default()
                .with_color(Color::from_rgb(0.44, 0.48, 0.52))
                .with_width(1.5),
        );
    }

    fn cell_rect(&self, cell_x: u32, cell_y: u32, width: u32, height: u32) -> Rectangle {
        let cell_w = self.map.cell_width as f32 * self.camera.zoom;
        let cell_h = self.map.cell_height as f32 * self.camera.zoom;

        Rectangle {
            x: self.camera.offset.x + cell_x as f32 * cell_w,
            y: self.camera.offset.y + cell_y as f32 * cell_h,
            width: width as f32 * cell_w,
            height: height as f32 * cell_h,
        }
    }

    fn draw_overlay(&self, frame: &mut canvas::Frame) {
        if let Some(selection) = self.selection {
            let rect = self.cell_rect(selection.x, selection.y, selection.width, selection.height);
            frame.fill_rectangle(
                Point::new(rect.x, rect.y),
                Size::new(rect.width, rect.height),
                Color::from_rgba(0.25, 0.55, 1.0, 0.18),
            );
            frame.stroke_rectangle(
                Point::new(rect.x, rect.y),
                Size::new(rect.width, rect.height),
                canvas::Stroke::default()
                    .with_color(Color::from_rgba(0.3, 0.8, 1.0, 0.95))
                    .with_width(2.0),
            );
        }

        if let Some((cell_x, cell_y)) = self.hover_cell {
            match self.tool {
                Tool::Paint => {
                    if let Some(brush) = self.brush {
                        let rect = self.cell_rect(cell_x, cell_y, brush.width, brush.height);
                        frame.fill_rectangle(
                            Point::new(rect.x, rect.y),
                            Size::new(rect.width, rect.height),
                            Color::from_rgba(0.2, 0.8, 1.0, 0.2),
                        );
                        frame.stroke_rectangle(
                            Point::new(rect.x, rect.y),
                            Size::new(rect.width, rect.height),
                            canvas::Stroke::default()
                                .with_color(Color::from_rgba(0.2, 0.95, 1.0, 0.95))
                                .with_width(2.0),
                        );
                    }
                }
                Tool::Erase => {
                    let rect = self.cell_rect(cell_x, cell_y, 1, 1);
                    frame.fill_rectangle(
                        Point::new(rect.x, rect.y),
                        Size::new(rect.width, rect.height),
                        Color::from_rgba(1.0, 0.2, 0.2, 0.20),
                    );
                    frame.stroke_rectangle(
                        Point::new(rect.x, rect.y),
                        Size::new(rect.width, rect.height),
                        canvas::Stroke::default()
                            .with_color(Color::from_rgba(1.0, 0.35, 0.35, 0.95))
                            .with_width(2.0),
                    );
                }
                Tool::Select => {
                    let rect = self.cell_rect(cell_x, cell_y, 1, 1);
                    frame.stroke_rectangle(
                        Point::new(rect.x, rect.y),
                        Size::new(rect.width, rect.height),
                        canvas::Stroke::default()
                            .with_color(Color::from_rgba(1.0, 0.89, 0.22, 0.95))
                            .with_width(2.0),
                    );
                }
            }
        }
    }
}

impl<'a> canvas::Program<Message> for MapCanvasProgram<'a> {
    type State = MapCanvasState;

    fn update(
        &self,
        state: &mut Self::State,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if let Some(local) = cursor.position_in(bounds)
                    && let Some(cell) = self.cell_at(local)
                {
                    state.last_cell = Some(cell);
                    match self.tool {
                        Tool::Paint => {
                            state.painting = true;
                            state.erasing = false;
                            state.selecting = false;
                            return Some(
                                canvas::Action::publish(Message::MapCanvasEvent(
                                    MapCanvasMessage::PaintAt {
                                        x: cell.0,
                                        y: cell.1,
                                        begin: true,
                                    },
                                ))
                                .and_capture(),
                            );
                        }
                        Tool::Erase => {
                            state.painting = false;
                            state.erasing = true;
                            state.selecting = false;
                            return Some(
                                canvas::Action::publish(Message::MapCanvasEvent(
                                    MapCanvasMessage::EraseAt {
                                        x: cell.0,
                                        y: cell.1,
                                        begin: true,
                                    },
                                ))
                                .and_capture(),
                            );
                        }
                        Tool::Select => {
                            state.painting = false;
                            state.erasing = false;
                            state.selecting = true;
                            state.selection_anchor = Some(cell);
                            let selection = GridRect::from_points(cell, cell);
                            return Some(
                                canvas::Action::publish(Message::MapCanvasEvent(
                                    MapCanvasMessage::SetSelection(Some(selection)),
                                ))
                                .and_capture(),
                            );
                        }
                    }
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) => {
                if let Some(local) = cursor.position_in(bounds)
                    && let Some(cell) = self.cell_at(local)
                {
                    state.painting = false;
                    state.erasing = true;
                    state.selecting = false;
                    state.last_cell = Some(cell);
                    return Some(
                        canvas::Action::publish(Message::MapCanvasEvent(
                            MapCanvasMessage::EraseAt {
                                x: cell.0,
                                y: cell.1,
                                begin: true,
                            },
                        ))
                        .and_capture(),
                    );
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Middle)) => {
                if let Some(local) = cursor.position_in(bounds) {
                    state.panning = true;
                    state.last_cursor_position = Some(local);
                    state.painting = false;
                    state.erasing = false;
                    state.selecting = false;
                    return Some(canvas::Action::capture());
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                let was_paint_or_erase = state.painting || state.erasing;
                let was_active = was_paint_or_erase || state.selecting;
                state.painting = false;
                state.erasing = false;
                state.selecting = false;
                state.selection_anchor = None;
                state.last_cell = None;
                if was_active {
                    if was_paint_or_erase {
                        return Some(
                            canvas::Action::publish(Message::MapCanvasEvent(
                                MapCanvasMessage::EndEdit,
                            ))
                            .and_capture(),
                        );
                    }
                    return Some(canvas::Action::capture());
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Right)) => {
                if state.erasing {
                    state.erasing = false;
                    state.last_cell = None;
                    return Some(
                        canvas::Action::publish(Message::MapCanvasEvent(MapCanvasMessage::EndEdit))
                            .and_capture(),
                    );
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Middle)) => {
                if state.panning {
                    state.panning = false;
                    state.last_cursor_position = None;
                    return Some(canvas::Action::capture());
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let hover_cell = cursor.position_in(bounds).and_then(|pos| self.cell_at(pos));

                if state.panning {
                    if let (Some(current), Some(previous)) =
                        (cursor.position_in(bounds), state.last_cursor_position)
                    {
                        let delta = current - previous;
                        state.last_cursor_position = Some(current);

                        if delta.x.abs() > 0.0 || delta.y.abs() > 0.0 {
                            return Some(
                                canvas::Action::publish(Message::MapCanvasEvent(
                                    MapCanvasMessage::Pan(delta.x, delta.y),
                                ))
                                .and_capture(),
                            );
                        }
                    }
                }

                if (state.painting || state.erasing)
                    && let Some(cell) = hover_cell
                    && state.last_cell != Some(cell)
                {
                    state.last_cell = Some(cell);
                    let message = if state.erasing {
                        MapCanvasMessage::EraseAt {
                            x: cell.0,
                            y: cell.1,
                            begin: false,
                        }
                    } else {
                        MapCanvasMessage::PaintAt {
                            x: cell.0,
                            y: cell.1,
                            begin: false,
                        }
                    };

                    return Some(
                        canvas::Action::publish(Message::MapCanvasEvent(message)).and_capture(),
                    );
                }

                if state.selecting
                    && let Some(anchor) = state.selection_anchor
                    && let Some(cell) = hover_cell
                {
                    let selection = GridRect::from_points(anchor, cell);
                    return Some(
                        canvas::Action::publish(Message::MapCanvasEvent(
                            MapCanvasMessage::SetSelection(Some(selection)),
                        ))
                        .and_capture(),
                    );
                }

                if state.hover_cell != hover_cell {
                    state.hover_cell = hover_cell;
                    return Some(
                        canvas::Action::publish(Message::MapCanvasEvent(
                            MapCanvasMessage::HoverCell(hover_cell),
                        ))
                        .and_capture(),
                    );
                }
            }
            Event::Mouse(mouse::Event::CursorLeft) => {
                let was_editing = state.painting || state.erasing;
                state.painting = false;
                state.erasing = false;
                state.hover_cell = None;
                if was_editing {
                    return Some(
                        canvas::Action::publish(Message::MapCanvasEvent(MapCanvasMessage::EndEdit))
                            .and_capture(),
                    );
                }
                return Some(
                    canvas::Action::publish(Message::MapCanvasEvent(MapCanvasMessage::HoverCell(
                        None,
                    )))
                    .and_capture(),
                );
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                if let Some(local) = cursor.position_in(bounds) {
                    let zoom_delta = match delta {
                        mouse::ScrollDelta::Lines { y, .. } => y * 0.12,
                        mouse::ScrollDelta::Pixels { y, .. } => y * 0.0015,
                    }
                    .clamp(-0.85, 2.0);

                    return Some(
                        canvas::Action::publish(Message::MapCanvasEvent(MapCanvasMessage::Zoom {
                            delta: zoom_delta,
                            cursor: local,
                        }))
                        .and_capture(),
                    );
                }
            }
            _ => {}
        }

        None
    }

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &iced::Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let base = self
            .cache
            .draw(renderer, bounds.size(), |frame| self.draw_base(frame));

        let mut overlay = canvas::Frame::new(renderer, bounds.size());
        self.draw_overlay(&mut overlay);

        vec![base, overlay.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        state: &Self::State,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if state.panning {
            mouse::Interaction::Grabbing
        } else if cursor.is_over(bounds) {
            match self.tool {
                Tool::Paint | Tool::Erase => mouse::Interaction::Crosshair,
                Tool::Select => mouse::Interaction::Pointer,
            }
        } else {
            mouse::Interaction::default()
        }
    }
}

struct PaletteCanvasProgram<'a> {
    cache: &'a canvas::Cache,
    tileset: &'a Tileset,
    zoom: f32,
    selection: Option<GridRect>,
}

#[derive(Debug, Default)]
struct PaletteCanvasState {
    hover_tile: Option<(u32, u32)>,
    drag_anchor: Option<(u32, u32)>,
}

impl<'a> PaletteCanvasProgram<'a> {
    fn tile_at(&self, local_position: Point) -> Option<(u32, u32)> {
        if local_position.x < 0.0 || local_position.y < 0.0 {
            return None;
        }

        let image_x = local_position.x / self.zoom;
        let image_y = local_position.y / self.zoom;

        if image_x >= self.tileset.image_width as f32 || image_y >= self.tileset.image_height as f32
        {
            return None;
        }

        let col = (image_x / self.tileset.tile_width as f32).floor() as u32;
        let row = (image_y / self.tileset.tile_height as f32).floor() as u32;

        if col >= self.tileset.columns || row >= self.tileset.rows {
            return None;
        }

        Some((col, row))
    }

    fn tile_rect(&self, col: u32, row: u32) -> Rectangle {
        Rectangle {
            x: col as f32 * self.tileset.tile_width as f32 * self.zoom,
            y: row as f32 * self.tileset.tile_height as f32 * self.zoom,
            width: self.tileset.tile_width as f32 * self.zoom,
            height: self.tileset.tile_height as f32 * self.zoom,
        }
    }

    fn selection_rect_pixels(&self, selection: GridRect) -> Rectangle {
        Rectangle {
            x: selection.x as f32 * self.tileset.tile_width as f32 * self.zoom,
            y: selection.y as f32 * self.tileset.tile_height as f32 * self.zoom,
            width: selection.width as f32 * self.tileset.tile_width as f32 * self.zoom,
            height: selection.height as f32 * self.tileset.tile_height as f32 * self.zoom,
        }
    }

    fn draw_base(&self, frame: &mut canvas::Frame) {
        frame.fill_rectangle(
            Point::new(0.0, 0.0),
            frame.size(),
            Color::from_rgb(0.06, 0.07, 0.09),
        );

        let image = canvas::Image::new(self.tileset.handle.clone())
            .filter_method(FilterMethod::Nearest)
            .snap(true);

        frame.draw_image(
            Rectangle {
                x: 0.0,
                y: 0.0,
                width: self.tileset.image_width as f32 * self.zoom,
                height: self.tileset.image_height as f32 * self.zoom,
            },
            image,
        );

        if self.zoom >= 0.35 {
            let stroke = canvas::Stroke::default()
                .with_color(Color::from_rgba(0.84, 0.87, 0.92, 0.24))
                .with_width(1.0);

            for row in 0..self.tileset.rows {
                for col in 0..self.tileset.columns {
                    let rect = self.tile_rect(col, row);
                    frame.stroke_rectangle(
                        Point::new(rect.x, rect.y),
                        Size::new(rect.width, rect.height),
                        stroke,
                    );
                }
            }
        }
    }

    fn draw_overlay(&self, state: &PaletteCanvasState, frame: &mut canvas::Frame) {
        if let Some(selection) = self.selection {
            let rect = self.selection_rect_pixels(selection);
            frame.fill_rectangle(
                Point::new(rect.x, rect.y),
                Size::new(rect.width, rect.height),
                Color::from_rgba(1.0, 0.75, 0.12, 0.20),
            );
            frame.stroke_rectangle(
                Point::new(rect.x, rect.y),
                Size::new(rect.width, rect.height),
                canvas::Stroke::default()
                    .with_color(Color::from_rgba(1.0, 0.85, 0.25, 1.0))
                    .with_width(3.0),
            );
        }

        if let Some((col, row)) = state.hover_tile {
            let rect = self.tile_rect(col, row);
            frame.fill_rectangle(
                Point::new(rect.x, rect.y),
                Size::new(rect.width, rect.height),
                Color::from_rgba(0.2, 0.95, 1.0, 0.25),
            );
            frame.stroke_rectangle(
                Point::new(rect.x, rect.y),
                Size::new(rect.width, rect.height),
                canvas::Stroke::default()
                    .with_color(Color::from_rgba(0.15, 1.0, 1.0, 1.0))
                    .with_width(3.0),
            );
        }
    }
}

impl<'a> canvas::Program<Message> for PaletteCanvasProgram<'a> {
    type State = PaletteCanvasState;

    fn update(
        &self,
        state: &mut Self::State,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        match event {
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let hover_tile = cursor.position_in(bounds).and_then(|pos| self.tile_at(pos));

                if let Some(anchor) = state.drag_anchor
                    && let Some(current) = hover_tile
                {
                    let selection = GridRect::from_points(anchor, current);
                    state.hover_tile = hover_tile;
                    return Some(
                        canvas::Action::publish(Message::PaletteCanvasEvent(
                            PaletteCanvasMessage::SelectRect(selection),
                        ))
                        .and_capture(),
                    );
                }

                if state.hover_tile != hover_tile {
                    state.hover_tile = hover_tile;
                    return Some(canvas::Action::request_redraw());
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if let Some(local) = cursor.position_in(bounds)
                    && let Some(tile) = self.tile_at(local)
                {
                    state.drag_anchor = Some(tile);
                    state.hover_tile = Some(tile);
                    let selection = GridRect::from_points(tile, tile);
                    return Some(
                        canvas::Action::publish(Message::PaletteCanvasEvent(
                            PaletteCanvasMessage::SelectRect(selection),
                        ))
                        .and_capture(),
                    );
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if state.drag_anchor.take().is_some() {
                    return Some(canvas::Action::request_redraw().and_capture());
                }
            }
            Event::Mouse(mouse::Event::CursorLeft) => {
                if state.hover_tile.take().is_some() {
                    return Some(canvas::Action::request_redraw());
                }
            }
            _ => {}
        }

        None
    }

    fn draw(
        &self,
        state: &Self::State,
        renderer: &iced::Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let base = self
            .cache
            .draw(renderer, bounds.size(), |frame| self.draw_base(frame));

        let mut overlay = canvas::Frame::new(renderer, bounds.size());
        self.draw_overlay(state, &mut overlay);

        vec![base, overlay.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        _state: &Self::State,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if cursor.is_over(bounds) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }
}

fn draw_sub_image(
    frame: &mut canvas::Frame,
    atlas: &canvas::Image,
    atlas_size: Size,
    source: Rectangle,
    destination: Rectangle,
) {
    if source.width <= 0.0 || source.height <= 0.0 {
        return;
    }

    let scale_x = destination.width / source.width;
    let scale_y = destination.height / source.height;

    let image_bounds = Rectangle {
        x: destination.x - source.x * scale_x,
        y: destination.y - source.y * scale_y,
        width: atlas_size.width * scale_x,
        height: atlas_size.height * scale_y,
    };

    frame.with_clip(destination, |frame| {
        frame.draw_image(image_bounds, atlas.clone());
    });
}
