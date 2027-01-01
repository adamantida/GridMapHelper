//! Модульные тесты Task 8: история, вкладки, выделение, команды, слои, привязка, drag и inline.

use std::collections::HashSet;
use std::io::Cursor;
use std::path::PathBuf;

use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};

use crate::app::TabId;
use crate::app::*;
use crate::assets::{AssetStatus, AssetStore, ImageAsset, encode_data_url};
use crate::geometry::*;
use crate::model::*;
use crate::persistence::{ProjectFile, validate_project_file};

fn loc_id(id: &str) -> LocationId {
    LocationId::from(id)
}

fn pin(id: &str) -> AnchorId {
    AnchorId::from(id)
}

fn path_id(id: &str) -> PathId {
    PathId::from(id)
}

fn note_id(id: &str) -> NoteId {
    NoteId::from(id)
}

fn group_id(id: &str) -> GroupId {
    GroupId::from(id)
}

fn sample_project() -> Project {
    Project {
        title: "Земли Семи Ветров".to_owned(),
        locations: vec![
            Location {
                id: loc_id("loc-a"),
                title: "Старый перевал".to_owned(),
                description: "Горный тракт.".to_owned(),
                image: AssetId::from("asset-a"),
                x: 0.0,
                y: 0.0,
                width: 300.0,
                aspect: 1.5,
                anchors: vec![
                    Anchor {
                        id: pin("pin-a"),
                        name: "Северные ворота".to_owned(),
                        u: 0.2,
                        v: 0.2,
                    },
                    Anchor {
                        id: pin("pin-b"),
                        name: "Смотровая".to_owned(),
                        u: 0.9,
                        v: 0.5,
                    },
                ],
                z_index: 0,
                group_id: None,
            },
            Location {
                id: loc_id("loc-b"),
                title: "Северная гавань".to_owned(),
                description: "Вольный порт.".to_owned(),
                image: AssetId::from("asset-b"),
                x: 500.0,
                y: 0.0,
                width: 200.0,
                aspect: 1.0,
                anchors: vec![Anchor {
                    id: pin("pin-c"),
                    name: "Рыночная площадь".to_owned(),
                    u: 0.5,
                    v: 0.5,
                }],
                z_index: 0,
                group_id: None,
            },
        ],
        paths: vec![Path {
            id: path_id("way-1"),
            from: pin("pin-a"),
            to: pin("pin-c"),
            name: "Соляной тракт".to_owned(),
            duration: "3 дня".to_owned(),
            travel_hours: 72.0,
            kind: PathKind::Road,
            shape: PathShape::Curved,
            routing: PathRouting::Over,
            bidirectional: false,
            bend: DEFAULT_BEND,
            waypoints: Vec::new(),
            description: "Караванная дорога.".to_owned(),
            z_index: DEFAULT_PATH_Z,
        }],
        notes: vec![
            Note {
                id: note_id("note-1"),
                x: 30.0,
                y: 20.0,
                width: NOTE_DEFAULT_WIDTH,
                height: None,
                tone: NoteTone::Parchment,
                title: "Слух из таверны".to_owned(),
                text: "Текст заметки.".to_owned(),
                z_index: 0,
                group_id: None,
                attachment: None,
            },
            Note {
                id: note_id("note-2"),
                x: 400.0,
                y: 300.0,
                width: NOTE_DEFAULT_WIDTH,
                height: None,
                tone: NoteTone::Ink,
                title: "Свободная заметка".to_owned(),
                text: "Текст.".to_owned(),
                z_index: 0,
                group_id: None,
                attachment: None,
            },
        ],
        groups: Vec::new(),
    }
}

fn tab() -> AtlasTab {
    AtlasTab::with_project(TabId::new(1), sample_project())
}

fn location_opt<'a>(tab: &'a AtlasTab, id: &str) -> Option<&'a Location> {
    tab.project.locations.iter().find(|l| l.id == loc_id(id))
}

fn path_opt<'a>(tab: &'a AtlasTab, id: &str) -> Option<&'a Path> {
    tab.project.paths.iter().find(|p| p.id == path_id(id))
}

fn note_opt<'a>(tab: &'a AtlasTab, id: &str) -> Option<&'a Note> {
    tab.project.notes.iter().find(|n| n.id == note_id(id))
}

fn group_opt<'a>(tab: &'a AtlasTab, id: &str) -> Option<&'a Group> {
    tab.project.groups.iter().find(|g| g.id == group_id(id))
}

fn find_location<'a>(tab: &'a AtlasTab, id: &str) -> &'a Location {
    location_opt(tab, id).expect("location must exist")
}

fn find_path<'a>(tab: &'a AtlasTab, id: &str) -> &'a Path {
    path_opt(tab, id).expect("path must exist")
}

fn find_note<'a>(tab: &'a AtlasTab, id: &str) -> &'a Note {
    note_opt(tab, id).expect("note must exist")
}

fn find_group<'a>(tab: &'a AtlasTab, id: &str) -> &'a Group {
    group_opt(tab, id).expect("group must exist")
}

fn world(tab: &AtlasTab, anchor: &str) -> [f32; 2] {
    anchor_world_pos_by_id(&tab.project, &pin(anchor)).expect("anchor must exist")
}

fn assert_close(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() <= 1e-3,
        "expected {expected}, got {actual}"
    );
}

fn assert_point_close(actual: [f32; 2], expected: [f32; 2]) {
    assert_close(actual[0], expected[0]);
    assert_close(actual[1], expected[1]);
}

fn test_png_data_url() -> String {
    let image = RgbaImage::from_pixel(2, 2, Rgba([200, 40, 40, 255]));
    let mut cursor = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(image)
        .write_to(&mut cursor, ImageFormat::Png)
        .expect("test PNG must encode");
    encode_data_url("image/png", cursor.get_ref())
}

fn demo_asset(id: &str) -> ImageAsset {
    ImageAsset {
        id: AssetId::from(id),
        content_hash: "hash".to_owned(),
        original_data_url: test_png_data_url(),
        avif_data_url: None,
        width: 2,
        height: 2,
        thumbnail: None,
        status: AssetStatus::Pending,
    }
}

fn assert_project_valid(project: &Project) {
    let mut assets = AssetStore::default();
    for location in &project.locations {
        if !assets.contains_key(&location.image) {
            let asset = demo_asset(location.image.as_str());
            assets.insert(location.image.clone(), asset);
        }
    }
    let file = ProjectFile::from_domain(project, &assets, None);
    let file = file.expect("project DTO must build");
    validate_project_file(&file).expect("valid project");
}

fn max_locations_project() -> Project {
    let mut locations = Vec::with_capacity(MAX_LOCATIONS);
    for index in 0..MAX_LOCATIONS {
        locations.push(Location {
            id: LocationId::from(format!("loc-max-{index}")),
            title: "Локация".to_owned(),
            description: String::new(),
            image: AssetId::from("asset-test"),
            x: 0.0,
            y: 0.0,
            width: 100.0,
            aspect: 1.0,
            anchors: Vec::new(),
            z_index: DEFAULT_BLOCK_Z,
            group_id: None,
        });
    }
    Project {
        title: "Лимит локаций".to_owned(),
        locations,
        paths: Vec::new(),
        notes: Vec::new(),
        groups: Vec::new(),
    }
}

fn max_notes_project() -> Project {
    let mut notes = Vec::with_capacity(MAX_NOTES);
    for index in 0..MAX_NOTES {
        notes.push(Note {
            id: NoteId::from(format!("note-max-{index}")),
            x: 0.0,
            y: 0.0,
            width: NOTE_DEFAULT_WIDTH,
            height: None,
            tone: NoteTone::Parchment,
            title: "Заметка".to_owned(),
            text: String::new(),
            z_index: DEFAULT_BLOCK_Z,
            group_id: None,
            attachment: None,
        });
    }
    Project {
        title: "Лимит заметок".to_owned(),
        locations: Vec::new(),
        paths: Vec::new(),
        notes,
        groups: Vec::new(),
    }
}

fn max_anchors_and_paths_project() -> Project {
    let mut anchors = Vec::with_capacity(MAX_ANCHORS_PER_LOCATION);
    for index in 0..MAX_ANCHORS_PER_LOCATION {
        anchors.push(Anchor {
            id: AnchorId::from(format!("pin-max-{index}")),
            name: format!("Точка {}", index + 1),
            u: index as f32 / MAX_ANCHORS_PER_LOCATION as f32,
            v: 0.5,
        });
    }
    let location = Location {
        id: LocationId::from("loc-max"),
        title: "Локация с лимитами".to_owned(),
        description: String::new(),
        image: AssetId::from("asset-test"),
        x: 0.0,
        y: 0.0,
        width: 300.0,
        aspect: 1.5,
        anchors,
        z_index: DEFAULT_BLOCK_Z,
        group_id: None,
    };
    let mut paths = Vec::with_capacity(MAX_PATHS);
    'outer: for from in 0..MAX_ANCHORS_PER_LOCATION {
        for to in (from + 1)..MAX_ANCHORS_PER_LOCATION {
            if paths.len() >= MAX_PATHS {
                break 'outer;
            }
            let index = paths.len();
            paths.push(Path {
                id: PathId::from(format!("way-max-{index}")),
                from: AnchorId::from(format!("pin-max-{from}")),
                to: AnchorId::from(format!("pin-max-{to}")),
                name: "Путь".to_owned(),
                duration: String::new(),
                travel_hours: 1.0,
                kind: PathKind::Road,
                shape: PathShape::Curved,
                routing: PathRouting::Over,
                bidirectional: false,
                bend: 0.0,
                waypoints: Vec::new(),
                description: String::new(),
                z_index: DEFAULT_PATH_Z,
            });
        }
    }
    Project {
        title: "Лимит путей".to_owned(),
        locations: vec![location],
        paths,
        notes: Vec::new(),
        groups: Vec::new(),
    }
}

fn max_groups_project() -> Project {
    let mut project = sample_project();
    let mut groups = Vec::with_capacity(MAX_GROUPS);
    for index in 0..MAX_GROUPS {
        groups.push(Group {
            id: GroupId::from(format!("grp-max-{index}")),
            name: format!("Группа {index}"),
            color: GROUP_COLOR_CYCLE[index % GROUP_COLOR_CYCLE.len()],
        });
    }
    project.groups = groups;
    project
}

#[test]
fn history_records_undoes_redoes_and_clears_redo() {
    let mut history = History::new();
    assert!(!history.can_undo());
    assert!(!history.can_redo());
    let mut current = sample_project();
    assert!(!history.undo(&mut current));
    assert!(!history.redo(&mut current));

    let p0 = current.clone();
    current.title = "Версия 1".to_owned();
    assert!(
        !history.record(p0.clone(), &p0),
        "no change must not record"
    );
    assert_eq!(history.undo_len(), 0);
    assert!(history.record(p0.clone(), &current));
    assert_eq!(history.undo_len(), 1);
    assert!(history.can_undo());
    assert!(!history.can_redo());

    let p1 = current.clone();
    assert!(history.undo(&mut current));
    assert_eq!(current.title, p0.title);
    assert!(history.can_redo());
    assert_eq!(history.redo_len(), 1);
    assert!(history.redo(&mut current));
    assert_eq!(current.title, p1.title);
    assert_eq!(history.undo_len(), 1);
    assert_eq!(history.redo_len(), 0);

    assert!(history.undo(&mut current));
    let before_new = current.clone();
    current.title = "Версия 2".to_owned();
    assert!(history.record(before_new, &current));
    assert!(!history.can_redo(), "a new record must clear redo");
    assert_eq!(history.redo_len(), 0);
    assert_eq!(history.undo_len(), 1);
}

#[test]
fn history_limit_80_drops_the_oldest_snapshot() {
    assert_eq!(HISTORY_LIMIT, 80);
    let mut history = History::new();
    let mut current = sample_project();
    for index in 1..=HISTORY_LIMIT + 5 {
        let before = current.clone();
        current.title = format!("Версия {index}");
        assert!(history.record(before, &current));
    }
    assert_eq!(history.undo_len(), HISTORY_LIMIT);
    for _ in 0..HISTORY_LIMIT {
        assert!(history.undo(&mut current));
    }
    assert_eq!(current.title, "Версия 5");
    assert!(!history.can_undo());
    assert!(!history.undo(&mut current));
    assert_eq!(history.redo_len(), HISTORY_LIMIT);
}

#[test]
fn history_transactions_commit_cancel_and_ignore_nested_records() {
    let mut history = History::new();
    let p0 = sample_project();
    let mut current = p0.clone();

    history.begin_transaction(&p0);
    assert!(history.in_transaction());
    assert_eq!(history.transaction_snapshot(), Some(&p0));
    current.title = "A".to_owned();
    assert!(history.record(p0.clone(), &current));
    assert_eq!(
        history.undo_len(),
        0,
        "record inside a transaction adds no entry"
    );
    assert!(history.transaction_changed(&current));
    assert!(!history.undo(&mut current));
    assert!(!history.redo(&mut current));

    history.begin_transaction(&current);
    assert_eq!(
        history.transaction_snapshot(),
        Some(&p0),
        "a nested begin must keep the original snapshot"
    );
    current.title = "B".to_owned();
    assert!(history.commit_transaction(&current));
    assert!(!history.in_transaction());
    assert_eq!(history.undo_len(), 1);
    assert!(history.undo(&mut current));
    assert_eq!(current.title, p0.title);
    assert!(history.redo(&mut current));
    assert_eq!(current.title, "B");

    history.begin_transaction(&current);
    current.title = "C".to_owned();
    assert!(history.cancel_transaction(&mut current));
    assert_eq!(current.title, "B");
    assert_eq!(history.undo_len(), 1);
    assert!(!history.in_transaction());
    assert!(!history.cancel_transaction(&mut current));
    assert!(!history.commit_transaction(&current));
    assert_eq!(history.undo_len(), 1);
}

#[test]
fn history_clear_discards_snapshots_and_open_transaction() {
    let mut history = History::new();
    let mut current = sample_project();
    let p0 = current.clone();
    current.title = "A".to_owned();
    assert!(history.record(p0, &current));
    assert!(history.undo(&mut current));
    assert!(history.can_redo());

    history.begin_transaction(&current);
    current.title = "B".to_owned();
    assert!(history.record(sample_project(), &current));
    assert!(history.in_transaction());
    assert_eq!(history.undo_len(), 0);
    history.clear();
    assert!(!history.in_transaction());
    assert!(!history.can_undo());
    assert!(!history.can_redo());
    assert_eq!(history.undo_len(), 0);
    assert_eq!(history.redo_len(), 0);
    assert!(history.transaction_snapshot().is_none());

    let before = current.clone();
    assert!(!history.cancel_transaction(&mut current));
    assert_eq!(current, before);
    assert!(!history.commit_transaction(&current));
    assert!(!history.undo(&mut current));
    assert!(!history.redo(&mut current));
    assert_eq!(current, before);
}

#[test]
fn tab_new_with_project_titles_and_save_state() {
    let mut empty = AtlasTab::new(TabId::new(7));
    assert_eq!(empty.tab_id, TabId::new(7));
    assert_eq!(empty.project.title, NEW_TAB_TITLE);
    assert_eq!(empty.display_title(), NEW_TAB_TITLE);
    assert_eq!(empty.save_state(), SaveState::Draft);
    assert!(!empty.dirty());
    assert!(empty.assets.is_empty());
    assert_eq!(empty.camera, Camera::default());
    assert_eq!(empty.tool, Tool::Select);
    assert_eq!(empty.selection, Selection::None);
    assert_eq!(empty.current_path, None);
    assert_eq!(empty.saved_snapshot, None);
    empty.project.title = "   ".to_owned();
    assert_eq!(empty.display_title(), UNTITLED_PROJECT);

    let mut tab = self::tab();
    assert_eq!(tab.display_title(), "Земли Семи Ветров");
    assert_eq!(tab.save_state(), SaveState::Draft);
    assert!(!tab.dirty());
    add_note(&mut tab, 1.0, 2.0).expect("note must be added");
    assert!(tab.dirty(), "an edited draft with history is dirty");
    assert_eq!(tab.save_state(), SaveState::Draft);
    assert!(tab.undo());
    assert!(!tab.dirty(), "undoing back to the initial draft is clean");

    tab.history.begin_transaction(&tab.project);
    tab.project.title = "Черновик".to_owned();
    assert!(
        tab.dirty(),
        "uncommitted transaction changes make the draft dirty"
    );
    assert_eq!(tab.save_state(), SaveState::Draft);
    tab.history.cancel_transaction(&mut tab.project);
    assert!(!tab.dirty());

    tab.mark_saved();
    assert_eq!(tab.save_state(), SaveState::Saved);
    assert!(!tab.dirty());
    assert_eq!(
        tab.saved_snapshot.as_ref().map(|p| p.title.clone()),
        Some(tab.project.title.clone())
    );
    tab.project.title = "Изменено".to_owned();
    assert_eq!(tab.save_state(), SaveState::Dirty);
    assert!(tab.dirty());
    let path = PathBuf::from("atlas.gridmap");
    tab.mark_saved_to(path.clone());
    assert_eq!(tab.current_path, Some(path));
    assert_eq!(tab.save_state(), SaveState::Saved);
    assert!(!tab.dirty());
}

#[test]
fn tab_undo_and_redo_reset_transient_state_and_prune_references() {
    let mut tab = self::tab();
    let way_2 = add_path(&mut tab, &pin("pin-b"), &pin("pin-c")).expect("second path");
    tab.history.clear();
    tab.tool = Tool::Road;
    tab.selection = Selection::Path(way_2.clone());
    tab.set_route_highlight([path_id("way-1"), way_2.clone()]);
    tab.drag = Some(DragSession {
        kind: DragKind::Move,
        dx: 1.0,
        dy: 2.0,
        moved: true,
        start_height: 0.0,
    });
    tab.inline_edit = Some(InlineEdit {
        target: InlineTarget::PathName(path_id("way-1")),
        original: "Соляной тракт".to_owned(),
        text: "Черновик".to_owned(),
    });

    let before = tab.project.clone();
    tab.project.paths.retain(|p| p.id != way_2);
    assert!(tab.history.record(before, &tab.project));
    assert!(tab.undo());
    assert!(tab.drag.is_none());
    assert!(tab.inline_edit.is_none());
    assert_eq!(tab.tool, Tool::Select);
    assert_eq!(tab.selection, Selection::Path(way_2.clone()));
    assert!(path_opt(&tab, way_2.as_str()).is_some());
    let highlight = tab.route_highlight.as_ref().expect("highlight must stay");
    assert!(highlight.contains(&way_2));
    assert!(highlight.contains(&path_id("way-1")));

    tab.tool = Tool::Road;
    tab.drag = Some(DragSession {
        kind: DragKind::Move,
        dx: 0.0,
        dy: 0.0,
        moved: false,
        start_height: 0.0,
    });
    tab.inline_edit = Some(InlineEdit {
        target: InlineTarget::NoteTitle(note_id("note-1")),
        original: "Слух из таверны".to_owned(),
        text: "Слух".to_owned(),
    });
    assert!(tab.redo());
    assert!(tab.drag.is_none());
    assert!(tab.inline_edit.is_none());
    assert_eq!(tab.tool, Tool::Select);
    assert_eq!(tab.selection, Selection::None);
    assert!(path_opt(&tab, way_2.as_str()).is_none());
    assert_eq!(tab.route_highlight, Some(HashSet::from([path_id("way-1")])));
}

#[test]
fn tab_selection_normalization_collapses_multi_and_prunes_missing() {
    let mut tab = self::tab();
    tab.selection = Selection::Location(loc_id("missing"));
    tab.normalize_selection();
    assert_eq!(tab.selection, Selection::None);

    tab.selection = Selection::Anchor(pin("missing"));
    tab.normalize_selection();
    assert_eq!(tab.selection, Selection::None);
    tab.selection = Selection::Anchor(pin("pin-a"));
    tab.normalize_selection();
    assert_eq!(tab.selection, Selection::Anchor(pin("pin-a")));

    tab.selection = Selection::Path(path_id("missing"));
    tab.normalize_selection();
    assert_eq!(tab.selection, Selection::None);
    tab.selection = Selection::Note(note_id("missing"));
    tab.normalize_selection();
    assert_eq!(tab.selection, Selection::None);
    tab.selection = Selection::Group(group_id("missing"));
    tab.normalize_selection();
    assert_eq!(tab.selection, Selection::None);

    tab.selection = Selection::Multi(HashSet::from([BlockRef::Location(loc_id("loc-a"))]));
    tab.normalize_selection();
    assert_eq!(tab.selection, Selection::Location(loc_id("loc-a")));

    tab.selection = Selection::Multi(HashSet::from([BlockRef::Note(note_id("note-2"))]));
    tab.normalize_selection();
    assert_eq!(tab.selection, Selection::Note(note_id("note-2")));

    tab.selection = Selection::Multi(HashSet::from([
        BlockRef::Location(loc_id("loc-a")),
        BlockRef::Location(loc_id("missing")),
    ]));
    tab.normalize_selection();
    assert_eq!(tab.selection, Selection::Location(loc_id("loc-a")));

    tab.selection = Selection::Multi(HashSet::from([BlockRef::Location(loc_id("missing"))]));
    tab.normalize_selection();
    assert_eq!(tab.selection, Selection::None);

    tab.selection = Selection::Multi(HashSet::from([
        BlockRef::Location(loc_id("loc-a")),
        BlockRef::Note(note_id("note-2")),
    ]));
    tab.normalize_selection();
    assert_eq!(
        tab.selection,
        Selection::Multi(HashSet::from([
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Note(note_id("note-2")),
        ]))
    );
}

#[test]
fn tab_clicks_respect_groups_modifiers_and_single_selection_rules() {
    let mut tab = self::tab();
    tab.click_block(BlockRef::Location(loc_id("loc-a")), SelectModifiers::NONE);
    assert_eq!(tab.selection, Selection::Location(loc_id("loc-a")));
    tab.click_block(BlockRef::Note(note_id("note-2")), SelectModifiers::NONE);
    assert_eq!(tab.selection, Selection::Note(note_id("note-2")));

    tab.click_block(BlockRef::Location(loc_id("missing")), SelectModifiers::NONE);
    assert_eq!(tab.selection, Selection::Note(note_id("note-2")));

    // Additive clicks build a Multi selection and toggle blocks.
    tab.click_block(BlockRef::Location(loc_id("loc-a")), SelectModifiers::SHIFT);
    assert_eq!(
        tab.selection,
        Selection::Multi(HashSet::from([
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Note(note_id("note-2")),
        ]))
    );
    tab.click_block(BlockRef::Location(loc_id("loc-a")), SelectModifiers::CTRL);
    assert_eq!(tab.selection, Selection::Note(note_id("note-2")));

    // A group member click selects the whole group unless Alt is held.
    let group = group_blocks(
        &mut tab,
        &[
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Note(note_id("note-1")),
        ],
    )
    .expect("group must be created");
    tab.clear_selection();
    assert_eq!(tab.selection, Selection::None);
    tab.click_block(BlockRef::Location(loc_id("loc-a")), SelectModifiers::NONE);
    assert_eq!(tab.selection, Selection::Group(group.clone()));
    tab.click_block(BlockRef::Note(note_id("note-1")), SelectModifiers::ALT);
    assert_eq!(tab.selection, Selection::Note(note_id("note-1")));
    tab.click_block(BlockRef::Location(loc_id("loc-a")), SelectModifiers::SHIFT);
    assert_eq!(
        tab.selection,
        Selection::Multi(HashSet::from([
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Note(note_id("note-1")),
        ]))
    );

    // Anchors and paths are always selected alone.
    tab.click_anchor(pin("pin-a"));
    assert_eq!(tab.selection, Selection::Anchor(pin("pin-a")));
    tab.click_anchor(pin("missing"));
    assert_eq!(tab.selection, Selection::Anchor(pin("pin-a")));
    tab.click_path(path_id("way-1"));
    assert_eq!(tab.selection, Selection::Path(path_id("way-1")));
    tab.click_path(path_id("missing"));
    assert_eq!(tab.selection, Selection::Path(path_id("way-1")));

    tab.select_blocks(
        [
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Location(loc_id("missing")),
        ],
        false,
    );
    assert_eq!(tab.selection, Selection::Location(loc_id("loc-a")));
    tab.select_blocks([BlockRef::Note(note_id("note-2"))], true);
    assert_eq!(
        tab.selection,
        Selection::Multi(HashSet::from([
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Note(note_id("note-2")),
        ]))
    );
    tab.select_blocks([BlockRef::Note(note_id("note-2"))], true);
    assert_eq!(
        tab.selection,
        Selection::Multi(HashSet::from([
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Note(note_id("note-2")),
        ])),
        "additive selection is a union and must not toggle blocks off"
    );
    tab.select_blocks([BlockRef::Location(loc_id("missing"))], false);
    assert_eq!(tab.selection, Selection::None);
}

#[test]
fn tab_additive_click_from_group_selection_toggles_individual_blocks() {
    let mut tab = self::tab();
    let group = group_blocks(
        &mut tab,
        &[
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Note(note_id("note-1")),
        ],
    )
    .expect("group must be created");
    assert_eq!(tab.selection, Selection::Group(group.clone()));

    // Shift/Ctrl-click on a group member toggles that block off the additive selection.
    tab.click_block(BlockRef::Location(loc_id("loc-a")), SelectModifiers::SHIFT);
    assert_eq!(tab.selection, Selection::Note(note_id("note-1")));

    // Ctrl-click on an outside block adds it to the current group members.
    tab.click_block(BlockRef::Location(loc_id("loc-a")), SelectModifiers::NONE);
    assert_eq!(tab.selection, Selection::Group(group));
    tab.click_block(BlockRef::Note(note_id("note-2")), SelectModifiers::CTRL);
    assert_eq!(
        tab.selection,
        Selection::Multi(HashSet::from([
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Note(note_id("note-1")),
            BlockRef::Note(note_id("note-2")),
        ]))
    );

    // A repeated additive click removes the outside block again.
    tab.click_block(BlockRef::Note(note_id("note-2")), SelectModifiers::CTRL);
    assert_eq!(
        tab.selection,
        Selection::Multi(HashSet::from([
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Note(note_id("note-1")),
        ]))
    );

    // Shift-clicking the remaining group member collapses to the other single block.
    tab.click_block(BlockRef::Location(loc_id("loc-a")), SelectModifiers::SHIFT);
    assert_eq!(tab.selection, Selection::Note(note_id("note-1")));
}

#[test]
fn tab_route_highlight_sets_prunes_and_clears() {
    let mut tab = self::tab();
    tab.set_route_highlight([path_id("way-1")]);
    assert_eq!(tab.route_highlight, Some(HashSet::from([path_id("way-1")])));
    tab.set_route_highlight([path_id("way-1"), path_id("way-missing")]);
    tab.prune_route_highlight();
    assert_eq!(tab.route_highlight, Some(HashSet::from([path_id("way-1")])));
    tab.set_route_highlight([path_id("way-missing")]);
    tab.prune_route_highlight();
    assert_eq!(tab.route_highlight, None);
    tab.set_route_highlight([path_id("way-1")]);
    tab.clear_route_highlight();
    assert_eq!(tab.route_highlight, None);
    tab.set_route_highlight(Vec::new());
    assert_eq!(tab.route_highlight, None);
}

#[test]
fn add_location_sanitizes_inputs_and_selects_the_new_location() {
    let mut tab = self::tab();
    let count = tab.project.locations.len();
    let undo_before = tab.history.undo_len();
    let id = add_location(
        &mut tab,
        "Новая локация",
        AssetId::from("asset-new"),
        f32::NAN,
        f32::INFINITY,
        10.0,
        f32::NAN,
    )
    .expect("location must be added");
    let location = find_location(&tab, id.as_str());
    assert_eq!(location.title, "Новая локация");
    assert_eq!(location.description, "");
    assert_eq!(location.image, AssetId::from("asset-new"));
    assert_eq!(location.x, 0.0);
    assert_eq!(location.y, 0.0);
    assert_eq!(location.width, MIN_LOCATION_WIDTH);
    assert_eq!(location.aspect, 1.0);
    assert!(location.anchors.is_empty());
    assert_eq!(location.z_index, DEFAULT_BLOCK_Z);
    assert_eq!(location.group_id, None);
    assert_eq!(tab.selection, Selection::Location(id.clone()));
    assert_eq!(tab.project.locations.len(), count + 1);
    assert_eq!(tab.history.undo_len(), undo_before + 1);
    assert!(
        tab.assets.is_empty(),
        "adding a location must not touch AssetStore"
    );

    let wide = add_location(
        &mut tab,
        "Широкая",
        AssetId::from("asset-w"),
        10.0,
        20.0,
        5000.0,
        2.0,
    )
    .expect("location must be added");
    let wide_location = find_location(&tab, wide.as_str());
    assert_eq!(wide_location.width, MAX_LOCATION_WIDTH);
    assert_eq!(wide_location.x, 10.0);
    assert_eq!(wide_location.y, 20.0);
    assert_eq!(wide_location.aspect, 2.0);
    assert!(tab.undo());
    assert!(location_opt(&tab, wide.as_str()).is_none());
}

#[test]
fn move_resize_and_position_keep_attached_notes_in_sync() {
    let mut tab = self::tab();
    assert!(attach_note(&mut tab, &note_id("note-1"), &loc_id("loc-a")));
    let attachment = find_note(&tab, "note-1")
        .attachment
        .clone()
        .expect("note must be attached");
    assert_eq!(attachment.location_id, loc_id("loc-a"));
    assert_close(attachment.u, 0.1);
    assert_close(attachment.v, 0.1);
    assert_close(find_note(&tab, "note-1").x, 30.0);
    assert_close(find_note(&tab, "note-1").y, 20.0);

    assert!(move_location(&mut tab, &loc_id("loc-a"), 50.0, -20.0));
    assert_eq!(
        (
            find_location(&tab, "loc-a").x,
            find_location(&tab, "loc-a").y
        ),
        (50.0, -20.0)
    );
    assert_close(find_note(&tab, "note-1").x, 80.0);
    assert_close(find_note(&tab, "note-1").y, 0.0);
    assert_eq!(find_note(&tab, "note-2").x, 400.0);
    assert_eq!(find_note(&tab, "note-2").y, 300.0);

    assert!(set_location_position(
        &mut tab,
        &loc_id("loc-a"),
        100.0,
        50.0
    ));
    assert_eq!(
        (
            find_location(&tab, "loc-a").x,
            find_location(&tab, "loc-a").y
        ),
        (100.0, 50.0)
    );
    assert_close(find_note(&tab, "note-1").x, 130.0);
    assert_close(find_note(&tab, "note-1").y, 70.0);

    assert!(resize_location(&mut tab, &loc_id("loc-a"), 600.0));
    assert_eq!(find_location(&tab, "loc-a").width, 600.0);
    assert_close(find_note(&tab, "note-1").x, 160.0);
    assert_close(find_note(&tab, "note-1").y, 90.0);
    let resized_attachment = find_note(&tab, "note-1")
        .attachment
        .clone()
        .expect("note must stay attached");
    assert_close(resized_attachment.u, 0.1);
    assert_close(resized_attachment.v, 0.1);

    assert!(resize_location(&mut tab, &loc_id("loc-a"), 10.0));
    assert_eq!(find_location(&tab, "loc-a").width, MIN_LOCATION_WIDTH);
    assert!(resize_location(&mut tab, &loc_id("loc-a"), 5000.0));
    assert_eq!(find_location(&tab, "loc-a").width, MAX_LOCATION_WIDTH);

    let undo_len = tab.history.undo_len();
    assert!(!resize_location(&mut tab, &loc_id("loc-a"), f32::NAN));
    assert!(!resize_location(
        &mut tab,
        &loc_id("loc-a"),
        MAX_LOCATION_WIDTH
    ));
    assert!(!move_location(&mut tab, &loc_id("loc-a"), 0.0, 0.0));
    assert!(!move_location(
        &mut tab,
        &loc_id("loc-a"),
        f32::INFINITY,
        0.0
    ));
    assert!(!set_location_position(
        &mut tab,
        &loc_id("loc-a"),
        f32::NAN,
        0.0
    ));
    assert!(!move_location(&mut tab, &loc_id("missing"), 10.0, 0.0));
    assert!(!resize_location(&mut tab, &loc_id("missing"), 400.0));
    assert_eq!(tab.history.undo_len(), undo_len);

    assert!(tab.undo());
    assert_eq!(find_location(&tab, "loc-a").width, MIN_LOCATION_WIDTH);
    assert_close(find_note(&tab, "note-1").x, 118.0);
    assert_close(find_note(&tab, "note-1").y, 62.0);
}

#[test]
fn location_title_and_description_setters_are_noops_for_same_values() {
    let mut tab = self::tab();
    let undo_before = tab.history.undo_len();
    assert!(set_location_title(&mut tab, &loc_id("loc-a"), "Новое имя"));
    assert_eq!(find_location(&tab, "loc-a").title, "Новое имя");
    assert!(!set_location_title(&mut tab, &loc_id("loc-a"), "Новое имя"));
    assert!(set_location_description(
        &mut tab,
        &loc_id("loc-a"),
        "Новое описание"
    ));
    assert_eq!(find_location(&tab, "loc-a").description, "Новое описание");
    assert!(!set_location_description(
        &mut tab,
        &loc_id("loc-a"),
        "Новое описание"
    ));
    assert!(!set_location_title(&mut tab, &loc_id("missing"), "X"));
    assert!(!set_location_description(&mut tab, &loc_id("missing"), "X"));
    assert_eq!(tab.history.undo_len(), undo_before + 2);
}

#[test]
fn delete_location_cascades_and_preserves_assets_for_undo() {
    let mut tab = self::tab();
    assert!(attach_note(&mut tab, &note_id("note-1"), &loc_id("loc-a")));
    let note_pos = (find_note(&tab, "note-1").x, find_note(&tab, "note-1").y);
    let extra_path = add_path(&mut tab, &pin("pin-b"), &pin("pin-c")).expect("second path");
    tab.set_route_highlight([path_id("way-1"), extra_path.clone()]);
    tab.selection = Selection::Path(path_id("way-1"));
    let group = group_blocks(
        &mut tab,
        &[
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Note(note_id("note-2")),
        ],
    )
    .expect("group must be created");
    assert!(remove_from_group(
        &mut tab,
        &group,
        &BlockRef::Note(note_id("note-2"))
    ));
    assert!(group_opt(&tab, group.as_str()).is_some());

    let image_id = find_location(&tab, "loc-a").image.clone();
    tab.assets
        .insert(image_id.clone(), demo_asset(image_id.as_str()));
    let undo_before = tab.history.undo_len();
    assert!(delete_location(&mut tab, &loc_id("loc-a")));

    assert!(location_opt(&tab, "loc-a").is_none());
    assert!(location_opt(&tab, "loc-b").is_some());
    assert!(path_opt(&tab, "way-1").is_none());
    assert!(path_opt(&tab, extra_path.as_str()).is_none());
    assert!(group_opt(&tab, group.as_str()).is_none());
    let detached = find_note(&tab, "note-1");
    assert_eq!(detached.attachment, None);
    assert_eq!((detached.x, detached.y), note_pos);
    assert!(note_opt(&tab, "note-2").is_some());
    assert!(
        tab.assets.contains_key(&image_id),
        "assets must survive deletion"
    );
    assert_eq!(tab.selection, Selection::None);
    assert_eq!(tab.route_highlight, None);
    assert_eq!(tab.history.undo_len(), undo_before + 1);

    assert!(tab.undo());
    assert!(location_opt(&tab, "loc-a").is_some());
    assert!(path_opt(&tab, "way-1").is_some());
    assert!(path_opt(&tab, extra_path.as_str()).is_some());
    assert!(group_opt(&tab, group.as_str()).is_some());
    assert_eq!(
        find_note(&tab, "note-1")
            .attachment
            .as_ref()
            .map(|a| a.location_id.clone()),
        Some(loc_id("loc-a"))
    );
    assert!(tab.assets.contains_key(&image_id));
    assert!(!delete_location(&mut tab, &loc_id("loc-missing")));
}

#[test]
fn add_delete_anchor_clamps_coordinates_and_cascades_paths() {
    let mut tab = self::tab();
    let anchor_id =
        add_anchor(&mut tab, &loc_id("loc-a"), -0.5, 1.5).expect("anchor must be added");
    let added = find_location(&tab, "loc-a")
        .anchors
        .iter()
        .find(|a| a.id == anchor_id)
        .expect("added anchor must exist");
    assert_eq!(added.name, "Точка 3");
    assert_eq!(added.u, 0.0);
    assert_eq!(added.v, 1.0);
    assert_eq!(tab.selection, Selection::Anchor(anchor_id.clone()));
    assert_eq!(add_anchor(&mut tab, &loc_id("loc-a"), f32::NAN, 0.5), None);
    assert_eq!(
        add_anchor(&mut tab, &loc_id("loc-a"), 0.5, f32::INFINITY),
        None
    );
    assert_eq!(add_anchor(&mut tab, &loc_id("loc-missing"), 0.5, 0.5), None);

    tab.selection = Selection::Anchor(pin("pin-a"));
    tab.set_route_highlight([path_id("way-1")]);
    let undo_before = tab.history.undo_len();
    assert!(delete_anchor(&mut tab, &pin("pin-a")));
    assert!(
        find_location(&tab, "loc-a")
            .anchors
            .iter()
            .all(|a| a.id != pin("pin-a"))
    );
    assert!(path_opt(&tab, "way-1").is_none());
    assert_eq!(tab.selection, Selection::Location(loc_id("loc-a")));
    assert_eq!(tab.route_highlight, None);
    assert_eq!(tab.history.undo_len(), undo_before + 1);
    assert!(!delete_anchor(&mut tab, &pin("pin-a")));
    assert!(!delete_anchor(&mut tab, &pin("pin-missing")));

    assert!(set_anchor_name(&mut tab, &pin("pin-b"), "Новое имя"));
    let renamed = find_location(&tab, "loc-a")
        .anchors
        .iter()
        .find(|a| a.id == pin("pin-b"))
        .expect("anchor must exist");
    assert_eq!(renamed.name, "Новое имя");
    assert!(!set_anchor_name(&mut tab, &pin("pin-b"), "Новое имя"));
    assert!(!set_anchor_name(&mut tab, &pin("pin-missing"), "X"));
}

#[test]
fn add_path_validates_anchors_duplicates_and_defaults() {
    let mut tab = self::tab();
    tab.tool = Tool::Road;
    let undo_before = tab.history.undo_len();
    let new_id = add_path(&mut tab, &pin("pin-b"), &pin("pin-c")).expect("path must be added");
    let path = find_path(&tab, new_id.as_str());
    assert_eq!(path.from, pin("pin-b"));
    assert_eq!(path.to, pin("pin-c"));
    assert_eq!(path.name, "Новый путь");
    assert_eq!(path.duration, "");
    assert_eq!(path.travel_hours, DEFAULT_TRAVEL_HOURS);
    assert_eq!(path.kind, PathKind::Road);
    assert_eq!(path.shape, PathShape::Curved);
    assert_eq!(path.routing, PathRouting::Over);
    assert_eq!(path.bend, DEFAULT_BEND);
    assert!(path.waypoints.is_empty());
    assert_eq!(path.description, "");
    assert_eq!(path.z_index, DEFAULT_PATH_Z);
    assert_eq!(tab.selection, Selection::Path(new_id.clone()));
    assert_eq!(tab.tool, Tool::Select);
    assert_eq!(tab.history.undo_len(), undo_before + 1);

    let undo_after = tab.history.undo_len();
    assert_eq!(
        add_path(&mut tab, &pin("pin-missing"), &pin("pin-c")),
        Err(PathError::AnchorNotFound(pin("pin-missing")))
    );
    assert_eq!(
        add_path(&mut tab, &pin("pin-a"), &pin("pin-missing")),
        Err(PathError::AnchorNotFound(pin("pin-missing")))
    );
    assert_eq!(
        add_path(&mut tab, &pin("pin-a"), &pin("pin-a")),
        Err(PathError::SameAnchor)
    );
    assert_eq!(
        add_path(&mut tab, &pin("pin-a"), &pin("pin-c")),
        Err(PathError::Duplicate)
    );
    assert_eq!(
        add_path(&mut tab, &pin("pin-c"), &pin("pin-a")),
        Err(PathError::Duplicate)
    );
    assert_eq!(tab.history.undo_len(), undo_after);
    assert_eq!(tab.project.paths.len(), 2);
}

#[test]
fn swap_path_direction_mirrors_bend_and_waypoints() {
    let mut tab = self::tab();
    let a = world(&tab, "pin-a");
    let b = world(&tab, "pin-c");
    let path = tab
        .project
        .paths
        .iter_mut()
        .find(|p| p.id == path_id("way-1"))
        .expect("path must exist");
    path.bend = 0.2;
    path.waypoints = vec![
        PathWaypoint {
            along: 0.25,
            across: 0.5,
        },
        PathWaypoint {
            along: 0.75,
            across: -0.25,
        },
    ];
    let w1 = path.waypoints[0].to_world(a, b);
    let w2 = path.waypoints[1].to_world(a, b);

    assert!(swap_path_direction(&mut tab, &path_id("way-1")));
    let swapped = find_path(&tab, "way-1");
    assert_eq!(swapped.from, pin("pin-c"));
    assert_eq!(swapped.to, pin("pin-a"));
    assert_close(swapped.bend, -0.2);
    assert_eq!(swapped.waypoints.len(), 2);
    assert_close(swapped.waypoints[0].along, 0.25);
    assert_close(swapped.waypoints[0].across, 0.25);
    assert_close(swapped.waypoints[1].along, 0.75);
    assert_close(swapped.waypoints[1].across, -0.5);
    assert_point_close(swapped.waypoints[0].to_world(b, a), w2);
    assert_point_close(swapped.waypoints[1].to_world(b, a), w1);
    assert!(!swap_path_direction(&mut tab, &path_id("way-missing")));
}

#[test]
fn path_setters_update_fields_and_reject_invalid_values() {
    let mut tab = self::tab();
    let id = path_id("way-1");
    let undo_before = tab.history.undo_len();
    assert!(set_path_name(&mut tab, &id, "Новое имя"));
    assert_eq!(find_path(&tab, "way-1").name, "Новое имя");
    assert!(!set_path_name(&mut tab, &id, "Новое имя"));
    assert!(set_path_duration(&mut tab, &id, "2 дня"));
    assert_eq!(find_path(&tab, "way-1").duration, "2 дня");
    assert!(!set_path_duration(&mut tab, &id, "2 дня"));
    assert!(set_path_description(&mut tab, &id, "Новое описание"));
    assert_eq!(find_path(&tab, "way-1").description, "Новое описание");
    assert!(!set_path_description(&mut tab, &id, "Новое описание"));
    assert!(set_path_kind(&mut tab, &id, PathKind::Secret));
    assert_eq!(find_path(&tab, "way-1").kind, PathKind::Secret);
    assert!(!set_path_kind(&mut tab, &id, PathKind::Secret));
    assert!(set_path_bend(&mut tab, &id, 0.3));
    assert_eq!(find_path(&tab, "way-1").bend, 0.3);
    assert!(!set_path_bend(&mut tab, &id, 0.3));
    assert!(set_path_travel_hours(&mut tab, &id, 12.5));
    assert_eq!(find_path(&tab, "way-1").travel_hours, 12.5);
    assert!(!set_path_travel_hours(&mut tab, &id, 12.5));
    assert_eq!(tab.history.undo_len(), undo_before + 6);

    for bad in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        assert!(!set_path_travel_hours(&mut tab, &id, bad), "hours {bad}");
    }
    assert!(!set_path_bend(&mut tab, &id, f32::NAN));
    assert!(!set_path_bend(&mut tab, &id, f32::INFINITY));
    assert!(!set_path_name(&mut tab, &path_id("way-missing"), "X"));
    assert_eq!(tab.history.undo_len(), undo_before + 6);

    tab.selection = Selection::Path(id.clone());
    tab.set_route_highlight([id.clone()]);
    assert!(delete_path(&mut tab, &id));
    assert!(path_opt(&tab, "way-1").is_none());
    assert_eq!(tab.selection, Selection::None);
    assert_eq!(tab.route_highlight, None);
    assert!(!delete_path(&mut tab, &id));
}

#[test]
fn path_time_units_and_bidirectional_actions_keep_label_and_hours_in_sync() {
    let mut tab = self::tab();
    let id = path_id("way-1");
    let undo_before = tab.history.undo_len();

    assert!(set_path_time(&mut tab, &id, 30.0, TimeUnit::Minute));
    let path = find_path(&tab, "way-1");
    assert_eq!(path.duration, "30 минут");
    assert!((path.travel_hours - 0.5).abs() < 1e-5, "30 мин = 0,5 ч");
    assert!(!set_path_time(&mut tab, &id, 30.0, TimeUnit::Minute));

    assert!(set_path_time(&mut tab, &id, 2.0, TimeUnit::Day));
    let path = find_path(&tab, "way-1");
    assert_eq!(path.duration, "2 дня");
    assert!((path.travel_hours - 48.0).abs() < 1e-5);

    assert!(set_path_duration(&mut tab, &id, "1 час"));
    let path = find_path(&tab, "way-1");
    assert_eq!(path.duration, "1 час");
    assert!((path.travel_hours - 1.0).abs() < 1e-5);
    assert!(
        !set_path_duration(&mut tab, &id, "долго"),
        "неразбираемая подпись не меняет часы"
    );
    assert_eq!(find_path(&tab, "way-1").duration, "1 час");
    assert!((find_path(&tab, "way-1").travel_hours - 1.0).abs() < 1e-5);

    assert!(set_path_travel_hours(&mut tab, &id, 12.5));
    let path = find_path(&tab, "way-1");
    assert_eq!(path.duration, "12,5 часа");
    assert!((path.travel_hours - 12.5).abs() < 1e-5);

    assert!(set_path_time(&mut tab, &id, 45.0, TimeUnit::Second));
    let path = find_path(&tab, "way-1");
    assert_eq!(path.duration, "45 секунд");
    assert!((path.travel_hours - 45.0 / 3600.0).abs() < 1e-6);

    assert!(set_path_bidirectional(&mut tab, &id, true));
    assert!(find_path(&tab, "way-1").bidirectional);
    assert!(!set_path_bidirectional(&mut tab, &id, true));
    assert_eq!(tab.history.undo_len(), undo_before + 6);
    for bad in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        assert!(!set_path_time(&mut tab, &id, bad, TimeUnit::Hour), "{bad}");
    }
    assert_eq!(find_path(&tab, "way-1").duration, "45 секунд");
    assert!(!set_path_bidirectional(
        &mut tab,
        &path_id("way-missing"),
        true
    ));
}

#[test]
fn path_shape_and_routing_manage_default_waypoints_and_keep_stored_data() {
    let mut tab = self::tab();
    let id = path_id("way-1");
    let a = world(&tab, "pin-a");
    let b = world(&tab, "pin-c");
    let flex_defaults = default_waypoints(a, b, PathShape::Flex);
    let angular_defaults = default_waypoints(a, b, PathShape::Angular);
    assert!(
        !angular_defaults.is_empty(),
        "diagonal chord needs angular bends"
    );

    assert!(set_path_shape(&mut tab, &id, PathShape::Flex));
    assert_eq!(find_path(&tab, "way-1").shape, PathShape::Flex);
    assert_eq!(find_path(&tab, "way-1").waypoints, flex_defaults);
    assert_eq!(find_path(&tab, "way-1").bend, DEFAULT_BEND);

    assert!(set_path_shape(&mut tab, &id, PathShape::Angular));
    assert_eq!(find_path(&tab, "way-1").shape, PathShape::Angular);
    assert_eq!(find_path(&tab, "way-1").waypoints, angular_defaults);

    let stored = find_path(&tab, "way-1").waypoints.clone();
    assert!(set_path_shape(&mut tab, &id, PathShape::Curved));
    assert_eq!(find_path(&tab, "way-1").shape, PathShape::Curved);
    assert_eq!(
        find_path(&tab, "way-1").waypoints,
        stored,
        "Curved keeps stored waypoints"
    );
    assert!(!set_path_shape(&mut tab, &id, PathShape::Curved));

    assert!(set_path_bend(&mut tab, &id, -0.35));
    let bend = find_path(&tab, "way-1").bend;
    assert!(set_path_routing(&mut tab, &id, PathRouting::Around));
    let path = find_path(&tab, "way-1");
    assert_eq!(path.routing, PathRouting::Around);
    assert_eq!(path.bend, bend);
    assert_eq!(path.waypoints, stored);
    assert!(!set_path_routing(&mut tab, &id, PathRouting::Around));
    assert!(set_path_routing(&mut tab, &id, PathRouting::Over));
    assert_eq!(find_path(&tab, "way-1").waypoints, stored);
    assert_eq!(find_path(&tab, "way-1").bend, bend);
    assert!(!set_path_shape(
        &mut tab,
        &path_id("way-missing"),
        PathShape::Flex
    ));
    assert!(!set_path_routing(
        &mut tab,
        &path_id("way-missing"),
        PathRouting::Around
    ));
}

#[test]
fn waypoint_actions_add_remove_reset_clamp_and_limit() {
    let mut tab = self::tab();
    let id = path_id("way-1");
    assert!(add_waypoint(&mut tab, &id));
    assert_eq!(
        find_path(&tab, "way-1").waypoints,
        vec![PathWaypoint {
            along: 0.5,
            across: 0.0
        }]
    );
    assert!(add_waypoint(&mut tab, &id));
    assert_eq!(find_path(&tab, "way-1").waypoints.len(), 2);
    assert_close(find_path(&tab, "way-1").waypoints[1].along, 0.75);
    assert!(remove_last_waypoint(&mut tab, &id));
    assert_eq!(find_path(&tab, "way-1").waypoints.len(), 1);
    assert!(remove_last_waypoint(&mut tab, &id));
    assert!(find_path(&tab, "way-1").waypoints.is_empty());
    assert!(!remove_last_waypoint(&mut tab, &id));
    assert!(!reset_waypoints(&mut tab, &id));

    assert!(set_path_shape(&mut tab, &id, PathShape::Flex));
    let a = world(&tab, "pin-a");
    let b = world(&tab, "pin-c");
    let flex_defaults = default_waypoints(a, b, PathShape::Flex);
    assert!(set_waypoint(&mut tab, &id, 0, 0.5, 0.2));
    assert_ne!(find_path(&tab, "way-1").waypoints, flex_defaults);
    assert!(reset_waypoints(&mut tab, &id));
    assert_eq!(find_path(&tab, "way-1").waypoints, flex_defaults);
    assert!(!reset_waypoints(&mut tab, &id));

    assert!(set_waypoint(&mut tab, &id, 0, 99.0, -99.0));
    let clamped = find_path(&tab, "way-1").waypoints[0];
    assert_eq!(clamped.along, MAX_WAYPOINT_ALONG);
    assert_eq!(clamped.across, MIN_WAYPOINT_ACROSS);
    assert!(!set_waypoint(&mut tab, &id, 0, f32::NAN, 0.0));
    assert!(!set_waypoint(&mut tab, &id, 0, 0.0, f32::INFINITY));
    assert!(!set_waypoint(&mut tab, &id, 99, 0.0, 0.0));
    assert!(!set_waypoint(
        &mut tab,
        &id,
        0,
        MAX_WAYPOINT_ALONG,
        MIN_WAYPOINT_ACROSS
    ));

    while find_path(&tab, "way-1").waypoints.len() < MAX_WAYPOINTS {
        assert!(add_waypoint(&mut tab, &id));
    }
    assert_eq!(find_path(&tab, "way-1").waypoints.len(), MAX_WAYPOINTS);
    assert!(!add_waypoint(&mut tab, &id));
    assert!(!add_waypoint(&mut tab, &path_id("way-missing")));
    assert!(!remove_last_waypoint(&mut tab, &path_id("way-missing")));
    assert!(!reset_waypoints(&mut tab, &path_id("way-missing")));
}

#[test]
fn note_actions_cover_crud_attachment_and_group_cleanup() {
    let mut tab = self::tab();
    tab.tool = Tool::Road;
    let id = add_note(&mut tab, f32::NAN, 15.0).expect("note must be added");
    let note = find_note(&tab, id.as_str());
    assert_eq!(note.title, "Заметка Мастера");
    assert_eq!(note.text, "");
    assert_eq!(note.tone, NoteTone::Parchment);
    assert_eq!(note.x, 0.0);
    assert_eq!(note.y, 15.0);
    assert_eq!(note.z_index, DEFAULT_BLOCK_Z);
    assert_eq!(note.group_id, None);
    assert_eq!(note.attachment, None);
    assert_eq!(tab.selection, Selection::Note(id.clone()));
    assert_eq!(tab.tool, Tool::Select);

    assert!(set_note_title(
        &mut tab,
        &note_id("note-1"),
        "Новый заголовок"
    ));
    assert_eq!(find_note(&tab, "note-1").title, "Новый заголовок");
    assert!(!set_note_title(
        &mut tab,
        &note_id("note-1"),
        "Новый заголовок"
    ));
    assert!(set_note_text(&mut tab, &note_id("note-1"), "Новый текст"));
    assert_eq!(find_note(&tab, "note-1").text, "Новый текст");
    assert!(!set_note_text(&mut tab, &note_id("note-1"), "Новый текст"));
    assert!(set_note_tone(&mut tab, &note_id("note-1"), NoteTone::Wine));
    assert_eq!(find_note(&tab, "note-1").tone, NoteTone::Wine);
    assert!(!set_note_tone(&mut tab, &note_id("note-1"), NoteTone::Wine));
    assert!(!set_note_title(&mut tab, &note_id("note-missing"), "X"));
    assert!(!set_note_text(&mut tab, &note_id("note-missing"), "X"));
    assert!(!set_note_tone(
        &mut tab,
        &note_id("note-missing"),
        NoteTone::Ink
    ));

    assert!(move_note(&mut tab, &note_id("note-2"), 10.0, -5.0));
    assert_eq!(
        (find_note(&tab, "note-2").x, find_note(&tab, "note-2").y),
        (410.0, 295.0)
    );
    assert!(!move_note(&mut tab, &note_id("note-2"), 0.0, 0.0));
    assert!(!move_note(&mut tab, &note_id("note-2"), f32::NAN, 0.0));
    assert!(!move_note(&mut tab, &note_id("note-missing"), 1.0, 0.0));

    assert!(attach_note(&mut tab, &note_id("note-1"), &loc_id("loc-a")));
    let attached = find_note(&tab, "note-1");
    let attachment = attached.attachment.clone().expect("note must be attached");
    assert_eq!(attachment.location_id, loc_id("loc-a"));
    assert_close(attachment.u, 0.1);
    assert_close(attachment.v, 0.1);
    assert_close(attached.x, 30.0);
    assert_close(attached.y, 20.0);
    assert!(!attach_note(&mut tab, &note_id("note-1"), &loc_id("loc-a")));
    assert!(!attach_note(
        &mut tab,
        &note_id("note-missing"),
        &loc_id("loc-a")
    ));
    assert!(!attach_note(
        &mut tab,
        &note_id("note-1"),
        &loc_id("loc-missing")
    ));

    assert!(move_note(&mut tab, &note_id("note-1"), 30.0, 20.0));
    let moved = find_note(&tab, "note-1");
    assert_close(moved.x, 60.0);
    assert_close(moved.y, 40.0);
    assert_close(moved.attachment.as_ref().expect("attached").u, 0.2);
    assert_close(moved.attachment.as_ref().expect("attached").v, 0.2);

    assert!(move_note(&mut tab, &note_id("note-1"), 10000.0, 0.0));
    let clamped = find_note(&tab, "note-1");
    assert_eq!(clamped.attachment.as_ref().expect("attached").u, MAX_ATTACH);
    assert_close(clamped.x, MAX_ATTACH * 300.0);
    assert_close(clamped.y, 40.0);

    let (x, y) = (clamped.x, clamped.y);
    assert!(detach_note(&mut tab, &note_id("note-1")));
    let detached = find_note(&tab, "note-1");
    assert_eq!(detached.attachment, None);
    assert_eq!((detached.x, detached.y), (x, y));
    assert!(!detach_note(&mut tab, &note_id("note-1")));
    assert!(!detach_note(&mut tab, &note_id("note-missing")));

    let group = group_blocks(
        &mut tab,
        &[
            BlockRef::Location(loc_id("loc-b")),
            BlockRef::Note(note_id("note-2")),
        ],
    )
    .expect("group must be created");
    assert!(remove_from_group(
        &mut tab,
        &group,
        &BlockRef::Location(loc_id("loc-b"))
    ));
    assert!(group_opt(&tab, group.as_str()).is_some());
    assert!(delete_note(&mut tab, &note_id("note-2")));
    assert!(note_opt(&tab, "note-2").is_none());
    assert!(group_opt(&tab, group.as_str()).is_none());
    assert!(!delete_note(&mut tab, &note_id("note-2")));
}

#[test]
fn attach_note_clamps_out_of_range_uv_and_syncs_xy() {
    let mut tab = self::tab();
    assert!(move_note(&mut tab, &note_id("note-1"), 10000.0, 10000.0));
    assert!(attach_note(&mut tab, &note_id("note-1"), &loc_id("loc-a")));
    let attached = find_note(&tab, "note-1");
    let attachment = attached.attachment.clone().expect("attached");
    assert_eq!(attachment.location_id, loc_id("loc-a"));
    assert_eq!(attachment.u, MAX_ATTACH);
    assert_eq!(attachment.v, MAX_ATTACH);
    assert_close(attached.x, MAX_ATTACH * 300.0);
    assert_close(attached.y, MAX_ATTACH * 200.0);

    assert!(move_note(&mut tab, &note_id("note-2"), -10000.0, -10000.0));
    assert!(attach_note(&mut tab, &note_id("note-2"), &loc_id("loc-a")));
    let attached = find_note(&tab, "note-2");
    let attachment = attached.attachment.clone().expect("attached");
    assert_eq!(attachment.location_id, loc_id("loc-a"));
    assert_eq!(attachment.u, MIN_ATTACH);
    assert_eq!(attachment.v, MIN_ATTACH);
    assert_close(attached.x, MIN_ATTACH * 300.0);
    assert_close(attached.y, MIN_ATTACH * 200.0);

    // Clamping is per axis: an in-range u keeps the note's world x.
    let mut tab = self::tab();
    assert!(move_note(&mut tab, &note_id("note-1"), 0.0, -10000.0));
    assert!(attach_note(&mut tab, &note_id("note-1"), &loc_id("loc-a")));
    let attached = find_note(&tab, "note-1");
    let attachment = attached.attachment.clone().expect("attached");
    assert_close(attachment.u, 0.1);
    assert_eq!(attachment.v, MIN_ATTACH);
    assert_close(attached.x, 30.0);
    assert_close(attached.y, MIN_ATTACH * 200.0);
}

#[test]
fn attach_note_reattaches_to_another_location_and_recomputes_uv() {
    let mut tab = self::tab();
    assert!(attach_note(&mut tab, &note_id("note-2"), &loc_id("loc-a")));
    let note = find_note(&tab, "note-2");
    let attachment = note.attachment.clone().expect("attached");
    assert_eq!(attachment.location_id, loc_id("loc-a"));
    assert_close(attachment.u, 400.0 / 300.0);
    assert_close(attachment.v, 1.5);
    assert_close(note.x, 400.0);
    assert_close(note.y, 300.0);

    let undo_before = tab.history.undo_len();
    assert!(attach_note(&mut tab, &note_id("note-2"), &loc_id("loc-b")));
    let note = find_note(&tab, "note-2");
    let attachment = note.attachment.clone().expect("attached");
    assert_eq!(attachment.location_id, loc_id("loc-b"));
    assert_close(attachment.u, -0.5);
    assert_close(attachment.v, 1.5);
    assert_close(note.x, 400.0);
    assert_close(note.y, 300.0);
    assert_eq!(tab.history.undo_len(), undo_before + 1);

    assert!(tab.undo());
    let note = find_note(&tab, "note-2");
    let attachment = note.attachment.clone().expect("attached");
    assert_eq!(attachment.location_id, loc_id("loc-a"));
    assert_close(attachment.u, 400.0 / 300.0);
    assert_close(attachment.v, 1.5);
    assert_eq!(tab.history.undo_len(), undo_before);

    assert!(tab.redo());
    let note = find_note(&tab, "note-2");
    let attachment = note.attachment.clone().expect("attached");
    assert_eq!(attachment.location_id, loc_id("loc-b"));
    assert_close(attachment.u, -0.5);
    assert_close(attachment.v, 1.5);
    assert_eq!(tab.history.undo_len(), undo_before + 1);
}

#[test]
fn group_actions_create_rename_recolor_and_remove_members() {
    let mut tab = self::tab();
    let g1 = group_blocks(
        &mut tab,
        &[
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Note(note_id("note-1")),
        ],
    )
    .expect("first group must be created");
    assert_eq!(find_group(&tab, g1.as_str()).name, "Группа 1");
    assert_eq!(find_group(&tab, g1.as_str()).color, GroupColor::Gold);
    assert_eq!(find_location(&tab, "loc-a").group_id, Some(g1.clone()));
    assert_eq!(find_note(&tab, "note-1").group_id, Some(g1.clone()));
    assert_eq!(tab.selection, Selection::Group(g1.clone()));

    assert_eq!(
        group_blocks(
            &mut tab,
            &[
                BlockRef::Location(loc_id("loc-a")),
                BlockRef::Location(loc_id("loc-a")),
            ],
        ),
        Err(GroupError::TooFewBlocks)
    );
    assert_eq!(group_blocks(&mut tab, &[]), Err(GroupError::TooFewBlocks));
    assert_eq!(
        group_blocks(
            &mut tab,
            &[
                BlockRef::Location(loc_id("loc-a")),
                BlockRef::Location(loc_id("loc-missing")),
            ]
        ),
        Err(GroupError::BlockNotFound(BlockRef::Location(loc_id(
            "loc-missing"
        ))))
    );

    let g2 = group_blocks(
        &mut tab,
        &[
            BlockRef::Note(note_id("note-1")),
            BlockRef::Note(note_id("note-2")),
        ],
    )
    .expect("second group must be created");
    assert_eq!(find_group(&tab, g2.as_str()).name, "Группа 2");
    assert_eq!(find_group(&tab, g2.as_str()).color, GroupColor::Mint);
    assert_eq!(find_note(&tab, "note-1").group_id, Some(g2.clone()));
    assert_eq!(find_location(&tab, "loc-a").group_id, Some(g1.clone()));
    assert_eq!(tab.project.groups.len(), 2);

    let g3 = group_blocks(
        &mut tab,
        &[
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Location(loc_id("loc-b")),
        ],
    )
    .expect("third group must be created");
    assert_eq!(find_group(&tab, g3.as_str()).name, "Группа 3");
    assert_eq!(find_group(&tab, g3.as_str()).color, GroupColor::Rose);
    assert!(
        group_opt(&tab, g1.as_str()).is_none(),
        "emptied group must be removed"
    );
    assert_eq!(tab.project.groups.len(), 2);
    assert_eq!(find_location(&tab, "loc-a").group_id, Some(g3.clone()));
    assert_eq!(find_location(&tab, "loc-b").group_id, Some(g3.clone()));

    let long_name = format!("  {}  ", "я".repeat(MAX_GROUP_NAME_CHARS + 5));
    assert!(rename_group(&mut tab, &g3, long_name));
    assert_eq!(
        find_group(&tab, g3.as_str()).name,
        "я".repeat(MAX_GROUP_NAME_CHARS)
    );
    assert!(!rename_group(&mut tab, &g3, "   "));
    assert!(!rename_group(&mut tab, &g3, ""));
    assert!(!rename_group(
        &mut tab,
        &g3,
        "я".repeat(MAX_GROUP_NAME_CHARS)
    ));
    assert!(!rename_group(&mut tab, &group_id("grp-missing"), "Имя"));
    assert!(rename_group(&mut tab, &g3, "  Северный путь  "));
    assert_eq!(find_group(&tab, g3.as_str()).name, "Северный путь");

    assert!(set_group_color(&mut tab, &g3, GroupColor::Sky));
    assert_eq!(find_group(&tab, g3.as_str()).color, GroupColor::Sky);
    assert!(!set_group_color(&mut tab, &g3, GroupColor::Sky));
    assert!(!set_group_color(
        &mut tab,
        &group_id("grp-missing"),
        GroupColor::Gold
    ));

    assert!(!remove_from_group(
        &mut tab,
        &g3,
        &BlockRef::Note(note_id("note-1"))
    ));
    assert!(remove_from_group(
        &mut tab,
        &g3,
        &BlockRef::Location(loc_id("loc-b"))
    ));
    assert_eq!(find_location(&tab, "loc-b").group_id, None);
    assert!(group_opt(&tab, g3.as_str()).is_some());
    assert!(remove_from_group(
        &mut tab,
        &g3,
        &BlockRef::Location(loc_id("loc-a"))
    ));
    assert!(group_opt(&tab, g3.as_str()).is_none());
    assert!(!remove_from_group(
        &mut tab,
        &g3,
        &BlockRef::Location(loc_id("loc-a"))
    ));

    assert!(ungroup(&mut tab, &g2));
    assert!(group_opt(&tab, g2.as_str()).is_none());
    assert_eq!(find_note(&tab, "note-1").group_id, None);
    assert_eq!(find_note(&tab, "note-2").group_id, None);
    assert!(!ungroup(&mut tab, &g2));
}

#[test]
fn move_group_shifts_members_once_and_keeps_attached_note_in_sync() {
    let mut tab = self::tab();
    assert!(attach_note(&mut tab, &note_id("note-1"), &loc_id("loc-a")));
    let group = group_blocks(
        &mut tab,
        &[
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Note(note_id("note-1")),
        ],
    )
    .expect("group must be created");
    tab.history.clear();

    assert!(move_group(&mut tab, &group, 50.0, -20.0));
    assert_eq!(
        (
            find_location(&tab, "loc-a").x,
            find_location(&tab, "loc-a").y
        ),
        (50.0, -20.0)
    );
    assert_close(find_note(&tab, "note-1").x, 80.0);
    assert_close(find_note(&tab, "note-1").y, 0.0);
    let note = find_note(&tab, "note-1");
    let attachment = note.attachment.clone().expect("attached");
    assert_eq!(attachment.location_id, loc_id("loc-a"));
    assert_close(attachment.u, 0.1);
    assert_close(attachment.v, 0.1);
    assert_eq!(find_note(&tab, "note-2").x, 400.0);
    assert_eq!(find_note(&tab, "note-2").y, 300.0);
    assert_eq!(find_location(&tab, "loc-b").x, 500.0);
    assert_eq!(tab.history.undo_len(), 1);

    assert!(tab.undo());
    assert_eq!(
        (
            find_location(&tab, "loc-a").x,
            find_location(&tab, "loc-a").y
        ),
        (0.0, 0.0)
    );
    assert_close(find_note(&tab, "note-1").x, 30.0);
    assert_close(find_note(&tab, "note-1").y, 20.0);
    let note = find_note(&tab, "note-1");
    let attachment = note.attachment.clone().expect("attached");
    assert_close(attachment.u, 0.1);
    assert_close(attachment.v, 0.1);
    assert_eq!(tab.history.undo_len(), 0);
    assert_eq!(tab.history.redo_len(), 1);

    assert!(tab.redo());
    assert_eq!(
        (
            find_location(&tab, "loc-a").x,
            find_location(&tab, "loc-a").y
        ),
        (50.0, -20.0)
    );
    assert_close(find_note(&tab, "note-1").x, 80.0);
    assert_close(find_note(&tab, "note-1").y, 0.0);
    assert_eq!(tab.history.undo_len(), 1);
    assert_eq!(tab.history.redo_len(), 0);

    assert!(!move_group(&mut tab, &group, 0.0, 0.0));
    assert!(!move_group(&mut tab, &group, f32::NAN, 1.0));
    assert!(!move_group(&mut tab, &group_id("grp-missing"), 10.0, 10.0));
    assert_eq!(tab.history.undo_len(), 1);
}

#[test]
fn move_group_attached_note_without_its_location_updates_uv() {
    let mut tab = self::tab();
    assert!(attach_note(&mut tab, &note_id("note-1"), &loc_id("loc-a")));
    let group = group_blocks(
        &mut tab,
        &[
            BlockRef::Note(note_id("note-1")),
            BlockRef::Note(note_id("note-2")),
        ],
    )
    .expect("group must be created");
    tab.history.clear();

    assert!(move_group(&mut tab, &group, 30.0, 20.0));
    assert_eq!(
        (
            find_location(&tab, "loc-a").x,
            find_location(&tab, "loc-a").y
        ),
        (0.0, 0.0)
    );
    assert_close(find_note(&tab, "note-1").x, 60.0);
    assert_close(find_note(&tab, "note-1").y, 40.0);
    let note = find_note(&tab, "note-1");
    let attachment = note.attachment.clone().expect("attached");
    assert_eq!(attachment.location_id, loc_id("loc-a"));
    assert_close(attachment.u, 0.2);
    assert_close(attachment.v, 0.2);
    assert_close(find_note(&tab, "note-2").x, 430.0);
    assert_close(find_note(&tab, "note-2").y, 320.0);
    assert_eq!(tab.history.undo_len(), 1);

    assert!(tab.undo());
    assert_close(find_note(&tab, "note-1").x, 30.0);
    assert_close(find_note(&tab, "note-1").y, 20.0);
    let note = find_note(&tab, "note-1");
    let attachment = note.attachment.clone().expect("attached");
    assert_close(attachment.u, 0.1);
    assert_close(attachment.v, 0.1);
    assert_close(find_note(&tab, "note-2").x, 400.0);
    assert_close(find_note(&tab, "note-2").y, 300.0);
    assert_eq!(tab.history.undo_len(), 0);
    assert_eq!(tab.history.redo_len(), 1);

    assert!(tab.redo());
    assert_close(find_note(&tab, "note-1").x, 60.0);
    assert_close(find_note(&tab, "note-1").y, 40.0);
    let note = find_note(&tab, "note-1");
    let attachment = note.attachment.clone().expect("attached");
    assert_close(attachment.u, 0.2);
    assert_close(attachment.v, 0.2);
    assert_close(find_note(&tab, "note-2").x, 430.0);
    assert_close(find_note(&tab, "note-2").y, 320.0);
    assert_eq!(tab.history.undo_len(), 1);
    assert_eq!(tab.history.redo_len(), 0);
}

fn z_order_tab() -> AtlasTab {
    let mut project = sample_project();
    project.locations[0].z_index = 5;
    project.locations[1].z_index = 0;
    project.notes[0].z_index = 5;
    project.notes[1].z_index = 0;
    project.paths[0].z_index = 5;
    let mut second = project.paths[0].clone();
    second.id = path_id("way-2");
    second.from = pin("pin-b");
    second.to = pin("pin-c");
    second.name = "Второй путь".to_owned();
    second.z_index = 0;
    project.paths.push(second);
    AtlasTab::with_project(TabId::new(1), project)
}

#[test]
fn layer_order_sorts_by_z_then_locations_notes_paths() {
    let tab = z_order_tab();
    assert_eq!(
        layer_order(&tab.project),
        vec![
            LayerRef::Location(loc_id("loc-b")),
            LayerRef::Note(note_id("note-2")),
            LayerRef::Path(path_id("way-2")),
            LayerRef::Location(loc_id("loc-a")),
            LayerRef::Note(note_id("note-1")),
            LayerRef::Path(path_id("way-1")),
        ]
    );
}

#[test]
fn z_order_commands_move_single_note_and_path_objects() {
    let mut tab = z_order_tab();
    tab.history.clear();
    tab.selection = Selection::None;
    assert!(!bring_to_front(&mut tab));
    tab.selection = Selection::Anchor(pin("pin-a"));
    assert!(!send_to_back(&mut tab));
    assert_eq!(tab.history.undo_len(), 0);

    tab.selection = Selection::Note(note_id("note-2"));
    assert!(bring_to_front(&mut tab));
    let order = layer_order(&tab.project);
    assert_eq!(order.last(), Some(&LayerRef::Note(note_id("note-2"))));
    assert_eq!(find_note(&tab, "note-2").z_index, 5);
    let mut z_values: Vec<i32> = tab
        .project
        .locations
        .iter()
        .map(|l| l.z_index)
        .chain(tab.project.notes.iter().map(|n| n.z_index))
        .chain(tab.project.paths.iter().map(|p| p.z_index))
        .collect();
    z_values.sort_unstable();
    assert_eq!(z_values, vec![0, 1, 2, 3, 4, 5]);
    assert_eq!(tab.history.undo_len(), 1);
    assert!(!bring_to_front(&mut tab), "already on top is a no-op");
    assert_eq!(tab.history.undo_len(), 1);
    assert!(tab.undo());
    assert_eq!(find_note(&tab, "note-2").z_index, 0);
    assert_eq!(find_path(&tab, "way-1").z_index, 5);

    let mut tab = z_order_tab();
    tab.history.clear();
    tab.selection = Selection::Path(path_id("way-1"));
    assert!(send_to_back(&mut tab));
    let order = layer_order(&tab.project);
    assert_eq!(order.first(), Some(&LayerRef::Path(path_id("way-1"))));
    assert_eq!(find_path(&tab, "way-1").z_index, 0);
    let path_pos = order
        .iter()
        .position(|l| l == &LayerRef::Path(path_id("way-1")))
        .unwrap();
    for location in &tab.project.locations {
        let pos = order
            .iter()
            .position(|l| l == &LayerRef::Location(location.id.clone()))
            .unwrap();
        assert!(pos > path_pos, "path must be below every block");
    }
    assert_eq!(tab.history.undo_len(), 1);

    let mut tab = z_order_tab();
    tab.history.clear();
    tab.selection = Selection::Location(loc_id("loc-b"));
    assert!(bring_forward(&mut tab));
    assert_eq!(
        layer_order(&tab.project),
        vec![
            LayerRef::Note(note_id("note-2")),
            LayerRef::Location(loc_id("loc-b")),
            LayerRef::Path(path_id("way-2")),
            LayerRef::Location(loc_id("loc-a")),
            LayerRef::Note(note_id("note-1")),
            LayerRef::Path(path_id("way-1")),
        ]
    );
    assert_eq!(tab.history.undo_len(), 1);

    let mut tab = z_order_tab();
    tab.history.clear();
    tab.selection = Selection::Path(path_id("way-1"));
    assert!(send_backward(&mut tab));
    assert_eq!(
        layer_order(&tab.project),
        vec![
            LayerRef::Location(loc_id("loc-b")),
            LayerRef::Note(note_id("note-2")),
            LayerRef::Path(path_id("way-2")),
            LayerRef::Location(loc_id("loc-a")),
            LayerRef::Path(path_id("way-1")),
            LayerRef::Note(note_id("note-1")),
        ]
    );
    assert_eq!(tab.history.undo_len(), 1);

    let mut tab = z_order_tab();
    tab.history.clear();
    tab.selection = Selection::Location(loc_id("loc-b"));
    assert!(!send_to_back(&mut tab), "already at the bottom is a no-op");
    tab.selection = Selection::Path(path_id("way-1"));
    assert!(!bring_to_front(&mut tab), "already on top is a no-op");
    assert_eq!(tab.history.undo_len(), 0);
}

#[test]
fn z_order_commands_move_group_and_multi_as_single_units() {
    let mut tab = z_order_tab();
    let group = group_blocks(
        &mut tab,
        &[
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Note(note_id("note-2")),
        ],
    )
    .expect("group must be created");
    tab.history.clear();
    tab.selection = Selection::Group(group.clone());
    assert!(bring_to_front(&mut tab));
    assert_eq!(
        layer_order(&tab.project),
        vec![
            LayerRef::Location(loc_id("loc-b")),
            LayerRef::Path(path_id("way-2")),
            LayerRef::Note(note_id("note-1")),
            LayerRef::Path(path_id("way-1")),
            LayerRef::Note(note_id("note-2")),
            LayerRef::Location(loc_id("loc-a")),
        ]
    );
    assert_eq!(tab.history.undo_len(), 1);
    assert!(tab.undo());
    assert_eq!(
        layer_order(&tab.project),
        vec![
            LayerRef::Location(loc_id("loc-b")),
            LayerRef::Note(note_id("note-2")),
            LayerRef::Path(path_id("way-2")),
            LayerRef::Location(loc_id("loc-a")),
            LayerRef::Note(note_id("note-1")),
            LayerRef::Path(path_id("way-1")),
        ]
    );

    let mut tab = z_order_tab();
    tab.select_blocks(
        [
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Location(loc_id("loc-b")),
        ],
        false,
    );
    tab.history.clear();
    assert!(send_to_back(&mut tab));
    assert_eq!(
        layer_order(&tab.project),
        vec![
            LayerRef::Location(loc_id("loc-b")),
            LayerRef::Location(loc_id("loc-a")),
            LayerRef::Note(note_id("note-2")),
            LayerRef::Path(path_id("way-2")),
            LayerRef::Note(note_id("note-1")),
            LayerRef::Path(path_id("way-1")),
        ]
    );
    assert_eq!(tab.history.undo_len(), 1);
    assert!(bring_to_front(&mut tab));
    assert_eq!(
        layer_order(&tab.project),
        vec![
            LayerRef::Note(note_id("note-2")),
            LayerRef::Path(path_id("way-2")),
            LayerRef::Note(note_id("note-1")),
            LayerRef::Path(path_id("way-1")),
            LayerRef::Location(loc_id("loc-b")),
            LayerRef::Location(loc_id("loc-a")),
        ]
    );
    assert_eq!(tab.history.undo_len(), 2);
}

#[test]
fn note_above_path_and_path_below_block_by_z_order_commands() {
    let mut tab = self::tab();
    assert_eq!(find_note(&tab, "note-1").z_index, 0);
    assert_eq!(find_path(&tab, "way-1").z_index, 5);
    let order = layer_order(&tab.project);
    let note_pos = order
        .iter()
        .position(|l| l == &LayerRef::Note(note_id("note-1")))
        .unwrap();
    let path_pos = order
        .iter()
        .position(|l| l == &LayerRef::Path(path_id("way-1")))
        .unwrap();
    assert!(note_pos < path_pos, "by default paths are above notes");

    tab.selection = Selection::Note(note_id("note-1"));
    assert!(bring_to_front(&mut tab));
    let order = layer_order(&tab.project);
    let note_pos = order
        .iter()
        .position(|l| l == &LayerRef::Note(note_id("note-1")))
        .unwrap();
    let path_pos = order
        .iter()
        .position(|l| l == &LayerRef::Path(path_id("way-1")))
        .unwrap();
    assert!(
        note_pos > path_pos,
        "bring_to_front must put the note above the path"
    );

    tab.selection = Selection::Path(path_id("way-1"));
    assert!(send_to_back(&mut tab));
    let order = layer_order(&tab.project);
    let path_pos = order
        .iter()
        .position(|l| l == &LayerRef::Path(path_id("way-1")))
        .unwrap();
    for location in &tab.project.locations {
        let pos = order
            .iter()
            .position(|l| l == &LayerRef::Location(location.id.clone()))
            .unwrap();
        assert!(
            path_pos < pos,
            "send_to_back must put the path below blocks"
        );
    }
}

#[test]
fn drag_move_is_one_transaction_without_drift_and_moves_attached_notes_once() {
    let mut tab = self::tab();
    assert!(attach_note(&mut tab, &note_id("note-1"), &loc_id("loc-a")));
    tab.history.clear();
    tab.selection = Selection::Location(loc_id("loc-a"));
    assert!(begin_drag(&mut tab, DragKind::Move));
    assert!(tab.history.in_transaction());
    assert!(!begin_drag(&mut tab, DragKind::Move));

    assert!(update_drag(&mut tab, 10.0, 5.0));
    assert_eq!(
        (
            find_location(&tab, "loc-a").x,
            find_location(&tab, "loc-a").y
        ),
        (10.0, 5.0)
    );
    assert_close(find_note(&tab, "note-1").x, 40.0);
    assert_close(find_note(&tab, "note-1").y, 25.0);
    assert_eq!(find_note(&tab, "note-2").x, 400.0);

    assert!(update_drag(&mut tab, 25.0, 15.0));
    assert_eq!(
        (
            find_location(&tab, "loc-a").x,
            find_location(&tab, "loc-a").y
        ),
        (25.0, 15.0)
    );
    assert_close(find_note(&tab, "note-1").x, 55.0);
    assert_close(find_note(&tab, "note-1").y, 35.0);
    let session = tab.drag.as_ref().expect("drag session must be active");
    assert_eq!((session.dx, session.dy), (25.0, 15.0));
    assert!(session.moved);
    assert_eq!(tab.history.undo_len(), 0);

    assert!(end_drag(&mut tab));
    assert!(tab.drag.is_none());
    assert!(!tab.history.in_transaction());
    assert_eq!(tab.history.undo_len(), 1);
    assert!(!end_drag(&mut tab));
    assert!(tab.undo());
    assert_eq!(
        (
            find_location(&tab, "loc-a").x,
            find_location(&tab, "loc-a").y
        ),
        (0.0, 0.0)
    );
    assert_close(find_note(&tab, "note-1").x, 30.0);
    assert_close(find_note(&tab, "note-1").y, 20.0);

    // Selected attached note and its location move together without a double shift.
    let mut tab = self::tab();
    assert!(attach_note(&mut tab, &note_id("note-1"), &loc_id("loc-a")));
    tab.history.clear();
    tab.select_blocks(
        [
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Note(note_id("note-1")),
            BlockRef::Note(note_id("note-2")),
        ],
        false,
    );
    assert!(begin_drag(&mut tab, DragKind::Move));
    assert!(update_drag(&mut tab, 50.0, 0.0));
    assert_eq!(find_location(&tab, "loc-a").x, 50.0);
    assert_close(find_note(&tab, "note-1").x, 80.0);
    assert_close(find_note(&tab, "note-1").y, 20.0);
    assert_close(find_note(&tab, "note-2").x, 450.0);
    assert!(end_drag(&mut tab));
    assert_eq!(tab.history.undo_len(), 1);

    // A selected attached note moves alone and updates its relative attachment.
    let mut tab = self::tab();
    assert!(attach_note(&mut tab, &note_id("note-1"), &loc_id("loc-a")));
    tab.history.clear();
    tab.selection = Selection::Note(note_id("note-1"));
    assert!(begin_drag(&mut tab, DragKind::Move));
    assert!(update_drag(&mut tab, 30.0, 20.0));
    assert_eq!(
        (
            find_location(&tab, "loc-a").x,
            find_location(&tab, "loc-a").y
        ),
        (0.0, 0.0)
    );
    let moved = find_note(&tab, "note-1");
    assert_close(moved.x, 60.0);
    assert_close(moved.y, 40.0);
    assert_close(moved.attachment.as_ref().expect("attached").u, 0.2);
    assert_close(moved.attachment.as_ref().expect("attached").v, 0.2);
    assert!(end_drag(&mut tab));
    assert_eq!(tab.history.undo_len(), 1);

    let mut tab = self::tab();
    tab.selection = Selection::None;
    assert!(!begin_drag(&mut tab, DragKind::Move));
    assert!(!begin_drag(
        &mut tab,
        DragKind::Resize(loc_id("loc-missing"))
    ));
    assert!(!begin_drag(
        &mut tab,
        DragKind::Waypoint {
            path_id: path_id("way-1"),
            index: 0,
        }
    ));
    assert!(!update_drag(&mut tab, 10.0, 0.0));
    assert!(!cancel_drag(&mut tab));
}

#[test]
fn drag_group_selection_moves_attached_note_once_and_commits_one_entry() {
    let mut tab = self::tab();
    assert!(attach_note(&mut tab, &note_id("note-1"), &loc_id("loc-a")));
    let group = group_blocks(
        &mut tab,
        &[
            BlockRef::Location(loc_id("loc-a")),
            BlockRef::Note(note_id("note-1")),
            BlockRef::Note(note_id("note-2")),
        ],
    )
    .expect("group must be created");
    assert_eq!(tab.selection, Selection::Group(group));
    tab.history.clear();

    assert!(begin_drag(&mut tab, DragKind::Move));
    assert!(tab.history.in_transaction());
    assert!(update_drag(&mut tab, 25.0, 15.0));
    assert_eq!(
        (
            find_location(&tab, "loc-a").x,
            find_location(&tab, "loc-a").y
        ),
        (25.0, 15.0)
    );
    assert_close(find_note(&tab, "note-1").x, 55.0);
    assert_close(find_note(&tab, "note-1").y, 35.0);
    assert_close(find_note(&tab, "note-2").x, 425.0);
    assert_close(find_note(&tab, "note-2").y, 315.0);
    assert_eq!(tab.history.undo_len(), 0);

    assert!(update_drag(&mut tab, 40.0, 10.0));
    assert_eq!(
        (
            find_location(&tab, "loc-a").x,
            find_location(&tab, "loc-a").y
        ),
        (40.0, 10.0)
    );
    assert_close(find_note(&tab, "note-1").x, 70.0);
    assert_close(find_note(&tab, "note-1").y, 30.0);
    assert_close(find_note(&tab, "note-2").x, 440.0);
    assert_close(find_note(&tab, "note-2").y, 310.0);
    let note = find_note(&tab, "note-1");
    let attachment = note.attachment.clone().expect("attached");
    assert_eq!(attachment.location_id, loc_id("loc-a"));
    assert_close(attachment.u, 0.1);
    assert_close(attachment.v, 0.1);
    assert_eq!(tab.history.undo_len(), 0);

    assert!(end_drag(&mut tab));
    assert!(tab.drag.is_none());
    assert!(!tab.history.in_transaction());
    assert_eq!(tab.history.undo_len(), 1);

    assert!(tab.undo());
    assert_eq!(
        (
            find_location(&tab, "loc-a").x,
            find_location(&tab, "loc-a").y
        ),
        (0.0, 0.0)
    );
    assert_close(find_note(&tab, "note-1").x, 30.0);
    assert_close(find_note(&tab, "note-1").y, 20.0);
    assert_close(find_note(&tab, "note-2").x, 400.0);
    assert_close(find_note(&tab, "note-2").y, 300.0);
    assert_eq!(tab.history.undo_len(), 0);
    assert_eq!(tab.history.redo_len(), 1);

    assert!(tab.redo());
    assert_eq!(
        (
            find_location(&tab, "loc-a").x,
            find_location(&tab, "loc-a").y
        ),
        (40.0, 10.0)
    );
    assert_close(find_note(&tab, "note-1").x, 70.0);
    assert_close(find_note(&tab, "note-1").y, 30.0);
    assert_close(find_note(&tab, "note-2").x, 440.0);
    assert_close(find_note(&tab, "note-2").y, 310.0);
    assert_eq!(tab.history.undo_len(), 1);
    assert_eq!(tab.history.redo_len(), 0);
}

#[test]
fn drag_group_with_attached_note_without_location_updates_uv() {
    let mut tab = self::tab();
    assert!(attach_note(&mut tab, &note_id("note-1"), &loc_id("loc-a")));
    let group = group_blocks(
        &mut tab,
        &[
            BlockRef::Note(note_id("note-1")),
            BlockRef::Note(note_id("note-2")),
        ],
    )
    .expect("group must be created");
    assert_eq!(tab.selection, Selection::Group(group));
    tab.history.clear();

    assert!(begin_drag(&mut tab, DragKind::Move));
    assert!(update_drag(&mut tab, 30.0, 20.0));
    assert_eq!(
        (
            find_location(&tab, "loc-a").x,
            find_location(&tab, "loc-a").y
        ),
        (0.0, 0.0)
    );
    assert_close(find_note(&tab, "note-1").x, 60.0);
    assert_close(find_note(&tab, "note-1").y, 40.0);
    let note = find_note(&tab, "note-1");
    let attachment = note.attachment.clone().expect("attached");
    assert_eq!(attachment.location_id, loc_id("loc-a"));
    assert_close(attachment.u, 0.2);
    assert_close(attachment.v, 0.2);
    assert_close(find_note(&tab, "note-2").x, 430.0);
    assert_close(find_note(&tab, "note-2").y, 320.0);
    assert_eq!(tab.history.undo_len(), 0);

    assert!(end_drag(&mut tab));
    assert_eq!(tab.history.undo_len(), 1);

    assert!(tab.undo());
    assert_close(find_note(&tab, "note-1").x, 30.0);
    assert_close(find_note(&tab, "note-1").y, 20.0);
    let note = find_note(&tab, "note-1");
    let attachment = note.attachment.clone().expect("attached");
    assert_close(attachment.u, 0.1);
    assert_close(attachment.v, 0.1);
    assert_close(find_note(&tab, "note-2").x, 400.0);
    assert_close(find_note(&tab, "note-2").y, 300.0);
    assert_eq!(tab.history.undo_len(), 0);
    assert_eq!(tab.history.redo_len(), 1);

    assert!(tab.redo());
    assert_close(find_note(&tab, "note-1").x, 60.0);
    assert_close(find_note(&tab, "note-1").y, 40.0);
    let note = find_note(&tab, "note-1");
    let attachment = note.attachment.clone().expect("attached");
    assert_close(attachment.u, 0.2);
    assert_close(attachment.v, 0.2);
    assert_close(find_note(&tab, "note-2").x, 430.0);
    assert_close(find_note(&tab, "note-2").y, 320.0);
    assert_eq!(tab.history.undo_len(), 1);
    assert_eq!(tab.history.redo_len(), 0);
}

#[test]
fn drag_cancel_restores_snapshot_without_history_entry() {
    let mut tab = self::tab();
    tab.selection = Selection::Location(loc_id("loc-a"));
    assert!(begin_drag(&mut tab, DragKind::Move));
    assert!(update_drag(&mut tab, 30.0, 10.0));
    assert_eq!(find_location(&tab, "loc-a").x, 30.0);
    assert!(cancel_drag(&mut tab));
    assert_eq!(
        (
            find_location(&tab, "loc-a").x,
            find_location(&tab, "loc-a").y
        ),
        (0.0, 0.0)
    );
    assert!(tab.drag.is_none());
    assert!(!tab.history.in_transaction());
    assert_eq!(tab.history.undo_len(), 0);
    assert!(!cancel_drag(&mut tab));
}

#[test]
fn end_drag_without_movement_or_zero_net_delta_records_no_history() {
    let mut tab = self::tab();
    tab.selection = Selection::Location(loc_id("loc-a"));
    tab.history.clear();

    assert!(begin_drag(&mut tab, DragKind::Move));
    assert!(tab.history.in_transaction());
    assert!(!end_drag(&mut tab));
    assert!(tab.drag.is_none());
    assert!(!tab.history.in_transaction());
    assert_eq!(tab.history.undo_len(), 0);

    assert!(begin_drag(&mut tab, DragKind::Move));
    assert!(!update_drag(&mut tab, 0.0, 0.0));
    assert_eq!(
        (
            find_location(&tab, "loc-a").x,
            find_location(&tab, "loc-a").y
        ),
        (0.0, 0.0)
    );
    assert!(!end_drag(&mut tab));
    assert_eq!(tab.history.undo_len(), 0);

    assert!(begin_drag(&mut tab, DragKind::Move));
    assert!(update_drag(&mut tab, 30.0, 10.0));
    assert_eq!(find_location(&tab, "loc-a").x, 30.0);
    assert!(!update_drag(&mut tab, 0.0, 0.0));
    assert_eq!(
        (
            find_location(&tab, "loc-a").x,
            find_location(&tab, "loc-a").y
        ),
        (0.0, 0.0)
    );
    assert!(!end_drag(&mut tab));
    assert!(tab.drag.is_none());
    assert!(!tab.history.in_transaction());
    assert_eq!(tab.history.undo_len(), 0);
}

#[test]
fn drag_resize_clamps_width_and_updates_attached_notes() {
    let mut tab = self::tab();
    assert!(attach_note(&mut tab, &note_id("note-1"), &loc_id("loc-a")));
    tab.history.clear();
    assert!(begin_drag(&mut tab, DragKind::Resize(loc_id("loc-a"))));
    assert!(update_drag(&mut tab, 100.0, 0.0));
    assert_eq!(find_location(&tab, "loc-a").width, 400.0);
    // The attached note keeps (u, v) = (0.1, 0.1): height = 400 / 1.5, so y = 0.1 * height.
    assert_close(find_note(&tab, "note-1").x, 40.0);
    assert_close(find_note(&tab, "note-1").y, 26.6667);

    assert!(update_drag(&mut tab, 50.0, 0.0));
    assert_eq!(find_location(&tab, "loc-a").width, 350.0);
    assert_close(find_note(&tab, "note-1").x, 35.0);
    assert_close(find_note(&tab, "note-1").y, 23.3333);
    let attachment = find_note(&tab, "note-1")
        .attachment
        .clone()
        .expect("note must stay attached");
    assert_close(attachment.u, 0.1);
    assert_close(attachment.v, 0.1);

    assert!(update_drag(&mut tab, 1000.0, 0.0));
    assert_eq!(find_location(&tab, "loc-a").width, MAX_LOCATION_WIDTH);
    assert!(update_drag(&mut tab, -1000.0, 0.0));
    assert_eq!(find_location(&tab, "loc-a").width, MIN_LOCATION_WIDTH);
    assert!(update_drag(&mut tab, 100.0, 0.0));
    assert!(end_drag(&mut tab));
    assert_eq!(tab.history.undo_len(), 1);
    assert!(tab.undo());
    assert_eq!(find_location(&tab, "loc-a").width, 300.0);
    assert_close(find_note(&tab, "note-1").x, 30.0);
    assert_close(find_note(&tab, "note-1").y, 20.0);
}

#[test]
fn drag_waypoint_uses_total_delta_materializes_defaults_and_clamps() {
    let mut tab = self::tab();
    let a = world(&tab, "pin-a");
    let b = world(&tab, "pin-c");
    let initial = PathWaypoint {
        along: 0.5,
        across: 0.0,
    };
    tab.project.paths[0].shape = PathShape::Flex;
    tab.project.paths[0].waypoints = vec![initial];
    let origin = initial.to_world(a, b);
    tab.history.clear();

    assert!(begin_drag(
        &mut tab,
        DragKind::Waypoint {
            path_id: path_id("way-1"),
            index: 0,
        }
    ));
    assert!(update_drag(&mut tab, 20.0, 10.0));
    let expected = PathWaypoint::from_world(a, b, [origin[0] + 20.0, origin[1] + 10.0]);
    let current = find_path(&tab, "way-1").waypoints[0];
    assert_close(current.along, expected.along);
    assert_close(current.across, expected.across);

    assert!(update_drag(&mut tab, 30.0, 15.0));
    let expected = PathWaypoint::from_world(a, b, [origin[0] + 30.0, origin[1] + 15.0]);
    let current = find_path(&tab, "way-1").waypoints[0];
    assert_close(current.along, expected.along);
    assert_close(current.across, expected.across);

    assert!(update_drag(&mut tab, 100000.0, 100000.0));
    let clamped = find_path(&tab, "way-1").waypoints[0];
    assert!((MIN_WAYPOINT_ALONG..=MAX_WAYPOINT_ALONG).contains(&clamped.along));
    assert!((MIN_WAYPOINT_ACROSS..=MAX_WAYPOINT_ACROSS).contains(&clamped.across));

    assert!(end_drag(&mut tab));
    assert_eq!(tab.history.undo_len(), 1);
    assert!(tab.undo());
    assert_eq!(find_path(&tab, "way-1").waypoints[0], initial);

    let mut tab = self::tab();
    tab.project.paths[0].shape = PathShape::Flex;
    tab.project.paths[0].waypoints.clear();
    tab.history.clear();
    assert!(begin_drag(
        &mut tab,
        DragKind::Waypoint {
            path_id: path_id("way-1"),
            index: 0,
        }
    ));
    assert!(update_drag(&mut tab, 10.0, 0.0));
    let a = world(&tab, "pin-a");
    let b = world(&tab, "pin-c");
    let defaults = default_waypoints(a, b, PathShape::Flex);
    let materialized = &find_path(&tab, "way-1").waypoints;
    assert_eq!(materialized.len(), defaults.len());
    assert_ne!(materialized[0], defaults[0]);
    assert_eq!(materialized[1], defaults[1]);
    assert!(end_drag(&mut tab));
    assert_eq!(tab.history.undo_len(), 1);
    assert!(!begin_drag(
        &mut tab,
        DragKind::Waypoint {
            path_id: path_id("way-1"),
            index: 5,
        }
    ));
}

#[test]
fn inline_edit_commits_cancel_and_switch_targets_as_transactions() {
    let mut tab = self::tab();
    tab.history.clear();
    let target = InlineTarget::LocationTitle(loc_id("loc-a"));
    assert!(begin_inline_edit(&mut tab, target.clone()));
    assert!(tab.history.in_transaction());
    let edit = tab
        .inline_edit
        .as_ref()
        .expect("inline edit must be active");
    assert_eq!(edit.target, target);
    assert_eq!(edit.original, "Старый перевал");
    assert_eq!(edit.text, "Старый перевал");
    assert!(!edit.is_multiline());

    assert!(update_inline_edit(&mut tab, "Новое имя"));
    assert_eq!(find_location(&tab, "loc-a").title, "Новое имя");
    assert_eq!(tab.inline_edit.as_ref().expect("active").text, "Новое имя");
    assert_eq!(tab.history.undo_len(), 0);
    assert!(!update_inline_edit(&mut tab, "Новое имя"));
    assert!(commit_inline_edit(&mut tab));
    assert!(tab.inline_edit.is_none());
    assert!(!tab.history.in_transaction());
    assert_eq!(tab.history.undo_len(), 1);
    assert!(tab.undo());
    assert_eq!(find_location(&tab, "loc-a").title, "Старый перевал");

    let undo_before = tab.history.undo_len();
    assert!(begin_inline_edit(
        &mut tab,
        InlineTarget::PathName(path_id("way-1"))
    ));
    assert!(update_inline_edit(&mut tab, "Черновик"));
    assert_eq!(find_path(&tab, "way-1").name, "Черновик");
    assert!(cancel_inline_edit(&mut tab));
    assert_eq!(find_path(&tab, "way-1").name, "Соляной тракт");
    assert_eq!(tab.history.undo_len(), undo_before);
    assert!(!cancel_inline_edit(&mut tab));
    assert!(!commit_inline_edit(&mut tab));

    assert!(begin_inline_edit(
        &mut tab,
        InlineTarget::NoteText(note_id("note-1"))
    ));
    assert!(tab.inline_edit.as_ref().expect("active").is_multiline());
    assert!(update_inline_edit(&mut tab, "Первая строка\nВторая строка"));
    assert!(begin_inline_edit(
        &mut tab,
        InlineTarget::NoteTitle(note_id("note-1"))
    ));
    assert_eq!(
        find_note(&tab, "note-1").text,
        "Первая строка\nВторая строка"
    );
    assert_eq!(tab.history.undo_len(), undo_before + 1);
    assert_eq!(
        tab.inline_edit.as_ref().expect("active").target,
        InlineTarget::NoteTitle(note_id("note-1"))
    );
    assert!(update_inline_edit(&mut tab, "Новый заголовок"));
    assert!(commit_inline_edit(&mut tab));
    assert_eq!(find_note(&tab, "note-1").title, "Новый заголовок");
    assert_eq!(tab.history.undo_len(), undo_before + 2);

    assert!(begin_inline_edit(
        &mut tab,
        InlineTarget::PathDuration(path_id("way-1"))
    ));
    let undo_len = tab.history.undo_len();
    assert!(
        !commit_inline_edit(&mut tab),
        "unchanged edit must not add history"
    );
    assert_eq!(tab.history.undo_len(), undo_len);
    assert!(!begin_inline_edit(
        &mut tab,
        InlineTarget::PathName(path_id("way-missing"))
    ));
    assert!(!update_inline_edit(
        &mut tab,
        "без активного редактирования"
    ));
}

#[test]
fn tabs_create_open_activate_and_deduplicate_paths() {
    let mut tabs = TabSet::new();
    assert!(tabs.is_empty());
    assert_eq!(tabs.len(), 0);
    assert_eq!(tabs.active_index(), None);
    assert!(tabs.active().is_none());
    assert_eq!(tabs.active_id(), None);
    assert!(!tabs.activate(TabId::new(1)));
    assert!(!tabs.activate_index(0));

    let t1 = tabs.new_tab();
    assert_eq!(t1, TabId::new(1));
    assert_eq!(tabs.len(), 1);
    assert_eq!(tabs.active_id(), Some(t1));
    assert_eq!(
        tabs.active().expect("active").display_title(),
        NEW_TAB_TITLE
    );
    let t2 = tabs.new_tab();
    assert_eq!(t2, TabId::new(2));
    assert_eq!(tabs.active_id(), Some(t2));
    assert!(tabs.activate(t1));
    assert_eq!(tabs.active_id(), Some(t1));
    assert!(!tabs.activate(TabId::new(99)));
    assert!(tabs.activate_index(1));
    assert_eq!(tabs.active_id(), Some(t2));
    assert!(!tabs.activate_index(2));
    assert_eq!(tabs.index_of(t2), Some(1));
    assert_eq!(tabs.index_of(TabId::new(99)), None);
    assert!(tabs.get(t1).is_some());
    assert!(tabs.get_mut(t1).is_some());

    let path_a = PathBuf::from("atlas-a.gridmap");
    let project_a = sample_project();
    let mut assets_a = AssetStore::default();
    assets_a.insert(AssetId::from("asset-a"), demo_asset("asset-a"));
    let opened = tabs.open_project(project_a.clone(), assets_a, path_a.clone());
    assert_eq!(opened, TabId::new(3));
    assert_eq!(tabs.len(), 3);
    assert_eq!(tabs.active_id(), Some(opened));
    let tab = tabs.get(opened).expect("opened tab must exist");
    assert_eq!(tab.project, project_a);
    assert_eq!(tab.saved_snapshot.as_ref(), Some(&project_a));
    assert_eq!(tab.current_path, Some(path_a.clone()));
    assert!(!tab.dirty());
    assert_eq!(tab.save_state(), SaveState::Saved);
    assert!(tab.assets.contains_key(&AssetId::from("asset-a")));
    assert_eq!(tabs.find_by_path(&path_a), Some(opened));

    // Opening the same path again activates the existing tab and keeps its data.
    assert!(tabs.activate(t1));
    let mut other_project = project_a.clone();
    other_project.title = "Другой проект".to_owned();
    let again = tabs.open_project(other_project, AssetStore::default(), path_a.clone());
    assert_eq!(again, opened);
    assert_eq!(tabs.len(), 3);
    assert_eq!(tabs.active_id(), Some(opened));
    assert_eq!(tabs.get(opened).expect("existing tab").project, project_a);

    let path_b = PathBuf::from("atlas-b.gridmap");
    let opened_b = tabs.open_project(sample_project(), AssetStore::default(), path_b.clone());
    assert_eq!(opened_b, TabId::new(4));
    assert_eq!(tabs.len(), 4);
    assert_eq!(tabs.active_id(), Some(opened_b));
    assert_eq!(tabs.find_by_path(&path_b), Some(opened_b));
}

#[test]
fn tabs_close_dirty_tabs_with_confirmation_and_list_dirty_titles() {
    let mut tabs = TabSet::new();
    let t1 = tabs.new_tab();
    let t2 = tabs.new_tab();
    let t3 = tabs.new_tab();
    tabs.get_mut(t1).expect("tab 1").project.title = "Чистый".to_owned();
    tabs.get_mut(t2).expect("tab 2").project.title = "Второй".to_owned();
    tabs.get_mut(t3).expect("tab 3").project.title = "Третий".to_owned();
    tabs.get_mut(t1).expect("tab 1").mark_saved();
    tabs.get_mut(t2).expect("tab 2").mark_saved();
    tabs.get_mut(t3).expect("tab 3").mark_saved();
    add_note(tabs.get_mut(t2).expect("tab 2"), 1.0, 2.0).expect("note must be added");
    add_note(tabs.get_mut(t3).expect("tab 3"), 3.0, 4.0).expect("note must be added");
    tabs.activate(t3);

    assert_eq!(tabs.dirty_tab_ids(), vec![t3, t2]);
    assert_eq!(
        tabs.dirty_titles(),
        vec!["Третий".to_owned(), "Второй".to_owned()]
    );
    assert_eq!(tabs.dirty_tabs().len(), 2);
    assert_eq!(tabs.dirty_tabs()[0].tab_id, t3);

    let dialog = tabs
        .request_close_window()
        .expect("dirty tabs need confirmation");
    assert_eq!(
        dialog.action,
        ConfirmAction::CloseWindow {
            dirty_titles: vec!["Третий".to_owned(), "Второй".to_owned()],
        }
    );
    assert!(dialog.title.contains("Закрыть окно"));
    assert!(dialog.message.contains("Третий"));
    assert!(dialog.message.contains("Второй"));
    assert_eq!(dialog.confirm_label, "Закрыть без сохранения");
    assert_eq!(dialog.cancel_label, "Отмена");
    assert_eq!(dialog.save_label.as_deref(), Some("Сохранить активную…"));
    let third_pos = dialog.message.find("Третий").unwrap();
    let second_pos = dialog.message.find("Второй").unwrap();
    assert!(
        third_pos < second_pos,
        "active dirty tab must be listed first"
    );

    let dialog = match tabs.close_tab(t2) {
        CloseTabOutcome::NeedsConfirmation(dialog) => dialog,
        other => panic!("dirty tab must need confirmation, got {other:?}"),
    };
    assert_eq!(dialog.action, ConfirmAction::CloseTab(t2));
    assert_eq!(dialog.title, "Закрыть вкладку «Второй»?");
    assert!(dialog.message.contains("несохранённые изменения"));
    assert_eq!(dialog.confirm_label, "Закрыть без сохранения");
    assert_eq!(dialog.cancel_label, "Отмена");
    assert_eq!(dialog.save_label.as_deref(), Some("Сохранить…"));
    assert_eq!(tabs.len(), 3);
    assert!(tabs.get(t2).is_some());

    assert_eq!(tabs.close_tab(TabId::new(99)), CloseTabOutcome::NotFound);
    assert_eq!(tabs.close_tab(t1), CloseTabOutcome::Closed);
    assert!(tabs.get(t1).is_none());
    assert_eq!(tabs.len(), 2);
    assert_eq!(tabs.dirty_tab_ids(), vec![t3, t2]);
    assert!(tabs.active_id() == Some(t3));

    assert!(tabs.force_close_tab(t2));
    assert!(tabs.get(t2).is_none());
    assert!(!tabs.force_close_tab(t2));
    assert_eq!(tabs.len(), 1);
    assert_eq!(tabs.dirty_tab_ids(), vec![t3]);
    assert!(tabs.request_close_window().is_some());

    assert!(tabs.force_close_tab(t3));
    assert!(tabs.is_empty());
    assert_eq!(tabs.active_id(), None);
    assert_eq!(tabs.dirty_tab_ids(), Vec::new());
    assert!(tabs.request_close_window().is_none());
}

#[test]
fn tabs_closing_active_tab_activates_neighbor_and_keeps_other_tabs() {
    let mut tabs = TabSet::new();
    let t1 = tabs.new_tab();
    let t2 = tabs.new_tab();
    let t3 = tabs.new_tab();
    assert_eq!(tabs.active_id(), Some(t3));

    assert!(tabs.activate(t2));
    assert_eq!(tabs.close_tab(t2), CloseTabOutcome::Closed);
    assert_eq!(tabs.len(), 2);
    assert!(tabs.get(t1).is_some());
    assert!(tabs.get(t3).is_some());
    assert_eq!(tabs.active_id(), Some(t3));

    assert!(tabs.activate(t3));
    assert_eq!(tabs.close_tab(t3), CloseTabOutcome::Closed);
    assert_eq!(tabs.len(), 1);
    assert!(tabs.get(t1).is_some());
    assert_eq!(tabs.active_id(), Some(t1));

    assert_eq!(tabs.close_tab(t1), CloseTabOutcome::Closed);
    assert!(tabs.is_empty());
    assert_eq!(tabs.active_id(), None);
    assert_eq!(tabs.active_index(), None);
}

#[test]
fn tabs_clean_draft_and_saved_tabs_close_without_confirmation() {
    let mut tabs = TabSet::new();
    let draft = tabs.new_tab();
    assert!(!tabs.get(draft).expect("draft").dirty());
    assert_eq!(tabs.dirty_tabs().len(), 0);
    assert!(tabs.request_close_window().is_none());
    assert_eq!(tabs.close_tab(draft), CloseTabOutcome::Closed);

    let saved = tabs.open_project(
        sample_project(),
        AssetStore::default(),
        PathBuf::from("a.gridmap"),
    );
    assert!(!tabs.get(saved).expect("saved").dirty());
    assert!(set_location_title(
        tabs.get_mut(saved).expect("saved"),
        &loc_id("loc-a"),
        "Изменено"
    ));
    assert!(tabs.get(saved).expect("saved").dirty());
    assert_eq!(tabs.dirty_tab_ids(), vec![saved]);
    assert!(tabs.get_mut(saved).expect("saved").undo());
    assert!(!tabs.get(saved).expect("saved").dirty());
    assert_eq!(tabs.close_tab(saved), CloseTabOutcome::Closed);
    assert!(tabs.is_empty());
}

#[test]
fn add_location_and_add_note_refuse_at_count_limits() {
    let locations_project = max_locations_project();
    assert_project_valid(&locations_project);
    let mut tab = AtlasTab::with_project(TabId::new(1), locations_project);
    tab.selection = Selection::Location(LocationId::from("loc-max-0"));
    let before = tab.project.clone();
    let selection_before = tab.selection.clone();
    let added = add_location(
        &mut tab,
        "Лишняя локация",
        AssetId::from("asset-test"),
        0.0,
        0.0,
        300.0,
        1.0,
    );
    assert_eq!(added, None);
    assert_eq!(tab.project, before);
    assert_eq!(tab.selection, selection_before);
    assert_eq!(tab.history.undo_len(), 0);
    assert!(!tab.history.in_transaction());

    let notes_project = max_notes_project();
    assert_project_valid(&notes_project);
    let mut tab = AtlasTab::with_project(TabId::new(2), notes_project);
    tab.tool = Tool::Road;
    let before = tab.project.clone();
    assert_eq!(add_note(&mut tab, 10.0, 20.0), None);
    assert_eq!(tab.project, before);
    assert_eq!(tab.selection, Selection::None);
    assert_eq!(tab.tool, Tool::Road);
    assert_eq!(tab.history.undo_len(), 0);
    assert!(!tab.history.in_transaction());
}

#[test]
fn add_anchor_add_path_and_group_blocks_respect_count_limits() {
    let project = max_anchors_and_paths_project();
    assert_project_valid(&project);
    let mut tab = AtlasTab::with_project(TabId::new(1), project);
    tab.selection = Selection::Location(LocationId::from("loc-max"));
    let before = tab.project.clone();
    let selection_before = tab.selection.clone();
    assert_eq!(
        add_anchor(&mut tab, &LocationId::from("loc-max"), 0.5, 0.5),
        None
    );
    assert_eq!(tab.project, before);
    assert_eq!(tab.selection, selection_before);
    assert_eq!(tab.history.undo_len(), 0);

    tab.tool = Tool::Road;
    let missing = AnchorId::from("pin-missing");
    let pin0 = AnchorId::from("pin-max-0");
    let pin1 = AnchorId::from("pin-max-1");
    let pin62 = AnchorId::from("pin-max-62");
    let pin63 = AnchorId::from("pin-max-63");
    assert_eq!(
        add_path(&mut tab, &missing, &pin0),
        Err(PathError::AnchorNotFound(missing.clone()))
    );
    assert_eq!(add_path(&mut tab, &pin0, &pin0), Err(PathError::SameAnchor));
    assert_eq!(add_path(&mut tab, &pin0, &pin1), Err(PathError::Duplicate));
    assert_eq!(
        add_path(&mut tab, &pin62, &pin63),
        Err(PathError::TooManyPaths)
    );
    assert_eq!(tab.project, before);
    assert_eq!(tab.selection, selection_before);
    assert_eq!(tab.tool, Tool::Road);
    assert_eq!(tab.history.undo_len(), 0);
    assert!(!tab.history.in_transaction());

    let groups_project = max_groups_project();
    assert_project_valid(&groups_project);
    let mut tab = AtlasTab::with_project(TabId::new(2), groups_project);
    tab.selection = Selection::Note(note_id("note-2"));
    let before = tab.project.clone();
    let selection_before = tab.selection.clone();
    let blocks = [
        BlockRef::Location(loc_id("loc-a")),
        BlockRef::Note(note_id("note-1")),
    ];
    assert_eq!(
        group_blocks(&mut tab, &blocks),
        Err(GroupError::TooManyGroups)
    );
    let missing_block = BlockRef::Location(loc_id("loc-missing"));
    let missing_blocks = [missing_block.clone(), BlockRef::Note(note_id("note-1"))];
    assert_eq!(
        group_blocks(&mut tab, &missing_blocks),
        Err(GroupError::BlockNotFound(missing_block))
    );
    let single = [BlockRef::Location(loc_id("loc-a"))];
    assert_eq!(
        group_blocks(&mut tab, &single),
        Err(GroupError::TooFewBlocks)
    );
    assert_eq!(tab.project, before);
    assert_eq!(tab.selection, selection_before);
    assert_eq!(tab.history.undo_len(), 0);
}

#[test]
fn text_setters_clip_to_char_limits_and_keep_project_valid() {
    let mut tab = self::tab();
    tab.history.clear();
    let title = "я".repeat(MAX_TITLE_CHARS);
    let long_title = "я".repeat(MAX_TITLE_CHARS + 25);
    let text = "ж".repeat(MAX_TEXT_CHARS);
    let long_text = "ж".repeat(MAX_TEXT_CHARS + 37);

    assert!(set_location_title(
        &mut tab,
        &loc_id("loc-a"),
        long_title.clone()
    ));
    assert_eq!(find_location(&tab, "loc-a").title, title);
    assert!(!set_location_title(
        &mut tab,
        &loc_id("loc-a"),
        long_title.clone()
    ));

    assert!(set_location_description(
        &mut tab,
        &loc_id("loc-a"),
        long_text.clone()
    ));
    assert_eq!(find_location(&tab, "loc-a").description, text);
    assert!(!set_location_description(
        &mut tab,
        &loc_id("loc-a"),
        long_text.clone()
    ));

    assert!(set_path_name(
        &mut tab,
        &path_id("way-1"),
        long_title.clone()
    ));
    assert_eq!(find_path(&tab, "way-1").name, title);
    assert!(!set_path_name(
        &mut tab,
        &path_id("way-1"),
        long_title.clone()
    ));

    assert!(
        !set_path_duration(&mut tab, &path_id("way-1"), long_title.clone()),
        "неразбираемая подпись времени не принимается"
    );
    assert_ne!(find_path(&tab, "way-1").duration, title);
    assert!(set_path_duration(&mut tab, &path_id("way-1"), "1 час"));
    assert_eq!(find_path(&tab, "way-1").duration, "1 час");
    assert_eq!(find_path(&tab, "way-1").travel_hours, 1.0);
    assert!(!set_path_duration(&mut tab, &path_id("way-1"), "1 час"));

    assert!(set_path_description(
        &mut tab,
        &path_id("way-1"),
        long_text.clone()
    ));
    assert_eq!(find_path(&tab, "way-1").description, text);
    assert!(!set_path_description(
        &mut tab,
        &path_id("way-1"),
        long_text.clone()
    ));

    assert!(set_anchor_name(
        &mut tab,
        &pin("pin-b"),
        long_title.as_str()
    ));
    let anchor = find_location(&tab, "loc-a")
        .anchors
        .iter()
        .find(|anchor| anchor.id == pin("pin-b"))
        .expect("anchor must exist");
    assert_eq!(anchor.name, title);
    assert!(!set_anchor_name(
        &mut tab,
        &pin("pin-b"),
        long_title.as_str()
    ));

    assert!(set_note_title(
        &mut tab,
        &note_id("note-1"),
        long_title.clone()
    ));
    assert_eq!(find_note(&tab, "note-1").title, title);
    assert!(!set_note_title(
        &mut tab,
        &note_id("note-1"),
        long_title.clone()
    ));

    assert!(set_note_text(
        &mut tab,
        &note_id("note-1"),
        long_text.clone()
    ));
    assert_eq!(find_note(&tab, "note-1").text, text);
    assert!(!set_note_text(
        &mut tab,
        &note_id("note-1"),
        long_text.clone()
    ));
    assert_eq!(tab.history.undo_len(), 8);

    let added = add_location(
        &mut tab,
        long_title,
        AssetId::from("asset-test"),
        10.0,
        20.0,
        300.0,
        1.5,
    );
    let added = added.expect("location must be added");
    assert_eq!(find_location(&tab, added.as_str()).title, title);
    assert_eq!(tab.history.undo_len(), 9);
    assert_project_valid(&tab.project);
}

#[test]
fn inline_edit_clips_text_to_field_limit_and_updates_model() {
    let mut tab = self::tab();
    tab.history.clear();
    let title = "я".repeat(MAX_TITLE_CHARS);
    let long_title = "я".repeat(MAX_TITLE_CHARS + 25);
    let text = "ж".repeat(MAX_TEXT_CHARS);
    let long_text = "ж".repeat(MAX_TEXT_CHARS + 37);

    assert!(begin_inline_edit(
        &mut tab,
        InlineTarget::LocationTitle(loc_id("loc-a"))
    ));
    assert!(update_inline_edit(&mut tab, long_title.clone()));
    assert_eq!(find_location(&tab, "loc-a").title, title);
    assert_eq!(tab.inline_edit.as_ref().expect("active").text, title);
    assert!(!update_inline_edit(&mut tab, long_title.clone()));
    assert!(commit_inline_edit(&mut tab));
    assert_eq!(tab.history.undo_len(), 1);

    assert!(begin_inline_edit(
        &mut tab,
        InlineTarget::PathName(path_id("way-1"))
    ));
    assert!(update_inline_edit(&mut tab, long_title.clone()));
    assert_eq!(find_path(&tab, "way-1").name, title);
    assert_eq!(tab.inline_edit.as_ref().expect("active").text, title);
    assert!(commit_inline_edit(&mut tab));
    assert_eq!(tab.history.undo_len(), 2);

    assert!(begin_inline_edit(
        &mut tab,
        InlineTarget::PathDuration(path_id("way-1"))
    ));
    assert!(update_inline_edit(&mut tab, "1 час"));
    assert_eq!(find_path(&tab, "way-1").duration, "1 час");
    assert_eq!(find_path(&tab, "way-1").travel_hours, 1.0);
    assert!(commit_inline_edit(&mut tab));
    assert_eq!(tab.history.undo_len(), 3);
    assert!(begin_inline_edit(
        &mut tab,
        InlineTarget::PathDuration(path_id("way-1"))
    ));
    assert!(update_inline_edit(&mut tab, long_title.clone()));
    assert_eq!(find_path(&tab, "way-1").duration, title);
    assert_eq!(tab.inline_edit.as_ref().expect("active").text, title);
    assert!(
        !commit_inline_edit(&mut tab),
        "неразбираемая подпись не коммитится"
    );
    assert_eq!(find_path(&tab, "way-1").duration, "1 час");
    assert_eq!(find_path(&tab, "way-1").travel_hours, 1.0);
    assert_eq!(tab.history.undo_len(), 3);

    assert!(begin_inline_edit(
        &mut tab,
        InlineTarget::NoteTitle(note_id("note-1"))
    ));
    assert!(update_inline_edit(&mut tab, long_title.clone()));
    assert_eq!(find_note(&tab, "note-1").title, title);
    assert_eq!(tab.inline_edit.as_ref().expect("active").text, title);
    assert!(commit_inline_edit(&mut tab));
    assert_eq!(tab.history.undo_len(), 4);

    assert!(begin_inline_edit(
        &mut tab,
        InlineTarget::NoteText(note_id("note-1"))
    ));
    assert!(update_inline_edit(&mut tab, long_text.clone()));
    assert_eq!(find_note(&tab, "note-1").text, text);
    assert_eq!(tab.inline_edit.as_ref().expect("active").text, text);
    assert!(!update_inline_edit(&mut tab, long_text.clone()));
    assert!(commit_inline_edit(&mut tab));
    assert_eq!(tab.history.undo_len(), 5);

    assert!(begin_inline_edit(
        &mut tab,
        InlineTarget::LocationTitle(loc_id("loc-a"))
    ));
    assert!(!update_inline_edit(&mut tab, long_title));
    assert!(!commit_inline_edit(&mut tab));
    assert_eq!(tab.history.undo_len(), 5);

    assert!(begin_inline_edit(
        &mut tab,
        InlineTarget::NoteText(note_id("note-1"))
    ));
    assert!(!update_inline_edit(&mut tab, long_text));
    assert!(!commit_inline_edit(&mut tab));
    assert_eq!(tab.history.undo_len(), 5);
    assert_project_valid(&tab.project);
}

#[test]
fn drag_and_inline_are_mutually_exclusive_and_reject_foreign_transaction() {
    let mut tab = self::tab();
    tab.selection = Selection::Location(loc_id("loc-a"));
    assert!(begin_inline_edit(
        &mut tab,
        InlineTarget::LocationTitle(loc_id("loc-a"))
    ));
    assert!(update_inline_edit(&mut tab, "Черновик"));
    let project_before = tab.project.clone();
    let snapshot = tab.history.transaction_snapshot().cloned();
    assert!(!begin_drag(&mut tab, DragKind::Move));
    assert!(!begin_drag(&mut tab, DragKind::Resize(loc_id("loc-a"))));
    assert!(tab.drag.is_none());
    assert_eq!(tab.project, project_before);
    assert_eq!(tab.history.transaction_snapshot().cloned(), snapshot);
    let inline = tab.inline_edit.as_ref().expect("inline must stay active");
    assert_eq!(inline.target, InlineTarget::LocationTitle(loc_id("loc-a")));
    assert_eq!(inline.text, "Черновик");
    assert!(!update_drag(&mut tab, 10.0, 0.0));
    assert!(commit_inline_edit(&mut tab));
    assert_eq!(tab.history.undo_len(), 1);
    assert!(tab.undo());
    assert_eq!(find_location(&tab, "loc-a").title, "Старый перевал");

    let mut tab = self::tab();
    tab.selection = Selection::Location(loc_id("loc-a"));
    assert!(begin_drag(&mut tab, DragKind::Move));
    let drag_before = tab.drag.clone();
    let project_before = tab.project.clone();
    let snapshot = tab.history.transaction_snapshot().cloned();
    assert!(!begin_inline_edit(
        &mut tab,
        InlineTarget::LocationTitle(loc_id("loc-a"))
    ));
    assert!(tab.inline_edit.is_none());
    assert_eq!(tab.drag, drag_before);
    assert_eq!(tab.project, project_before);
    assert_eq!(tab.history.transaction_snapshot().cloned(), snapshot);
    assert!(update_drag(&mut tab, 15.0, 5.0));
    assert_eq!(find_location(&tab, "loc-a").x, 15.0);
    assert!(end_drag(&mut tab));
    assert_eq!(tab.history.undo_len(), 1);

    let mut tab = self::tab();
    tab.selection = Selection::Location(loc_id("loc-a"));
    tab.history.begin_transaction(&tab.project);
    let project_before = tab.project.clone();
    let snapshot = tab.history.transaction_snapshot().cloned();
    assert!(!begin_drag(&mut tab, DragKind::Move));
    assert!(!begin_inline_edit(
        &mut tab,
        InlineTarget::LocationTitle(loc_id("loc-a"))
    ));
    assert!(tab.drag.is_none());
    assert!(tab.inline_edit.is_none());
    assert!(tab.history.in_transaction());
    assert_eq!(tab.project, project_before);
    assert_eq!(tab.history.transaction_snapshot().cloned(), snapshot);
    assert_eq!(tab.history.undo_len(), 0);
    assert!(!tab.history.cancel_transaction(&mut tab.project));
    assert!(!tab.history.in_transaction());
    assert!(begin_drag(&mut tab, DragKind::Move));
    assert!(!cancel_drag(&mut tab));
    assert!(tab.drag.is_none());
}

#[test]
fn begin_drag_waypoint_requires_over_and_non_curved_shape() {
    let mut tab = self::tab();
    let initial = PathWaypoint {
        along: 0.5,
        across: 0.0,
    };
    tab.project.paths[0].shape = PathShape::Flex;
    tab.project.paths[0].routing = PathRouting::Around;
    tab.project.paths[0].waypoints = vec![initial];
    tab.history.clear();
    let before = tab.project.clone();
    assert!(!begin_drag(
        &mut tab,
        DragKind::Waypoint {
            path_id: path_id("way-1"),
            index: 0,
        }
    ));
    assert!(tab.drag.is_none());
    assert!(!tab.history.in_transaction());
    assert_eq!(tab.project, before);

    tab.project.paths[0].shape = PathShape::Curved;
    tab.project.paths[0].routing = PathRouting::Over;
    let before = tab.project.clone();
    assert!(!begin_drag(
        &mut tab,
        DragKind::Waypoint {
            path_id: path_id("way-1"),
            index: 0,
        }
    ));
    assert!(tab.drag.is_none());
    assert!(!tab.history.in_transaction());
    assert_eq!(tab.project, before);

    tab.project.paths[0].shape = PathShape::Flex;
    tab.project.paths[0].routing = PathRouting::Over;
    assert!(begin_drag(
        &mut tab,
        DragKind::Waypoint {
            path_id: path_id("way-1"),
            index: 0,
        }
    ));
    assert!(tab.drag.is_some());
    assert!(tab.history.in_transaction());
    assert!(!end_drag(&mut tab));
    assert!(tab.drag.is_none());
    assert!(!tab.history.in_transaction());

    tab.project.paths[0].routing = PathRouting::Around;
    tab.history.clear();
    tab.history.begin_transaction(&tab.project);
    tab.drag = Some(DragSession {
        kind: DragKind::Waypoint {
            path_id: path_id("way-1"),
            index: 0,
        },
        dx: 0.0,
        dy: 0.0,
        moved: false,
        start_height: 0.0,
    });
    let before = tab.project.clone();
    assert!(!update_drag(&mut tab, 10.0, 5.0));
    assert_eq!(tab.project, before);
    assert!(!cancel_drag(&mut tab));
    assert!(tab.drag.is_none());
    assert!(!tab.history.in_transaction());
}

#[test]
fn confirm_dialogs_expose_save_labels_for_dirty_tabs() {
    let mut tabs = TabSet::new();
    let t1 = tabs.new_tab();
    let t2 = tabs.new_tab();
    tabs.get_mut(t1).expect("tab 1").project.title = "Чистый".to_owned();
    tabs.get_mut(t1).expect("tab 1").mark_saved();
    tabs.get_mut(t2).expect("tab 2").project.title = "Грязный".to_owned();
    tabs.get_mut(t2).expect("tab 2").mark_saved();
    add_note(tabs.get_mut(t2).expect("tab 2"), 1.0, 2.0).expect("note must be added");

    let dialog = match tabs.close_tab(t2) {
        CloseTabOutcome::NeedsConfirmation(dialog) => dialog,
        other => panic!("dirty tab must need confirmation, got {other:?}"),
    };
    assert_eq!(dialog.action, ConfirmAction::CloseTab(t2));
    assert_eq!(dialog.save_label.as_deref(), Some("Сохранить…"));
    assert_eq!(dialog.confirm_label, "Закрыть без сохранения");
    assert_eq!(dialog.cancel_label, "Отмена");

    let dialog = tabs
        .request_close_window()
        .expect("dirty tab needs confirmation");
    assert_eq!(
        dialog.action,
        ConfirmAction::CloseWindow {
            dirty_titles: vec!["Грязный".to_owned()],
        }
    );
    assert_eq!(dialog.save_label.as_deref(), Some("Сохранить активную…"));
    assert_eq!(dialog.confirm_label, "Закрыть без сохранения");
    assert_eq!(dialog.cancel_label, "Отмена");
}

#[test]
fn anchor_lookup_works_across_locations_for_paths_names_and_deletion() {
    let mut tab = self::tab();
    let pin_c = pin("pin-c");
    assert!(set_anchor_name(&mut tab, &pin_c, "Новые ворота"));
    assert_eq!(find_location(&tab, "loc-b").anchors[0].name, "Новые ворота");
    let new_path = add_path(&mut tab, &pin("pin-b"), &pin_c).expect("path must be added");
    assert_eq!(find_path(&tab, new_path.as_str()).to, pin_c);
    assert_eq!(
        add_path(&mut tab, &pin("pin-b"), &pin("pin-missing")),
        Err(PathError::AnchorNotFound(pin("pin-missing")))
    );
    tab.selection = Selection::Anchor(pin_c.clone());
    assert!(delete_anchor(&mut tab, &pin_c));
    assert!(find_location(&tab, "loc-b").anchors.is_empty());
    assert_eq!(tab.selection, Selection::Location(loc_id("loc-b")));
    assert!(path_opt(&tab, new_path.as_str()).is_none());
    assert!(path_opt(&tab, "way-1").is_none());
}

// ----------------------------------------------------------------------
// Task 10: сквозные сценарии ввода полотна через handle_canvas_input/actions
// ----------------------------------------------------------------------

use crate::canvas::context_menu::{ContextCommand, apply_context_command};
use crate::canvas::inline_edit::apply_inline_key;
use crate::canvas::input::{
    CanvasInput, CanvasKey, CanvasState, confirm_pending_delete, handle_canvas_input,
};
use egui::{Pos2, Rect, pos2, vec2};

fn canvas_viewport() -> Rect {
    Rect::from_min_size(Pos2::ZERO, vec2(1440.0, 900.0))
}

fn canvas_hover(
    tab: &mut AtlasTab,
    state: &mut CanvasState,
    pointer: Pos2,
) -> crate::canvas::input::InputOutcome {
    handle_canvas_input(tab, state, canvas_viewport(), &CanvasInput::hover(pointer))
}

fn canvas_click(
    tab: &mut AtlasTab,
    state: &mut CanvasState,
    pointer: Pos2,
    modifiers: SelectModifiers,
) -> crate::canvas::input::InputOutcome {
    handle_canvas_input(
        tab,
        state,
        canvas_viewport(),
        &CanvasInput::click(pointer, modifiers),
    )
}

fn canvas_press(
    tab: &mut AtlasTab,
    state: &mut CanvasState,
    pointer: Pos2,
    modifiers: SelectModifiers,
) -> crate::canvas::input::InputOutcome {
    handle_canvas_input(
        tab,
        state,
        canvas_viewport(),
        &CanvasInput::press(pointer, modifiers),
    )
}

fn canvas_drag(
    tab: &mut AtlasTab,
    state: &mut CanvasState,
    pointer: Pos2,
    modifiers: SelectModifiers,
) -> crate::canvas::input::InputOutcome {
    handle_canvas_input(
        tab,
        state,
        canvas_viewport(),
        &CanvasInput::drag(pointer, modifiers),
    )
}

fn canvas_release(
    tab: &mut AtlasTab,
    state: &mut CanvasState,
    pointer: Pos2,
    modifiers: SelectModifiers,
) -> crate::canvas::input::InputOutcome {
    handle_canvas_input(
        tab,
        state,
        canvas_viewport(),
        &CanvasInput::release(pointer, modifiers),
    )
}

fn canvas_key(
    tab: &mut AtlasTab,
    state: &mut CanvasState,
    key: egui::Key,
) -> crate::canvas::input::InputOutcome {
    handle_canvas_input(tab, state, canvas_viewport(), &CanvasInput::key(key))
}

fn canvas_key_with(
    tab: &mut AtlasTab,
    state: &mut CanvasState,
    key: CanvasKey,
) -> crate::canvas::input::InputOutcome {
    handle_canvas_input(tab, state, canvas_viewport(), &CanvasInput::key_with(key))
}

#[test]
fn canvas_input_point_and_path_creation_drive_app_history() {
    let mut tab = tab();
    let mut state = CanvasState::new();

    // Point tool: a click on the image adds an anchor through app actions.
    let outcome = canvas_key(&mut tab, &mut state, egui::Key::P);
    assert!(outcome.repaint);
    assert_eq!(tab.tool, Tool::Point);
    let outcome = canvas_click(
        &mut tab,
        &mut state,
        pos2(150.0, 180.0),
        SelectModifiers::NONE,
    );
    assert!(outcome.repaint);
    assert!(outcome.toast.is_some());
    let location = find_location(&tab, "loc-a");
    assert_eq!(location.anchors.len(), 3);
    let added = location.anchors.last().expect("new anchor").clone();
    assert_eq!(added.name, "Точка 3");
    assert_close(added.u, 0.5);
    assert_close(added.v, 0.9);
    assert_eq!(tab.selection, Selection::Anchor(added.id.clone()));
    assert_eq!(tab.history.undo_len(), 1);

    // Ctrl+Z / Ctrl+Y undo and redo the input-driven anchor creation.
    let outcome = canvas_key_with(&mut tab, &mut state, CanvasKey::ctrl(egui::Key::Z));
    assert!(outcome.repaint);
    assert_eq!(find_location(&tab, "loc-a").anchors.len(), 2);
    assert_eq!(tab.history.undo_len(), 0);
    assert_eq!(tab.history.redo_len(), 1);
    let outcome = canvas_key_with(&mut tab, &mut state, CanvasKey::ctrl(egui::Key::Y));
    assert!(outcome.repaint);
    assert_eq!(find_location(&tab, "loc-a").anchors.len(), 3);
    assert_eq!(tab.history.undo_len(), 1);

    // Road tool: Esc cancels the draft without creating a path.
    let outcome = canvas_key(&mut tab, &mut state, egui::Key::R);
    assert!(outcome.repaint);
    assert_eq!(tab.tool, Tool::Road);
    canvas_click(
        &mut tab,
        &mut state,
        pos2(270.0, 100.0),
        SelectModifiers::NONE,
    );
    assert!(state.draft.is_some());
    let outcome = canvas_key(&mut tab, &mut state, egui::Key::Escape);
    assert!(outcome.repaint);
    assert!(state.draft.is_none());
    assert_eq!(tab.tool, Tool::Road);
    assert_eq!(tab.project.paths.len(), 1);
    assert_eq!(tab.history.undo_len(), 1);

    // Source -> preview -> target creates the path and focuses its name inline.
    canvas_click(
        &mut tab,
        &mut state,
        pos2(270.0, 100.0),
        SelectModifiers::NONE,
    );
    let draft = state.draft.clone().expect("draft");
    assert_eq!(draft.from, pin("pin-b"));
    canvas_hover(&mut tab, &mut state, pos2(600.0, 100.0));
    let draft = state.draft.clone().expect("draft");
    assert_eq!(draft.to_anchor, Some(pin("pin-c")));
    let outcome = canvas_click(
        &mut tab,
        &mut state,
        pos2(600.0, 100.0),
        SelectModifiers::NONE,
    );
    assert!(outcome.repaint);
    assert!(state.draft.is_none());
    assert_eq!(tab.tool, Tool::Select);
    assert_eq!(tab.project.paths.len(), 2);
    let edit = tab.inline_edit.clone().expect("autofocus on path name");
    let InlineTarget::PathName(new_id) = edit.target.clone() else {
        panic!("expected PathName, got {:?}", edit.target);
    };
    assert_eq!(edit.original, "Новый путь");
    assert_eq!(tab.selection, Selection::Path(new_id.clone()));
    let created = find_path(&tab, new_id.as_str());
    assert_eq!(created.from, pin("pin-b"));
    assert_eq!(created.to, pin("pin-c"));
    assert_eq!(created.name, "Новый путь");
    assert_eq!(created.shape, PathShape::Curved);
    assert!(tab.history.in_transaction());
    assert_eq!(tab.history.undo_len(), 2);

    // Typing and Enter commit the inline rename as one more history entry.
    assert!(update_inline_edit(&mut tab, "Тропа вдоль реки"));
    assert_eq!(find_path(&tab, new_id.as_str()).name, "Тропа вдоль реки");
    let outcome = apply_inline_key(&mut tab, egui::Key::Enter, false, false);
    assert!(outcome.committed);
    assert!(tab.inline_edit.is_none());
    assert!(!tab.history.in_transaction());
    assert_eq!(tab.history.undo_len(), 3);

    // Undo walks back rename, path creation and anchor creation; redo restores all.
    canvas_key_with(&mut tab, &mut state, CanvasKey::ctrl(egui::Key::Z));
    assert_eq!(find_path(&tab, new_id.as_str()).name, "Новый путь");
    assert_eq!(tab.history.undo_len(), 2);
    canvas_key_with(&mut tab, &mut state, CanvasKey::ctrl(egui::Key::Z));
    assert!(path_opt(&tab, new_id.as_str()).is_none());
    assert_eq!(tab.selection, Selection::None);
    assert_eq!(tab.history.undo_len(), 1);
    canvas_key_with(&mut tab, &mut state, CanvasKey::ctrl(egui::Key::Z));
    assert_eq!(find_location(&tab, "loc-a").anchors.len(), 2);
    assert_eq!(tab.history.undo_len(), 0);

    for _ in 0..3 {
        canvas_key_with(&mut tab, &mut state, CanvasKey::ctrl_shift(egui::Key::Z));
    }
    assert_eq!(find_location(&tab, "loc-a").anchors.len(), 3);
    assert_eq!(tab.project.paths.len(), 2);
    assert_eq!(find_path(&tab, new_id.as_str()).name, "Тропа вдоль реки");
    assert_eq!(tab.history.undo_len(), 3);
}

#[test]
fn canvas_input_marquee_shift_click_and_group_drag_commit_one_transaction() {
    let mut tab = tab();
    let mut state = CanvasState::new();
    let shift = SelectModifiers::SHIFT;

    // Shift+drag marquee selects the note intersecting the rectangle.
    canvas_press(&mut tab, &mut state, pos2(750.0, 500.0), shift);
    canvas_drag(&mut tab, &mut state, pos2(20.0, 310.0), shift);
    assert!(state.marquee.is_some());
    let outcome = canvas_release(&mut tab, &mut state, pos2(20.0, 310.0), shift);
    assert!(outcome.repaint);
    assert!(state.marquee.is_none());
    assert_eq!(tab.selection, Selection::Note(note_id("note-2")));
    assert_eq!(tab.history.undo_len(), 0);

    // Shift+click adds the location block to the multi selection.
    let outcome = canvas_click(&mut tab, &mut state, pos2(505.0, 280.0), shift);
    assert!(outcome.repaint);
    assert_eq!(
        tab.selection,
        Selection::Multi(HashSet::from([
            BlockRef::Location(loc_id("loc-b")),
            BlockRef::Note(note_id("note-2")),
        ]))
    );

    // Ctrl+G groups the selected blocks through the shared action.
    let outcome = canvas_key_with(&mut tab, &mut state, CanvasKey::ctrl(egui::Key::G));
    assert!(outcome.repaint);
    assert_eq!(tab.project.groups.len(), 1);
    let group = tab.project.groups[0].clone();
    assert_eq!(group.name, "Группа 1");
    assert_eq!(tab.selection, Selection::Group(group.id.clone()));
    assert_eq!(
        find_location(&tab, "loc-b").group_id,
        Some(group.id.clone())
    );
    assert_eq!(find_note(&tab, "note-2").group_id, Some(group.id.clone()));
    assert_eq!(tab.history.undo_len(), 1);

    // Dragging any group member moves the whole group as one transaction.
    canvas_press(
        &mut tab,
        &mut state,
        pos2(500.0, 350.0),
        SelectModifiers::NONE,
    );
    assert_eq!(tab.selection, Selection::Group(group.id.clone()));
    assert!(tab.drag.is_some());
    canvas_drag(
        &mut tab,
        &mut state,
        pos2(540.0, 375.0),
        SelectModifiers::NONE,
    );
    assert_close(find_location(&tab, "loc-b").x, 540.0);
    assert_close(find_location(&tab, "loc-b").y, 25.0);
    assert_close(find_note(&tab, "note-2").x, 440.0);
    assert_close(find_note(&tab, "note-2").y, 325.0);
    assert_eq!(
        tab.history.undo_len(),
        1,
        "drag is not committed before release"
    );
    let outcome = canvas_release(
        &mut tab,
        &mut state,
        pos2(540.0, 375.0),
        SelectModifiers::NONE,
    );
    assert!(outcome.repaint);
    assert!(tab.drag.is_none());
    assert_eq!(tab.history.undo_len(), 2);

    // Undo restores the drag, then the grouping; redo replays both.
    canvas_key_with(&mut tab, &mut state, CanvasKey::ctrl(egui::Key::Z));
    assert_close(find_location(&tab, "loc-b").x, 500.0);
    assert_close(find_location(&tab, "loc-b").y, 0.0);
    assert_close(find_note(&tab, "note-2").x, 400.0);
    assert_close(find_note(&tab, "note-2").y, 300.0);
    assert!(group_opt(&tab, group.id.as_str()).is_some());
    assert_eq!(tab.history.undo_len(), 1);
    canvas_key_with(&mut tab, &mut state, CanvasKey::ctrl(egui::Key::Z));
    assert!(tab.project.groups.is_empty());
    assert_eq!(find_location(&tab, "loc-b").group_id, None);
    assert_eq!(find_note(&tab, "note-2").group_id, None);
    assert_eq!(tab.history.undo_len(), 0);
    for _ in 0..2 {
        canvas_key_with(&mut tab, &mut state, CanvasKey::ctrl_shift(egui::Key::Z));
    }
    assert_close(find_location(&tab, "loc-b").x, 540.0);
    assert_close(find_note(&tab, "note-2").x, 440.0);
    assert_eq!(tab.project.groups.len(), 1);
}

#[test]
fn canvas_input_drag_moves_location_with_attached_note_once_and_undo_restores() {
    let mut tab = tab();
    let mut state = CanvasState::new();
    assert!(attach_note(&mut tab, &note_id("note-1"), &loc_id("loc-a")));
    tab.history.clear();

    // (20, 250) is on loc-a's plaque, clear of the attached note and anchors.
    canvas_press(
        &mut tab,
        &mut state,
        pos2(20.0, 250.0),
        SelectModifiers::NONE,
    );
    assert_eq!(tab.selection, Selection::Location(loc_id("loc-a")));
    assert!(tab.drag.is_some());
    canvas_drag(
        &mut tab,
        &mut state,
        pos2(70.0, 280.0),
        SelectModifiers::NONE,
    );
    assert_close(find_location(&tab, "loc-a").x, 50.0);
    assert_close(find_location(&tab, "loc-a").y, 30.0);
    let note = find_note(&tab, "note-1");
    assert_close(note.x, 80.0);
    assert_close(note.y, 50.0);
    let attachment = note.attachment.clone().expect("note stays attached");
    assert_eq!(attachment.location_id, loc_id("loc-a"));
    assert_close(attachment.u, 0.1);
    assert_close(attachment.v, 0.1);
    assert_eq!(tab.history.undo_len(), 0);

    let outcome = canvas_release(
        &mut tab,
        &mut state,
        pos2(70.0, 280.0),
        SelectModifiers::NONE,
    );
    assert!(outcome.repaint);
    assert!(tab.drag.is_none());
    assert_eq!(tab.history.undo_len(), 1);
    assert_eq!(find_note(&tab, "note-2").x, 400.0);
    assert_eq!(find_note(&tab, "note-2").y, 300.0);

    canvas_key_with(&mut tab, &mut state, CanvasKey::ctrl(egui::Key::Z));
    assert_close(find_location(&tab, "loc-a").x, 0.0);
    assert_close(find_location(&tab, "loc-a").y, 0.0);
    assert_close(find_note(&tab, "note-1").x, 30.0);
    assert_close(find_note(&tab, "note-1").y, 20.0);
    assert!(find_note(&tab, "note-1").attachment.is_some());
    assert_eq!(tab.history.undo_len(), 0);
    canvas_key_with(&mut tab, &mut state, CanvasKey::ctrl(egui::Key::Y));
    assert_close(find_location(&tab, "loc-a").x, 50.0);
    assert_close(find_note(&tab, "note-1").x, 80.0);
    assert_close(find_note(&tab, "note-1").y, 50.0);
    assert_eq!(tab.history.undo_len(), 1);
}

#[test]
fn canvas_input_waypoint_drag_updates_waypoints_and_undo_redo() {
    let mut tab = tab();
    let mut state = CanvasState::new();
    let way = path_id("way-1");
    assert!(set_path_shape(&mut tab, &way, PathShape::Flex));
    let stored = find_path(&tab, "way-1").waypoints.clone();
    assert_eq!(stored.len(), 2);
    tab.history.clear();

    // Clicking the visible path line selects the path and exposes its waypoint markers.
    let mid = path_geometry(&tab.project, &tab.project.paths[0])
        .expect("geometry")
        .midpoint();
    canvas_click(
        &mut tab,
        &mut state,
        pos2(mid[0], mid[1]),
        SelectModifiers::NONE,
    );
    assert_eq!(tab.selection, Selection::Path(way.clone()));
    assert!(tab.drag.is_none());

    let a = world(&tab, "pin-a");
    let b = world(&tab, "pin-c");
    let positions = resolved_waypoint_positions(a, b, PathShape::Flex, &stored);
    assert_eq!(positions.len(), 2);
    let origin = positions[0];
    canvas_press(
        &mut tab,
        &mut state,
        pos2(origin[0], origin[1]),
        SelectModifiers::NONE,
    );
    let session = tab.drag.clone().expect("waypoint drag must start");
    assert!(matches!(
        session.kind,
        DragKind::Waypoint { ref path_id, index: 0 } if path_id == &way
    ));
    canvas_drag(
        &mut tab,
        &mut state,
        pos2(origin[0] + 25.0, origin[1] + 15.0),
        SelectModifiers::NONE,
    );
    let expected = PathWaypoint::from_world(a, b, [origin[0] + 25.0, origin[1] + 15.0]);
    let dragged = find_path(&tab, "way-1").waypoints.clone();
    assert_eq!(dragged.len(), 2);
    assert_close(dragged[0].along, expected.along);
    assert_close(dragged[0].across, expected.across);
    assert_close(dragged[1].along, stored[1].along);
    assert_close(dragged[1].across, stored[1].across);
    assert_eq!(tab.history.undo_len(), 0);
    let outcome = canvas_release(
        &mut tab,
        &mut state,
        pos2(origin[0] + 25.0, origin[1] + 15.0),
        SelectModifiers::NONE,
    );
    assert!(outcome.repaint);
    assert!(tab.drag.is_none());
    assert_eq!(tab.history.undo_len(), 1);

    canvas_key_with(&mut tab, &mut state, CanvasKey::ctrl(egui::Key::Z));
    assert_eq!(find_path(&tab, "way-1").waypoints, stored);
    assert_eq!(tab.history.undo_len(), 0);
    canvas_key_with(&mut tab, &mut state, CanvasKey::ctrl_shift(egui::Key::Z));
    let redone = find_path(&tab, "way-1").waypoints.clone();
    assert_close(redone[0].along, expected.along);
    assert_close(redone[0].across, expected.across);
    assert_eq!(tab.history.undo_len(), 1);
}

#[test]
fn context_menu_commands_execute_shared_actions_with_history() {
    let mut tab = tab();
    let mut state = CanvasState::new();
    let viewport = canvas_viewport();
    let way = path_id("way-1");
    let loc_a = loc_id("loc-a");
    let pin_c = pin("pin-c");
    let a = world(&tab, "pin-a");
    let b = world(&tab, "pin-c");
    let flex_defaults = default_waypoints(a, b, PathShape::Flex);

    // Path shape/routing/waypoints/direction commands call app::actions.
    let before = tab.history.undo_len();
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::SetPathShape(way.clone(), PathShape::Flex),
    );
    assert!(outcome.repaint);
    assert_eq!(find_path(&tab, "way-1").shape, PathShape::Flex);
    assert_eq!(find_path(&tab, "way-1").waypoints, flex_defaults);
    assert_eq!(tab.history.undo_len(), before + 1);

    let before = tab.history.undo_len();
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::AddWaypoint(way.clone()),
    );
    assert!(outcome.repaint);
    assert_eq!(find_path(&tab, "way-1").waypoints.len(), 3);
    assert_eq!(tab.history.undo_len(), before + 1);

    let before = tab.history.undo_len();
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::ResetWaypoints(way.clone()),
    );
    assert!(outcome.repaint);
    assert_eq!(find_path(&tab, "way-1").waypoints, flex_defaults);
    assert_eq!(tab.history.undo_len(), before + 1);

    let before = tab.history.undo_len();
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::SetPathRouting(way.clone(), PathRouting::Around),
    );
    assert!(outcome.repaint);
    assert_eq!(find_path(&tab, "way-1").routing, PathRouting::Around);
    assert_eq!(tab.history.undo_len(), before + 1);

    let before = tab.history.undo_len();
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::SwapPathDirection(way.clone()),
    );
    assert!(outcome.repaint);
    assert_eq!(find_path(&tab, "way-1").from, pin("pin-c"));
    assert_eq!(find_path(&tab, "way-1").to, pin("pin-a"));
    assert_eq!(tab.history.undo_len(), before + 1);
    assert!(tab.undo());
    assert_eq!(find_path(&tab, "way-1").from, pin("pin-a"));

    // Note tone and attachment commands.
    let note_1 = note_id("note-1");
    let before = tab.history.undo_len();
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::SetNoteTone(note_1.clone(), NoteTone::Wine),
    );
    assert!(outcome.repaint);
    assert_eq!(find_note(&tab, "note-1").tone, NoteTone::Wine);
    assert_eq!(tab.history.undo_len(), before + 1);

    let before = tab.history.undo_len();
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::AttachNote {
            note_id: note_1.clone(),
            location_id: loc_a.clone(),
        },
    );
    assert!(outcome.repaint);
    let attachment = find_note(&tab, "note-1")
        .attachment
        .clone()
        .expect("note must be attached");
    assert_eq!(attachment.location_id, loc_a);
    assert_close(attachment.u, 0.1);
    assert_close(attachment.v, 0.1);
    assert_eq!(tab.history.undo_len(), before + 1);

    let before = tab.history.undo_len();
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::DetachNote(note_1.clone()),
    );
    assert!(outcome.repaint);
    assert!(find_note(&tab, "note-1").attachment.is_none());
    assert_eq!(tab.history.undo_len(), before + 1);

    // Layer command applies to the current selection.
    tab.selection = Selection::Note(note_1.clone());
    let before = tab.history.undo_len();
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::ZOrder(ZOrderCommand::BringToFront),
    );
    assert!(outcome.repaint);
    assert_eq!(
        layer_order(&tab.project).last(),
        Some(&LayerRef::Note(note_1.clone()))
    );
    assert_eq!(tab.history.undo_len(), before + 1);

    // Group/ungroup commands operate on the selected blocks.
    tab.select_blocks(
        [
            BlockRef::Location(loc_id("loc-b")),
            BlockRef::Note(note_id("note-2")),
        ],
        false,
    );
    let before = tab.history.undo_len();
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::GroupSelection,
    );
    assert!(outcome.repaint);
    assert!(outcome.toast.is_some());
    assert_eq!(tab.project.groups.len(), 1);
    let group = tab.project.groups[0].clone();
    assert_eq!(tab.selection, Selection::Group(group.id.clone()));
    assert_eq!(tab.history.undo_len(), before + 1);
    let before = tab.history.undo_len();
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::Ungroup(group.id.clone()),
    );
    assert!(outcome.repaint);
    assert!(tab.project.groups.is_empty());
    assert_eq!(tab.selection, Selection::None);
    assert_eq!(tab.history.undo_len(), before + 1);

    // Inline commands open the inline editor on the same fields.
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::EditNoteTitle(note_1.clone()),
    );
    assert!(outcome.repaint);
    assert_eq!(
        tab.inline_edit.as_ref().map(|edit| edit.target.clone()),
        Some(InlineTarget::NoteTitle(note_1.clone()))
    );
    let _ = cancel_inline_edit(&mut tab);
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::RenameLocation(loc_a.clone()),
    );
    assert!(outcome.repaint);
    assert_eq!(
        tab.inline_edit.as_ref().map(|edit| edit.target.clone()),
        Some(InlineTarget::LocationTitle(loc_a.clone()))
    );
    let _ = cancel_inline_edit(&mut tab);

    // Tool-switching commands reset transients and select the right object.
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::AddAnchorMode(loc_a.clone()),
    );
    assert!(outcome.repaint);
    assert_eq!(tab.tool, Tool::Point);
    assert_eq!(tab.selection, Selection::Location(loc_a.clone()));
    assert!(outcome.toast.is_some());
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::StartPathFrom(pin("pin-b")),
    );
    assert!(outcome.repaint);
    assert_eq!(tab.tool, Tool::Road);
    assert_eq!(tab.selection, Selection::Anchor(pin("pin-b")));
    assert_eq!(
        state.draft.as_ref().map(|draft| draft.from.clone()),
        Some(pin("pin-b"))
    );

    // Create-note-at opens the inline title editor for the new note.
    let notes_before = tab.project.notes.len();
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::CreateNoteAt {
            world: [900.0, 500.0],
        },
    );
    assert!(outcome.repaint);
    assert_eq!(tab.project.notes.len(), notes_before + 1);
    let new_note = tab.project.notes.last().expect("new note");
    assert_eq!((new_note.x, new_note.y), (900.0, 500.0));
    assert_eq!(
        tab.inline_edit.as_ref().map(|edit| edit.target.clone()),
        Some(InlineTarget::NoteTitle(new_note.id.clone()))
    );
    let _ = cancel_inline_edit(&mut tab);

    // File/view intents.
    let outcome = apply_context_command(&mut tab, &mut state, viewport, ContextCommand::AddImage);
    assert!(outcome.add_image_requested);
    assert!(outcome.repaint);
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::OpenProperties,
    );
    assert!(outcome.reveal_inspector);
    assert!(outcome.repaint);
    let outcome = apply_context_command(&mut tab, &mut state, viewport, ContextCommand::FitAtlas);
    assert!(outcome.repaint);
    assert_ne!(tab.camera, Camera::default());
    let outcome = apply_context_command(&mut tab, &mut state, viewport, ContextCommand::FitAtlas);
    assert!(!outcome.repaint);
    let outcome = apply_context_command(&mut tab, &mut state, viewport, ContextCommand::ZoomReset);
    assert!(outcome.repaint);
    assert_close(tab.camera.zoom, 1.0);
    let outcome = apply_context_command(&mut tab, &mut state, viewport, ContextCommand::ZoomReset);
    assert!(!outcome.repaint);

    // Delete commands go through confirmation or immediate deletion with history.
    let before = tab.history.undo_len();
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::DeletePath(way.clone()),
    );
    assert!(outcome.repaint);
    assert!(outcome.toast.is_some());
    assert!(path_opt(&tab, "way-1").is_none());
    assert_eq!(tab.history.undo_len(), before + 1);
    assert!(tab.undo());
    assert!(path_opt(&tab, "way-1").is_some());

    let before = tab.history.undo_len();
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::DeleteNote(note_id("note-2")),
    );
    assert!(outcome.repaint);
    assert!(outcome.toast.is_some());
    assert!(note_opt(&tab, "note-2").is_none());
    assert_eq!(tab.history.undo_len(), before + 1);
    assert!(tab.undo());
    assert!(note_opt(&tab, "note-2").is_some());

    let before = tab.history.undo_len();
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::DeleteLocation(loc_a.clone()),
    );
    assert!(outcome.repaint);
    assert!(state.pending_delete.is_some());
    assert_eq!(tab.project.locations.len(), 2);
    let outcome = confirm_pending_delete(&mut tab, &mut state);
    assert!(outcome.repaint);
    assert!(location_opt(&tab, "loc-a").is_none());
    assert_eq!(tab.history.undo_len(), before + 1);
    assert!(tab.undo());
    assert!(location_opt(&tab, "loc-a").is_some());

    let before = tab.history.undo_len();
    let outcome = apply_context_command(
        &mut tab,
        &mut state,
        viewport,
        ContextCommand::DeleteAnchor(pin_c.clone()),
    );
    assert!(outcome.repaint);
    assert!(state.pending_delete.is_some());
    assert_eq!(
        state
            .pending_delete
            .as_ref()
            .map(|pending| pending.action.clone()),
        Some(crate::canvas::input::DeleteAction::Anchor(pin_c.clone()))
    );
    let outcome = confirm_pending_delete(&mut tab, &mut state);
    assert!(outcome.repaint);
    assert!(path_opt(&tab, "way-1").is_none());
    assert_eq!(tab.history.undo_len(), before + 1);
    assert!(tab.undo());
    assert!(path_opt(&tab, "way-1").is_some());
}

#[test]
fn canvas_input_context_menu_keyboard_executes_shape_and_tone_commands() {
    let mut tab = tab();
    let mut state = CanvasState::new();
    let way = path_id("way-1");
    let mid = path_geometry(&tab.project, &tab.project.paths[0])
        .expect("geometry")
        .midpoint();

    // Right-click on the visible path line selects the path and opens its menu.
    let outcome = handle_canvas_input(
        &mut tab,
        &mut state,
        canvas_viewport(),
        &CanvasInput::secondary_click(pos2(mid[0], mid[1]), SelectModifiers::NONE),
    );
    assert!(outcome.repaint);
    assert_eq!(tab.selection, Selection::Path(way.clone()));
    let menu = state.context_menu.clone().expect("path menu");
    assert_eq!(menu.highlighted, Some(0));

    // Down, Down reaches «Гибкая»; Enter applies the shape command and closes the menu.
    canvas_key(&mut tab, &mut state, egui::Key::ArrowDown);
    canvas_key(&mut tab, &mut state, egui::Key::ArrowDown);
    let menu = state.context_menu.clone().expect("path menu");
    assert_eq!(
        menu.highlighted_command(),
        Some(&ContextCommand::SetPathShape(way.clone(), PathShape::Flex))
    );
    let outcome = canvas_key(&mut tab, &mut state, egui::Key::Enter);
    assert!(outcome.repaint);
    assert!(state.context_menu.is_none());
    assert_eq!(find_path(&tab, "way-1").shape, PathShape::Flex);
    let a = world(&tab, "pin-a");
    let b = world(&tab, "pin-c");
    assert_eq!(
        find_path(&tab, "way-1").waypoints,
        default_waypoints(a, b, PathShape::Flex)
    );
    assert_eq!(tab.history.undo_len(), 1);

    // Right-click on the free note opens its menu; four downs reach «Печать».
    let outcome = handle_canvas_input(
        &mut tab,
        &mut state,
        canvas_viewport(),
        &CanvasInput::secondary_click(pos2(450.0, 350.0), SelectModifiers::NONE),
    );
    assert!(outcome.repaint);
    assert_eq!(tab.selection, Selection::Note(note_id("note-2")));
    assert!(state.context_menu.is_some());
    for _ in 0..4 {
        canvas_key(&mut tab, &mut state, egui::Key::ArrowDown);
    }
    let menu = state.context_menu.clone().expect("note menu");
    assert_eq!(
        menu.highlighted_command(),
        Some(&ContextCommand::SetNoteTone(
            note_id("note-2"),
            NoteTone::Wine
        ))
    );
    let outcome = canvas_key(&mut tab, &mut state, egui::Key::Enter);
    assert!(outcome.repaint);
    assert!(state.context_menu.is_none());
    assert_eq!(find_note(&tab, "note-2").tone, NoteTone::Wine);
    assert_eq!(tab.history.undo_len(), 2);

    // Undo reverts the tone and then the path shape.
    canvas_key_with(&mut tab, &mut state, CanvasKey::ctrl(egui::Key::Z));
    assert_eq!(find_note(&tab, "note-2").tone, NoteTone::Ink);
    assert_eq!(tab.history.undo_len(), 1);
    canvas_key_with(&mut tab, &mut state, CanvasKey::ctrl(egui::Key::Z));
    assert_eq!(find_path(&tab, "way-1").shape, PathShape::Curved);
    assert_eq!(tab.history.undo_len(), 0);
}

#[test]
fn canvas_input_double_click_opens_inline_editor_and_commit_cancel_update_history() {
    let mut tab = tab();
    let mut state = CanvasState::new();

    // Double-click on the note title starts inline editing of NoteTitle.
    let outcome = handle_canvas_input(
        &mut tab,
        &mut state,
        canvas_viewport(),
        &CanvasInput::double_click(pos2(500.0, 320.0), SelectModifiers::NONE),
    );
    assert!(outcome.repaint);
    assert_eq!(
        tab.inline_edit.as_ref().map(|edit| edit.target.clone()),
        Some(InlineTarget::NoteTitle(note_id("note-2")))
    );
    assert!(update_inline_edit(&mut tab, "Новый заголовок"));
    assert_eq!(find_note(&tab, "note-2").title, "Новый заголовок");
    let outcome = apply_inline_key(&mut tab, egui::Key::Enter, false, false);
    assert!(outcome.committed);
    assert!(tab.inline_edit.is_none());
    assert_eq!(tab.history.undo_len(), 1);

    // Undo/redo through canvas input reverts and reapplies the committed title.
    canvas_key_with(&mut tab, &mut state, CanvasKey::ctrl(egui::Key::Z));
    assert_eq!(find_note(&tab, "note-2").title, "Свободная заметка");
    assert_eq!(tab.history.undo_len(), 0);
    canvas_key_with(&mut tab, &mut state, CanvasKey::ctrl(egui::Key::Y));
    assert_eq!(find_note(&tab, "note-2").title, "Новый заголовок");
    assert_eq!(tab.history.undo_len(), 1);

    // Double-click on the location plaque edits the title; Esc cancels the edit.
    let outcome = handle_canvas_input(
        &mut tab,
        &mut state,
        canvas_viewport(),
        &CanvasInput::double_click(pos2(100.0, 220.0), SelectModifiers::NONE),
    );
    assert!(outcome.repaint);
    assert_eq!(
        tab.inline_edit.as_ref().map(|edit| edit.target.clone()),
        Some(InlineTarget::LocationTitle(loc_id("loc-a")))
    );
    assert!(update_inline_edit(&mut tab, "Черновик имени"));
    assert_eq!(find_location(&tab, "loc-a").title, "Черновик имени");
    let outcome = apply_inline_key(&mut tab, egui::Key::Escape, false, false);
    assert!(outcome.cancelled);
    assert!(tab.inline_edit.is_none());
    assert_eq!(find_location(&tab, "loc-a").title, "Старый перевал");
    assert_eq!(tab.history.undo_len(), 1);

    // Canvas input is frozen while the inline editor is active.
    handle_canvas_input(
        &mut tab,
        &mut state,
        canvas_viewport(),
        &CanvasInput::double_click(pos2(500.0, 320.0), SelectModifiers::NONE),
    );
    assert!(tab.inline_edit.is_some());
    let outcome = canvas_key(&mut tab, &mut state, egui::Key::Escape);
    assert_eq!(outcome, crate::canvas::input::InputOutcome::default());
    assert!(tab.inline_edit.is_some());
    let _ = cancel_inline_edit(&mut tab);
}

// ======================================================================
// Task 11 (QA): оконная оболочка, вкладки, сохранение, импорт и воркеры.
// ======================================================================

mod task11_app_tests {
    use std::io::Cursor;
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use egui::{Context, Event, Key, Modifiers, Pos2, RawInput, Rect, Vec2, pos2, vec2};
    use image::{DynamicImage, ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};

    use crate::app::{
        AppUiState, AtlasTab, ConfirmAction, EncodingProgress, GlobalShortcuts, GridMapApp,
        InlineTarget, SaveState, Selection, TabId, TabSet, Toast, ToastKind, Tool,
        begin_inline_edit, commit_inline_edit, encoding_status_for, path_identity,
        paths_refer_to_same_file, read_image_file_bounded, request_inspector_delete,
        set_location_title, set_project_title, take_global_shortcuts, update_inline_edit,
    };
    use crate::assets::{
        AssetStatus, AssetStore, DecodeError, asset_id_for_bytes, content_hash, encode_avif_rgba,
        encode_data_url, insert_image_from_bytes, register_pending_image_from_bytes,
        sniff_image_media_type,
    };
    use crate::canvas::{
        CanvasState, DeleteAction, InputOutcome, ZOOM_BUTTON_FACTOR, cancel_pending_delete,
        confirm_pending_delete, show_delete_confirmation,
    };
    use crate::demo::{
        DEMO_OBSERVATORY_ID, DEMO_PASS_ID, DEMO_RUMOR_NOTE_ID, DEMO_SALT_ROAD_ID, DEMO_TITLE,
        demo_tab,
    };
    use crate::geometry::{Camera, MAX_ZOOM, MIN_ZOOM};
    use crate::model::{
        Anchor, AnchorId, AssetId, Location, LocationId, MAX_IMAGE_BYTES, MAX_LOCATIONS, PathId,
        Project, Viewport,
    };
    use crate::persistence::{read_project_file, write_project_file};
    use crate::routes::{RouteGraph, alternative_routes};
    use crate::ui::{
        ChromeAction, ConfirmChoice, ErrorDialog, InspectorDeleteRequest, RouteTab,
        SaveDialogAction, SaveDialogError, SaveDialogState, SaveMode, SaveTarget,
        check_target_not_open_elsewhere, plan_save, plan_save_for_tabs, show_save_dialog,
        status_text, window_chrome, window_title,
    };

    fn task11_assert_close(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() <= 1.0e-3,
            "expected {expected}, got {actual}"
        );
    }

    fn task11_location<'a>(tab: &'a AtlasTab, id: &str) -> &'a Location {
        tab.project
            .locations
            .iter()
            .find(|location| location.id.as_str() == id)
            .expect("location must exist")
    }

    fn task11_png_bytes() -> Vec<u8> {
        let image = RgbaImage::from_pixel(4, 4, Rgba([210, 120, 60, 255]));
        let mut cursor = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(image)
            .write_to(&mut cursor, ImageFormat::Png)
            .expect("PNG encoding must succeed");
        cursor.into_inner()
    }

    fn task11_png_project(title: &str) -> (Project, AssetStore) {
        let bytes = task11_png_bytes();
        let data_url = encode_data_url("image/png", &bytes);
        let mut assets = AssetStore::default();
        let image = insert_image_from_bytes(&mut assets, &data_url, &bytes)
            .expect("PNG must decode into the asset store");
        let project = Project {
            title: title.to_owned(),
            locations: vec![Location {
                id: LocationId::from("loc-task11"),
                title: "Локация Task 11".to_owned(),
                description: "Проверка открытия файла.".to_owned(),
                image,
                x: 10.0,
                y: 20.0,
                width: 300.0,
                aspect: 1.0,
                anchors: vec![Anchor {
                    id: AnchorId::from("pin-task11"),
                    name: "Вход".to_owned(),
                    u: 0.5,
                    v: 0.5,
                }],
                z_index: 0,
                group_id: None,
            }],
            paths: Vec::new(),
            notes: Vec::new(),
            groups: Vec::new(),
        };
        (project, assets)
    }

    fn task11_write_project(dir: &Path, name: &str, title: &str) -> PathBuf {
        let (project, assets) = task11_png_project(title);
        let path = dir.join(name);
        let viewport = Viewport {
            x: 111.0,
            y: 222.0,
            zoom: 1.25,
        };
        write_project_file(&path, &project, &assets, Some(viewport))
            .expect("project file must be written");
        path
    }

    // ------------------------------------------------------------------
    // new_headless / Default
    // ------------------------------------------------------------------

    #[test]
    fn task11_new_headless_and_default_expose_demo_state() {
        let app = GridMapApp::new_headless();
        assert_eq!(app.tabs.len(), 1);
        assert!(app.app_icon.is_none(), "headless app has no icon texture");
        let active = app.tabs.active().expect("demo tab must be active");
        assert_eq!(active.project.title, DEMO_TITLE);
        assert_eq!(active.display_title(), DEMO_TITLE);
        assert_eq!(active.project.locations.len(), 3);
        assert_eq!(active.project.paths.len(), 3);
        assert_eq!(active.project.notes.len(), 2);
        assert_eq!(active.project.groups.len(), 1);
        assert!(app.ui.inspector_open);
        assert!(!app.ui.route_calculator_open);
        assert!(!app.ui.shortcuts_open);
        assert!(!app.ui.about_open);
        assert!(!app.ui.maximized);
        assert_eq!(app.ui.encoding, None);
        assert!(app.route_dialog.is_none());
        assert!(app.confirm.is_none());
        assert!(app.error.is_none());
        assert!(!app.save_dialog.open);
        assert_eq!(app.save_dialog.tab_id, None);
        assert!(app.toasts.is_empty());
        assert!(!app.exit_requested);
        assert!(app.pending_after_save.is_none());
        assert!(app.recent_folders.is_empty());
        assert!(app.encoding.is_empty());
        assert_eq!(
            window_title(&app.tabs),
            format!("{DEMO_TITLE} — GridMapHelper")
        );

        let default_app = GridMapApp::default();
        assert_eq!(default_app.tabs.len(), 1);
        assert_eq!(
            default_app
                .tabs
                .active()
                .map(|tab| tab.project.title.as_str()),
            Some(DEMO_TITLE)
        );
        assert!(default_app.ui.inspector_open);
        assert!(default_app.save_dialog.tab_id.is_none());
    }

    // ------------------------------------------------------------------
    // apply_chrome_action
    // ------------------------------------------------------------------

    #[test]
    fn task11_chrome_new_project_adds_empty_active_tab_and_activate_switches_back() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless();
        let demo_id = app.tabs.active_id().expect("demo tab");
        app.apply_chrome_action(&ctx, ChromeAction::NewProject);
        assert_eq!(app.tabs.len(), 2);
        let new_id = app.tabs.active_id().expect("new tab must be active");
        assert_ne!(new_id, demo_id);
        let new_tab = app.tabs.get(new_id).expect("new tab");
        assert_eq!(new_tab.project.title, "Новый атлас");
        assert!(new_tab.project.locations.is_empty());
        assert!(new_tab.project.paths.is_empty());
        assert!(new_tab.project.notes.is_empty());
        assert!(new_tab.project.groups.is_empty());
        assert!(new_tab.assets.is_empty());
        assert_eq!(new_tab.current_path, None);
        assert!(app.ui.inspector_open);
        assert!(app.toasts.is_empty());

        app.apply_chrome_action(&ctx, ChromeAction::ActivateTab(demo_id));
        assert_eq!(app.tabs.active_id(), Some(demo_id));
        assert_eq!(
            app.tabs.active().expect("demo tab").project.title,
            DEMO_TITLE
        );
        app.apply_chrome_action(&ctx, ChromeAction::ActivateTab(TabId::new(9999)));
        assert_eq!(app.tabs.active_id(), Some(demo_id));

        // Closing a clean tab removes it immediately and keeps the other tab active.
        app.apply_chrome_action(&ctx, ChromeAction::CloseTab(new_id));
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.tabs.active_id(), Some(demo_id));
        assert!(app.confirm.is_none());
        assert_eq!(
            app.toasts
                .last()
                .map(|toast| (toast.kind, toast.message.as_str())),
            Some((ToastKind::Info, "Вкладка закрыта"))
        );

        // Unknown ids are ignored.
        let toast_count = app.toasts.len();
        app.apply_chrome_action(&ctx, ChromeAction::CloseTab(TabId::new(9999)));
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.toasts.len(), toast_count);

        // Closing the last clean tab leaves an empty replacement tab.
        app.apply_chrome_action(&ctx, ChromeAction::CloseTab(demo_id));
        assert_eq!(app.tabs.len(), 1);
        let replacement = app.tabs.active().expect("replacement tab");
        assert_ne!(replacement.tab_id, demo_id);
        assert_eq!(replacement.project.title, "Новый атлас");
        assert!(replacement.project.locations.is_empty());
        assert!(app.confirm.is_none());
        assert!(!app.exit_requested);
    }

    #[test]
    fn task11_chrome_toggle_inspector_and_route_calculator_flags_and_highlight() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless();
        let demo_id = app.tabs.active_id().expect("demo tab");
        assert!(app.ui.inspector_open);
        app.apply_chrome_action(&ctx, ChromeAction::ToggleInspector);
        assert!(!app.ui.inspector_open);
        app.apply_chrome_action(&ctx, ChromeAction::ToggleInspector);
        assert!(app.ui.inspector_open);

        let road = PathId::from(DEMO_SALT_ROAD_ID);
        app.tabs
            .active_mut()
            .expect("demo tab")
            .set_route_highlight([road.clone()]);
        assert!(
            app.tabs
                .active()
                .expect("demo tab")
                .route_highlight
                .as_ref()
                .is_some_and(|highlight| highlight.contains(&road))
        );
        assert!(app.route_dialog.is_none());
        app.apply_chrome_action(&ctx, ChromeAction::ToggleRouteCalculator);
        assert!(app.ui.route_calculator_open);
        assert!(app.route_dialog.is_some());
        assert!(
            app.tabs
                .active()
                .expect("demo tab")
                .route_highlight
                .is_some()
        );
        app.apply_chrome_action(&ctx, ChromeAction::ToggleRouteCalculator);
        assert!(!app.ui.route_calculator_open);
        assert!(app.route_dialog.is_none());
        assert!(
            app.tabs
                .active()
                .expect("demo tab")
                .route_highlight
                .is_none(),
            "closing the calculator clears the highlight"
        );

        // A new project keeps the calculator open and moves the demo session to the
        // inactive-tab map while the new tab gets a fresh session.
        app.apply_chrome_action(&ctx, ChromeAction::ToggleRouteCalculator);
        assert!(app.route_dialog.is_some());
        app.canvas.space_down = true;
        app.apply_chrome_action(&ctx, ChromeAction::NewProject);
        let new_id = app.tabs.active_id().expect("new tab");
        assert!(app.ui.route_calculator_open);
        assert!(app.route_dialog.is_some());
        assert!(app.route_dialogs.contains_key(&demo_id));
        assert!(!app.route_dialogs.contains_key(&new_id));
        assert!(!app.canvas.space_down);
        assert_eq!(app.tabs.len(), 2);
        assert_ne!(new_id, demo_id);
        app.apply_chrome_action(&ctx, ChromeAction::ToggleRouteCalculator);
        assert!(!app.ui.route_calculator_open);
        assert!(app.route_dialog.is_none());
        assert!(app.route_dialogs.is_empty());
    }

    #[test]
    fn task11_chrome_zoom_actions_update_active_camera_and_empty_tabset_is_safe() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless();
        let demo_id = app.tabs.active_id().expect("demo tab");
        app.last_viewport = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0));
        let initial = app.tabs.get(demo_id).expect("demo tab").camera;
        assert!(initial.zoom.is_finite() && initial.zoom > 0.0);

        app.apply_chrome_action(&ctx, ChromeAction::ZoomIn);
        let zoomed_in = app.tabs.get(demo_id).expect("demo tab").camera;
        assert!(zoomed_in.zoom > initial.zoom);
        task11_assert_close(
            zoomed_in.zoom,
            (initial.zoom * ZOOM_BUTTON_FACTOR).min(MAX_ZOOM),
        );
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").history.undo_len(),
            0,
            "zoom is not a project edit"
        );

        app.apply_chrome_action(&ctx, ChromeAction::ZoomOut);
        let zoomed_out = app.tabs.get(demo_id).expect("demo tab").camera;
        task11_assert_close(zoomed_out.zoom, initial.zoom);
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").project.title,
            DEMO_TITLE
        );

        for _ in 0..40 {
            app.apply_chrome_action(&ctx, ChromeAction::ZoomIn);
        }
        task11_assert_close(
            app.tabs.get(demo_id).expect("demo tab").camera.zoom,
            MAX_ZOOM,
        );
        for _ in 0..80 {
            app.apply_chrome_action(&ctx, ChromeAction::ZoomOut);
        }
        task11_assert_close(
            app.tabs.get(demo_id).expect("demo tab").camera.zoom,
            MIN_ZOOM,
        );

        // Fit is deterministic and idempotent; it differs from a forced extreme camera.
        app.tabs.get_mut(demo_id).expect("demo tab").camera = Camera {
            x: 0.0,
            y: 0.0,
            zoom: MAX_ZOOM,
        };
        app.apply_chrome_action(&ctx, ChromeAction::Fit);
        let fitted = app.tabs.get(demo_id).expect("demo tab").camera;
        assert_ne!(
            fitted,
            Camera {
                x: 0.0,
                y: 0.0,
                zoom: MAX_ZOOM,
            }
        );
        assert!((MIN_ZOOM..=MAX_ZOOM).contains(&fitted.zoom));
        app.apply_chrome_action(&ctx, ChromeAction::Fit);
        assert_eq!(app.tabs.get(demo_id).expect("demo tab").camera, fitted);

        // Actions with an empty tab set must not panic or create tabs.
        assert!(app.tabs.force_close_tab(demo_id));
        assert!(app.tabs.is_empty());
        for action in [
            ChromeAction::Undo,
            ChromeAction::Redo,
            ChromeAction::ZoomIn,
            ChromeAction::ZoomOut,
            ChromeAction::Fit,
            ChromeAction::ToggleInspector,
            ChromeAction::ToggleRouteCalculator,
            ChromeAction::ActivateTab(TabId::new(42)),
            ChromeAction::CloseTab(TabId::new(42)),
            ChromeAction::RevealCurrentFile,
            ChromeAction::CopyPath,
        ] {
            app.apply_chrome_action(&ctx, action);
        }
        assert!(app.tabs.is_empty());
        assert!(app.save_dialog.tab_id.is_none());
        assert!(app.ui.route_calculator_open);
        assert!(app.route_dialog.is_some());
        app.apply_chrome_action(&ctx, ChromeAction::ToggleRouteCalculator);
        assert!(!app.ui.route_calculator_open);
        assert!(app.route_dialog.is_none());
        app.apply_chrome_action(&ctx, ChromeAction::ToggleInspector);
        assert!(app.ui.inspector_open);
    }

    #[test]
    fn task11_chrome_undo_redo_restore_renames_reset_canvas_and_are_noops_on_empty_history() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless();
        let demo_id = app.tabs.active_id().expect("demo tab");
        let original_project = app.tabs.get(demo_id).expect("demo tab").project.clone();
        app.undo_active();
        app.redo_active();
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").project,
            original_project
        );
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").history.undo_len(),
            0
        );

        app.canvas.space_down = true;
        app.undo_active();
        assert!(
            app.canvas.space_down,
            "a no-op undo must not reset canvas interaction state"
        );
        app.apply_chrome_action(&ctx, ChromeAction::Redo);
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").project,
            original_project
        );

        let pass_id = LocationId::from(DEMO_PASS_ID);
        {
            let tab = app.tabs.get_mut(demo_id).expect("demo tab");
            assert!(set_location_title(tab, &pass_id, "Переименованный перевал"));
        }
        assert_eq!(
            task11_location(app.tabs.get(demo_id).expect("demo tab"), DEMO_PASS_ID).title,
            "Переименованный перевал"
        );
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").history.undo_len(),
            1
        );

        app.apply_chrome_action(&ctx, ChromeAction::Undo);
        assert_eq!(
            task11_location(app.tabs.get(demo_id).expect("demo tab"), DEMO_PASS_ID).title,
            "Старый перевал"
        );
        assert!(
            !app.canvas.space_down,
            "a successful undo resets canvas interaction state"
        );
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").history.redo_len(),
            1
        );
        app.undo_active();
        assert_eq!(
            task11_location(app.tabs.get(demo_id).expect("demo tab"), DEMO_PASS_ID).title,
            "Старый перевал"
        );
        app.apply_chrome_action(&ctx, ChromeAction::Redo);
        assert_eq!(
            task11_location(app.tabs.get(demo_id).expect("demo tab"), DEMO_PASS_ID).title,
            "Переименованный перевал"
        );
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").history.undo_len(),
            1
        );

        {
            let tab = app.tabs.get_mut(demo_id).expect("demo tab");
            assert!(set_project_title(tab, "Новое имя"));
        }
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").project.title,
            "Новое имя"
        );
        app.undo_active();
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").project.title,
            DEMO_TITLE
        );
        app.redo_active();
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").project.title,
            "Новое имя"
        );
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").history.undo_len(),
            2
        );
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").history.redo_len(),
            0
        );
    }

    #[test]
    fn task11_chrome_minimize_maximize_and_help_flags() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless();
        app.apply_chrome_action(&ctx, ChromeAction::Minimize);
        assert!(!app.ui.maximized);
        assert!(!app.exit_requested);
        app.apply_chrome_action(&ctx, ChromeAction::ToggleMaximize);
        assert!(app.ui.maximized);
        app.apply_chrome_action(&ctx, ChromeAction::ToggleMaximize);
        assert!(!app.ui.maximized);
        assert!(!app.ui.shortcuts_open);
        assert!(!app.ui.about_open);
        app.apply_chrome_action(&ctx, ChromeAction::Shortcuts);
        assert!(app.ui.shortcuts_open);
        assert!(!app.ui.about_open);
        app.apply_chrome_action(&ctx, ChromeAction::About);
        assert!(app.ui.about_open);
        app.apply_chrome_action(&ctx, ChromeAction::None);
        assert!(app.ui.shortcuts_open);
        assert!(app.ui.about_open);
        assert_eq!(app.tabs.len(), 1);
        assert!(app.error.is_none());
    }

    #[test]
    fn task11_chrome_repository_actions_report_missing_file_or_copy_path() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = GridMapApp::new_headless();
        let demo_id = app.tabs.active_id().expect("demo tab");

        app.apply_chrome_action(&ctx, ChromeAction::RevealCurrentFile);
        assert_eq!(
            app.toasts
                .last()
                .map(|toast| (toast.kind, toast.message.as_str())),
            Some((ToastKind::Alert, "Атлас ещё не сохранён в файл"))
        );
        assert!(app.error.is_none());

        app.toasts.clear();
        app.apply_chrome_action(&ctx, ChromeAction::CopyPath);
        assert_eq!(
            app.toasts
                .last()
                .map(|toast| (toast.kind, toast.message.as_str())),
            Some((ToastKind::Alert, "Атлас ещё не сохранён в файл"))
        );
        assert!(app.error.is_none());

        app.toasts.clear();
        let saved_path = dir.path().join("atlas.gridmap");
        app.tabs.get_mut(demo_id).expect("demo tab").current_path = Some(saved_path.clone());
        app.apply_chrome_action(&ctx, ChromeAction::CopyPath);
        assert_eq!(
            app.toasts
                .last()
                .map(|toast| (toast.kind, toast.message.as_str())),
            Some((ToastKind::Success, "Путь к файлу скопирован"))
        );
        assert!(app.error.is_none());

        // A missing current file only reports a toast; existing files are not opened here.
        app.toasts.clear();
        let missing_path = dir.path().join("missing.gridmap");
        app.tabs.get_mut(demo_id).expect("demo tab").current_path = Some(missing_path);
        app.apply_chrome_action(&ctx, ChromeAction::RevealCurrentFile);
        assert_eq!(
            app.toasts
                .last()
                .map(|toast| (toast.kind, toast.message.as_str())),
            Some((ToastKind::Alert, "Файл атласа не найден на диске"))
        );
        assert!(app.error.is_none());
        assert_eq!(
            app.tabs
                .get(demo_id)
                .expect("demo tab")
                .current_path
                .as_ref(),
            Some(&dir.path().join("missing.gridmap"))
        );

        assert!(app.error.is_none());
    }

    // ------------------------------------------------------------------
    // Закрытие вкладок
    // ------------------------------------------------------------------

    #[test]
    fn task11_close_dirty_tab_confirm_cancel_and_confirm_without_save() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless();
        let demo_id = app.tabs.active_id().expect("demo tab");
        assert!(set_project_title(
            app.tabs.get_mut(demo_id).expect("demo tab"),
            "Грязный атлас"
        ));
        app.request_close_tab(&ctx, demo_id);
        let dialog = app
            .confirm
            .clone()
            .expect("dirty tab must request confirmation");
        assert_eq!(dialog.action, ConfirmAction::CloseTab(demo_id));
        assert_eq!(dialog.title, "Закрыть вкладку «Грязный атлас»?");
        assert!(dialog.message.contains("Грязный атлас"));
        assert!(dialog.message.contains("несохранённые изменения"));
        assert_eq!(dialog.save_label.as_deref(), Some("Сохранить…"));
        assert_eq!(dialog.confirm_label, "Закрыть без сохранения");
        assert_eq!(dialog.cancel_label, "Отмена");
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").project.title,
            "Грязный атлас"
        );
        assert!(app.toasts.is_empty());
        assert!(!app.exit_requested);

        app.resolve_confirm(&ctx, ConfirmChoice::Cancel);
        assert!(app.confirm.is_none());
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.tabs.active_id(), Some(demo_id));
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").project.title,
            "Грязный атлас"
        );
        assert!(app.tabs.get(demo_id).expect("demo tab").dirty());
        assert!(app.toasts.is_empty());

        // Resolving without a dialog is a no-op.
        app.resolve_confirm(&ctx, ConfirmChoice::Cancel);
        app.request_close_tab(&ctx, demo_id);
        assert!(app.confirm.is_some());
        app.resolve_confirm(&ctx, ConfirmChoice::Confirm);
        assert!(app.confirm.is_none());
        assert_eq!(app.tabs.len(), 1);
        let replacement = app.tabs.active().expect("replacement tab");
        assert_ne!(replacement.tab_id, demo_id);
        assert_eq!(replacement.project.title, "Новый атлас");
        assert!(!app.exit_requested);
        assert_eq!(
            app.toasts
                .last()
                .map(|toast| (toast.kind, toast.message.as_str())),
            Some((ToastKind::Info, "Вкладка закрыта"))
        );
    }

    #[test]
    fn task11_close_dirty_tab_save_retries_after_error_and_closes_after_success() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = GridMapApp::new_headless();
        let demo_id = app.tabs.active_id().expect("demo tab");
        assert!(set_project_title(
            app.tabs.get_mut(demo_id).expect("demo tab"),
            "Закрываемый атлас"
        ));
        app.request_close_tab(&ctx, demo_id);
        let dialog = app.confirm.clone().expect("dirty tab must ask");
        assert_eq!(dialog.action, ConfirmAction::CloseTab(demo_id));
        assert_eq!(dialog.save_label.as_deref(), Some("Сохранить…"));
        assert_eq!(app.tabs.len(), 1);
        assert!(app.tabs.get(demo_id).expect("demo tab").dirty());

        app.resolve_confirm(&ctx, ConfirmChoice::Save);
        assert!(app.confirm.is_none());
        assert!(app.save_dialog.open);
        assert_eq!(app.save_dialog.tab_id, Some(demo_id));
        assert_eq!(app.save_dialog.title, "Закрываемый атлас");
        assert_eq!(app.save_dialog.mode, SaveMode::NewFile);
        assert_eq!(
            app.pending_after_save,
            Some(ConfirmAction::CloseTab(demo_id))
        );
        assert!(app.tabs.get(demo_id).is_some());
        assert!(!app.exit_requested);

        let bad_target = SaveTarget {
            path: dir.path().join("missing").join("closed.gridmap"),
            mode: SaveMode::NewFile,
            name: "closed.gridmap".to_owned(),
        };
        app.handle_save_action(
            &ctx,
            SaveDialogAction::Save {
                tab_id: demo_id,
                target: bad_target,
                title: "Закрываемый атлас".to_owned(),
            },
        );
        assert!(app.save_dialog.open);
        assert!(
            app.save_dialog
                .error
                .as_deref()
                .is_some_and(|message| message.starts_with("Не удалось сохранить атлас:"))
        );
        assert!(!app.save_dialog.overwrite_pending);
        assert_eq!(app.save_dialog.tab_id, Some(demo_id));
        assert!(
            app.tabs.get(demo_id).is_some(),
            "failed save must not close the tab"
        );
        assert!(app.tabs.get(demo_id).expect("demo tab").dirty());
        assert_eq!(app.tabs.get(demo_id).expect("demo tab").current_path, None);
        assert_eq!(
            app.pending_after_save,
            Some(ConfirmAction::CloseTab(demo_id))
        );
        assert!(app.toasts.is_empty());
        assert!(app.error.is_none());

        let good_target = SaveTarget {
            path: dir.path().join("closed.gridmap"),
            mode: SaveMode::NewFile,
            name: "closed.gridmap".to_owned(),
        };
        let saved_path = good_target.path.clone();
        app.handle_save_action(
            &ctx,
            SaveDialogAction::Save {
                tab_id: demo_id,
                target: good_target,
                title: "Закрываемый атлас".to_owned(),
            },
        );
        assert!(!app.save_dialog.open);
        assert_eq!(app.save_dialog.error, None);
        assert!(app.pending_after_save.is_none());
        assert!(app.tabs.get(demo_id).is_none());
        assert_eq!(app.tabs.len(), 1);
        let replacement = app.tabs.active().expect("replacement tab");
        assert_ne!(replacement.tab_id, demo_id);
        assert_eq!(replacement.project.title, "Новый атлас");
        assert!(replacement.project.locations.is_empty());
        assert!(!app.exit_requested);
        assert!(saved_path.is_file());
        let loaded = read_project_file(&saved_path).expect("saved atlas must load");
        assert_eq!(loaded.project.title, "Закрываемый атлас");
        assert_eq!(loaded.project.locations.len(), 3);
        assert!(app.recent_folders.contains(&dir.path().to_path_buf()));
        let messages: Vec<&str> = app
            .toasts
            .iter()
            .map(|toast| toast.message.as_str())
            .collect();
        assert!(messages.contains(&"Атлас сохранён: closed.gridmap"));
        assert!(messages.contains(&"Вкладка закрыта"));
    }

    #[test]
    fn task11_close_dirty_background_tab_with_save_activates_it_first() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = GridMapApp::new_headless();
        let demo_id = app.tabs.active_id().expect("demo tab");
        app.new_tab();
        let dirty_id = app.tabs.active_id().expect("second tab");
        assert_ne!(dirty_id, demo_id);
        assert!(set_project_title(
            app.tabs.get_mut(dirty_id).expect("second tab"),
            "Фоновая вкладка"
        ));
        assert!(app.tabs.activate(demo_id));
        app.request_close_tab(&ctx, dirty_id);
        let dialog = app.confirm.clone().expect("dirty background tab must ask");
        assert_eq!(dialog.action, ConfirmAction::CloseTab(dirty_id));
        assert!(dialog.title.contains("Фоновая вкладка"));
        app.resolve_confirm(&ctx, ConfirmChoice::Save);
        assert!(app.confirm.is_none());
        assert_eq!(
            app.tabs.active_id(),
            Some(dirty_id),
            "saving a background tab activates it"
        );
        assert!(app.save_dialog.open);
        assert_eq!(app.save_dialog.tab_id, Some(dirty_id));
        assert_eq!(app.save_dialog.title, "Фоновая вкладка");
        assert_eq!(
            app.pending_after_save,
            Some(ConfirmAction::CloseTab(dirty_id))
        );

        let target = SaveTarget {
            path: dir.path().join("background.gridmap"),
            mode: SaveMode::NewFile,
            name: "background.gridmap".to_owned(),
        };
        let saved_path = target.path.clone();
        app.handle_save_action(
            &ctx,
            SaveDialogAction::Save {
                tab_id: dirty_id,
                target,
                title: "Фоновая вкладка".to_owned(),
            },
        );
        assert!(saved_path.is_file());
        assert!(app.tabs.get(dirty_id).is_none());
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.tabs.active_id(), Some(demo_id));
        assert_eq!(
            app.tabs.active().expect("demo tab").project.title,
            DEMO_TITLE
        );
        assert!(!app.save_dialog.open);
        assert!(app.pending_after_save.is_none());
        assert!(!app.exit_requested);
    }

    // ------------------------------------------------------------------
    // Выход из приложения
    // ------------------------------------------------------------------

    #[test]
    fn task11_request_exit_without_dirty_tabs_marks_exit_and_clears_state() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless();
        let demo_id = app.tabs.active_id().expect("demo tab");
        app.open_save_dialog();
        assert!(app.save_dialog.open);
        app.encoding.insert(
            demo_id,
            EncodingProgress {
                completed: 1,
                total: 2,
            },
        );
        app.request_exit(&ctx);
        assert!(app.exit_requested);
        assert!(app.confirm.is_none());
        assert!(app.encoding.is_empty());
        assert!(!app.save_dialog.open);
        assert_eq!(app.tabs.len(), 1);
        app.request_exit(&ctx);
        assert!(app.exit_requested);
        assert!(app.confirm.is_none());
        assert_eq!(app.tabs.len(), 1);
        assert!(app.error.is_none());
    }

    #[test]
    fn task11_request_exit_lists_dirty_tabs_active_first_and_cancel_keeps_state() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless();
        let demo_id = app.tabs.active_id().expect("demo tab");
        assert!(set_project_title(
            app.tabs.get_mut(demo_id).expect("demo tab"),
            "Первый"
        ));
        app.new_tab();
        let second_id = app.tabs.active_id().expect("second tab");
        assert_ne!(second_id, demo_id);
        assert!(set_project_title(
            app.tabs.get_mut(second_id).expect("second tab"),
            "Второй"
        ));

        app.request_exit(&ctx);
        let dialog = app
            .confirm
            .clone()
            .expect("dirty tabs must request confirmation");
        assert_eq!(
            dialog.action,
            ConfirmAction::CloseWindow {
                dirty_titles: vec!["Второй".to_owned(), "Первый".to_owned()],
            }
        );
        assert_eq!(dialog.title, "Закрыть окно с несохранёнными изменениями?");
        assert_eq!(dialog.save_label.as_deref(), Some("Сохранить активную…"));
        assert_eq!(dialog.confirm_label, "Закрыть без сохранения");
        assert_eq!(dialog.cancel_label, "Отмена");
        let second_pos = dialog
            .message
            .find("Второй")
            .expect("message must list the active tab");
        let first_pos = dialog
            .message
            .find("Первый")
            .expect("message must list the other dirty tab");
        assert!(
            second_pos < first_pos,
            "active dirty tab must be listed first"
        );
        assert!(!app.exit_requested);
        assert_eq!(app.tabs.len(), 2);

        app.resolve_confirm(&ctx, ConfirmChoice::Cancel);
        assert!(app.confirm.is_none());
        assert!(!app.exit_requested);
        assert_eq!(app.tabs.len(), 2);
        assert_eq!(app.tabs.active_id(), Some(second_id));

        // Activating another dirty tab changes the order in the dialog.
        assert!(app.tabs.activate(demo_id));
        app.request_exit(&ctx);
        let dialog = app.confirm.clone().expect("dirty tabs must ask again");
        assert_eq!(
            dialog.action,
            ConfirmAction::CloseWindow {
                dirty_titles: vec!["Первый".to_owned(), "Второй".to_owned()],
            }
        );
        assert!(!app.exit_requested);
    }

    #[test]
    fn task11_request_exit_confirm_closes_without_saving_and_blocks_reentry() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless();
        let demo_id = app.tabs.active_id().expect("demo tab");
        assert!(set_project_title(
            app.tabs.get_mut(demo_id).expect("demo tab"),
            "Несохранённый"
        ));
        app.request_exit(&ctx);
        let dialog = app.confirm.clone().expect("dirty tab must ask");
        assert_eq!(
            dialog.action,
            ConfirmAction::CloseWindow {
                dirty_titles: vec!["Несохранённый".to_owned()],
            }
        );
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").saved_snapshot,
            None
        );
        app.resolve_confirm(&ctx, ConfirmChoice::Confirm);
        assert!(app.confirm.is_none());
        assert!(app.exit_requested);
        assert_eq!(app.tabs.len(), 1);
        assert!(app.tabs.get(demo_id).expect("demo tab").dirty());
        // A second exit request while exiting is a no-op.
        app.request_exit(&ctx);
        assert!(app.exit_requested);
        assert!(app.confirm.is_none());
    }

    #[test]
    fn task11_request_exit_save_active_then_exit_after_success_and_error_keeps_dialog() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = GridMapApp::new_headless();
        let demo_id = app.tabs.active_id().expect("demo tab");
        assert!(set_project_title(
            app.tabs.get_mut(demo_id).expect("demo tab"),
            "Перед выходом"
        ));
        app.request_exit(&ctx);
        assert!(app.confirm.is_some());
        app.resolve_confirm(&ctx, ConfirmChoice::Save);
        assert!(app.confirm.is_none());
        assert!(app.save_dialog.open);
        assert_eq!(app.save_dialog.tab_id, Some(demo_id));
        assert_eq!(app.save_dialog.title, "Перед выходом");
        assert_eq!(app.save_dialog.mode, SaveMode::NewFile);
        assert_eq!(app.tabs.active_id(), Some(demo_id));
        assert_eq!(
            app.pending_after_save,
            Some(ConfirmAction::CloseWindow {
                dirty_titles: vec!["Перед выходом".to_owned()],
            })
        );
        assert!(!app.exit_requested);

        let bad_target = SaveTarget {
            path: dir.path().join("no-such").join("before-exit.gridmap"),
            mode: SaveMode::NewFile,
            name: "before-exit.gridmap".to_owned(),
        };
        app.handle_save_action(
            &ctx,
            SaveDialogAction::Save {
                tab_id: demo_id,
                target: bad_target,
                title: "Перед выходом".to_owned(),
            },
        );
        assert!(!app.exit_requested);
        assert!(app.save_dialog.open);
        assert!(app.save_dialog.error.is_some());
        assert!(app.pending_after_save.is_some());
        assert!(app.tabs.get(demo_id).expect("demo tab").dirty());

        let good_target = SaveTarget {
            path: dir.path().join("before-exit.gridmap"),
            mode: SaveMode::NewFile,
            name: "before-exit.gridmap".to_owned(),
        };
        let saved_path = good_target.path.clone();
        app.handle_save_action(
            &ctx,
            SaveDialogAction::Save {
                tab_id: demo_id,
                target: good_target,
                title: "Перед выходом".to_owned(),
            },
        );
        assert!(app.exit_requested);
        assert!(!app.save_dialog.open);
        assert_eq!(app.save_dialog.error, None);
        assert!(app.pending_after_save.is_none());
        assert_eq!(app.tabs.len(), 1, "exit does not remove tabs from the set");
        assert!(saved_path.is_file());
        let loaded = read_project_file(&saved_path).expect("saved atlas must load");
        assert_eq!(loaded.project.title, "Перед выходом");
        assert_eq!(loaded.project.locations.len(), 3);
        assert_eq!(
            app.toasts
                .last()
                .map(|toast| (toast.kind, toast.message.as_str())),
            Some((ToastKind::Success, "Атлас сохранён: before-exit.gridmap"))
        );
        assert!(app.encoding.is_empty());
    }

    #[test]
    fn task11_request_exit_save_switches_from_clean_active_to_first_dirty_tab() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = GridMapApp::new_headless();
        let demo_id = app.tabs.active_id().expect("demo tab");
        assert!(set_project_title(
            app.tabs.get_mut(demo_id).expect("demo tab"),
            "Грязный демо"
        ));
        app.new_tab();
        let clean_id = app.tabs.active_id().expect("clean tab");
        assert_ne!(clean_id, demo_id);
        assert!(!app.tabs.get(clean_id).expect("clean tab").dirty());
        app.request_exit(&ctx);
        let dialog = app.confirm.clone().expect("dirty tab must ask");
        assert_eq!(
            dialog.action,
            ConfirmAction::CloseWindow {
                dirty_titles: vec!["Грязный демо".to_owned()],
            }
        );
        app.resolve_confirm(&ctx, ConfirmChoice::Save);
        assert_eq!(
            app.tabs.active_id(),
            Some(demo_id),
            "save must switch to the first dirty tab"
        );
        assert!(app.save_dialog.open);
        assert_eq!(app.save_dialog.tab_id, Some(demo_id));
        assert_eq!(app.save_dialog.title, "Грязный демо");
        assert_eq!(
            app.pending_after_save,
            Some(ConfirmAction::CloseWindow {
                dirty_titles: vec!["Грязный демо".to_owned()],
            })
        );

        let target = SaveTarget {
            path: dir.path().join("dirty-demo.gridmap"),
            mode: SaveMode::NewFile,
            name: "dirty-demo.gridmap".to_owned(),
        };
        app.handle_save_action(
            &ctx,
            SaveDialogAction::Save {
                tab_id: demo_id,
                target,
                title: "Грязный демо".to_owned(),
            },
        );
        assert!(app.exit_requested);
        assert!(!app.save_dialog.open);
        assert!(app.pending_after_save.is_none());
        assert_eq!(app.tabs.len(), 2);
        assert_eq!(app.tabs.active_id(), Some(demo_id));
    }

    // ------------------------------------------------------------------
    // Открытие файлов
    // ------------------------------------------------------------------

    #[test]
    fn task11_open_project_from_path_adds_tab_restores_state_and_activates_existing() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().expect("tempdir");
        let first_path = task11_write_project(dir.path(), "first.gridmap", "Первый атлас");
        let second_path = task11_write_project(dir.path(), "second.gridmap", "Второй атлас");
        let mut app = GridMapApp::new_headless();
        let demo_id = app.tabs.active_id().expect("demo tab");
        let first_id = app
            .open_project_from_path(&ctx, first_path.clone())
            .expect("valid project must open");
        assert_ne!(first_id, demo_id);
        assert_eq!(app.tabs.len(), 2);
        assert_eq!(app.tabs.active_id(), Some(first_id));
        let expected_viewport = Viewport {
            x: 111.0,
            y: 222.0,
            zoom: 1.25,
        };
        {
            let tab = app.tabs.get(first_id).expect("opened tab");
            assert_eq!(tab.project.title, "Первый атлас");
            assert_eq!(tab.project.locations.len(), 1);
            assert_eq!(tab.project.locations[0].title, "Локация Task 11");
            assert!(tab.project.paths.is_empty());
            assert!(tab.project.notes.is_empty());
            assert_eq!(tab.current_path, Some(first_path.clone()));
            assert_eq!(tab.saved_snapshot, Some(tab.project.clone()));
            assert_eq!(tab.save_state(), SaveState::Saved);
            assert!(!tab.dirty());
            assert_eq!(status_text(tab), "Сохранено");
            assert_eq!(tab.assets.len(), 1);
            assert_eq!(tab.camera, Camera::from_viewport(&expected_viewport));
            assert_eq!(tab.history.undo_len(), 0);
        }
        assert_eq!(window_title(&app.tabs), "Первый атлас — GridMapHelper");
        assert!(app.error.is_none());
        assert_eq!(
            app.toasts
                .last()
                .map(|toast| (toast.kind, toast.message.as_str())),
            Some((ToastKind::Success, "Атлас «Первый атлас» открыт"))
        );

        let second_id = app
            .open_project_from_path(&ctx, second_path.clone())
            .expect("second project must open");
        assert_ne!(second_id, first_id);
        assert_eq!(app.tabs.len(), 3);
        assert_eq!(app.tabs.active_id(), Some(second_id));

        // Reopening the first file activates the existing tab instead of adding one.
        let reopened = app
            .open_project_from_path(&ctx, first_path.clone())
            .expect("existing tab must be activated");
        assert_eq!(reopened, first_id);
        assert_eq!(app.tabs.len(), 3);
        assert_eq!(app.tabs.active_id(), Some(first_id));
        assert_eq!(
            app.toasts
                .last()
                .map(|toast| (toast.kind, toast.message.as_str())),
            Some((ToastKind::Info, "Вкладка уже открыта"))
        );

        // An equivalent path with a "." segment resolves to the same open tab.
        let detour = dir.path().join(".").join("first.gridmap");
        let reopened_detour = app
            .open_project_from_path(&ctx, detour)
            .expect("canonical path must match the open tab");
        assert_eq!(reopened_detour, first_id);
        assert_eq!(app.tabs.len(), 3);
        assert_eq!(app.tabs.active_id(), Some(first_id));
        assert_eq!(
            app.tabs.get(first_id).expect("opened tab").current_path,
            Some(first_path)
        );
    }

    #[test]
    fn task11_open_project_from_path_errors_leave_tabs_unchanged() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = GridMapApp::new_headless();
        let demo_id = app.tabs.active_id().expect("demo tab");
        assert!(set_project_title(
            app.tabs.get_mut(demo_id).expect("demo tab"),
            "Грязный демо"
        ));
        let titles_before: Vec<String> = app
            .tabs
            .tabs()
            .iter()
            .map(|tab| tab.display_title().to_owned())
            .collect();
        let projects_before: Vec<Project> = app
            .tabs
            .tabs()
            .iter()
            .map(|tab| tab.project.clone())
            .collect();
        let active_before = app.tabs.active_id();

        let missing = dir.path().join("missing.gridmap");
        let error = app
            .open_project_from_path(&ctx, missing.clone())
            .expect_err("missing file must fail");
        assert!(error.contains("Не удалось открыть атлас"));
        assert!(error.contains("missing.gridmap"));
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.tabs.active_id(), active_before);
        assert_eq!(
            app.tabs
                .tabs()
                .iter()
                .map(|tab| tab.display_title().to_owned())
                .collect::<Vec<_>>(),
            titles_before
        );
        assert_eq!(
            app.tabs
                .tabs()
                .iter()
                .map(|tab| tab.project.clone())
                .collect::<Vec<_>>(),
            projects_before
        );
        let dialog = app
            .error
            .as_ref()
            .expect("open failure must set the error dialog");
        assert_eq!(dialog.title, "Не удалось открыть атлас");
        assert!(dialog.message.contains("Открытые вкладки не изменены"));
        assert!(
            dialog
                .details
                .as_deref()
                .is_some_and(|details| details.contains("missing.gridmap"))
        );
        assert!(app.toasts.is_empty());

        app.error = None;
        let corrupt = dir.path().join("corrupt.gridmap");
        std::fs::write(&corrupt, "{ not valid json").expect("corrupt file must be written");
        let error = app
            .open_project_from_path(&ctx, corrupt)
            .expect_err("corrupt file must fail");
        assert!(error.contains("Не удалось открыть атлас"));
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.tabs.active_id(), active_before);
        assert!(app.tabs.get(demo_id).expect("demo tab").dirty());
        let dialog = app
            .error
            .as_ref()
            .expect("corrupt file must set the error dialog");
        assert_eq!(dialog.title, "Не удалось открыть атлас");
        assert!(dialog.details.is_some());
        assert!(app.toasts.is_empty());
    }

    // ------------------------------------------------------------------
    // Окно сохранения и handle_save_action
    // ------------------------------------------------------------------

    #[test]
    fn task11_open_save_dialog_prefills_title_mode_folder_and_progress() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = GridMapApp::new_headless();
        let demo_id = app.tabs.active_id().expect("demo tab");
        assert!(set_project_title(
            app.tabs.get_mut(demo_id).expect("demo tab"),
            "Атлас Мастера"
        ));
        app.open_save_dialog();
        assert!(app.save_dialog.open);
        assert_eq!(app.save_dialog.tab_id, Some(demo_id));
        assert_eq!(app.save_dialog.title, "Атлас Мастера");
        assert_eq!(app.save_dialog.mode, SaveMode::NewFile);
        assert_eq!(app.save_dialog.folder, None);
        assert_eq!(app.save_dialog.file_name, "atlas-mastera");
        assert!(!app.save_dialog.name_edited);
        assert!(!app.save_dialog.overwrite_pending);
        assert_eq!(app.save_dialog.error, None);
        assert_eq!(
            (
                app.save_dialog.encoding_completed,
                app.save_dialog.encoding_total
            ),
            (0, 0)
        );
        assert!(app.save_dialog.recent_folders.is_empty());
        // Encoding progress and recent folders are passed into the dialog.
        app.recent_folders = vec![dir.path().join("missing-recent"), dir.path().to_path_buf()];
        app.encoding.insert(
            demo_id,
            EncodingProgress {
                completed: 1,
                total: 3,
            },
        );
        app.tabs
            .get_mut(demo_id)
            .expect("demo tab")
            .assets
            .values_mut()
            .next()
            .expect("demo asset")
            .status = AssetStatus::Encoding;
        app.open_save_dialog();
        assert_eq!(
            app.save_dialog.folder.as_deref(),
            Some(dir.path()),
            "non-existent recent folders are skipped"
        );
        assert_eq!(
            (
                app.save_dialog.encoding_completed,
                app.save_dialog.encoding_total
            ),
            (1, 3)
        );
        assert_eq!(app.save_dialog.recent_folders, app.recent_folders);
        assert_eq!(app.ui.encoding, None);
        app.handle_save_action(&ctx, SaveDialogAction::Cancel);
        assert!(!app.save_dialog.open);
    }

    #[test]
    fn task11_handle_save_action_success_updates_tab_history_recent_and_toast() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = GridMapApp::new_headless();
        let demo_id = app.tabs.active_id().expect("demo tab");
        assert!(set_project_title(
            app.tabs.get_mut(demo_id).expect("demo tab"),
            "Исходное имя"
        ));
        app.recent_folders = vec![dir.path().to_path_buf()];
        app.open_save_dialog();
        assert!(app.save_dialog.open);
        assert_eq!(app.save_dialog.tab_id, Some(demo_id));
        assert_eq!(app.save_dialog.title, "Исходное имя");
        assert_eq!(app.save_dialog.mode, SaveMode::NewFile);
        assert_eq!(app.save_dialog.folder.as_deref(), Some(dir.path()));
        assert_eq!(app.save_dialog.file_name, "ishodnoe-imya");
        assert_eq!(
            app.save_dialog.recent_folders,
            vec![dir.path().to_path_buf()]
        );
        let target = plan_save(&app.save_dialog, app.tabs.active().expect("demo tab"))
            .expect("valid save plan");
        assert_eq!(target.path, dir.path().join("ishodnoe-imya.gridmap"));
        let saved_path = target.path.clone();
        // The dialog title is applied to the project only when saving succeeds.
        app.handle_save_action(
            &ctx,
            SaveDialogAction::Save {
                tab_id: demo_id,
                target,
                title: "Новое имя атласа".to_owned(),
            },
        );
        assert!(!app.save_dialog.open);
        assert_eq!(app.save_dialog.error, None);
        assert!(app.pending_after_save.is_none());
        assert!(app.error.is_none());
        assert!(!app.exit_requested);

        let camera = app.tabs.get(demo_id).expect("demo tab").camera;
        {
            let tab = app.tabs.get(demo_id).expect("demo tab");
            assert_eq!(tab.project.title, "Новое имя атласа");
            assert_eq!(tab.current_path, Some(saved_path.clone()));
            assert_eq!(tab.saved_snapshot, Some(tab.project.clone()));
            assert_eq!(tab.save_state(), SaveState::Saved);
            assert!(!tab.dirty());
            assert_eq!(status_text(tab), "Сохранено");
            assert_eq!(tab.history.undo_len(), 2);
        }
        assert_eq!(window_title(&app.tabs), "Новое имя атласа — GridMapHelper");
        let loaded = read_project_file(&saved_path).expect("saved file must load");
        assert_eq!(
            loaded.project,
            app.tabs.get(demo_id).expect("demo tab").project
        );
        assert_eq!(loaded.viewport, Some(camera.to_viewport()));
        assert_eq!(loaded.assets.len(), 3);
        assert_eq!(
            app.toasts
                .last()
                .map(|toast| (toast.kind, toast.message.as_str())),
            Some((ToastKind::Success, "Атлас сохранён: ishodnoe-imya.gridmap"))
        );
        assert_eq!(app.recent_folders.first(), Some(&dir.path().to_path_buf()));

        // Undo reverts the title rename and makes the saved tab dirty; redo returns to Saved.
        app.undo_active();
        {
            let tab = app.tabs.get(demo_id).expect("demo tab");
            assert_eq!(tab.project.title, "Исходное имя");
            assert_eq!(tab.save_state(), SaveState::Dirty);
            assert!(tab.dirty());
            assert_eq!(status_text(tab), "Есть несохранённые изменения");
        }
        assert_eq!(window_title(&app.tabs), "Исходное имя • — GridMapHelper");
        app.redo_active();
        {
            let tab = app.tabs.get(demo_id).expect("demo tab");
            assert_eq!(tab.project.title, "Новое имя атласа");
            assert_eq!(tab.save_state(), SaveState::Saved);
            assert!(!tab.dirty());
        }

        // A second open now defaults to Current mode with the saved folder pre-filled.
        app.open_save_dialog();
        assert_eq!(app.save_dialog.mode, SaveMode::Current);
        assert_eq!(app.save_dialog.folder.as_deref(), Some(dir.path()));
        assert!(app.save_dialog.open);
        app.handle_save_action(&ctx, SaveDialogAction::Cancel);
        assert!(!app.save_dialog.open);
    }

    #[test]
    fn task11_handle_save_action_write_error_keeps_dialog_and_tab() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = GridMapApp::new_headless();
        let demo_id = app.tabs.active_id().expect("demo tab");
        assert!(set_project_title(
            app.tabs.get_mut(demo_id).expect("demo tab"),
            "Черновик с ошибкой"
        ));
        app.open_save_dialog();
        app.save_dialog.folder = Some(dir.path().to_path_buf());
        app.save_dialog.file_name = "atlas".to_owned();
        let project_before = app.tabs.get(demo_id).expect("demo tab").project.clone();
        let camera_before = app.tabs.get(demo_id).expect("demo tab").camera;
        let target = SaveTarget {
            path: dir.path().join("no-such").join("atlas.gridmap"),
            mode: SaveMode::NewFile,
            name: "atlas.gridmap".to_owned(),
        };
        app.handle_save_action(
            &ctx,
            SaveDialogAction::Save {
                tab_id: demo_id,
                target,
                title: "Другое имя".to_owned(),
            },
        );
        assert!(app.save_dialog.open);
        assert!(!app.save_dialog.overwrite_pending);
        let error = app.save_dialog.error.clone().expect("inline save error");
        assert!(
            error.starts_with("Не удалось сохранить атлас:"),
            "unexpected error: {error}"
        );
        assert_eq!(app.pending_after_save, None);
        assert!(app.toasts.is_empty());
        assert!(app.error.is_none());
        assert_eq!(app.save_dialog.tab_id, Some(demo_id));
        {
            let tab = app.tabs.get(demo_id).expect("demo tab");
            assert_eq!(tab.project, project_before);
            assert_eq!(tab.current_path, None);
            assert_eq!(tab.saved_snapshot, None);
            assert_eq!(tab.camera, camera_before);
            assert_eq!(tab.save_state(), SaveState::Draft);
            assert!(tab.dirty());
            assert_eq!(tab.history.undo_len(), 1);
        }
        assert!(!dir.path().join("no-such").exists());
        assert!(!dir.path().join("atlas.gridmap").exists());
    }

    #[test]
    fn task11_handle_save_action_cancel_and_none_do_not_touch_project() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = GridMapApp::new_headless();
        let demo_id = app.tabs.active_id().expect("demo tab");
        assert!(set_project_title(
            app.tabs.get_mut(demo_id).expect("demo tab"),
            "Черновик для отмены"
        ));
        let project_before = app.tabs.get(demo_id).expect("demo tab").project.clone();
        app.recent_folders = vec![dir.path().to_path_buf()];
        app.open_save_dialog();
        assert!(app.save_dialog.open);
        app.save_dialog.file_name = "cancelled".to_owned();
        app.save_dialog.overwrite_pending = true;
        app.save_dialog.error = Some("старая ошибка".to_owned());
        app.save_dialog.name_edited = true;
        app.pending_after_save = Some(ConfirmAction::CloseTab(demo_id));
        app.handle_save_action(&ctx, SaveDialogAction::None);
        assert!(app.save_dialog.open);
        assert_eq!(app.save_dialog.error.as_deref(), Some("старая ошибка"));
        assert!(app.save_dialog.overwrite_pending);
        assert_eq!(
            app.pending_after_save,
            Some(ConfirmAction::CloseTab(demo_id))
        );
        app.handle_save_action(&ctx, SaveDialogAction::Cancel);
        assert!(!app.save_dialog.open);
        assert_eq!(app.save_dialog.error, None);
        assert!(!app.save_dialog.overwrite_pending);
        assert!(!app.save_dialog.name_edited);
        assert!(app.pending_after_save.is_none());
        {
            let tab = app.tabs.get(demo_id).expect("demo tab");
            assert_eq!(tab.project, project_before);
            assert_eq!(tab.current_path, None);
            assert_eq!(tab.saved_snapshot, None);
            assert!(tab.dirty());
        }
        assert!(!dir.path().join("cancelled.gridmap").exists());
        assert!(app.recent_folders.contains(&dir.path().to_path_buf()));
    }

    // ------------------------------------------------------------------
    // Импорт изображений
    // ------------------------------------------------------------------

    #[test]
    fn task11_import_png_adds_location_asset_history_and_completes_avif_encoding() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless();
        let demo_id = app.tabs.active_id().expect("demo tab");
        let project_before = app.tabs.get(demo_id).expect("demo tab").project.clone();
        let camera_before = app.tabs.get(demo_id).expect("demo tab").camera;
        let world_center = camera_before.screen_to_world([550.0, 350.0]);
        // last_viewport is 1100x700, three demo locations → cascade (3 % 6) * 28.
        let expected_x = world_center[0] - 170.0 + 84.0;
        let expected_y = world_center[1] - 170.0 + 84.0;
        let bytes = task11_png_bytes();
        let data_url = encode_data_url("image/png", &bytes);
        let asset_id = asset_id_for_bytes(&bytes);

        let location_id = app
            .import_image_bytes(&bytes, "Новая карта")
            .expect("PNG import must succeed");
        {
            let tab = app.tabs.get(demo_id).expect("demo tab");
            assert_eq!(tab.project.locations.len(), 4);
            let location = tab.project.locations.last().expect("new location");
            assert_eq!(location.id, location_id);
            assert_eq!(location.title, "Новая карта");
            assert_eq!(location.image, asset_id);
            assert_eq!(location.description, "");
            assert!(location.anchors.is_empty());
            assert_eq!(location.z_index, 0);
            assert_eq!(location.group_id, None);
            task11_assert_close(location.width, 340.0);
            task11_assert_close(location.aspect, 1.0);
            task11_assert_close(location.x, expected_x);
            task11_assert_close(location.y, expected_y);
            assert_eq!(tab.selection, Selection::Location(location_id.clone()));
            assert_eq!(tab.history.undo_len(), 1);
            assert_eq!(tab.history.redo_len(), 0);
            assert_eq!(tab.assets.len(), 4);
            let asset = tab.assets.get(&asset_id).expect("imported asset");
            assert_eq!(asset.id, asset_id);
            assert_eq!(asset.content_hash, content_hash(&bytes));
            assert_eq!(asset.original_data_url, data_url);
            assert_eq!(asset.avif_data_url, None);
            assert_eq!((asset.width, asset.height), (4, 4));
            assert_eq!(asset.thumbnail, None);
            assert_eq!(asset.status, AssetStatus::Encoding);
        }
        assert_eq!(app.active_encoding(), Some((0, 1)));
        assert_eq!(
            app.encoding.get(&demo_id),
            Some(&EncodingProgress {
                completed: 0,
                total: 1,
            })
        );

        assert!(
            app.worker_pool.wait_idle(Duration::from_secs(30)),
            "AVIF encoding must finish"
        );
        app.poll_worker_events(&ctx);
        {
            let tab = app.tabs.get(demo_id).expect("demo tab");
            let encoded = tab.assets.get(&asset_id).expect("encoded asset");
            assert_eq!(encoded.status, AssetStatus::Ready);
            let avif_url = encoded
                .avif_data_url
                .as_deref()
                .expect("AVIF data URL must be set");
            assert!(avif_url.starts_with("data:image/avif;base64,"));
            let thumbnail = encoded
                .thumbnail
                .as_ref()
                .expect("thumbnail must be produced");
            assert_eq!((thumbnail.width, thumbnail.height), (4, 4));
            assert_eq!(encoded.original_data_url, data_url);
        }
        assert_eq!(app.active_encoding(), None);
        assert_eq!(app.encoding.get(&demo_id), None);
        assert!(app.toasts.is_empty(), "successful encoding pushes no toast");

        // Undo removes the location but keeps the asset for redo while the tab is open.
        app.undo_active();
        {
            let tab = app.tabs.get(demo_id).expect("demo tab");
            assert_eq!(tab.project, project_before);
            assert_eq!(tab.history.undo_len(), 0);
            assert_eq!(tab.history.redo_len(), 1);
            let kept = tab
                .assets
                .get(&asset_id)
                .expect("asset stays in the store after undo");
            assert_eq!(kept.status, AssetStatus::Ready);
        }
        app.redo_active();
        {
            let tab = app.tabs.get(demo_id).expect("demo tab");
            assert_eq!(tab.project.locations.len(), 4);
            assert!(
                tab.project
                    .locations
                    .iter()
                    .any(|location| location.id == location_id)
            );
            assert_eq!(tab.history.undo_len(), 1);
            assert_eq!(tab.history.redo_len(), 0);
        }
    }

    #[test]
    fn task11_import_image_bytes_rejects_empty_oversized_and_corrupt_without_changes() {
        let mut app = GridMapApp::new_headless();
        let demo_id = app.tabs.active_id().expect("demo tab");
        let project_before = app.tabs.get(demo_id).expect("demo tab").project.clone();

        let error = app
            .import_image_bytes(&[], "Пусто")
            .expect_err("empty bytes must be rejected");
        assert_eq!(error, "файл пуст");

        let huge = vec![0u8; MAX_IMAGE_BYTES + 1];
        let error = app
            .import_image_bytes(&huge, "Гигант")
            .expect_err("oversized bytes must be rejected");
        drop(huge);
        assert!(error.contains("превышает лимит"));
        assert!(error.contains(&MAX_IMAGE_BYTES.to_string()));

        let error = app
            .import_image_bytes(b"not an image", "Мусор")
            .expect_err("unknown format must be rejected");
        assert!(error.contains("неподдерживаемый формат"));

        let mut truncated = task11_png_bytes();
        truncated.truncate(24);
        let error = app
            .import_image_bytes(&truncated, "Битый PNG")
            .expect_err("corrupt PNG must be rejected");
        assert!(error.contains("не удалось декодировать изображение"));

        {
            let tab = app.tabs.get(demo_id).expect("demo tab");
            assert_eq!(tab.project, project_before);
            assert_eq!(tab.assets.len(), 3);
            assert_eq!(tab.history.undo_len(), 0);
            assert_eq!(tab.history.redo_len(), 0);
        }
        assert!(app.toasts.is_empty());
        assert!(app.error.is_none());
        assert_eq!(app.active_encoding(), None);
        assert_eq!(app.worker_pool.active_jobs(), 0);

        // No open tab is also an error, not a panic.
        assert!(app.tabs.force_close_tab(demo_id));
        assert!(app.tabs.is_empty());
        let error = app
            .import_image_bytes(&task11_png_bytes(), "Без вкладки")
            .expect_err("import without a tab must fail");
        assert_eq!(error, "нет открытой вкладки");
        assert!(app.toasts.is_empty());
    }

    #[test]
    fn task11_import_image_bytes_deduplicates_bytes_and_uses_default_title() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless();
        let demo_id = app.tabs.active_id().expect("demo tab");
        let bytes = task11_png_bytes();
        let asset_id = asset_id_for_bytes(&bytes);
        let first_id = app
            .import_image_bytes(&bytes, "Первая карта")
            .expect("first import must succeed");
        assert!(app.worker_pool.wait_idle(Duration::from_secs(30)));
        app.poll_worker_events(&ctx);

        let second_id = app
            .import_image_bytes(&bytes, "   ")
            .expect("duplicate import must reuse the existing asset");
        assert_ne!(first_id, second_id);
        let tab = app.tabs.get(demo_id).expect("demo tab");
        assert_eq!(tab.project.locations.len(), 5);
        let first = tab
            .project
            .locations
            .iter()
            .find(|location| location.id == first_id)
            .expect("first location");
        let second = tab
            .project
            .locations
            .iter()
            .find(|location| location.id == second_id)
            .expect("second location");
        assert_eq!(first.title, "Первая карта");
        assert_eq!(second.title, "Новая локация");
        assert_eq!(first.image, asset_id);
        assert_eq!(second.image, asset_id);
        assert_eq!(
            tab.assets.len(),
            4,
            "identical bytes must not create a second asset"
        );
        assert_eq!(tab.history.undo_len(), 2);
        let asset = tab.assets.get(&asset_id).expect("deduplicated asset");
        assert_eq!(asset.status, AssetStatus::Ready);
        assert!(asset.avif_data_url.is_some());
        assert_eq!(app.worker_pool.active_jobs(), 0);
        assert_eq!(app.active_encoding(), None);
        assert!(app.toasts.is_empty());
    }

    #[test]
    fn task11_import_image_bytes_at_location_limit_rolls_back_asset() {
        let mut app = GridMapApp::new_headless();
        let tab_id = app.tabs.active_id().expect("demo tab");
        let project = Project {
            title: "Лимит локаций".to_owned(),
            locations: (0..MAX_LOCATIONS)
                .map(|index| Location {
                    id: LocationId::from(format!("loc-limit-{index}")),
                    title: format!("Локация {index}"),
                    description: String::new(),
                    image: AssetId::from("asset-limit"),
                    x: 0.0,
                    y: 0.0,
                    width: 100.0,
                    aspect: 1.0,
                    anchors: Vec::new(),
                    z_index: 0,
                    group_id: None,
                })
                .collect(),
            paths: Vec::new(),
            notes: Vec::new(),
            groups: Vec::new(),
        };
        *app.tabs.active_mut().expect("demo tab") = AtlasTab::with_project(tab_id, project);

        let error = app
            .import_image_bytes(&task11_png_bytes(), "Сверх лимита")
            .expect_err("location limit must reject the import");
        assert!(error.contains("Достигнут лимит локаций"));
        assert!(error.contains(&MAX_LOCATIONS.to_string()));
        {
            let tab = app.tabs.get(tab_id).expect("demo tab");
            assert_eq!(tab.project.locations.len(), MAX_LOCATIONS);
            assert!(
                tab.assets.is_empty(),
                "unused asset must be rolled back on limit failure"
            );
            assert_eq!(tab.history.undo_len(), 0);
        }
        assert!(app.toasts.is_empty());
        assert_eq!(app.active_encoding(), None);
        assert_eq!(app.worker_pool.active_jobs(), 0);
    }

    // ------------------------------------------------------------------
    // poll_worker_events
    // ------------------------------------------------------------------

    #[test]
    fn task11_poll_worker_events_applies_to_owning_tab_not_active_tab() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless();
        let first_id = app.tabs.active_id().expect("demo tab");
        let bytes = task11_png_bytes();
        let data_url = encode_data_url("image/png", &bytes);
        let asset_id = {
            let tab = app.tabs.active_mut().expect("demo tab");
            insert_image_from_bytes(&mut tab.assets, &data_url, &bytes).expect("PNG must decode")
        };
        let token = {
            let tab = app.tabs.active_mut().expect("demo tab");
            app.worker_pool
                .enqueue_encode_asset(first_id, &asset_id, &mut tab.assets)
                .expect("pending asset must be enqueued")
        };
        assert_eq!(token.tab_id, first_id);
        assert_eq!(
            app.tabs
                .active()
                .expect("demo tab")
                .assets
                .get(&asset_id)
                .expect("asset")
                .status,
            AssetStatus::Encoding
        );
        app.encoding.insert(
            first_id,
            EncodingProgress {
                completed: 0,
                total: 1,
            },
        );
        assert_eq!(app.active_encoding(), Some((0, 1)));

        app.new_tab();
        let second_id = app.tabs.active_id().expect("second tab");
        assert_ne!(first_id, second_id);
        assert!(app.worker_pool.wait_idle(Duration::from_secs(30)));
        app.poll_worker_events(&ctx);
        {
            let first = app.tabs.get(first_id).expect("first tab");
            let encoded = first.assets.get(&asset_id).expect("encoded asset");
            assert_eq!(encoded.status, AssetStatus::Ready);
            assert!(
                encoded
                    .avif_data_url
                    .as_deref()
                    .is_some_and(|url| url.starts_with("data:image/avif;base64,"))
            );
            assert!(encoded.thumbnail.is_some());
            let second = app.tabs.get(second_id).expect("second tab");
            assert!(second.assets.is_empty());
        }
        assert!(app.toasts.is_empty());
        assert_eq!(app.active_encoding(), None);
        assert_eq!(app.encoding.get(&first_id), None);
    }

    #[test]
    fn task11_poll_worker_events_marks_failed_asset_and_warns() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless();
        let tab_id = app.tabs.active_id().expect("demo tab");
        let (asset_id, original_url) = {
            let tab = app.tabs.active_mut().expect("demo tab");
            let (id, asset) = tab.assets.iter_mut().next().expect("demo asset");
            asset.status = AssetStatus::Encoding;
            asset.avif_data_url = None;
            (id.clone(), asset.original_data_url.clone())
        };
        let job =
            app.worker_pool
                .enqueue_encode(tab_id, asset_id.clone(), "data:image/png;base64,AAAA");
        assert_eq!(job.tab_id, tab_id);
        app.encoding.insert(
            tab_id,
            EncodingProgress {
                completed: 0,
                total: 1,
            },
        );
        assert_eq!(app.active_encoding(), Some((0, 1)));
        assert!(app.worker_pool.wait_idle(Duration::from_secs(30)));
        app.poll_worker_events(&ctx);

        let asset = app
            .tabs
            .get(tab_id)
            .expect("demo tab")
            .assets
            .get(&asset_id)
            .expect("asset");
        assert_eq!(asset.status, AssetStatus::Failed);
        assert_eq!(asset.avif_data_url, None);
        assert_eq!(asset.original_data_url, original_url);
        assert_eq!(app.active_encoding(), None);
        assert_eq!(app.encoding.get(&tab_id), None);
        let toast = app.toasts.last().expect("failed encode must show a toast");
        assert_eq!(toast.kind, ToastKind::Alert);
        assert!(
            toast
                .message
                .contains("Не удалось преобразовать изображение в AVIF")
        );
        assert!(toast.message.contains("исходный формат"));
        assert!(app.error.is_none());
    }

    #[test]
    fn task11_poll_worker_events_ignores_stale_generation_without_panic() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless();
        let tab_id = app.tabs.active_id().expect("demo tab");
        let bytes = task11_png_bytes();
        let data_url = encode_data_url("image/png", &bytes);
        let asset_id = {
            let tab = app.tabs.active_mut().expect("demo tab");
            insert_image_from_bytes(&mut tab.assets, &data_url, &bytes).expect("PNG must decode")
        };
        {
            let tab = app.tabs.active_mut().expect("demo tab");
            app.worker_pool
                .enqueue_encode_asset(tab_id, &asset_id, &mut tab.assets)
                .expect("pending asset must be enqueued");
        }
        let new_generation = app.worker_pool.cancel_tab(tab_id);
        assert!(!app.worker_pool.is_current(tab_id, new_generation - 1));
        assert!(app.worker_pool.wait_idle(Duration::from_secs(30)));
        app.poll_worker_events(&ctx);
        {
            let asset = app
                .tabs
                .get(tab_id)
                .expect("demo tab")
                .assets
                .get(&asset_id)
                .expect("asset");
            assert_eq!(
                asset.status,
                AssetStatus::Encoding,
                "stale result must not be applied"
            );
            assert_eq!(asset.avif_data_url, None);
        }
        assert!(app.toasts.is_empty());
        assert!(app.encoding.is_empty());
        assert_eq!(app.worker_pool.active_jobs(), 0);
        // Polling with no pending events is a safe no-op.
        app.poll_worker_events(&ctx);
        assert!(app.toasts.is_empty());
        assert!(app.encoding.is_empty());
    }

    // ------------------------------------------------------------------
    // handle_input_outcome и удаление из инспектора
    // ------------------------------------------------------------------

    #[test]
    fn task11_handle_input_outcome_sets_flags_toast_and_respects_open_modal() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless();
        app.ui.inspector_open = false;
        let outcome = InputOutcome {
            reveal_inspector: true,
            toast: Some(Toast::info("Проверка тоста")),
            repaint: true,
            ..InputOutcome::default()
        };
        app.handle_input_outcome(&ctx, outcome);
        assert!(app.ui.inspector_open);
        assert!(!app.save_dialog.open);
        assert_eq!(
            app.toasts
                .last()
                .map(|toast| (toast.kind, toast.message.as_str())),
            Some((ToastKind::Info, "Проверка тоста"))
        );
        assert_eq!(app.toasts.len(), 1);
        app.handle_input_outcome(&ctx, InputOutcome::default());
        assert_eq!(app.toasts.len(), 1);

        // With a modal open, save/open/add-image requests are ignored (no rfd dialog opens).
        app.open_save_dialog();
        assert!(app.save_dialog.open);
        app.save_dialog.error = Some("сохранённая ошибка".to_owned());
        app.handle_input_outcome(
            &ctx,
            InputOutcome {
                save_requested: true,
                open_requested: true,
                add_image_requested: true,
                ..InputOutcome::default()
            },
        );
        assert!(app.save_dialog.open);
        assert_eq!(app.save_dialog.error.as_deref(), Some("сохранённая ошибка"));
        assert_eq!(app.toasts.len(), 1);

        // Without a modal, save_requested opens the save dialog.
        app.handle_save_action(&ctx, SaveDialogAction::Cancel);
        assert!(!app.save_dialog.open);
        app.handle_input_outcome(
            &ctx,
            InputOutcome {
                save_requested: true,
                ..InputOutcome::default()
            },
        );
        assert!(app.save_dialog.open);
        assert_eq!(app.save_dialog.error, None);
        assert_eq!(app.save_dialog.tab_id, app.tabs.active_id());

        // An open error modal also blocks open/add-image requests.
        app.handle_save_action(&ctx, SaveDialogAction::Cancel);
        app.error = Some(ErrorDialog::new("Ошибка", "Текст ошибки"));
        app.handle_input_outcome(
            &ctx,
            InputOutcome {
                open_requested: true,
                add_image_requested: true,
                ..InputOutcome::default()
            },
        );
        assert!(!app.save_dialog.open);
        assert!(app.error.is_some());
        assert_eq!(app.tabs.len(), 1);
    }

    #[test]
    fn task11_request_inspector_delete_location_and_anchor_use_confirmation_then_apply() {
        let mut tab = super::tab();
        let mut state = CanvasState::new();
        let location_id = super::loc_id("loc-a");
        let before = tab.project.clone();
        let outcome = request_inspector_delete(
            &mut tab,
            &mut state,
            InspectorDeleteRequest::Location(location_id.clone()),
        );
        assert!(outcome.repaint);
        assert!(outcome.toast.is_none());
        assert_eq!(
            tab.project, before,
            "request must not delete before confirmation"
        );
        assert_eq!(tab.history.undo_len(), 0);
        let pending = state
            .pending_delete
            .clone()
            .expect("location deletion must ask for confirmation");
        assert_eq!(pending.action, DeleteAction::Location(location_id.clone()));
        assert_eq!(pending.title, "Удалить локацию «Старый перевал»?");
        assert_eq!(pending.confirm_label, "Удалить локацию");
        assert_eq!(pending.cancel_label, "Отмена");
        assert!(pending.message.contains("2 точки"));
        assert!(pending.message.contains("1 путь"));
        assert!(pending.message.contains("отменить"));

        let cancel = cancel_pending_delete(&mut state);
        assert!(cancel.repaint);
        assert!(state.pending_delete.is_none());
        assert_eq!(tab.project, before);
        assert_eq!(tab.history.undo_len(), 0);

        let again = request_inspector_delete(
            &mut tab,
            &mut state,
            InspectorDeleteRequest::Location(location_id.clone()),
        );
        assert!(again.repaint);
        assert!(state.pending_delete.is_some());
        let confirmed = confirm_pending_delete(&mut tab, &mut state);
        assert!(confirmed.repaint);
        assert_eq!(
            confirmed
                .toast
                .as_ref()
                .map(|toast| (toast.kind, toast.message.as_str())),
            Some((ToastKind::Success, "Локация удалена"))
        );
        assert!(state.pending_delete.is_none());
        assert!(
            tab.project
                .locations
                .iter()
                .all(|location| location.id != location_id)
        );
        assert_eq!(tab.project.locations.len(), 1);
        assert!(tab.project.paths.is_empty());
        assert_eq!(tab.history.undo_len(), 1);
        assert!(tab.undo());
        assert_eq!(tab.project.locations.len(), 2);
        assert_eq!(tab.project.paths.len(), 1);

        // Anchor with an attached path asks; anchor without paths deletes immediately.
        let mut tab = super::tab();
        let mut state = CanvasState::new();
        let anchor_id = super::pin("pin-a");
        let before = tab.project.clone();
        let outcome = request_inspector_delete(
            &mut tab,
            &mut state,
            InspectorDeleteRequest::Anchor(anchor_id.clone()),
        );
        assert!(outcome.repaint);
        assert_eq!(tab.project, before);
        let pending = state
            .pending_delete
            .clone()
            .expect("attached path requires confirmation");
        assert_eq!(pending.action, DeleteAction::Anchor(anchor_id.clone()));
        assert_eq!(pending.title, "Удалить точку привязки?");
        assert!(pending.message.contains("Северные ворота"));
        assert!(pending.message.contains("1 путь"));
        let confirmed = confirm_pending_delete(&mut tab, &mut state);
        assert!(confirmed.repaint);
        assert_eq!(
            confirmed.toast.as_ref().map(|toast| toast.message.as_str()),
            Some("Точка и связанные пути удалены")
        );
        assert!(
            tab.project
                .locations
                .iter()
                .flat_map(|location| location.anchors.iter())
                .all(|anchor| anchor.id != anchor_id)
        );
        assert!(tab.project.paths.is_empty());
        assert_eq!(tab.history.undo_len(), 1);

        let mut tab = super::tab();
        let mut state = CanvasState::new();
        let free_anchor = super::pin("pin-b");
        let outcome = request_inspector_delete(
            &mut tab,
            &mut state,
            InspectorDeleteRequest::Anchor(free_anchor.clone()),
        );
        assert!(outcome.repaint);
        assert!(state.pending_delete.is_none());
        assert_eq!(
            outcome
                .toast
                .as_ref()
                .map(|toast| (toast.kind, toast.message.as_str())),
            Some((ToastKind::Success, "Точка удалена"))
        );
        assert!(
            tab.project
                .locations
                .iter()
                .flat_map(|location| location.anchors.iter())
                .all(|anchor| anchor.id != free_anchor)
        );
        assert_eq!(tab.history.undo_len(), 1);
        assert_eq!(tab.project.paths.len(), 1, "unrelated path stays");

        // Deleting a location with an attached note detaches the note.
        let mut demo = demo_tab(TabId::new(7));
        let mut demo_state = CanvasState::new();
        let pass_id = LocationId::from(DEMO_PASS_ID);
        let outcome = request_inspector_delete(
            &mut demo,
            &mut demo_state,
            InspectorDeleteRequest::Location(pass_id.clone()),
        );
        assert!(outcome.repaint);
        assert!(demo_state.pending_delete.is_some());
        let confirmed = confirm_pending_delete(&mut demo, &mut demo_state);
        assert!(confirmed.repaint);
        assert!(
            demo.project
                .locations
                .iter()
                .all(|location| location.id != pass_id)
        );
        let rumor = demo
            .project
            .notes
            .iter()
            .find(|note| note.id.as_str() == DEMO_RUMOR_NOTE_ID)
            .expect("attached note must remain after deleting its location");
        assert!(rumor.attachment.is_none());
    }

    #[test]
    fn task11_request_inspector_delete_path_note_and_unknown_are_immediate_or_noops() {
        let mut tab = super::tab();
        let mut state = CanvasState::new();
        let path = super::path_id("way-1");
        let outcome =
            request_inspector_delete(&mut tab, &mut state, InspectorDeleteRequest::Path(path));
        assert!(outcome.repaint);
        assert!(state.pending_delete.is_none());
        assert_eq!(
            outcome
                .toast
                .as_ref()
                .map(|toast| (toast.kind, toast.message.as_str())),
            Some((ToastKind::Success, "Путь удалён"))
        );
        assert!(tab.project.paths.is_empty());
        assert_eq!(tab.history.undo_len(), 1);

        let mut tab = super::tab();
        let mut state = CanvasState::new();
        let note = super::note_id("note-1");
        let outcome =
            request_inspector_delete(&mut tab, &mut state, InspectorDeleteRequest::Note(note));
        assert!(outcome.repaint);
        assert!(state.pending_delete.is_none());
        assert_eq!(
            outcome
                .toast
                .as_ref()
                .map(|toast| (toast.kind, toast.message.as_str())),
            Some((ToastKind::Success, "Заметка удалена"))
        );
        assert_eq!(tab.project.notes.len(), 1);
        assert_eq!(tab.history.undo_len(), 1);

        let mut tab = super::tab();
        let mut state = CanvasState::new();
        let before = tab.project.clone();
        for request in [
            InspectorDeleteRequest::Location(super::loc_id("missing")),
            InspectorDeleteRequest::Anchor(super::pin("missing")),
            InspectorDeleteRequest::Path(super::path_id("missing")),
            InspectorDeleteRequest::Note(super::note_id("missing")),
        ] {
            let outcome = request_inspector_delete(&mut tab, &mut state, request);
            assert_eq!(outcome, InputOutcome::default());
            assert!(state.pending_delete.is_none());
        }
        assert_eq!(tab.project, before);
        assert_eq!(tab.history.undo_len(), 0);
    }

    // ------------------------------------------------------------------
    // Хелперы Task 11 (Q11-01..15): headless-кадры App::ui, события, форматы.
    // ------------------------------------------------------------------

    fn task11_screen_input(events: Vec<Event>) -> RawInput {
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1440.0, 900.0))),
            events,
            ..RawInput::default()
        }
    }

    fn task11_frame_ctx() -> Context {
        let ctx = Context::default();
        crate::theme::apply(&ctx);
        let mut output = ctx.run_ui(task11_screen_input(Vec::new()), |_ui| {});
        output.textures_delta.clear();
        ctx
    }

    fn task11_app_frame(
        ctx: &Context,
        app: &mut GridMapApp,
        input: RawInput,
    ) -> Vec<egui::epaint::ClippedShape> {
        let mut output = ctx.run_ui(input, |ui| {
            let mut frame = eframe::Frame::_new_kittest();
            eframe::App::ui(app, ui, &mut frame);
        });
        let shapes = std::mem::take(&mut output.shapes);
        output.textures_delta.clear();
        shapes
    }

    fn task11_run_in_ui<R>(
        ctx: &Context,
        input: RawInput,
        mut run: impl FnMut(&mut egui::Ui) -> R,
    ) -> R {
        let mut result = None;
        let mut output = ctx.run_ui(input, |ui| {
            result = Some(run(ui));
        });
        output.textures_delta.clear();
        result.expect("run_ui must invoke the closure exactly once")
    }

    fn task11_visit_shape(shape: &egui::Shape, visit: &mut impl FnMut(&egui::Shape)) {
        visit(shape);
        if let egui::Shape::Vec(children) = shape {
            for child in children {
                task11_visit_shape(child, visit);
            }
        }
    }

    fn task11_text_positions(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, Pos2, Vec2)> {
        let mut out = Vec::new();
        for clipped in shapes {
            task11_visit_shape(&clipped.shape, &mut |shape| {
                if let egui::Shape::Text(text) = shape {
                    out.push((text.galley.text().to_owned(), text.pos, text.galley.size()));
                }
            });
        }
        out
    }

    fn task11_key_event(key: Key, pressed: bool, repeat: bool, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: Some(key),
            pressed,
            repeat,
            modifiers,
        }
    }

    fn task11_key_press(key: Key, modifiers: Modifiers) -> Vec<Event> {
        vec![
            task11_key_event(key, true, false, modifiers),
            task11_key_event(key, false, false, modifiers),
        ]
    }

    fn task11_pointer_button(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    fn task11_click_app_label(
        ctx: &Context,
        app: &mut GridMapApp,
        label: &str,
    ) -> Vec<egui::epaint::ClippedShape> {
        let _ = task11_app_frame(ctx, app, task11_screen_input(Vec::new()));
        let shapes = task11_app_frame(ctx, app, task11_screen_input(Vec::new()));
        let target = task11_text_positions(&shapes)
            .into_iter()
            .find(|(text, _, _)| text == label)
            .map(|(_, pos, size)| pos + size * 0.5)
            .unwrap_or_else(|| panic!("App frame must paint «{label}»"));
        let now = ctx.input(|input| input.time);
        let mut press = task11_screen_input(vec![
            Event::PointerMoved(target),
            task11_pointer_button(target, true),
        ]);
        press.time = Some(now + 1.0);
        let _ = task11_app_frame(ctx, app, press);
        let mut release = task11_screen_input(vec![task11_pointer_button(target, false)]);
        release.time = Some(now + 1.05);
        task11_app_frame(ctx, app, release)
    }

    fn task11_chrome_frame(
        ctx: &Context,
        tabs: &TabSet,
        state: &AppUiState,
        input: RawInput,
    ) -> (ChromeAction, Vec<egui::epaint::ClippedShape>) {
        let mut action = ChromeAction::None;
        let mut output = ctx.run_ui(input, |ui| {
            action = window_chrome(ui, tabs, state);
        });
        let shapes = std::mem::take(&mut output.shapes);
        output.textures_delta.clear();
        (action, shapes)
    }

    fn task11_click_plus(ctx: &Context, tabs: &TabSet, state: &AppUiState) -> ChromeAction {
        let _ = task11_chrome_frame(ctx, tabs, state, task11_screen_input(Vec::new()));
        let _ = task11_chrome_frame(ctx, tabs, state, task11_screen_input(Vec::new()));
        // Только три кнопки окна справа (138 px), «+» центрирована в w-155.
        let target = Pos2::new(1440.0 - 155.0, 19.0);
        let now = ctx.input(|input| input.time);
        let mut press = task11_screen_input(vec![
            Event::PointerMoved(target),
            task11_pointer_button(target, true),
        ]);
        press.time = Some(now + 1.0);
        let (press_action, _) = task11_chrome_frame(ctx, tabs, state, press);
        assert_eq!(press_action, ChromeAction::None);
        let mut release = task11_screen_input(vec![task11_pointer_button(target, false)]);
        release.time = Some(now + 1.05);
        let (action, _) = task11_chrome_frame(ctx, tabs, state, release);
        action
    }

    fn task11_encode_image(image: &DynamicImage, format: ImageFormat) -> Vec<u8> {
        let mut cursor = Cursor::new(Vec::new());
        image
            .write_to(&mut cursor, format)
            .unwrap_or_else(|error| panic!("test image must encode as {format:?}: {error}"));
        cursor.into_inner()
    }

    fn task11_rgb_fixture(format: ImageFormat) -> Vec<u8> {
        let image = RgbImage::from_pixel(8, 6, Rgb([220, 40, 90]));
        task11_encode_image(&DynamicImage::ImageRgb8(image), format)
    }

    fn task11_jpeg_bytes() -> Vec<u8> {
        task11_rgb_fixture(ImageFormat::Jpeg)
    }

    fn task11_webp_bytes() -> Vec<u8> {
        task11_rgb_fixture(ImageFormat::WebP)
    }

    fn task11_bmp_bytes() -> Vec<u8> {
        task11_rgb_fixture(ImageFormat::Bmp)
    }

    fn task11_gif_bytes() -> Vec<u8> {
        let mut bytes = Vec::new();
        {
            let mut encoder = image::codecs::gif::GifEncoder::new(&mut bytes);
            encoder
                .encode_frame(image::Frame::new(RgbaImage::from_pixel(
                    6,
                    4,
                    Rgba([220, 30, 30, 255]),
                )))
                .expect("GIF frame must encode");
        }
        bytes
    }

    fn task11_svg_bytes() -> Vec<u8> {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="24"
            viewBox="0 0 32 24"><rect width="32" height="24" fill="#336699"/></svg>"##;
        svg.to_vec()
    }

    fn task11_avif_bytes() -> Vec<u8> {
        encode_avif_rgba(&[180u8; 8 * 8 * 4], 8, 8).expect("AVIF encoding must succeed in tests")
    }

    // ------------------------------------------------------------------
    // Q11-01 / Q11-04: headless App::ui, модалки, глобальные Ctrl+S/O/N.
    // ------------------------------------------------------------------

    #[test]
    fn task11_app_ui_renders_demo_tab_headless_without_panicking() {
        let ctx = task11_frame_ctx();
        let mut app = GridMapApp::new_headless();
        let demo_id = app.tabs.active_id().expect("demo tab");
        let project_before = app.tabs.get(demo_id).expect("demo tab").project.clone();
        let _ = task11_app_frame(&ctx, &mut app, task11_screen_input(Vec::new()));
        let shapes = task11_app_frame(&ctx, &mut app, task11_screen_input(Vec::new()));
        let texts: Vec<String> = task11_text_positions(&shapes)
            .into_iter()
            .map(|(text, _, _)| text)
            .collect();
        for expected in [DEMO_TITLE, "Сохранить", "Загрузить", "Инспектор"]
        {
            assert!(
                texts.iter().any(|text| text == expected),
                "App::ui must paint «{expected}», painted: {texts:?}"
            );
        }
        assert!(app.last_viewport.width() > 0.0 && app.last_viewport.height() > 0.0);
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").project,
            project_before
        );
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").history.undo_len(),
            0
        );
        assert!(app.toasts.is_empty());
    }

    #[test]
    fn task11_app_ui_modal_blocks_keyboard_and_restores_input_after_close() {
        let ctx = task11_frame_ctx();
        let mut app = GridMapApp::new_headless();
        let demo_id = app.tabs.active_id().expect("demo tab");
        {
            let tab = app.tabs.get_mut(demo_id).expect("demo tab");
            tab.selection = Selection::Location(LocationId::from(DEMO_PASS_ID));
            tab.tool = Tool::Select;
        }
        assert!(set_project_title(
            app.tabs.get_mut(demo_id).expect("demo tab"),
            "Грязный атлас"
        ));
        let project_before = app.tabs.get(demo_id).expect("demo tab").project.clone();
        let selection_before = app.tabs.get(demo_id).expect("demo tab").selection.clone();
        let undo_before = app.tabs.get(demo_id).expect("demo tab").history.undo_len();
        let redo_before = app.tabs.get(demo_id).expect("demo tab").history.redo_len();

        app.open_save_dialog();
        assert!(app.save_dialog.open);
        let keys: [(Key, Modifiers); 15] = [
            (Key::Delete, Modifiers::NONE),
            (Key::Backspace, Modifiers::NONE),
            (Key::Z, Modifiers::CTRL),
            (Key::G, Modifiers::CTRL),
            (Key::F, Modifiers::NONE),
            (Key::V, Modifiers::NONE),
            (Key::H, Modifiers::NONE),
            (Key::P, Modifiers::NONE),
            (Key::R, Modifiers::NONE),
            (Key::T, Modifiers::NONE),
            (Key::OpenBracket, Modifiers::NONE),
            (Key::CloseBracket, Modifiers::NONE),
            (Key::Plus, Modifiers::NONE),
            (Key::Minus, Modifiers::NONE),
            (Key::Z, Modifiers::CTRL),
        ];
        for (key, modifiers) in keys {
            let input = task11_screen_input(task11_key_press(key, modifiers));
            let _ = task11_app_frame(&ctx, &mut app, input);
            let tab = app.tabs.get(demo_id).expect("demo tab");
            assert_eq!(
                tab.project, project_before,
                "{key:?} must not edit under save dialog"
            );
            assert_eq!(
                tab.selection, selection_before,
                "{key:?} must not change selection"
            );
            assert_eq!(tab.tool, Tool::Select, "{key:?} must not switch tool");
            assert_eq!(tab.history.undo_len(), undo_before);
            assert_eq!(tab.history.redo_len(), redo_before);
            assert!(app.save_dialog.open);
            assert_eq!(app.tabs.len(), 1);
            assert!(app.confirm.is_none());
            assert!(!app.exit_requested);
        }

        app.handle_save_action(&ctx, SaveDialogAction::Cancel);
        assert!(!app.save_dialog.open);
        app.request_exit(&ctx);
        assert!(app.confirm.is_some());
        for (key, modifiers) in [
            (Key::Delete, Modifiers::NONE),
            (Key::Z, Modifiers::CTRL),
            (Key::P, Modifiers::NONE),
            (Key::F, Modifiers::NONE),
        ] {
            let input = task11_screen_input(task11_key_press(key, modifiers));
            let _ = task11_app_frame(&ctx, &mut app, input);
            let tab = app.tabs.get(demo_id).expect("demo tab");
            assert_eq!(
                tab.project, project_before,
                "{key:?} must not edit under confirm"
            );
            assert_eq!(tab.selection, selection_before);
            assert_eq!(tab.tool, Tool::Select);
            assert_eq!(tab.history.undo_len(), undo_before);
            assert!(app.confirm.is_some());
            assert!(!app.exit_requested);
        }
        app.resolve_confirm(&ctx, ConfirmChoice::Cancel);
        assert!(app.confirm.is_none());

        // After the modals are closed the canvas receives input again.
        let input = task11_screen_input(task11_key_press(Key::P, Modifiers::NONE));
        let _ = task11_app_frame(&ctx, &mut app, input);
        assert_eq!(app.tabs.get(demo_id).expect("demo tab").tool, Tool::Point);
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").project,
            project_before
        );
        let input = task11_screen_input(task11_key_press(Key::Z, Modifiers::CTRL));
        let _ = task11_app_frame(&ctx, &mut app, input);
        let tab = app.tabs.get(demo_id).expect("demo tab");
        assert_eq!(
            tab.project.title, DEMO_TITLE,
            "Ctrl+Z works after modal closes"
        );
        assert_eq!(tab.history.undo_len(), 0);
    }

    #[test]
    fn task11_app_ui_ctrl_n_creates_tab_and_ctrl_s_opens_save_dialog() {
        let ctx = task11_frame_ctx();
        let mut app = GridMapApp::new_headless();
        let demo_id = app.tabs.active_id().expect("demo tab");
        let _ = task11_app_frame(&ctx, &mut app, task11_screen_input(Vec::new()));
        let input = task11_screen_input(task11_key_press(Key::N, Modifiers::CTRL));
        let _ = task11_app_frame(&ctx, &mut app, input);
        assert_eq!(app.tabs.len(), 2);
        let new_id = app.tabs.active_id().expect("new tab");
        assert_ne!(new_id, demo_id);
        assert_eq!(
            app.tabs.active().expect("new tab").project.title,
            "Новый атлас"
        );
        let input = task11_screen_input(task11_key_press(Key::S, Modifiers::CTRL));
        let _ = task11_app_frame(&ctx, &mut app, input);
        assert!(app.save_dialog.open);
        assert_eq!(app.save_dialog.tab_id, Some(new_id));
        assert_eq!(app.save_dialog.title, "Новый атлас");
        assert_eq!(app.save_dialog.mode, SaveMode::NewFile);
    }

    #[test]
    fn task11_take_global_shortcuts_consumes_ctrl_s_o_n_and_ignores_other_events() {
        let ctx = Context::default();
        let alt_ctrl = Modifiers {
            ctrl: true,
            alt: true,
            ..Modifiers::NONE
        };
        let events = vec![
            task11_key_event(Key::S, true, false, Modifiers::CTRL),
            task11_key_event(Key::O, true, false, Modifiers::CTRL),
            task11_key_event(Key::N, true, false, Modifiers::COMMAND),
            task11_key_event(Key::Z, true, false, Modifiers::CTRL),
            task11_key_event(Key::S, true, false, Modifiers::NONE),
            task11_key_event(Key::S, true, false, alt_ctrl),
        ];
        let (shortcuts, remaining) = task11_run_in_ui(&ctx, task11_screen_input(events), |ui| {
            let shortcuts = take_global_shortcuts(ui.ctx());
            let again = take_global_shortcuts(ui.ctx());
            assert_eq!(again, GlobalShortcuts::default());
            let remaining = ui.ctx().input(|input| input.events.clone());
            (shortcuts, remaining)
        });
        assert_eq!(
            shortcuts,
            GlobalShortcuts {
                save: true,
                open: true,
                new_tab: true,
            }
        );
        assert!(!shortcuts.is_empty());
        assert_eq!(
            remaining.len(),
            3,
            "only unrelated key events stay unconsumed"
        );

        let repeat = vec![task11_key_event(Key::S, true, true, Modifiers::CTRL)];
        let (shortcuts, remaining) = task11_run_in_ui(&ctx, task11_screen_input(repeat), |ui| {
            let shortcuts = take_global_shortcuts(ui.ctx());
            let remaining = ui.ctx().input(|input| input.events.clone());
            (shortcuts, remaining)
        });
        assert_eq!(shortcuts, GlobalShortcuts::default());
        assert!(shortcuts.is_empty());
        assert_eq!(remaining.len(), 1, "auto-repeat events are not consumed");
    }

    #[test]
    fn task11_handle_global_shortcuts_commits_inline_and_gates_under_modal() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless();
        let demo_id = app.tabs.active_id().expect("demo tab");
        let pass_id = LocationId::from(DEMO_PASS_ID);
        {
            let tab = app.tabs.get_mut(demo_id).expect("demo tab");
            assert!(begin_inline_edit(
                tab,
                InlineTarget::LocationTitle(pass_id.clone())
            ));
            assert!(update_inline_edit(tab, "Новое имя перевала"));
            assert_eq!(
                task11_location(tab, DEMO_PASS_ID).title,
                "Новое имя перевала"
            );
            assert!(tab.inline_edit.is_some());
            assert!(tab.history.in_transaction());
        }
        let shortcuts = task11_run_in_ui(
            &ctx,
            task11_screen_input(task11_key_press(Key::S, Modifiers::CTRL)),
            |ui| app.handle_global_shortcuts(ui.ctx()),
        );
        assert_eq!(
            shortcuts,
            GlobalShortcuts {
                save: true,
                open: false,
                new_tab: false,
            }
        );
        assert!(app.save_dialog.open);
        assert_eq!(app.save_dialog.tab_id, Some(demo_id));
        assert_eq!(app.save_dialog.title, DEMO_TITLE);
        assert_eq!(app.save_dialog.file_name, "zemli-semi-vetrov");
        assert_eq!(app.save_dialog.mode, SaveMode::NewFile);
        {
            let tab = app.tabs.get(demo_id).expect("demo tab");
            assert!(tab.inline_edit.is_none());
            assert!(!tab.history.in_transaction());
            assert_eq!(tab.history.undo_len(), 1);
            assert_eq!(
                task11_location(tab, DEMO_PASS_ID).title,
                "Новое имя перевала"
            );
        }

        // Ctrl+N with an active inline edit commits it on the old tab, then adds a tab.
        let mut app = GridMapApp::new_headless();
        let demo_id = app.tabs.active_id().expect("demo tab");
        {
            let tab = app.tabs.get_mut(demo_id).expect("demo tab");
            assert!(begin_inline_edit(tab, InlineTarget::LocationTitle(pass_id)));
            assert!(update_inline_edit(tab, "Второе имя"));
        }
        let shortcuts = task11_run_in_ui(
            &ctx,
            task11_screen_input(task11_key_press(Key::N, Modifiers::CTRL)),
            |ui| app.handle_global_shortcuts(ui.ctx()),
        );
        assert_eq!(
            shortcuts,
            GlobalShortcuts {
                save: false,
                open: false,
                new_tab: true,
            }
        );
        assert_eq!(app.tabs.len(), 2);
        let new_id = app.tabs.active_id().expect("new tab");
        assert_ne!(new_id, demo_id);
        assert_eq!(
            app.tabs.active().expect("new tab").project.title,
            "Новый атлас"
        );
        {
            let old = app.tabs.get(demo_id).expect("old tab");
            assert!(old.inline_edit.is_none());
            assert!(!old.history.in_transaction());
            assert_eq!(old.history.undo_len(), 1);
            assert_eq!(task11_location(old, DEMO_PASS_ID).title, "Второе имя");
        }

        // Under an open modal S/O/N are consumed but no action (and no rfd dialog) fires.
        let mut app = GridMapApp::new_headless();
        app.open_save_dialog();
        app.save_dialog.error = Some("keep".to_owned());
        let events = vec![
            task11_key_event(Key::S, true, false, Modifiers::CTRL),
            task11_key_event(Key::O, true, false, Modifiers::CTRL),
            task11_key_event(Key::N, true, false, Modifiers::CTRL),
        ];
        let remaining = task11_run_in_ui(&ctx, task11_screen_input(events), |ui| {
            let _ = app.handle_global_shortcuts(ui.ctx());
            ui.ctx().input(|input| input.events.clone())
        });
        assert!(
            remaining.is_empty(),
            "shortcut events are consumed under modal"
        );
        assert!(app.save_dialog.open);
        assert_eq!(app.save_dialog.error.as_deref(), Some("keep"));
        assert_eq!(app.tabs.len(), 1);
        assert!(app.toasts.is_empty());
        assert!(!app.exit_requested);
    }

    #[test]
    fn task11_any_modal_open_covers_all_modal_kinds_but_not_route_calculator() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless();
        assert!(!app.any_modal_open());
        app.open_save_dialog();
        assert!(app.any_modal_open());
        app.handle_save_action(&ctx, SaveDialogAction::Cancel);
        assert!(!app.any_modal_open());
        app.ui.shortcuts_open = true;
        assert!(app.any_modal_open());
        app.ui.shortcuts_open = false;
        app.ui.about_open = true;
        assert!(app.any_modal_open());
        app.ui.about_open = false;
        app.error = Some(ErrorDialog::new("Ошибка", "Текст"));
        assert!(app.any_modal_open());
        app.error = None;
        assert!(!app.any_modal_open());
        let demo_id = app.tabs.active_id().expect("demo tab");
        assert!(set_project_title(
            app.tabs.get_mut(demo_id).expect("demo tab"),
            "Грязный"
        ));
        app.request_exit(&ctx);
        assert!(app.confirm.is_some());
        assert!(app.any_modal_open());
        app.resolve_confirm(&ctx, ConfirmChoice::Cancel);
        assert!(!app.any_modal_open());
        app.toggle_route_calculator();
        assert!(!app.any_modal_open(), "route calculator is not a modal");
    }

    // ------------------------------------------------------------------
    // Q11-06: fresh-подтверждение удаления из инспектора.
    // ------------------------------------------------------------------

    #[test]
    fn task11_inspector_delete_fresh_requires_next_frame_enter_to_confirm() {
        let ctx = task11_frame_ctx();
        let mut tab = super::tab();
        let mut state = CanvasState::new();
        let location_id = super::loc_id("loc-a");
        let outcome = request_inspector_delete(
            &mut tab,
            &mut state,
            InspectorDeleteRequest::Location(location_id.clone()),
        );
        assert!(outcome.repaint);
        assert!(state.pending_delete.is_some());
        assert!(
            state.pending_delete_fresh,
            "inspector delete must mark pending as fresh"
        );
        let project_before = tab.project.clone();

        // Enter in the same frame is ignored: the first call only consumes the fresh flag.
        let same_frame = task11_run_in_ui(
            &ctx,
            task11_screen_input(vec![task11_key_event(
                Key::Enter,
                true,
                false,
                Modifiers::NONE,
            )]),
            |ui| show_delete_confirmation(ui.ctx(), &mut tab, &mut state),
        );
        assert_eq!(same_frame, InputOutcome::default());
        assert!(!state.pending_delete_fresh);
        assert!(state.pending_delete.is_some());
        assert_eq!(tab.project, project_before);
        assert_eq!(tab.history.undo_len(), 0);

        // Key release alone does nothing.
        let release = task11_run_in_ui(
            &ctx,
            task11_screen_input(vec![task11_key_event(
                Key::Enter,
                false,
                false,
                Modifiers::NONE,
            )]),
            |ui| show_delete_confirmation(ui.ctx(), &mut tab, &mut state),
        );
        assert_eq!(release, InputOutcome::default());
        assert!(state.pending_delete.is_some());
        assert_eq!(tab.project, project_before);

        // A separate Enter press in the next frame confirms the deletion.
        let confirmed = task11_run_in_ui(
            &ctx,
            task11_screen_input(vec![task11_key_event(
                Key::Enter,
                true,
                false,
                Modifiers::NONE,
            )]),
            |ui| show_delete_confirmation(ui.ctx(), &mut tab, &mut state),
        );
        assert!(confirmed.repaint);
        assert!(confirmed.toast.is_some());
        assert!(state.pending_delete.is_none());
        assert!(
            tab.project
                .locations
                .iter()
                .all(|location| location.id != location_id)
        );
        assert_eq!(tab.history.undo_len(), 1);

        // Anchor with an attached path uses the same fresh contract (Space confirms next).
        let mut tab = super::tab();
        let mut state = CanvasState::new();
        let anchor_id = super::pin("pin-a");
        let outcome = request_inspector_delete(
            &mut tab,
            &mut state,
            InspectorDeleteRequest::Anchor(anchor_id.clone()),
        );
        assert!(outcome.repaint);
        assert!(state.pending_delete_fresh);
        let project_before = tab.project.clone();
        let same_frame = task11_run_in_ui(
            &ctx,
            task11_screen_input(vec![task11_key_event(
                Key::Space,
                true,
                false,
                Modifiers::NONE,
            )]),
            |ui| show_delete_confirmation(ui.ctx(), &mut tab, &mut state),
        );
        assert_eq!(same_frame, InputOutcome::default());
        assert!(state.pending_delete.is_some());
        assert_eq!(tab.project, project_before);
        let release = task11_run_in_ui(
            &ctx,
            task11_screen_input(vec![task11_key_event(
                Key::Space,
                false,
                false,
                Modifiers::NONE,
            )]),
            |ui| show_delete_confirmation(ui.ctx(), &mut tab, &mut state),
        );
        assert_eq!(release, InputOutcome::default());
        assert!(state.pending_delete.is_some());
        assert_eq!(tab.project, project_before);
        let confirmed = task11_run_in_ui(
            &ctx,
            task11_screen_input(vec![task11_key_event(
                Key::Space,
                true,
                false,
                Modifiers::NONE,
            )]),
            |ui| show_delete_confirmation(ui.ctx(), &mut tab, &mut state),
        );
        assert!(confirmed.repaint);
        assert!(state.pending_delete.is_none());
        assert!(
            tab.project
                .locations
                .iter()
                .flat_map(|location| location.anchors.iter())
                .all(|anchor| anchor.id != anchor_id)
        );
        assert!(tab.project.paths.is_empty());
        assert_eq!(tab.history.undo_len(), 1);
    }

    // ------------------------------------------------------------------
    // Q11-02: multi-dirty цикл сохранения при выходе.
    // ------------------------------------------------------------------

    fn task11_save_to(
        ctx: &Context,
        app: &mut GridMapApp,
        tab_id: TabId,
        path: PathBuf,
        name: &str,
        title: &str,
    ) {
        let target = SaveTarget {
            path,
            mode: SaveMode::NewFile,
            name: name.to_owned(),
        };
        app.handle_save_action(
            ctx,
            SaveDialogAction::Save {
                tab_id,
                target,
                title: title.to_owned(),
            },
        );
    }

    #[test]
    fn task11_request_exit_saves_all_dirty_tabs_one_by_one_then_exits() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = GridMapApp::new_headless();
        let first_id = app.tabs.active_id().expect("demo tab");
        assert!(set_project_title(
            app.tabs.get_mut(first_id).expect("first tab"),
            "Первый"
        ));
        app.new_tab();
        let second_id = app.tabs.active_id().expect("second tab");
        assert!(set_project_title(
            app.tabs.get_mut(second_id).expect("second tab"),
            "Второй"
        ));
        app.new_tab();
        let third_id = app.tabs.active_id().expect("third tab");
        assert!(set_project_title(
            app.tabs.get_mut(third_id).expect("third tab"),
            "Третий"
        ));
        assert_eq!(app.tabs.len(), 3);

        app.request_exit(&ctx);
        let dialog = app.confirm.clone().expect("dirty tabs must ask");
        assert_eq!(
            dialog.action,
            ConfirmAction::CloseWindow {
                dirty_titles: vec![
                    "Третий".to_owned(),
                    "Первый".to_owned(),
                    "Второй".to_owned()
                ],
            }
        );
        assert!(!app.exit_requested);

        // Save active «Третий».
        app.resolve_confirm(&ctx, ConfirmChoice::Save);
        assert!(app.save_dialog.open);
        assert_eq!(app.save_dialog.tab_id, Some(third_id));
        assert_eq!(app.save_dialog.title, "Третий");
        let third_path = dir.path().join("third.gridmap");
        task11_save_to(
            &ctx,
            &mut app,
            third_id,
            third_path.clone(),
            "third.gridmap",
            "Третий",
        );
        assert!(third_path.is_file());
        assert!(
            !app.exit_requested,
            "remaining dirty tabs must be confirmed again"
        );
        assert!(!app.save_dialog.open);
        let dialog = app.confirm.clone().expect("remaining dirty tabs must ask");
        assert_eq!(
            dialog.action,
            ConfirmAction::CloseWindow {
                dirty_titles: vec!["Первый".to_owned(), "Второй".to_owned()],
            }
        );
        assert!(app.save_dialog.tab_id.is_some());
        assert!(
            app.tabs
                .get(third_id)
                .expect("third tab")
                .current_path
                .is_some()
        );
        assert!(!app.tabs.get(third_id).expect("third tab").dirty());

        // Second step saves the first remaining dirty tab «Первый».
        app.resolve_confirm(&ctx, ConfirmChoice::Save);
        assert_eq!(app.tabs.active_id(), Some(first_id));
        assert!(app.save_dialog.open);
        assert_eq!(app.save_dialog.tab_id, Some(first_id));
        assert_eq!(app.save_dialog.title, "Первый");
        let first_path = dir.path().join("first.gridmap");
        task11_save_to(
            &ctx,
            &mut app,
            first_id,
            first_path.clone(),
            "first.gridmap",
            "Первый",
        );
        assert!(first_path.is_file());
        assert!(!app.exit_requested);
        let dialog = app.confirm.clone().expect("last dirty tab must ask");
        assert_eq!(
            dialog.action,
            ConfirmAction::CloseWindow {
                dirty_titles: vec!["Второй".to_owned()],
            }
        );

        // Third step saves «Второй»; no dirty tabs remain, so the app finally exits.
        app.resolve_confirm(&ctx, ConfirmChoice::Save);
        assert_eq!(app.tabs.active_id(), Some(second_id));
        assert!(app.save_dialog.open);
        assert_eq!(app.save_dialog.tab_id, Some(second_id));
        assert_eq!(app.save_dialog.title, "Второй");
        let second_path = dir.path().join("second.gridmap");
        task11_save_to(
            &ctx,
            &mut app,
            second_id,
            second_path.clone(),
            "second.gridmap",
            "Второй",
        );
        assert!(second_path.is_file(), "all three dirty tabs must be saved");
        assert!(app.exit_requested);
        assert!(app.confirm.is_none());
        assert!(!app.save_dialog.open);
        assert!(app.pending_after_save.is_none());
        assert_eq!(app.tabs.len(), 3);
        for (tab_id, title) in [
            (first_id, "Первый"),
            (second_id, "Второй"),
            (third_id, "Третий"),
        ] {
            let tab = app.tabs.get(tab_id).expect("saved tab");
            assert_eq!(tab.project.title, title);
            assert_eq!(tab.save_state(), SaveState::Saved);
            assert!(!tab.dirty());
            assert!(tab.current_path.is_some());
        }
        assert_eq!(
            read_project_file(&first_path)
                .expect("first loads")
                .project
                .title,
            "Первый"
        );
        assert_eq!(
            read_project_file(&second_path)
                .expect("second loads")
                .project
                .title,
            "Второй"
        );
        assert_eq!(
            read_project_file(&third_path)
                .expect("third loads")
                .project
                .title,
            "Третий"
        );
        assert_eq!(
            app.toasts
                .last()
                .map(|toast| (toast.kind, toast.message.as_str())),
            Some((ToastKind::Success, "Атлас сохранён: second.gridmap"))
        );
    }

    #[test]
    fn task11_request_exit_cancel_on_second_confirmation_keeps_remaining_dirty_tabs() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = GridMapApp::new_headless();
        let demo_id = app.tabs.active_id().expect("demo tab");
        assert!(set_project_title(
            app.tabs.get_mut(demo_id).expect("demo tab"),
            "Первый"
        ));
        app.new_tab();
        let second_id = app.tabs.active_id().expect("second tab");
        assert!(set_project_title(
            app.tabs.get_mut(second_id).expect("second tab"),
            "Второй"
        ));
        app.request_exit(&ctx);
        let dialog = app.confirm.clone().expect("dirty tabs must ask");
        assert_eq!(
            dialog.action,
            ConfirmAction::CloseWindow {
                dirty_titles: vec!["Второй".to_owned(), "Первый".to_owned()],
            }
        );
        app.resolve_confirm(&ctx, ConfirmChoice::Save);
        let second_path = dir.path().join("second.gridmap");
        task11_save_to(
            &ctx,
            &mut app,
            second_id,
            second_path.clone(),
            "second.gridmap",
            "Второй",
        );
        assert!(second_path.is_file());
        assert!(!app.exit_requested);
        let dialog = app.confirm.clone().expect("remaining dirty must ask");
        assert_eq!(
            dialog.action,
            ConfirmAction::CloseWindow {
                dirty_titles: vec!["Первый".to_owned()],
            }
        );

        app.resolve_confirm(&ctx, ConfirmChoice::Cancel);
        assert!(app.confirm.is_none());
        assert!(
            !app.exit_requested,
            "Cancel on the second step must not exit"
        );
        assert!(!app.save_dialog.open);
        assert_eq!(app.tabs.len(), 2);
        let demo = app.tabs.get(demo_id).expect("demo tab");
        assert!(demo.dirty(), "unsaved tab stays dirty");
        assert_eq!(demo.current_path, None);
        let second = app.tabs.get(second_id).expect("second tab");
        assert!(!second.dirty());
        assert_eq!(second.current_path, Some(second_path));

        app.request_exit(&ctx);
        let dialog = app
            .confirm
            .clone()
            .expect("only remaining dirty tab is listed");
        assert_eq!(
            dialog.action,
            ConfirmAction::CloseWindow {
                dirty_titles: vec!["Первый".to_owned()],
            }
        );
        app.resolve_confirm(&ctx, ConfirmChoice::Cancel);
        assert!(!app.exit_requested);
    }

    #[test]
    fn task11_request_exit_confirm_on_second_confirmation_exits_without_saving_rest() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = GridMapApp::new_headless();
        let demo_id = app.tabs.active_id().expect("demo tab");
        assert!(set_project_title(
            app.tabs.get_mut(demo_id).expect("demo tab"),
            "Первый"
        ));
        app.new_tab();
        let second_id = app.tabs.active_id().expect("second tab");
        assert!(set_project_title(
            app.tabs.get_mut(second_id).expect("second tab"),
            "Второй"
        ));
        app.request_exit(&ctx);
        app.resolve_confirm(&ctx, ConfirmChoice::Save);
        let second_path = dir.path().join("second.gridmap");
        task11_save_to(
            &ctx,
            &mut app,
            second_id,
            second_path.clone(),
            "second.gridmap",
            "Второй",
        );
        assert!(second_path.is_file());
        assert!(!app.exit_requested);
        let dialog = app.confirm.clone().expect("remaining dirty must ask");
        assert_eq!(
            dialog.action,
            ConfirmAction::CloseWindow {
                dirty_titles: vec!["Первый".to_owned()],
            }
        );

        app.resolve_confirm(&ctx, ConfirmChoice::Confirm);
        assert!(app.exit_requested);
        assert!(app.confirm.is_none());
        assert!(!app.save_dialog.open);
        let demo = app.tabs.get(demo_id).expect("demo tab");
        assert!(demo.dirty());
        assert_eq!(demo.current_path, None, "remaining tab was not saved");
        assert!(!dir.path().join("first.gridmap").exists());
        let entries: Vec<_> = std::fs::read_dir(dir.path())
            .expect("tempdir readable")
            .map(|entry| entry.expect("entry").file_name())
            .collect();
        assert_eq!(entries, vec![std::ffi::OsString::from("second.gridmap")]);
    }

    // ------------------------------------------------------------------
    // Q11-03: ограниченное чтение файла изображения.
    // ------------------------------------------------------------------

    #[test]
    fn task11_read_image_file_bounded_rejects_oversized_sparse_file_before_reading() {
        let dir = tempfile::tempdir().expect("tempdir");
        let huge_path = dir.path().join("huge.png");
        let file = std::fs::File::create(&huge_path).expect("sparse file must be created");
        file.set_len((MAX_IMAGE_BYTES + 1) as u64)
            .expect("sparse file must extend");
        drop(file);
        assert_eq!(
            std::fs::metadata(&huge_path).expect("metadata").len(),
            (MAX_IMAGE_BYTES + 1) as u64
        );
        let error = read_image_file_bounded(&huge_path)
            .expect_err("oversized file must be rejected by metadata before reading");
        assert!(error.contains("превышает лимит"));
        assert!(error.contains(&MAX_IMAGE_BYTES.to_string()));
        assert!(error.contains(&(MAX_IMAGE_BYTES + 1).to_string()));

        let mut app = GridMapApp::new_headless();
        let report = app.import_image_files(std::slice::from_ref(&huge_path));
        assert_eq!(report.queued, 0);
        assert_eq!(report.errors.len(), 1);
        assert!(report.has_errors());
        assert!(report.errors[0].contains("huge.png"));
        assert!(report.errors[0].contains("превышает лимит"));
        assert!(app.pending_imports.is_empty());
        assert_eq!(app.worker_pool.active_jobs(), 0);
        assert_eq!(app.tabs.active().expect("demo").assets.len(), 3);
        assert_eq!(app.tabs.active().expect("demo").project.locations.len(), 3);
        assert!(app.toasts.is_empty());
        assert!(app.error.is_none());

        let small_path = dir.path().join("small.png");
        let bytes = task11_png_bytes();
        std::fs::write(&small_path, &bytes).expect("small PNG must be written");
        assert_eq!(
            read_image_file_bounded(&small_path).expect("small file must be read"),
            bytes
        );
        let missing = dir.path().join("missing.png");
        assert!(read_image_file_bounded(&missing).is_err());

        let bad_path = dir.path().join("bad.bin");
        std::fs::write(&bad_path, b"not an image").expect("bad file must be written");
        let report = app.import_image_files(&[bad_path, small_path]);
        assert_eq!(report.queued, 1);
        assert_eq!(report.errors.len(), 1);
        assert!(report.has_errors());
        assert!(report.errors[0].contains("bad.bin"));
        assert!(report.errors[0].contains("неподдерживаемый формат"));
        assert_eq!(app.pending_imports.len(), 1);
        assert_eq!(app.tabs.active().expect("demo").project.locations.len(), 3);
        assert!(app.worker_pool.wait_idle(Duration::from_secs(30)));
    }

    // ------------------------------------------------------------------
    // Q11-05 / Q11-15: канонический sniff и импорт всех форматов.
    // ------------------------------------------------------------------

    #[test]
    fn task11_sniff_image_media_type_recognizes_supported_formats_and_rejects_garbage() {
        assert_eq!(
            sniff_image_media_type(&task11_png_bytes()),
            Some("image/png")
        );
        assert_eq!(
            sniff_image_media_type(&task11_jpeg_bytes()),
            Some("image/jpeg")
        );
        assert_eq!(
            sniff_image_media_type(&task11_webp_bytes()),
            Some("image/webp")
        );
        assert_eq!(
            sniff_image_media_type(&task11_gif_bytes()),
            Some("image/gif")
        );
        assert_eq!(
            sniff_image_media_type(&task11_bmp_bytes()),
            Some("image/bmp")
        );
        assert_eq!(
            sniff_image_media_type(&task11_svg_bytes()),
            Some("image/svg+xml")
        );
        let mut svg_with_bom = b"\xEF\xBB\xBF  ".to_vec();
        svg_with_bom.extend_from_slice(&task11_svg_bytes());
        assert_eq!(sniff_image_media_type(&svg_with_bom), Some("image/svg+xml"));
        assert_eq!(
            sniff_image_media_type(&task11_avif_bytes()),
            Some("image/avif")
        );
        assert_eq!(sniff_image_media_type(b"GIF87a"), Some("image/gif"));
        assert_eq!(sniff_image_media_type(b"GIF89a"), Some("image/gif"));
        assert_eq!(
            sniff_image_media_type(b"RIFF\0\0\0\0WEBP"),
            Some("image/webp")
        );
        assert_eq!(sniff_image_media_type(b"BM"), Some("image/bmp"));
        assert_eq!(sniff_image_media_type(&[]), None);
        assert_eq!(sniff_image_media_type(b"not an image at all"), None);
        assert_eq!(
            sniff_image_media_type(b"<html><body>no svg</body></html>"),
            None
        );
    }

    #[test]
    fn task11_import_image_bytes_accepts_all_supported_formats_with_matching_data_urls() {
        let ctx = Context::default();
        let formats = [
            ("PNG", task11_png_bytes(), "data:image/png;base64,"),
            ("JPEG", task11_jpeg_bytes(), "data:image/jpeg;base64,"),
            ("WebP", task11_webp_bytes(), "data:image/webp;base64,"),
            ("GIF", task11_gif_bytes(), "data:image/gif;base64,"),
            ("BMP", task11_bmp_bytes(), "data:image/bmp;base64,"),
            ("SVG", task11_svg_bytes(), "data:image/svg+xml;base64,"),
            ("AVIF", task11_avif_bytes(), "data:image/avif;base64,"),
        ];
        for (name, bytes, prefix) in formats {
            let mut app = GridMapApp::new_headless();
            let demo_id = app.tabs.active_id().expect("demo tab");
            let location_id = app
                .import_image_bytes(&bytes, name)
                .unwrap_or_else(|error| panic!("{name} import failed: {error}"));
            let tab = app.tabs.get(demo_id).expect("demo tab");
            assert_eq!(tab.project.locations.len(), 4, "{name} adds a location");
            assert_eq!(
                tab.history.undo_len(),
                1,
                "{name} records one history entry"
            );
            let location = tab
                .project
                .locations
                .iter()
                .find(|location| location.id == location_id)
                .expect("imported location");
            assert_eq!(location.title, name);
            let asset_id = location.image.clone();
            {
                let asset = tab.assets.get(&asset_id).expect("imported asset");
                assert!(
                    asset.original_data_url.starts_with(prefix),
                    "{name} data URL prefix, got {}",
                    asset.original_data_url.chars().take(40).collect::<String>()
                );
                assert!(
                    asset.width > 0 && asset.height > 0,
                    "{name} decoded dimensions"
                );
                if name == "AVIF" {
                    assert_eq!(asset.status, AssetStatus::Ready);
                    assert_eq!(
                        asset.avif_data_url.as_deref(),
                        Some(asset.original_data_url.as_str())
                    );
                } else {
                    assert_eq!(asset.status, AssetStatus::Encoding);
                    assert_eq!(asset.avif_data_url, None);
                }
            }
            if name == "AVIF" {
                assert_eq!(app.active_encoding(), None);
                assert_eq!(app.encoding.get(&demo_id), None);
                assert_eq!(app.worker_pool.active_jobs(), 0);
            } else {
                assert_eq!(
                    app.active_encoding(),
                    Some((0, 1)),
                    "{name} starts encoding"
                );
                assert!(
                    app.worker_pool.wait_idle(Duration::from_secs(30)),
                    "{name} AVIF encoding must finish"
                );
                app.poll_worker_events(&ctx);
                let asset = app
                    .tabs
                    .get(demo_id)
                    .expect("demo tab")
                    .assets
                    .get(&asset_id)
                    .expect("imported asset")
                    .clone();
                assert_eq!(asset.status, AssetStatus::Ready, "{name} becomes Ready");
                assert!(
                    asset
                        .avif_data_url
                        .as_deref()
                        .is_some_and(|url| url.starts_with("data:image/avif;base64,")),
                    "{name} AVIF data URL"
                );
                assert!(asset.thumbnail.is_some(), "{name} thumbnail");
                assert_eq!(app.active_encoding(), None);
                assert_eq!(app.encoding.get(&demo_id), None);
            }
        }
    }

    // ------------------------------------------------------------------
    // Q11-14: строгий tab_id в handle_save_action / show_modals.
    // ------------------------------------------------------------------

    #[test]
    fn task11_handle_save_action_missing_tab_id_does_not_save_active_tab() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = GridMapApp::new_headless();
        let demo_id = app.tabs.active_id().expect("demo tab");
        assert!(set_project_title(
            app.tabs.get_mut(demo_id).expect("demo tab"),
            "Активная вкладка"
        ));
        app.recent_folders = vec![dir.path().to_path_buf()];
        app.open_save_dialog();
        assert!(app.save_dialog.open);
        app.pending_after_save = Some(ConfirmAction::CloseTab(demo_id));
        let project_before = app.tabs.get(demo_id).expect("demo tab").project.clone();
        let history_before = app.tabs.get(demo_id).expect("demo tab").history.undo_len();
        let target = SaveTarget {
            path: dir.path().join("missing-tab.gridmap"),
            mode: SaveMode::NewFile,
            name: "missing-tab.gridmap".to_owned(),
        };
        app.handle_save_action(
            &ctx,
            SaveDialogAction::Save {
                tab_id: TabId::new(9999),
                target: target.clone(),
                title: "Чужое имя".to_owned(),
            },
        );
        assert!(
            !target.path.exists(),
            "missing tab_id must not write a file"
        );
        assert!(!app.save_dialog.open, "dialog closes for missing tab");
        assert_eq!(app.save_dialog.error, None);
        assert!(app.pending_after_save.is_none());
        assert_eq!(app.tabs.len(), 1);
        let tab = app.tabs.get(demo_id).expect("demo tab");
        assert_eq!(tab.project, project_before, "active tab stays untouched");
        assert_eq!(tab.current_path, None);
        assert_eq!(tab.saved_snapshot, None);
        assert_eq!(tab.history.undo_len(), history_before);
        assert!(tab.dirty());
        assert_eq!(
            app.toasts
                .last()
                .map(|toast| (toast.kind, toast.message.as_str())),
            Some((ToastKind::Alert, "Вкладка для сохранения больше не открыта"))
        );
        assert!(app.error.is_none());
        assert_eq!(app.recent_folders.first(), Some(&dir.path().to_path_buf()));
    }

    #[test]
    fn task11_show_modals_closes_save_dialog_for_missing_or_none_tab_id() {
        let ctx = task11_frame_ctx();
        let mut app = GridMapApp::new_headless();
        let _ = task11_app_frame(&ctx, &mut app, task11_screen_input(Vec::new()));
        app.open_save_dialog();
        assert!(app.save_dialog.open);
        app.save_dialog.tab_id = Some(TabId::new(9999));
        let _ = task11_app_frame(&ctx, &mut app, task11_screen_input(Vec::new()));
        assert!(!app.save_dialog.open, "dialog for missing tab closes");
        assert!(app.toasts.is_empty());
        assert!(app.error.is_none());

        app.open_save_dialog();
        assert!(app.save_dialog.open);
        app.save_dialog.tab_id = None;
        let _ = task11_app_frame(&ctx, &mut app, task11_screen_input(Vec::new()));
        assert!(!app.save_dialog.open, "dialog without tab_id closes");
        assert_eq!(app.tabs.len(), 1);
        assert!(app.toasts.is_empty());
    }

    #[test]
    fn task11_show_modals_saves_tab_by_save_dialog_tab_id_not_active_tab() {
        let ctx = task11_frame_ctx();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = GridMapApp::new_headless();
        let demo_id = app.tabs.active_id().expect("demo tab");
        assert!(set_project_title(
            app.tabs.get_mut(demo_id).expect("demo tab"),
            "Фоновая"
        ));
        app.new_tab();
        let active_id = app.tabs.active_id().expect("new active tab");
        assert_ne!(active_id, demo_id);
        let active_project_before = app.tabs.get(active_id).expect("active tab").project.clone();
        let folder = dir.path().to_path_buf();
        app.save_dialog.open_for(
            app.tabs.get(demo_id).expect("demo tab"),
            std::slice::from_ref(&folder),
            None,
        );
        assert!(app.save_dialog.open);
        assert_eq!(app.save_dialog.tab_id, Some(demo_id));
        assert_eq!(app.save_dialog.mode, SaveMode::NewFile);
        app.save_dialog.file_name = "background-modal".to_owned();

        let _ = task11_click_app_label(&ctx, &mut app, "Создать и сохранить");
        let saved_path = folder.join("background-modal.gridmap");
        assert!(
            saved_path.is_file(),
            "modal must save its own tab by tab_id"
        );
        assert!(!app.save_dialog.open);
        {
            let demo = app.tabs.get(demo_id).expect("demo tab");
            assert_eq!(demo.project.title, "Фоновая");
            assert_eq!(demo.current_path, Some(saved_path.clone()));
            assert_eq!(demo.save_state(), SaveState::Saved);
            assert!(!demo.dirty());
        }
        {
            let active = app.tabs.get(active_id).expect("active tab");
            assert_eq!(active.project, active_project_before);
            assert_eq!(active.current_path, None);
            assert_eq!(active.saved_snapshot, None);
        }
        assert_eq!(
            app.tabs.active_id(),
            Some(active_id),
            "active tab stays active"
        );
        let loaded = read_project_file(&saved_path).expect("saved background tab loads");
        assert_eq!(loaded.project.title, "Фоновая");
    }

    // ------------------------------------------------------------------
    // Q11-07: асинхронный импорт (Pending → Decoded → AVIF).
    // ------------------------------------------------------------------

    #[test]
    fn task11_register_pending_and_async_import_decode_then_encode_flow() {
        let ctx = Context::default();
        let mut store = AssetStore::default();
        let bytes = task11_png_bytes();
        let data_url = encode_data_url("image/png", &bytes);
        let asset_id = register_pending_image_from_bytes(&mut store, &data_url, &bytes)
            .expect("pending PNG must register without decoding");
        assert_eq!(asset_id, asset_id_for_bytes(&bytes));
        {
            let asset = store.get(&asset_id).expect("pending asset");
            assert_eq!(asset.status, AssetStatus::Pending);
            assert_eq!((asset.width, asset.height), (0, 0));
            assert_eq!(asset.thumbnail, None);
            assert_eq!(asset.avif_data_url, None);
            assert_eq!(asset.original_data_url, data_url);
        }
        assert_eq!(
            register_pending_image_from_bytes(&mut store, &data_url, &bytes)
                .expect("dedup returns existing id"),
            asset_id
        );
        assert_eq!(store.len(), 1, "identical bytes reuse pending asset");
        assert!(matches!(
            register_pending_image_from_bytes(&mut store, "data:image/png;base64,", &[]),
            Err(DecodeError::Empty)
        ));
        assert!(matches!(
            register_pending_image_from_bytes(
                &mut store,
                "data:image/png;base64,",
                b"not an image"
            ),
            Err(DecodeError::UnsupportedFormat(_))
        ));
        let huge = vec![0u8; MAX_IMAGE_BYTES + 1];
        assert!(matches!(
            register_pending_image_from_bytes(&mut store, "data:image/png;base64,", &huge),
            Err(DecodeError::TooLarge { size, max })
                if size == MAX_IMAGE_BYTES + 1 && max == MAX_IMAGE_BYTES
        ));
        drop(huge);

        let mut app = GridMapApp::new_headless();
        let tab_id = app.tabs.active_id().expect("demo tab");
        let token = app
            .import_image_bytes_async(&bytes, "Асинхронная карта")
            .expect("async PNG import must queue");
        assert_eq!(token.tab_id, tab_id);
        {
            let tab = app.tabs.get(tab_id).expect("demo tab");
            assert_eq!(
                tab.project.locations.len(),
                3,
                "location is not added synchronously"
            );
            assert_eq!(tab.history.undo_len(), 0);
            assert_eq!(tab.assets.len(), 4);
            let asset = tab.assets.get(&asset_id).expect("pending asset in tab");
            assert_eq!(asset.status, AssetStatus::Pending);
            assert_eq!((asset.width, asset.height), (0, 0));
            assert_eq!(asset.thumbnail, None);
            assert_eq!(asset.avif_data_url, None);
            assert_eq!(asset.original_data_url, data_url);
        }
        assert_eq!(app.pending_imports.len(), 1);
        let pending = app
            .pending_imports
            .get(&token)
            .expect("pending import entry");
        assert!(pending.created_asset);
        assert_eq!(pending.tab_id, tab_id);
        assert_eq!(pending.asset_id, asset_id);
        assert_eq!(pending.title, "Асинхронная карта");
        task11_assert_close(pending.width, 340.0);
        assert!(pending.x.is_finite() && pending.y.is_finite());
        let pending_x = pending.x;
        let pending_y = pending.y;
        assert_eq!(
            app.active_encoding(),
            None,
            "no AVIF encoding before decode completes"
        );

        // First wait: background decode event creates the location and starts AVIF encoding.
        assert!(app.worker_pool.wait_idle(Duration::from_secs(30)));
        app.poll_worker_events(&ctx);
        {
            let tab = app.tabs.get(tab_id).expect("demo tab");
            assert_eq!(tab.project.locations.len(), 4);
            let location = tab.project.locations.last().expect("async location");
            assert_eq!(location.title, "Асинхронная карта");
            assert_eq!(location.image, asset_id);
            assert_eq!(tab.selection, Selection::Location(location.id.clone()));
            assert_eq!(tab.history.undo_len(), 1);
            task11_assert_close(location.aspect, 1.0);
            task11_assert_close(location.width, 340.0);
            task11_assert_close(location.x, pending_x);
            task11_assert_close(location.y, pending_y);
            let asset = tab.assets.get(&asset_id).expect("decoded asset");
            assert_eq!((asset.width, asset.height), (4, 4));
            let thumbnail = asset
                .thumbnail
                .as_ref()
                .expect("thumbnail set after decode");
            assert_eq!((thumbnail.width, thumbnail.height), (4, 4));
            assert_eq!(asset.status, AssetStatus::Encoding);
            assert_eq!(asset.avif_data_url, None);
        }
        assert!(app.pending_imports.is_empty());
        assert_eq!(
            app.active_encoding(),
            Some((0, 1)),
            "only EncodeAvif is counted in AVIF progress"
        );
        assert_eq!(
            app.encoding.get(&tab_id).copied(),
            Some(EncodingProgress {
                completed: 0,
                total: 1,
            })
        );

        // Second wait: AVIF encoding completes.
        assert!(app.worker_pool.wait_idle(Duration::from_secs(30)));
        app.poll_worker_events(&ctx);
        {
            let tab = app.tabs.get(tab_id).expect("demo tab");
            let asset = tab.assets.get(&asset_id).expect("encoded asset");
            assert_eq!(asset.status, AssetStatus::Ready);
            assert!(
                asset
                    .avif_data_url
                    .as_deref()
                    .is_some_and(|url| url.starts_with("data:image/avif;base64,"))
            );
            assert!(asset.thumbnail.is_some());
        }
        assert_eq!(app.active_encoding(), None);
        assert_eq!(app.encoding.get(&tab_id), None);
        assert!(app.encoding.is_empty());
        assert!(app.toasts.is_empty());

        // Async import validation errors do not touch the tab or pending map.
        let before = app.tabs.get(tab_id).expect("demo tab").project.clone();
        assert_eq!(
            app.import_image_bytes_async(&[], "Пусто")
                .expect_err("empty"),
            "файл пуст"
        );
        let error = app
            .import_image_bytes_async(b"not an image", "Мусор")
            .expect_err("garbage");
        assert!(error.contains("неподдерживаемый формат"));
        assert!(app.pending_imports.is_empty());
        assert_eq!(app.tabs.get(tab_id).expect("demo tab").project, before);
        assert_eq!(app.tabs.get(tab_id).expect("demo tab").assets.len(), 4);
    }

    #[test]
    fn task11_async_import_avif_ready_without_encode_and_decode_failure_cleans_up() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless();
        let tab_id = app.tabs.active_id().expect("demo tab");
        let avif = task11_avif_bytes();
        let avif_id = asset_id_for_bytes(&avif);
        let _token = app
            .import_image_bytes_async(&avif, "AVIF-карта")
            .expect("AVIF async queue");
        assert_eq!(app.pending_imports.len(), 1);
        assert_eq!(
            app.tabs
                .get(tab_id)
                .expect("demo tab")
                .assets
                .get(&avif_id)
                .expect("pending AVIF")
                .status,
            AssetStatus::Pending
        );
        assert!(app.worker_pool.wait_idle(Duration::from_secs(30)));
        app.poll_worker_events(&ctx);
        {
            let tab = app.tabs.get(tab_id).expect("demo tab");
            assert_eq!(tab.project.locations.len(), 4);
            let location = tab.project.locations.last().expect("AVIF location");
            assert_eq!(location.title, "AVIF-карта");
            assert_eq!(location.image, avif_id);
            assert_eq!(tab.history.undo_len(), 1);
            let asset = tab.assets.get(&avif_id).expect("AVIF asset");
            assert_eq!(asset.status, AssetStatus::Ready);
            assert_eq!(
                asset.avif_data_url.as_deref(),
                Some(asset.original_data_url.as_str())
            );
            assert!(
                asset
                    .original_data_url
                    .starts_with("data:image/avif;base64,")
            );
            assert_eq!((asset.width, asset.height), (8, 8));
            assert!(asset.thumbnail.is_some());
        }
        assert!(app.pending_imports.is_empty());
        assert_eq!(app.active_encoding(), None);
        assert_eq!(app.encoding.get(&tab_id), None);
        assert_eq!(app.worker_pool.active_jobs(), 0);

        // Corrupt PNG shell: sniff passes, background decode fails.
        let mut bad = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        bad.extend_from_slice(b"broken-not-a-real-png-payload");
        assert_eq!(sniff_image_media_type(&bad), Some("image/png"));
        let bad_id = asset_id_for_bytes(&bad);
        let mut app = GridMapApp::new_headless();
        let tab_id = app.tabs.active_id().expect("demo tab");
        let _token = app
            .import_image_bytes_async(&bad, "Битый PNG")
            .expect("sniff-valid corrupt PNG is queued");
        assert!(
            app.tabs
                .get(tab_id)
                .expect("demo tab")
                .assets
                .contains_key(&bad_id)
        );
        assert!(app.worker_pool.wait_idle(Duration::from_secs(30)));
        app.poll_worker_events(&ctx);
        {
            let tab = app.tabs.get(tab_id).expect("demo tab");
            assert_eq!(
                tab.project.locations.len(),
                3,
                "failed decode adds no location"
            );
            assert_eq!(tab.history.undo_len(), 0);
            assert_eq!(tab.assets.len(), 3);
            assert!(
                !tab.assets.contains_key(&bad_id),
                "unused failed asset is removed from the store"
            );
        }
        assert!(app.pending_imports.is_empty());
        assert_eq!(app.active_encoding(), None);
        assert_eq!(app.encoding.get(&tab_id), None);
        assert!(app.error.is_none());
        let toast = app.toasts.last().expect("decode failure must show a toast");
        assert_eq!(toast.kind, ToastKind::Alert);
        assert!(
            toast
                .message
                .contains("Не удалось декодировать изображение")
        );
        assert!(toast.message.contains("Битый PNG"));
    }

    #[test]
    fn task11_async_import_cancel_tab_ignores_late_decoded_and_decode_failed() {
        let ctx = Context::default();
        let bytes = task11_png_bytes();
        let asset_id = asset_id_for_bytes(&bytes);
        let mut app = GridMapApp::new_headless();
        let tab_id = app.tabs.active_id().expect("demo tab");
        let _token = app
            .import_image_bytes_async(&bytes, "Отменённая")
            .expect("queue");
        let new_generation = app.worker_pool.cancel_tab(tab_id);
        assert!(!app.worker_pool.is_current(tab_id, new_generation - 1));
        assert!(app.worker_pool.wait_idle(Duration::from_secs(30)));
        app.poll_worker_events(&ctx);
        {
            let tab = app.tabs.get(tab_id).expect("demo tab");
            assert_eq!(tab.project.locations.len(), 3, "late Decoded is ignored");
            assert_eq!(tab.history.undo_len(), 0);
            let asset = tab
                .assets
                .get(&asset_id)
                .expect("pending asset stays after cancel");
            assert_eq!(asset.status, AssetStatus::Pending);
            assert_eq!((asset.width, asset.height), (0, 0));
            assert_eq!(asset.thumbnail, None);
        }
        assert!(app.toasts.is_empty());
        assert_eq!(app.active_encoding(), None);

        let mut bad = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        bad.extend_from_slice(b"broken-not-a-real-png-payload");
        let bad_id = asset_id_for_bytes(&bad);
        let mut app = GridMapApp::new_headless();
        let tab_id = app.tabs.active_id().expect("demo tab");
        let _token = app
            .import_image_bytes_async(&bad, "Отменённый битый")
            .expect("queue corrupt PNG");
        let new_generation = app.worker_pool.cancel_tab(tab_id);
        assert!(!app.worker_pool.is_current(tab_id, new_generation - 1));
        assert!(app.worker_pool.wait_idle(Duration::from_secs(30)));
        app.poll_worker_events(&ctx);
        {
            let tab = app.tabs.get(tab_id).expect("demo tab");
            assert_eq!(
                tab.project.locations.len(),
                3,
                "late DecodeFailed is ignored"
            );
            assert_eq!(tab.history.undo_len(), 0);
            assert_eq!(
                tab.assets.get(&bad_id).expect("asset stays pending").status,
                AssetStatus::Pending
            );
        }
        assert!(app.toasts.is_empty(), "stale failure must not toast");
        assert_eq!(app.active_encoding(), None);
        assert_eq!(app.worker_pool.active_jobs(), 0);
    }

    // ------------------------------------------------------------------
    // Q11-08 / Q11-09: полоса вкладок с 12–15 вкладками.
    // ------------------------------------------------------------------

    #[test]
    fn task11_chrome_tab_strip_keeps_plus_clickable_and_active_last_tab_visible() {
        for count in [12usize, 15usize] {
            let ctx = task11_frame_ctx();
            let state = AppUiState::default();
            let mut tabs = TabSet::new();
            let mut ids = Vec::new();
            for index in 0..count {
                let id = tabs.new_tab();
                tabs.get_mut(id).expect("tab").project.title = format!("Атлас {:02}", index + 1);
                ids.push(id);
            }
            let active_id = tabs.active_id().expect("active tab");
            assert_eq!(active_id, *ids.last().expect("last tab"));
            for _ in 0..3 {
                let (action, _) =
                    task11_chrome_frame(&ctx, &tabs, &state, task11_screen_input(Vec::new()));
                assert_eq!(action, ChromeAction::None);
            }
            let (action, shapes) =
                task11_chrome_frame(&ctx, &tabs, &state, task11_screen_input(Vec::new()));
            assert_eq!(action, ChromeAction::None);
            let active_title = format!("Атлас {count:02}");
            let (_, pos, size) = task11_text_positions(&shapes)
                .into_iter()
                .find(|(text, _, _)| text == &active_title)
                .unwrap_or_else(|| panic!("{count} tabs: active title must be painted"));
            let center_x = pos.x + size.x * 0.5;
            assert!(
                (250.0..1260.0).contains(&center_x),
                "{count} tabs: active last tab must be scrolled into view, center_x={center_x}"
            );
            let action = task11_click_plus(&ctx, &tabs, &state);
            assert_eq!(
                action,
                ChromeAction::NewProject,
                "{count} tabs: + must stay visible and clickable"
            );
        }
    }

    #[test]
    fn task11_chrome_tab_strip_wheel_scroll_reveals_late_tabs() {
        let ctx = task11_frame_ctx();
        let state = AppUiState::default();
        let mut tabs = TabSet::new();
        let mut ids = Vec::new();
        for index in 0..15 {
            let id = tabs.new_tab();
            tabs.get_mut(id).expect("tab").project.title = format!("Атлас {:02}", index + 1);
            ids.push(id);
        }
        assert!(tabs.activate(ids[0]));
        for _ in 0..3 {
            let _ = task11_chrome_frame(&ctx, &tabs, &state, task11_screen_input(Vec::new()));
        }
        let (_, shapes) = task11_chrome_frame(&ctx, &tabs, &state, task11_screen_input(Vec::new()));
        let before_x = task11_text_positions(&shapes)
            .into_iter()
            .find(|(text, _, _)| text == "Атлас 15")
            .map(|(_, pos, size)| pos.x + size.x * 0.5)
            .unwrap_or(f32::INFINITY);
        assert!(
            before_x > 1260.0,
            "15th tab must start offscreen, center_x={before_x}"
        );

        for _ in 0..8 {
            let events = vec![
                Event::PointerMoved(Pos2::new(600.0, 19.0)),
                Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0.0, -120.0),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                    modifiers: Modifiers::NONE,
                },
            ];
            let _ = task11_chrome_frame(&ctx, &tabs, &state, task11_screen_input(events));
        }
        let (_, shapes) = task11_chrome_frame(&ctx, &tabs, &state, task11_screen_input(Vec::new()));
        let (_, pos, size) = task11_text_positions(&shapes)
            .into_iter()
            .find(|(text, _, _)| text == "Атлас 15")
            .expect("15th tab text shape");
        let after_x = pos.x + size.x * 0.5;
        assert!(
            (250.0..1260.0).contains(&after_x),
            "wheel must scroll late tabs into view, center_x={after_x}"
        );
        assert_eq!(
            tabs.active_id(),
            Some(ids[0]),
            "wheel scroll does not switch tabs"
        );
    }

    // ------------------------------------------------------------------
    // F-04: запрет сохранения в файл, открытый в другой вкладке.
    // ------------------------------------------------------------------

    #[test]
    fn task11_path_collision_helpers_and_plan_save_for_tabs() {
        let dir = tempfile::tempdir().expect("tempdir");
        let shared = dir.path().join("shared.gridmap");
        std::fs::write(&shared, "x").expect("shared file must be written");
        let shared_dot = dir.path().join(".").join("shared.gridmap");
        let canonical = std::fs::canonicalize(&shared).expect("shared canonical path");
        let canonical_dir = std::fs::canonicalize(dir.path()).expect("dir canonical path");
        assert_eq!(path_identity(&shared), Some(canonical.clone()));
        assert_eq!(path_identity(&shared_dot), Some(canonical));
        assert_eq!(path_identity(Path::new("")), None);
        assert!(paths_refer_to_same_file(&shared, &shared_dot));
        let fresh = dir.path().join("fresh.gridmap");
        let fresh_dot = dir.path().join(".").join("fresh.gridmap");
        assert!(paths_refer_to_same_file(&fresh, &fresh_dot));
        assert!(!paths_refer_to_same_file(&shared, &fresh));
        assert_eq!(
            path_identity(&fresh),
            Some(canonical_dir.join("fresh.gridmap"))
        );

        let mut tabs = TabSet::new();
        let first = tabs.new_tab();
        {
            let tab = tabs.get_mut(first).expect("first tab");
            tab.current_path = Some(shared.clone());
            tab.project.title = "Первый".to_owned();
        }
        let second = tabs.new_tab();
        tabs.get_mut(second).expect("second tab").project.title = "Второй".to_owned();

        let target = SaveTarget {
            path: shared.clone(),
            mode: SaveMode::NewFile,
            name: "shared.gridmap".to_owned(),
        };
        let error = check_target_not_open_elsewhere(&target, second, &tabs)
            .expect_err("other tab owns the file");
        assert_eq!(error, SaveDialogError::PathAlreadyOpen(shared.clone()));
        let expected = format!(
            concat!(
                "Этот файл уже открыт в другой вкладке: «{}». ",
                "Закройте ту вкладку или выберите другое имя или папку."
            ),
            shared.display()
        );
        assert_eq!(error.message(), expected);
        assert_eq!(error.to_string(), error.message());
        assert_eq!(
            check_target_not_open_elsewhere(&target, first, &tabs),
            Ok(())
        );
        let canonical_target = SaveTarget {
            path: shared_dot,
            mode: SaveMode::NewFile,
            name: "shared.gridmap".to_owned(),
        };
        assert_eq!(
            check_target_not_open_elsewhere(&canonical_target, second, &tabs),
            Err(SaveDialogError::PathAlreadyOpen(shared.clone()))
        );
        let other_target = SaveTarget {
            path: fresh.clone(),
            mode: SaveMode::NewFile,
            name: "fresh.gridmap".to_owned(),
        };
        assert_eq!(
            check_target_not_open_elsewhere(&other_target, second, &tabs),
            Ok(())
        );

        let mut state = SaveDialogState {
            folder: Some(dir.path().to_path_buf()),
            file_name: "shared".to_owned(),
            ..SaveDialogState::default()
        };
        assert!(
            plan_save(&state, tabs.get(second).expect("second tab")).is_ok(),
            "legacy plan_save does not know about other tabs"
        );
        assert_eq!(
            plan_save_for_tabs(&state, tabs.get(second).expect("second tab"), &tabs),
            Err(SaveDialogError::PathAlreadyOpen(shared.clone()))
        );
        state.file_name = "fresh".to_owned();
        let planned = plan_save_for_tabs(&state, tabs.get(second).expect("second tab"), &tabs)
            .expect("unique target must plan");
        assert_eq!(planned.path, fresh);
        assert_eq!(planned.mode, SaveMode::NewFile);

        let mut own_state = SaveDialogState::default();
        own_state.open_for(tabs.get(first).expect("first tab"), &[], None);
        assert_eq!(own_state.mode, SaveMode::Current);
        let own = plan_save_for_tabs(&own_state, tabs.get(first).expect("first tab"), &tabs)
            .expect("own current path is allowed");
        assert_eq!(own.path, shared);
        assert_eq!(own.mode, SaveMode::Current);
        tabs.get_mut(second).expect("second tab").current_path = Some(shared.clone());
        assert_eq!(
            plan_save_for_tabs(&own_state, tabs.get(first).expect("first tab"), &tabs),
            Err(SaveDialogError::PathAlreadyOpen(shared.clone())),
            "Current mode cannot overwrite a file claimed by another tab"
        );
    }

    #[test]
    fn task11_save_dialog_and_app_refuse_path_open_in_another_tab() {
        let ctx = task11_frame_ctx();
        let dir = tempfile::tempdir().expect("tempdir");
        let shared = dir.path().join("shared.gridmap");
        std::fs::write(&shared, "original-F-content").expect("existing target must be written");
        let mut app = GridMapApp::new_headless();
        let first_id = app.tabs.active_id().expect("demo tab");
        app.tabs.get_mut(first_id).expect("first tab").current_path = Some(shared.clone());
        app.new_tab();
        let second_id = app.tabs.active_id().expect("second tab");
        assert_ne!(second_id, first_id);
        app.open_save_dialog();
        assert!(app.save_dialog.open);
        assert_eq!(app.save_dialog.other_open_paths, vec![shared.clone()]);
        app.save_dialog.folder = Some(dir.path().to_path_buf());
        app.save_dialog.file_name = "shared".to_owned();
        let second_project_before = app.tabs.get(second_id).expect("second tab").project.clone();
        let expected = SaveDialogError::PathAlreadyOpen(shared.clone()).message();

        // Inline error from clicking «Создать и сохранить» in the dialog.
        let _ = task11_click_app_label(&ctx, &mut app, "Создать и сохранить");
        assert!(app.save_dialog.open, "dialog stays open on path collision");
        assert_eq!(app.save_dialog.error.as_deref(), Some(expected.as_str()));
        assert!(
            app.save_dialog
                .error
                .as_deref()
                .is_some_and(|error| error.contains("уже открыт в другой вкладке"))
        );
        assert!(!app.save_dialog.overwrite_pending);
        assert_eq!(
            std::fs::read_to_string(&shared).expect("shared file readable"),
            "original-F-content"
        );
        {
            let tab = app.tabs.get(second_id).expect("second tab");
            assert_eq!(tab.project, second_project_before);
            assert_eq!(tab.current_path, None);
            assert_eq!(tab.saved_snapshot, None);
            assert_eq!(tab.history.undo_len(), 0);
        }
        assert_eq!(
            app.tabs.get(first_id).expect("first tab").current_path,
            Some(shared.clone())
        );

        // Hard protection in handle_save_action: no write, dialog remains open with error.
        app.save_dialog.error = None;
        let target = SaveTarget {
            path: shared.clone(),
            mode: SaveMode::NewFile,
            name: "shared.gridmap".to_owned(),
        };
        app.handle_save_action(
            &ctx,
            SaveDialogAction::Save {
                tab_id: second_id,
                target,
                title: "Вторая".to_owned(),
            },
        );
        assert!(app.save_dialog.open);
        let error = app
            .save_dialog
            .error
            .clone()
            .expect("inline collision error");
        assert_eq!(error, expected);
        assert!(!app.save_dialog.overwrite_pending);
        assert_eq!(
            std::fs::read_to_string(&shared).expect("shared file readable"),
            "original-F-content",
            "colliding file must not be overwritten"
        );
        {
            let tab = app.tabs.get(second_id).expect("second tab");
            assert_eq!(tab.project, second_project_before);
            assert_eq!(tab.current_path, None);
            assert_eq!(tab.saved_snapshot, None);
            assert_eq!(tab.history.undo_len(), 0);
        }
        assert_eq!(
            app.tabs.get(first_id).expect("first tab").current_path,
            Some(shared.clone())
        );
        assert!(app.toasts.is_empty());
        app.handle_save_action(&ctx, SaveDialogAction::Cancel);
        assert!(!app.save_dialog.open);

        // Current mode of the first tab also cannot overwrite a path claimed by the second.
        app.tabs
            .get_mut(second_id)
            .expect("second tab")
            .current_path = Some(shared.clone());
        app.activate_tab(first_id);
        let first_project_before = app.tabs.get(first_id).expect("first tab").project.clone();
        app.open_save_dialog();
        assert_eq!(app.save_dialog.mode, SaveMode::Current);
        assert_eq!(app.save_dialog.other_open_paths, vec![shared.clone()]);
        let current_target = SaveTarget {
            path: shared.clone(),
            mode: SaveMode::Current,
            name: "shared.gridmap".to_owned(),
        };
        app.handle_save_action(
            &ctx,
            SaveDialogAction::Save {
                tab_id: first_id,
                target: current_target,
                title: "Первая".to_owned(),
            },
        );
        assert!(app.save_dialog.open);
        assert!(
            app.save_dialog
                .error
                .as_deref()
                .is_some_and(|error| error.contains("уже открыт в другой вкладке"))
        );
        assert!(!app.save_dialog.overwrite_pending);
        assert_eq!(
            std::fs::read_to_string(&shared).expect("shared file readable"),
            "original-F-content"
        );
        assert_eq!(
            app.tabs.get(first_id).expect("first tab").project,
            first_project_before
        );
        assert_eq!(
            app.tabs.get(first_id).expect("first tab").current_path,
            Some(shared)
        );
        app.handle_save_action(&ctx, SaveDialogAction::Cancel);
        assert!(!app.save_dialog.open);
    }

    // ------------------------------------------------------------------
    // F-06: сессии калькулятора маршрутов на вкладку.
    // ------------------------------------------------------------------

    #[test]
    fn task11_route_calculator_sessions_follow_tabs_and_close_everywhere() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless();
        let demo_id = app.tabs.active_id().expect("demo tab");
        assert!(app.route_dialogs.is_empty());
        assert!(app.route_dialog.is_none());
        app.apply_chrome_action(&ctx, ChromeAction::ToggleRouteCalculator);
        assert!(app.ui.route_calculator_open);
        assert!(app.route_dialog.is_some());
        let from = LocationId::from(DEMO_PASS_ID);
        let to = LocationId::from(DEMO_OBSERVATORY_ID);
        let routes = {
            let graph = RouteGraph::from_project(&app.tabs.get(demo_id).expect("demo tab").project);
            alternative_routes(&graph, &from, &to).expect("demo routes")
        };
        assert_eq!(routes.len(), 2);
        let selected_index = 1usize;
        let selected_ids = routes[selected_index].path_ids();
        let mut session = app.route_dialog.clone().expect("demo route dialog");
        session.tab = RouteTab::Matrix;
        session.from = Some(from);
        session.to = Some(to);
        session.routes = routes;
        session.selected = Some(selected_index);
        session.calculated = true;
        app.route_dialog = Some(session.clone());
        app.tabs
            .get_mut(demo_id)
            .expect("demo tab")
            .set_route_highlight(selected_ids.clone());

        // New project keeps the calculator open and stores the demo session per tab.
        app.apply_chrome_action(&ctx, ChromeAction::NewProject);
        let new_id = app.tabs.active_id().expect("new tab");
        assert_ne!(new_id, demo_id);
        assert!(app.ui.route_calculator_open);
        {
            let fresh = app.route_dialog.as_ref().expect("fresh dialog for new tab");
            assert_eq!(fresh.tab, RouteTab::Routes);
            assert_eq!(fresh.from, None);
            assert_eq!(fresh.to, None);
            assert!(fresh.routes.is_empty());
            assert_eq!(fresh.selected, None);
            assert!(!fresh.calculated);
        }
        assert!(app.route_dialogs.contains_key(&demo_id));
        assert!(!app.route_dialogs.contains_key(&new_id));
        {
            let highlight = app
                .tabs
                .get(demo_id)
                .expect("demo tab")
                .route_highlight
                .as_ref()
                .expect("demo highlight must stay while demo is inactive");
            assert_eq!(highlight.len(), selected_ids.len());
            for path_id in &selected_ids {
                assert!(highlight.contains(path_id));
            }
        }

        // Returning to demo restores its session and highlight, saving the new tab session.
        app.apply_chrome_action(&ctx, ChromeAction::ActivateTab(demo_id));
        assert_eq!(app.tabs.active_id(), Some(demo_id));
        assert!(app.ui.route_calculator_open);
        assert_eq!(app.route_dialog.as_ref(), Some(&session));
        assert!(!app.route_dialogs.contains_key(&demo_id));
        assert!(app.route_dialogs.contains_key(&new_id));
        let expected_highlight: std::collections::HashSet<PathId> =
            selected_ids.iter().cloned().collect();
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").route_highlight,
            Some(expected_highlight)
        );

        // Moving back to the new tab keeps demo's session stored and demo's highlight intact.
        app.apply_chrome_action(&ctx, ChromeAction::ActivateTab(new_id));
        assert_eq!(app.tabs.active_id(), Some(new_id));
        assert_eq!(
            app.route_dialog.as_ref().map(|state| state.tab),
            Some(RouteTab::Routes)
        );
        assert!(app.route_dialogs.contains_key(&demo_id));
        {
            let highlight = app
                .tabs
                .get(demo_id)
                .expect("demo tab")
                .route_highlight
                .as_ref()
                .expect("demo highlight survives tab switches");
            assert_eq!(highlight.len(), selected_ids.len());
        }

        // Closing the calculator clears sessions and highlights on every tab.
        app.apply_chrome_action(&ctx, ChromeAction::ToggleRouteCalculator);
        assert!(!app.ui.route_calculator_open);
        assert!(app.route_dialog.is_none());
        assert!(app.route_dialogs.is_empty());
        assert_eq!(
            app.tabs.get(demo_id).expect("demo tab").route_highlight,
            None
        );
        assert_eq!(app.tabs.get(new_id).expect("new tab").route_highlight, None);
    }

    #[test]
    fn task11_route_calculator_close_tab_keeps_sessions_for_surviving_tabs() {
        let ctx = Context::default();
        // Closing a background tab removes only its saved session.
        let mut app = GridMapApp::new_headless();
        let demo_id = app.tabs.active_id().expect("demo tab");
        app.apply_chrome_action(&ctx, ChromeAction::ToggleRouteCalculator);
        {
            let demo_state = app.route_dialog.as_mut().expect("demo session");
            demo_state.from = Some(LocationId::from(DEMO_PASS_ID));
            demo_state.tab = RouteTab::Matrix;
            demo_state.calculated = true;
        }
        let demo_session = app.route_dialog.clone().expect("demo session");
        app.new_tab();
        let second_id = app.tabs.active_id().expect("second tab");
        assert_ne!(second_id, demo_id);
        {
            let second_state = app.route_dialog.as_mut().expect("second session");
            second_state.from = Some(LocationId::from("loc-session-b"));
            second_state.tab = RouteTab::Routes;
            second_state.calculated = true;
        }
        let second_session = app.route_dialog.clone().expect("second session");
        assert_ne!(second_session, demo_session);
        assert!(app.route_dialogs.contains_key(&demo_id));
        app.request_close_tab(&ctx, demo_id);
        assert!(app.tabs.get(demo_id).is_none());
        assert_eq!(app.tabs.active_id(), Some(second_id));
        assert!(app.ui.route_calculator_open);
        assert_eq!(app.route_dialog.as_ref(), Some(&second_session));
        assert!(app.route_dialogs.is_empty());

        // Closing the active tab restores the saved session of the new active tab.
        let mut app = GridMapApp::new_headless();
        let demo_id = app.tabs.active_id().expect("demo tab");
        app.apply_chrome_action(&ctx, ChromeAction::ToggleRouteCalculator);
        {
            let demo_state = app.route_dialog.as_mut().expect("demo session");
            demo_state.from = Some(LocationId::from(DEMO_PASS_ID));
            demo_state.to = Some(LocationId::from(DEMO_OBSERVATORY_ID));
            demo_state.tab = RouteTab::Matrix;
            demo_state.calculated = true;
        }
        let demo_session = app.route_dialog.clone().expect("demo session");
        app.new_tab();
        let second_id = app.tabs.active_id().expect("second tab");
        {
            let second_state = app.route_dialog.as_mut().expect("second session");
            second_state.from = Some(LocationId::from("loc-session-b"));
            second_state.tab = RouteTab::Routes;
        }
        app.request_close_tab(&ctx, second_id);
        assert!(app.tabs.get(second_id).is_none());
        assert_eq!(app.tabs.active_id(), Some(demo_id));
        assert!(app.ui.route_calculator_open);
        assert_eq!(app.route_dialog.as_ref(), Some(&demo_session));
        assert!(app.route_dialogs.is_empty());
    }

    // ------------------------------------------------------------------
    // F-07: откат импорта при лимите локаций сохраняет существовавший ассет.
    // ------------------------------------------------------------------

    fn task11_limit_location(index: usize, id: &str, title: &str, image: AssetId) -> Location {
        Location {
            id: LocationId::from(id),
            title: title.to_owned(),
            description: String::new(),
            image,
            x: index as f32 * 10.0,
            y: 0.0,
            width: 100.0,
            aspect: 1.0,
            anchors: Vec::new(),
            z_index: 0,
            group_id: None,
        }
    }

    fn task11_app_with_preexisting_asset_in_undo() -> (GridMapApp, TabId, AssetId, Vec<u8>) {
        let bytes = task11_png_bytes();
        let data_url = encode_data_url("image/png", &bytes);
        let asset_id = asset_id_for_bytes(&bytes);
        let mut assets = AssetStore::default();
        insert_image_from_bytes(&mut assets, &data_url, &bytes).expect("PNG must decode");
        let mut locations: Vec<Location> = (1..MAX_LOCATIONS)
            .map(|index| {
                task11_limit_location(
                    index,
                    &format!("loc-limit-{index}"),
                    &format!("Локация {index}"),
                    AssetId::from("asset-placeholder"),
                )
            })
            .collect();
        locations.insert(
            0,
            task11_limit_location(0, "loc-import-x", "X", asset_id.clone()),
        );
        assert_eq!(locations.len(), MAX_LOCATIONS);
        let before_delete = Project {
            title: "Лимит с X".to_owned(),
            locations,
            paths: Vec::new(),
            notes: Vec::new(),
            groups: Vec::new(),
        };
        let mut project = before_delete.clone();
        project.locations.remove(0);
        project.locations.push(task11_limit_location(
            MAX_LOCATIONS,
            "loc-filler-z",
            "Z",
            AssetId::from("asset-placeholder"),
        ));
        assert_eq!(project.locations.len(), MAX_LOCATIONS);
        let mut app = GridMapApp::new_headless();
        let tab_id = app.tabs.active_id().expect("demo tab");
        let mut tab = AtlasTab::with_project(tab_id, project);
        tab.assets = assets;
        assert!(tab.history.record(before_delete, &tab.project));
        assert_eq!(tab.history.undo_len(), 1);
        *app.tabs.active_mut().expect("demo tab") = tab;
        (app, tab_id, asset_id, bytes)
    }

    #[test]
    fn task11_import_limit_keeps_preexisting_asset_for_undo_sync_and_async() {
        let ctx = Context::default();
        // Synchronous import path.
        let (mut app, tab_id, asset_id, bytes) = task11_app_with_preexisting_asset_in_undo();
        let error = app
            .import_image_bytes(&bytes, "X")
            .expect_err("limit must reject sync import");
        assert!(error.contains("Достигнут лимит локаций"));
        {
            let tab = app.tabs.get(tab_id).expect("limit tab");
            assert_eq!(tab.project.locations.len(), MAX_LOCATIONS);
            assert!(
                tab.assets.contains_key(&asset_id),
                "preexisting asset must survive limit rollback"
            );
            assert!(
                tab.project
                    .locations
                    .iter()
                    .all(|location| location.id.as_str() != "loc-import-x")
            );
            assert_eq!(tab.history.undo_len(), 1);
        }
        assert!(app.toasts.is_empty());
        assert_eq!(app.active_encoding(), None);
        app.undo_active();
        {
            let tab = app.tabs.get(tab_id).expect("limit tab");
            assert_eq!(tab.history.undo_len(), 0);
            let restored = tab
                .project
                .locations
                .iter()
                .find(|location| location.id.as_str() == "loc-import-x")
                .expect("Undo restores the X location");
            assert_eq!(restored.image, asset_id);
            assert!(
                tab.assets.contains_key(&asset_id),
                "restored location keeps its existing asset"
            );
        }

        // Asynchronous import path.
        let (mut app, tab_id, asset_id, bytes) = task11_app_with_preexisting_asset_in_undo();
        let token = app
            .import_image_bytes_async(&bytes, "X async")
            .expect("existing asset must still queue decode");
        assert!(
            !app.pending_imports
                .get(&token)
                .expect("pending entry")
                .created_asset
        );
        assert!(app.worker_pool.wait_idle(Duration::from_secs(30)));
        app.poll_worker_events(&ctx);
        {
            let tab = app.tabs.get(tab_id).expect("limit tab");
            assert_eq!(tab.project.locations.len(), MAX_LOCATIONS);
            assert!(
                tab.project
                    .locations
                    .iter()
                    .all(|location| location.id.as_str() != "loc-import-x")
            );
            assert!(
                tab.assets.contains_key(&asset_id),
                "preexisting asset must survive async limit rollback"
            );
            let asset = tab.assets.get(&asset_id).expect("existing asset");
            assert_eq!((asset.width, asset.height), (4, 4));
            assert_eq!(tab.history.undo_len(), 1);
        }
        assert!(app.pending_imports.is_empty());
        assert_eq!(
            app.active_encoding(),
            None,
            "rejected import starts no encode"
        );
        assert_eq!(app.worker_pool.active_jobs(), 0);
        let toast = app.toasts.last().expect("limit toast");
        assert_eq!(toast.kind, ToastKind::Alert);
        assert!(toast.message.contains("достигнут лимит локаций"));
        assert!(toast.message.contains("X async"));
        app.undo_active();
        {
            let tab = app.tabs.get(tab_id).expect("limit tab");
            assert_eq!(tab.history.undo_len(), 0);
            let restored = tab
                .project
                .locations
                .iter()
                .find(|location| location.id.as_str() == "loc-import-x")
                .expect("Undo restores the X location");
            assert_eq!(restored.image, asset_id);
            assert!(tab.assets.contains_key(&asset_id));
        }
    }

    // ------------------------------------------------------------------
    // F-09: Undo/Redo при активном inline-редактировании.
    // ------------------------------------------------------------------

    #[test]
    fn task11_undo_redo_during_inline_edit_cancels_draft_without_committing() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless();
        let demo_id = app.tabs.active_id().expect("demo tab");
        let pass_id = LocationId::from(DEMO_PASS_ID);
        assert!(set_project_title(
            app.tabs.get_mut(demo_id).expect("demo tab"),
            "Завершённое действие"
        ));
        {
            let tab = app.tabs.get_mut(demo_id).expect("demo tab");
            assert_eq!(tab.history.undo_len(), 1);
            assert!(begin_inline_edit(
                tab,
                InlineTarget::LocationTitle(pass_id.clone())
            ));
            assert!(update_inline_edit(tab, "Черновик inline"));
            assert_eq!(task11_location(tab, DEMO_PASS_ID).title, "Черновик inline");
            assert!(tab.inline_edit.is_some());
            assert!(tab.history.in_transaction());
            assert_eq!(
                tab.history.undo_len(),
                1,
                "inline transaction is not committed yet"
            );
        }

        app.apply_chrome_action(&ctx, ChromeAction::Undo);
        {
            let tab = app.tabs.get(demo_id).expect("demo tab");
            assert!(tab.inline_edit.is_none(), "Undo closes the inline editor");
            assert!(!tab.history.in_transaction());
            assert_eq!(
                task11_location(tab, DEMO_PASS_ID).title,
                "Старый перевал",
                "inline draft must not be committed"
            );
            assert_eq!(
                tab.project.title, DEMO_TITLE,
                "previous completed action is undone"
            );
            assert_eq!(tab.history.undo_len(), 0);
            assert_eq!(tab.history.redo_len(), 1);
        }
        {
            let tab = app.tabs.get_mut(demo_id).expect("demo tab");
            assert!(!commit_inline_edit(tab), "cancelled draft is gone for blur");
            assert_eq!(task11_location(tab, DEMO_PASS_ID).title, "Старый перевал");
            assert_eq!(tab.project.title, DEMO_TITLE);
        }

        // Redo with a non-empty stack cancels the new inline draft, then redoes.
        {
            let tab = app.tabs.get_mut(demo_id).expect("demo tab");
            assert!(begin_inline_edit(
                tab,
                InlineTarget::LocationTitle(pass_id.clone())
            ));
            assert!(update_inline_edit(tab, "Черновик для redo"));
            assert_eq!(
                task11_location(tab, DEMO_PASS_ID).title,
                "Черновик для redo"
            );
            assert_eq!(tab.history.redo_len(), 1);
        }
        app.apply_chrome_action(&ctx, ChromeAction::Redo);
        {
            let tab = app.tabs.get(demo_id).expect("demo tab");
            assert!(tab.inline_edit.is_none());
            assert!(!tab.history.in_transaction());
            assert_eq!(task11_location(tab, DEMO_PASS_ID).title, "Старый перевал");
            assert_eq!(tab.project.title, "Завершённое действие");
            assert_eq!(tab.history.undo_len(), 1);
            assert_eq!(tab.history.redo_len(), 0);
        }

        // Redo with an empty redo stack still cancels the draft without committing it.
        {
            let tab = app.tabs.get_mut(demo_id).expect("demo tab");
            assert!(begin_inline_edit(tab, InlineTarget::LocationTitle(pass_id)));
            assert!(update_inline_edit(tab, "Черновик без redo"));
        }
        app.apply_chrome_action(&ctx, ChromeAction::Redo);
        {
            let tab = app.tabs.get(demo_id).expect("demo tab");
            assert!(tab.inline_edit.is_none());
            assert!(!tab.history.in_transaction());
            assert_eq!(task11_location(tab, DEMO_PASS_ID).title, "Старый перевал");
            assert_eq!(tab.project.title, "Завершённое действие");
            assert_eq!(tab.history.undo_len(), 1);
            assert_eq!(tab.history.redo_len(), 0);
        }
    }

    // ------------------------------------------------------------------
    // Q11-16..19: прогресс только AVIF, pending_imports, дубли в пачке.
    // ------------------------------------------------------------------

    fn task11_png_bytes_with_color(color: [u8; 4]) -> Vec<u8> {
        let image = RgbaImage::from_pixel(4, 4, Rgba(color));
        let mut cursor = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(image)
            .write_to(&mut cursor, ImageFormat::Png)
            .expect("PNG encoding must succeed");
        cursor.into_inner()
    }

    fn task11_dialog_shapes_frame(
        ctx: &Context,
        state: &mut SaveDialogState,
        tab: &mut AtlasTab,
        input: RawInput,
    ) -> (SaveDialogAction, Vec<egui::epaint::ClippedShape>) {
        let mut action = SaveDialogAction::None;
        let mut output = ctx.run_ui(input, |ui| {
            action = show_save_dialog(ui.ctx(), state, tab);
        });
        let shapes = std::mem::take(&mut output.shapes);
        output.textures_delta.clear();
        (action, shapes)
    }

    fn task11_click_dialog_label(
        ctx: &Context,
        state: &mut SaveDialogState,
        tab: &mut AtlasTab,
        label: &str,
    ) -> (SaveDialogAction, Vec<egui::epaint::ClippedShape>) {
        let _ = task11_dialog_shapes_frame(ctx, state, tab, task11_screen_input(Vec::new()));
        let (_, shapes) =
            task11_dialog_shapes_frame(ctx, state, tab, task11_screen_input(Vec::new()));
        let target = task11_text_positions(&shapes)
            .into_iter()
            .find(|(text, _, _)| text == label)
            .map(|(_, pos, size)| pos + size * 0.5)
            .unwrap_or_else(|| panic!("save dialog must paint «{label}»"));
        let now = ctx.input(|input| input.time);
        let mut press = task11_screen_input(vec![
            Event::PointerMoved(target),
            task11_pointer_button(target, true),
        ]);
        press.time = Some(now + 1.0);
        let (press_action, _) = task11_dialog_shapes_frame(ctx, state, tab, press);
        assert_eq!(press_action, SaveDialogAction::None);
        let mut release = task11_screen_input(vec![task11_pointer_button(target, false)]);
        release.time = Some(now + 1.05);
        task11_dialog_shapes_frame(ctx, state, tab, release)
    }

    fn task11_app_with_location_count(count: usize, title: &str) -> (GridMapApp, TabId) {
        let mut app = GridMapApp::new_headless();
        let tab_id = app.tabs.active_id().expect("demo tab");
        let project = Project {
            title: title.to_owned(),
            locations: (0..count)
                .map(|index| {
                    task11_limit_location(
                        index,
                        &format!("loc-cap-{index}"),
                        &format!("Локация {index}"),
                        AssetId::from("asset-placeholder"),
                    )
                })
                .collect(),
            paths: Vec::new(),
            notes: Vec::new(),
            groups: Vec::new(),
        };
        *app.tabs.active_mut().expect("demo tab") = AtlasTab::with_project(tab_id, project);
        (app, tab_id)
    }

    #[test]
    fn task11_encoding_status_for_uses_only_avif_progress_entries() {
        let app = GridMapApp::new_headless();
        let demo_id = app.tabs.active_id().expect("demo tab");
        let tab = app.tabs.get(demo_id).expect("demo tab");
        let mut progress = std::collections::HashMap::new();
        assert_eq!(encoding_status_for(tab, &progress), None);
        progress.insert(
            demo_id,
            EncodingProgress {
                completed: 0,
                total: 0,
            },
        );
        assert_eq!(encoding_status_for(tab, &progress), None);
        progress.insert(
            demo_id,
            EncodingProgress {
                completed: 0,
                total: 3,
            },
        );
        assert_eq!(encoding_status_for(tab, &progress), Some((0, 3)));
        progress.insert(
            demo_id,
            EncodingProgress {
                completed: 1,
                total: 3,
            },
        );
        assert_eq!(encoding_status_for(tab, &progress), Some((1, 3)));
        progress.insert(
            demo_id,
            EncodingProgress {
                completed: 2,
                total: 3,
            },
        );
        assert_eq!(encoding_status_for(tab, &progress), Some((2, 3)));
        progress.insert(
            demo_id,
            EncodingProgress {
                completed: 3,
                total: 3,
            },
        );
        assert_eq!(encoding_status_for(tab, &progress), None);
        progress.insert(
            demo_id,
            EncodingProgress {
                completed: 4,
                total: 3,
            },
        );
        assert_eq!(encoding_status_for(tab, &progress), None);
        progress.clear();
        progress.insert(
            TabId::new(999),
            EncodingProgress {
                completed: 1,
                total: 2,
            },
        );
        assert_eq!(
            encoding_status_for(tab, &progress),
            None,
            "entry of another tab is ignored"
        );
        assert!(
            tab.assets
                .values()
                .all(|asset| asset.status != AssetStatus::Encoding),
            "demo assets are not encoding; only the progress map matters"
        );
    }

    #[test]
    fn task11_async_batch_of_three_pngs_reports_encode_only_progress() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless();
        let tab_id = app.tabs.active_id().expect("demo tab");
        let colors = [
            [210u8, 120, 60, 255],
            [60, 180, 90, 255],
            [40, 90, 220, 255],
        ];
        let bytes: Vec<Vec<u8>> = colors
            .into_iter()
            .map(task11_png_bytes_with_color)
            .collect();
        let asset_ids: Vec<AssetId> = bytes.iter().map(|data| asset_id_for_bytes(data)).collect();
        let mut tokens = Vec::new();
        for (index, data) in bytes.iter().enumerate() {
            let token = app
                .import_image_bytes_async(data, &format!("Пакет {index}"))
                .expect("async PNG must queue");
            tokens.push(token);
        }
        assert_eq!(tokens.len(), 3);
        assert_eq!(app.pending_imports.len(), 3);
        assert_eq!(
            app.encoding.get(&tab_id),
            None,
            "decode queue is not AVIF progress"
        );
        assert_eq!(app.active_encoding(), None);
        assert_eq!(
            app.tabs
                .get(tab_id)
                .expect("demo tab")
                .project
                .locations
                .len(),
            3
        );

        // First wait: all three decode events add locations and enqueue three AVIF encodes.
        assert!(app.worker_pool.wait_idle(Duration::from_secs(30)));
        app.poll_worker_events(&ctx);
        {
            let tab = app.tabs.get(tab_id).expect("demo tab");
            assert_eq!(tab.project.locations.len(), 6);
            assert_eq!(tab.history.undo_len(), 3);
            for asset_id in &asset_ids {
                let asset = tab.assets.get(asset_id).expect("imported asset");
                assert_eq!(asset.status, AssetStatus::Encoding);
                assert_eq!(asset.avif_data_url, None);
            }
        }
        assert!(app.pending_imports.is_empty());
        assert_eq!(app.active_encoding(), Some((0, 3)));
        assert_eq!(
            app.encoding.get(&tab_id).copied(),
            Some(EncodingProgress {
                completed: 0,
                total: 3,
            }),
            "decode jobs do not increment AVIF completed/total"
        );

        // Poll as encode events arrive: completed grows by one per finished encode,
        // total stays 3, and the entry is removed after the third completion.
        let mut seen = Vec::new();
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        loop {
            app.poll_worker_events(&ctx);
            if let Some(progress) = app.active_encoding()
                && seen.last().copied() != Some(progress)
            {
                seen.push(progress);
            }
            let all_ready = asset_ids.iter().all(|asset_id| {
                app.tabs
                    .get(tab_id)
                    .expect("demo tab")
                    .assets
                    .get(asset_id)
                    .is_some_and(|asset| asset.status == AssetStatus::Ready)
            });
            if all_ready
                && app.worker_pool.active_jobs() == 0
                && !app.encoding.contains_key(&tab_id)
            {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "AVIF batch did not finish in time"
            );
            std::thread::yield_now();
        }
        for (completed, total) in &seen {
            assert_eq!(*total, 3, "AVIF total must count only encode jobs");
            assert!(
                *completed < 3,
                "completed == total must remove the entry instead of reporting it"
            );
        }
        assert_eq!(app.active_encoding(), None);
        assert_eq!(app.encoding.get(&tab_id), None);
        assert!(app.encoding.is_empty());
        assert_eq!(app.worker_pool.active_jobs(), 0);
        for asset_id in &asset_ids {
            let asset = app
                .tabs
                .get(tab_id)
                .expect("demo tab")
                .assets
                .get(asset_id)
                .expect("imported asset")
                .clone();
            assert_eq!(asset.status, AssetStatus::Ready);
            assert!(asset.avif_data_url.is_some());
        }
    }

    #[test]
    fn task11_save_blocked_while_import_decodes_then_while_avif_encodes() {
        let ctx = task11_frame_ctx();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = GridMapApp::new_headless();
        let tab_id = app.tabs.active_id().expect("demo tab");
        let bytes = task11_png_bytes_with_color([15, 140, 220, 255]);
        let _token = app
            .import_image_bytes_async(&bytes, "Импорт")
            .expect("async queue");
        assert_eq!(app.pending_imports.len(), 1);
        app.open_save_dialog();
        assert!(app.save_dialog.open);
        assert_eq!(app.save_dialog.tab_id, Some(tab_id));
        assert_eq!(app.save_dialog.pending_imports, 1);
        let expected_import = SaveDialogError::ImportInProgress.message();
        assert_eq!(
            expected_import,
            concat!(
                "Идёт импорт изображений: декодирование ещё не завершено. ",
                "Дождитесь окончания — сохранение пока недоступно."
            )
        );
        assert_eq!(
            SaveDialogError::ImportInProgress.to_string(),
            expected_import
        );
        {
            let tab = app.tabs.active().expect("demo tab");
            assert_eq!(
                plan_save(&app.save_dialog, tab),
                Err(SaveDialogError::ImportInProgress)
            );
            assert_eq!(
                plan_save_for_tabs(&app.save_dialog, tab, &app.tabs),
                Err(SaveDialogError::ImportInProgress)
            );
        }
        app.save_dialog.folder = Some(dir.path().to_path_buf());
        app.save_dialog.file_name = "blocked-import".to_owned();
        let target_path = dir.path().join("blocked-import.gridmap");
        let project_before = app.tabs.get(tab_id).expect("demo tab").project.clone();

        // Hard protection in handle_save_action even with a stale dialog state.
        app.save_dialog.overwrite_pending = true;
        app.handle_save_action(
            &ctx,
            SaveDialogAction::Save {
                tab_id,
                target: SaveTarget {
                    path: target_path.clone(),
                    mode: SaveMode::NewFile,
                    name: "blocked-import.gridmap".to_owned(),
                },
                title: DEMO_TITLE.to_owned(),
            },
        );
        assert!(!target_path.exists(), "pending import must block the write");
        assert!(app.save_dialog.open);
        assert!(!app.save_dialog.overwrite_pending);
        assert_eq!(
            app.save_dialog.error.as_deref(),
            Some(expected_import.as_str())
        );
        {
            let tab = app.tabs.get(tab_id).expect("demo tab");
            assert_eq!(tab.project, project_before);
            assert_eq!(tab.current_path, None);
            assert_eq!(tab.saved_snapshot, None);
        }
        assert!(app.toasts.is_empty());

        // The dialog renders the import info box and the primary click reports the error.
        app.save_dialog.error = None;
        {
            let GridMapApp {
                save_dialog, tabs, ..
            } = &mut app;
            let tab = tabs.active_mut().expect("demo tab");
            let _ =
                task11_dialog_shapes_frame(&ctx, save_dialog, tab, task11_screen_input(Vec::new()));
            let (_, shapes) =
                task11_dialog_shapes_frame(&ctx, save_dialog, tab, task11_screen_input(Vec::new()));
            let texts: Vec<String> = task11_text_positions(&shapes)
                .into_iter()
                .map(|(text, _, _)| text)
                .collect();
            assert!(
                texts
                    .iter()
                    .any(|text| text.contains("осталось декодировать файлов — 1")),
                "import info box must be painted: {texts:?}"
            );
            let (action, _) =
                task11_click_dialog_label(&ctx, save_dialog, tab, "Создать и сохранить");
            assert_eq!(action, SaveDialogAction::None);
            let expected = format!("{expected_import} (осталось файлов: 1)");
            assert_eq!(save_dialog.error.as_deref(), Some(expected.as_str()));
            assert!(save_dialog.open);
            assert!(!save_dialog.overwrite_pending);
        }
        assert!(!target_path.exists());

        // Decode completes: pending imports end, but AVIF encoding now blocks saving.
        assert!(app.worker_pool.wait_idle(Duration::from_secs(30)));
        app.poll_worker_events(&ctx);
        assert!(app.pending_imports.is_empty());
        assert_eq!(
            app.tabs
                .get(tab_id)
                .expect("demo tab")
                .project
                .locations
                .len(),
            4
        );
        assert_eq!(app.active_encoding(), Some((0, 1)));
        app.open_save_dialog();
        assert_eq!(app.save_dialog.pending_imports, 0);
        assert_eq!(
            (
                app.save_dialog.encoding_completed,
                app.save_dialog.encoding_total
            ),
            (0, 1)
        );
        app.save_dialog.folder = Some(dir.path().to_path_buf());
        app.save_dialog.file_name = "blocked-import".to_owned();
        {
            let tab = app.tabs.active().expect("demo tab");
            assert_eq!(
                plan_save(&app.save_dialog, tab),
                Err(SaveDialogError::EncodingInProgress)
            );
        }
        {
            let GridMapApp {
                save_dialog, tabs, ..
            } = &mut app;
            let tab = tabs.active_mut().expect("demo tab");
            let (action, _) =
                task11_click_dialog_label(&ctx, save_dialog, tab, "Создать и сохранить");
            assert_eq!(action, SaveDialogAction::None);
            let error = save_dialog.error.clone().expect("encoding inline error");
            assert!(error.contains("Идёт кодирование изображений в AVIF"));
            assert!(
                error.contains("(0 из 1)"),
                "progress suffix expected: {error}"
            );
            assert!(save_dialog.open);
        }
        assert!(!target_path.exists());

        // AVIF encoding completes: saving is available again.
        assert!(app.worker_pool.wait_idle(Duration::from_secs(30)));
        app.poll_worker_events(&ctx);
        assert_eq!(app.active_encoding(), None);
        assert!(app.encoding.is_empty());
        app.open_save_dialog();
        assert_eq!(app.save_dialog.pending_imports, 0);
        assert_eq!(
            (
                app.save_dialog.encoding_completed,
                app.save_dialog.encoding_total
            ),
            (0, 0)
        );
        app.save_dialog.folder = Some(dir.path().to_path_buf());
        app.save_dialog.file_name = "blocked-import".to_owned();
        let action = {
            let GridMapApp {
                save_dialog, tabs, ..
            } = &mut app;
            let tab = tabs.active_mut().expect("demo tab");
            assert!(
                plan_save(save_dialog, tab).is_ok(),
                "saving must be allowed after import and encode complete"
            );
            let (action, _) =
                task11_click_dialog_label(&ctx, save_dialog, tab, "Создать и сохранить");
            action
        };
        let SaveDialogAction::Save { target, title, .. } = action else {
            panic!("expected Save after imports finish, got {action:?}");
        };
        assert_eq!(target.path, target_path);
        app.handle_save_action(
            &ctx,
            SaveDialogAction::Save {
                tab_id,
                target,
                title,
            },
        );
        assert!(
            target_path.is_file(),
            "saving must succeed after progress finishes"
        );
        assert!(!app.save_dialog.open);
        {
            let tab = app.tabs.get(tab_id).expect("demo tab");
            assert_eq!(tab.current_path, Some(target_path.clone()));
            assert_eq!(tab.save_state(), SaveState::Saved);
            assert_eq!(tab.project.locations.len(), 4);
        }
    }

    #[test]
    fn task11_duplicate_pending_imports_at_limit_keep_asset_until_last_failure() {
        let ctx = Context::default();
        let (mut app, tab_id) = task11_app_with_location_count(MAX_LOCATIONS, "Лимит");
        let bytes = task11_png_bytes_with_color([12, 200, 80, 255]);
        let asset_id = asset_id_for_bytes(&bytes);
        let first = app
            .import_image_bytes_async(&bytes, "Первая X")
            .expect("first queue");
        let second = app
            .import_image_bytes_async(&bytes, "Вторая X")
            .expect("second queue");
        assert_ne!(first, second);
        assert_eq!(app.pending_imports.len(), 2);
        assert!(
            app.pending_imports
                .values()
                .all(|pending| pending.asset_id == asset_id)
        );
        assert_eq!(
            app.pending_imports
                .values()
                .filter(|pending| pending.created_asset)
                .count(),
            1,
            "only the first of two identical pending imports created the asset"
        );
        {
            let tab = app.tabs.get(tab_id).expect("limit tab");
            assert_eq!(tab.project.locations.len(), MAX_LOCATIONS);
            assert_eq!(
                tab.assets.get(&asset_id).expect("pending asset").status,
                AssetStatus::Pending
            );
        }
        assert!(app.worker_pool.wait_idle(Duration::from_secs(30)));
        app.poll_worker_events(&ctx);
        {
            let tab = app.tabs.get(tab_id).expect("limit tab");
            assert_eq!(
                tab.project.locations.len(),
                MAX_LOCATIONS,
                "both imports are rejected at the limit"
            );
            assert_eq!(tab.history.undo_len(), 0);
            assert!(
                !tab.assets.contains_key(&asset_id),
                "created asset is removed only after the last pending import fails"
            );
        }
        assert!(app.pending_imports.is_empty());
        assert!(app.encoding.is_empty());
        assert_eq!(app.active_encoding(), None);
        assert_eq!(app.worker_pool.active_jobs(), 0);
        let messages: Vec<&str> = app
            .toasts
            .iter()
            .map(|toast| toast.message.as_str())
            .collect();
        assert_eq!(messages.len(), 2, "both failures must toast: {messages:?}");
        assert!(
            messages
                .iter()
                .all(|message| message.contains("достигнут лимит локаций"))
        );
        assert!(messages.iter().any(|message| message.contains("Первая X")));
        assert!(messages.iter().any(|message| message.contains("Вторая X")));
        assert!(
            app.toasts
                .iter()
                .all(|toast| toast.kind == ToastKind::Alert)
        );
    }

    #[test]
    fn task11_duplicate_pending_imports_with_one_free_slot_keep_referenced_asset() {
        let ctx = Context::default();
        let (mut app, tab_id) = task11_app_with_location_count(MAX_LOCATIONS - 1, "Почти лимит");
        let bytes = task11_png_bytes_with_color([20, 30, 200, 255]);
        let asset_id = asset_id_for_bytes(&bytes);
        let _first = app
            .import_image_bytes_async(&bytes, "Первая X")
            .expect("first queue");
        let _second = app
            .import_image_bytes_async(&bytes, "Вторая X")
            .expect("second queue");
        assert_eq!(app.pending_imports.len(), 2);
        assert!(app.worker_pool.wait_idle(Duration::from_secs(30)));
        app.poll_worker_events(&ctx);
        {
            let tab = app.tabs.get(tab_id).expect("limit tab");
            assert_eq!(
                tab.project.locations.len(),
                MAX_LOCATIONS,
                "exactly one duplicate fits into the free slot"
            );
            assert_eq!(tab.history.undo_len(), 1);
            let added = tab.project.locations.last().expect("added location");
            assert!(added.title == "Первая X" || added.title == "Вторая X");
            assert_eq!(added.image, asset_id);
            let asset = tab.assets.get(&asset_id).expect("referenced asset stays");
            assert_eq!(
                asset.status,
                AssetStatus::Encoding,
                "added location starts AVIF encoding"
            );
        }
        assert!(app.pending_imports.is_empty());
        assert_eq!(app.active_encoding(), Some((0, 1)));
        let limit_toast = app.toasts.last().expect("failed duplicate toast");
        assert_eq!(limit_toast.kind, ToastKind::Alert);
        assert!(limit_toast.message.contains("достигнут лимит локаций"));
        assert!(app.worker_pool.wait_idle(Duration::from_secs(30)));
        app.poll_worker_events(&ctx);
        let asset = app
            .tabs
            .get(tab_id)
            .expect("limit tab")
            .assets
            .get(&asset_id)
            .expect("asset")
            .clone();
        assert_eq!(asset.status, AssetStatus::Ready);
        assert!(asset.avif_data_url.is_some());
        assert_eq!(app.active_encoding(), None);
        assert!(app.encoding.is_empty());
    }

    #[test]
    fn task11_async_import_missing_asset_toasts_unavailable() {
        let ctx = Context::default();
        let mut app = GridMapApp::new_headless();
        let tab_id = app.tabs.active_id().expect("demo tab");
        let bytes = task11_png_bytes_with_color([90, 90, 90, 255]);
        let asset_id = asset_id_for_bytes(&bytes);
        let token = app
            .import_image_bytes_async(&bytes, "Пропавший")
            .expect("queue");
        assert!(app.pending_imports.contains_key(&token));
        {
            let tab = app.tabs.get_mut(tab_id).expect("demo tab");
            let removed = tab.assets.remove(&asset_id);
            assert!(removed.is_some(), "asset existed before forced removal");
        }
        assert!(app.worker_pool.wait_idle(Duration::from_secs(30)));
        app.poll_worker_events(&ctx);
        {
            let tab = app.tabs.get(tab_id).expect("demo tab");
            assert_eq!(
                tab.project.locations.len(),
                3,
                "no location is added for the unavailable asset"
            );
            assert_eq!(tab.history.undo_len(), 0);
            assert!(!tab.assets.contains_key(&asset_id));
        }
        assert!(app.pending_imports.is_empty());
        assert_eq!(app.active_encoding(), None);
        assert!(app.encoding.is_empty());
        assert_eq!(app.worker_pool.active_jobs(), 0);
        let toast = app.toasts.last().expect("missing asset must alert");
        assert_eq!(toast.kind, ToastKind::Alert);
        assert!(toast.message.contains("изображение недоступно"));
        assert!(toast.message.contains("Пропавший"));
    }

    // ------------------------------------------------------------------
    // Строгий тёмный редизайн: раскладка, панели, статус-бар, прогресс
    // ------------------------------------------------------------------

    fn task11_raw_size(width: f32, height: f32, events: Vec<Event>, time: Option<f64>) -> RawInput {
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, height))),
            events,
            time,
            ..RawInput::default()
        }
    }

    fn task11_rects_with_fill(
        shapes: &[egui::epaint::ClippedShape],
        fill: egui::Color32,
    ) -> Vec<Rect> {
        let mut out = Vec::new();
        for clipped in shapes {
            task11_visit_shape(&clipped.shape, &mut |shape| {
                if let egui::Shape::Rect(rect) = shape
                    && rect.fill == fill
                {
                    out.push(rect.rect);
                }
            });
        }
        out
    }

    fn task11_app_click_with(
        ctx: &Context,
        app: &mut GridMapApp,
        width: f32,
        height: f32,
        pos: Pos2,
    ) -> Vec<egui::epaint::ClippedShape> {
        let now = ctx.input(|input| input.time);
        let press = task11_raw_size(
            width,
            height,
            vec![Event::PointerMoved(pos), task11_pointer_button(pos, true)],
            Some(now + 1.0),
        );
        let _ = task11_app_frame(ctx, app, press);
        let release = task11_raw_size(
            width,
            height,
            vec![task11_pointer_button(pos, false)],
            Some(now + 1.05),
        );
        task11_app_frame(ctx, app, release)
    }

    fn task11_click_app_text_with(
        ctx: &Context,
        app: &mut GridMapApp,
        width: f32,
        height: f32,
        label: &str,
        y_min: f32,
        y_max: f32,
    ) -> Vec<egui::epaint::ClippedShape> {
        let input = || task11_raw_size(width, height, Vec::new(), None);
        let _ = task11_app_frame(ctx, app, input());
        let shapes = task11_app_frame(ctx, app, input());
        let target = task11_text_positions(&shapes)
            .into_iter()
            .find(|(text, pos, size)| {
                text == label && {
                    let center_y = pos.y + size.y * 0.5;
                    center_y >= y_min && center_y <= y_max
                }
            })
            .map(|(_, pos, size)| pos + size * 0.5)
            .unwrap_or_else(|| panic!("App frame must paint «{label}» in band {y_min}..{y_max}"));
        task11_app_click_with(ctx, app, width, height, target)
    }

    #[test]
    fn redesign_app_ui_layout_matches_three_window_sizes_and_hides_inspector() {
        let palette = crate::theme::palette();
        for (width, height, inspector_w) in [
            (1440.0_f32, 900.0_f32, 360.0_f32),
            (1280.0, 800.0, 320.0),
            (1100.0, 700.0, 320.0),
        ] {
            let ctx = task11_frame_ctx();
            let mut app = GridMapApp::new_headless();
            assert!(
                app.app_icon.is_none(),
                "headless app must not need an icon texture"
            );
            let input = || task11_raw_size(width, height, Vec::new(), None);
            let _ = task11_app_frame(&ctx, &mut app, input());
            let shapes = task11_app_frame(&ctx, &mut app, input());

            // Canvas viewport: top bars 32+48, dock 48, status bar 28, inspector 360/320.
            let expected =
                Rect::from_min_max(pos2(48.0, 80.0), pos2(width - inspector_w, height - 28.0));
            assert_eq!(
                app.last_viewport, expected,
                "canvas viewport at {width}x{height}"
            );
            assert!(app.ui.inspector_open);
            assert_eq!(app.ui.encoding, None);

            let chrome = task11_rects_with_fill(&shapes, palette.chrome);
            assert!(
                chrome.iter().any(|rect| {
                    rect.top().abs() <= 0.5
                        && (rect.height() - 32.0).abs() <= 0.5
                        && (rect.width() - width).abs() <= 0.5
                }),
                "window chrome must be a {width}x32 surface: {chrome:?}"
            );
            assert!(
                chrome.iter().any(|rect| {
                    (rect.top() - 32.0).abs() <= 0.5
                        && (rect.height() - 48.0).abs() <= 0.5
                        && (rect.width() - width).abs() <= 0.5
                }),
                "document bar must be a {width}x48 surface: {chrome:?}"
            );

            let panel = task11_rects_with_fill(&shapes, palette.panel);
            let body_height = height - 108.0;
            assert!(
                panel.iter().any(|rect| {
                    rect.left().abs() <= 0.5
                        && (rect.top() - 80.0).abs() <= 0.5
                        && (rect.width() - 48.0).abs() <= 0.5
                        && (rect.height() - body_height).abs() <= 0.5
                }),
                "tool dock must be a 48x{body_height} panel at (0,80): {panel:?}"
            );
            assert!(
                panel.iter().any(|rect| {
                    rect.left().abs() <= 0.5
                        && (rect.top() - (height - 28.0)).abs() <= 0.5
                        && (rect.width() - width).abs() <= 0.5
                        && (rect.height() - 28.0).abs() <= 0.5
                }),
                "status bar must be a {width}x28 panel at the bottom: {panel:?}"
            );
            assert!(
                panel.iter().any(|rect| {
                    (rect.left() - (width - inspector_w)).abs() <= 0.5
                        && (rect.top() - 80.0).abs() <= 0.5
                        && (rect.width() - inspector_w).abs() <= 0.5
                        && (rect.height() - body_height).abs() <= 0.5
                }),
                "inspector must be a {inspector_w}x{body_height} panel at the right: {panel:?}"
            );
            let viewport_rects = task11_rects_with_fill(&shapes, palette.viewport);
            assert!(
                viewport_rects
                    .iter()
                    .any(|rect| rect.min.distance(expected.min) <= 1.0
                        && rect.max.distance(expected.max) <= 1.0),
                "canvas viewport surface must match {expected:?}: {viewport_rects:?}"
            );

            let texts = task11_text_positions(&shapes);
            let find_band = |predicate: &dyn Fn(&str) -> bool, y_min: f32, y_max: f32| {
                texts.iter().find(|(text, pos, size)| {
                    predicate(text) && {
                        let center_y = pos.y + size.y * 0.5;
                        center_y >= y_min && center_y <= y_max
                    }
                })
            };
            let top_band = (32.0, 80.0);
            let bottom_band = (height - 28.0, height);
            let status_label = status_text(app.tabs.active().expect("demo tab"));
            let title = find_band(
                &|text| text.starts_with("Земли Семи"),
                top_band.0,
                top_band.1,
            )
            .expect("top bar must paint the atlas title");
            let status = find_band(&|text| text == status_label, top_band.0, top_band.1)
                .expect("top bar must paint the save status");
            let load = find_band(&|text| text == "Загрузить", top_band.0, top_band.1)
                .expect("top bar must paint «Загрузить»");
            let save = find_band(&|text| text == "Сохранить", top_band.0, top_band.1)
                .expect("top bar must paint «Сохранить»");
            for (label, (_, pos, size)) in [
                ("title", title),
                ("status", status),
                ("Загрузить", load),
                ("Сохранить", save),
            ] {
                let center_y = pos.y + size.y * 0.5;
                assert!(
                    (32.0..=80.0).contains(&center_y),
                    "top bar «{label}» must sit in the 48 px document bar, got center y {center_y}"
                );
            }
            assert!(
                title.1.x + title.2.x <= status.1.x - 6.0,
                "title must not overlap the status pill at {width}px: title={:?} status={:?}",
                (title.1, title.2),
                (status.1, status.2)
            );
            assert!(
                status.1.x + status.2.x <= load.1.x - 6.0,
                "status pill must not overlap «Загрузить» at {width}px"
            );
            assert!(
                save.1.x >= 0.0 && save.1.x + save.2.x <= width,
                "«Сохранить» must stay inside the window at {width}px"
            );
            // Compact (< 1240 px) hides the toggle labels but keeps action labels.
            let inspector_in_top_bar = texts.iter().any(|(text, pos, size)| {
                text == "Инспектор" && {
                    let center_y = pos.y + size.y * 0.5;
                    (32.0..=80.0).contains(&center_y)
                }
            });
            if width >= 1240.0 {
                assert!(
                    inspector_in_top_bar,
                    "wide top bar must paint the «Инспектор» toggle label"
                );
                assert!(
                    find_band(&|text| text == "Калькулятор", top_band.0, top_band.1).is_some(),
                    "wide top bar must paint the «Калькулятор» toggle label"
                );
            } else {
                assert!(
                    !inspector_in_top_bar,
                    "compact top bar must hide the toggle labels"
                );
            }
            // Zoom readout stays inside the bottom 28 px status bar.
            let zoom_text = format!(
                "{}%",
                (app.tabs.active().expect("demo tab").camera.zoom * 100.0).round() as i32
            );
            let zoom = find_band(&|text| text == zoom_text, bottom_band.0, bottom_band.1)
                .unwrap_or_else(|| panic!("status bar must paint zoom {zoom_text}"));
            let zoom_center_y = zoom.1.y + zoom.2.y * 0.5;
            assert!(
                zoom_center_y >= height - 28.0 && zoom_center_y <= height,
                "zoom readout must be inside the 28 px status bar, got y {zoom_center_y}"
            );
            let hint = find_band(
                &|text| text.starts_with("Тяните карточки"),
                bottom_band.0,
                bottom_band.1,
            )
            .expect("status bar must paint the active tool hint");
            let hint_center_y = hint.1.y + hint.2.y * 0.5;
            assert!(
                hint_center_y >= height - 28.0 && hint_center_y <= height,
                "tool hint must be inside the status bar, got y {hint_center_y}"
            );
            assert!(
                hint.1.x + hint.2.x <= zoom.1.x,
                "tool hint must not overlap zoom controls"
            );

            // Hiding the inspector returns its width to the canvas.
            app.apply_chrome_action(&ctx, ChromeAction::ToggleInspector);
            assert!(!app.ui.inspector_open);
            let _ = task11_app_frame(&ctx, &mut app, input());
            assert_eq!(
                app.last_viewport,
                Rect::from_min_max(pos2(48.0, 80.0), pos2(width, height - 28.0)),
                "hidden inspector must expand the canvas to the right edge at {width}px"
            );
            app.apply_chrome_action(&ctx, ChromeAction::ToggleInspector);
            let _ = task11_app_frame(&ctx, &mut app, input());
            assert_eq!(app.last_viewport, expected);
        }
    }

    #[test]
    fn redesign_app_ui_status_bar_shows_avif_progress_and_hides_it_from_top_bar() {
        let ctx = task11_frame_ctx();
        let mut app = GridMapApp::new_headless();
        let tab_id = app.tabs.active_id().expect("demo tab");
        app.encoding.insert(
            tab_id,
            EncodingProgress {
                completed: 2,
                total: 5,
            },
        );
        let _ = task11_app_frame(&ctx, &mut app, task11_screen_input(Vec::new()));
        let shapes = task11_app_frame(&ctx, &mut app, task11_screen_input(Vec::new()));
        let texts = task11_text_positions(&shapes);
        let progress = texts
            .iter()
            .find(|(text, _, _)| text == "AVIF 2 из 5")
            .expect("status bar must paint AVIF progress");
        let progress_center_y = progress.1.y + progress.2.y * 0.5;
        assert!(
            (872.0..=900.0).contains(&progress_center_y),
            "AVIF progress must sit in the 28 px bottom status bar, got {progress_center_y}"
        );
        assert!(
            !texts.iter().any(|(text, pos, size)| {
                text.contains("AVIF")
                    && pos.y + size.y * 0.5 >= 32.0
                    && pos.y + size.y * 0.5 <= 80.0
            }),
            "AVIF progress must not be painted in the document bar: {texts:?}"
        );
        let zoom_text = format!(
            "{}%",
            (app.tabs.active().expect("demo tab").camera.zoom * 100.0).round() as i32
        );
        let zoom = texts
            .iter()
            .find(|(text, _, _)| text == &zoom_text)
            .expect("zoom readout must be painted");
        assert!(
            progress.1.x + progress.2.x <= zoom.1.x,
            "AVIF progress must stay left of the zoom readout"
        );
        let hint = texts
            .iter()
            .find(|(text, _, _)| text.starts_with("Тяните карточки"))
            .expect("tool hint must be painted");
        assert!(
            hint.1.x + hint.2.x <= progress.1.x - 6.0,
            "tool hint must be clipped before AVIF progress: hint right {}, progress left {}",
            hint.1.x + hint.2.x,
            progress.1.x
        );
        let status = status_text(app.tabs.active().expect("demo tab"));
        assert!(
            texts.iter().any(|(text, _, _)| &**text == status),
            "save status must stay in the document bar"
        );
        assert_eq!(app.tabs.active().expect("demo tab").history.undo_len(), 0);
    }

    #[test]
    fn redesign_app_ui_toggles_and_inspector_hide_commits_draft() {
        let ctx = task11_frame_ctx();
        let palette = crate::theme::palette();
        let mut app = GridMapApp::new_headless();
        let width = 1440.0_f32;
        let height = 900.0_f32;
        {
            let tab = app.tabs.active_mut().expect("demo tab");
            tab.selection = Selection::Location(LocationId::from(DEMO_PASS_ID));
        }
        let input = || task11_raw_size(width, height, Vec::new(), None);
        let _ = task11_app_frame(&ctx, &mut app, input());
        let initial_shapes = task11_app_frame(&ctx, &mut app, input());
        let field_rects: Vec<Rect> = {
            let mut rects = task11_rects_with_fill(&initial_shapes, palette.input_bg);
            rects.retain(|rect| {
                rect.width() > 100.0
                    && ((rect.height() - crate::theme::FIELD_HEIGHT).abs() <= 0.5
                        || rect.height() >= 60.0)
            });
            rects.sort_by(|a, b| a.top().total_cmp(&b.top()));
            rects
        };
        assert!(!field_rects.is_empty(), "inspector title field must render");
        let title_rect = field_rects[0];

        // Top bar toggle opens the calculator without changing the canvas viewport.
        let _ =
            task11_click_app_text_with(&ctx, &mut app, width, height, "Калькулятор", 32.0, 80.0);
        assert!(app.ui.route_calculator_open);
        assert!(app.route_dialog.is_some());
        let shapes = task11_app_frame(&ctx, &mut app, input());
        let texts: Vec<String> = task11_text_positions(&shapes)
            .into_iter()
            .map(|(text, _, _)| text)
            .collect();
        assert!(
            texts.iter().any(|text| text == "Калькулятор маршрутов"),
            "calculator floating window must be painted: {texts:?}"
        );
        assert_eq!(
            app.last_viewport,
            Rect::from_min_max(pos2(48.0, 80.0), pos2(1080.0, 872.0)),
            "floating calculator must not change the canvas viewport"
        );

        // Click the location title field and type a draft.
        let _ = task11_app_click_with(&ctx, &mut app, width, height, title_rect.center());
        let now = ctx.input(|input| input.time);
        let select_all = task11_raw_size(
            width,
            height,
            vec![task11_key_event(Key::A, true, false, Modifiers::COMMAND)],
            Some(now + 2.0),
        );
        let _ = task11_app_frame(&ctx, &mut app, select_all);
        let typed = task11_raw_size(
            width,
            height,
            vec![Event::Text("Свёрнутый перевал".to_owned())],
            Some(now + 2.05),
        );
        let _ = task11_app_frame(&ctx, &mut app, typed);
        assert_eq!(
            task11_location(app.tabs.active().expect("demo tab"), DEMO_PASS_ID).title,
            "Старый перевал",
            "draft must not commit until blur/collapse"
        );
        assert_eq!(app.tabs.active().expect("demo tab").history.undo_len(), 0);

        // Hide-inspector button in its 40 px header commits the draft and hides the panel.
        let density = crate::theme::InspectorDensity::for_window_width(width);
        let hide_pos = pos2(
            width - (density.side_padding - 8.0).max(4.0) - 16.0,
            80.0 + 20.0,
        );
        let _ = task11_app_click_with(&ctx, &mut app, width, height, hide_pos);
        assert!(
            !app.ui.inspector_open,
            "collapse button must hide the inspector"
        );
        assert_eq!(
            task11_location(app.tabs.active().expect("demo tab"), DEMO_PASS_ID).title,
            "Свёрнутый перевал",
            "hide_requested must commit the pending title draft"
        );
        assert_eq!(app.tabs.active().expect("demo tab").history.undo_len(), 1);
        let shapes = task11_app_frame(&ctx, &mut app, input());
        assert_eq!(
            app.last_viewport,
            Rect::from_min_max(pos2(48.0, 80.0), pos2(width, height - 28.0)),
            "hidden inspector must give its width to the canvas"
        );
        assert!(
            !task11_text_positions(&shapes)
                .iter()
                .any(|(text, _, _)| text == "Название и описание"),
            "hidden inspector must not paint its sections"
        );

        // Reopening the inspector from the top bar restores the 360 px panel.
        let _ = task11_click_app_text_with(&ctx, &mut app, width, height, "Инспектор", 32.0, 80.0);
        assert!(app.ui.inspector_open);
        let _ = task11_app_frame(&ctx, &mut app, input());
        assert_eq!(
            app.last_viewport,
            Rect::from_min_max(pos2(48.0, 80.0), pos2(1080.0, 872.0)),
            "reopened inspector must reserve its width again"
        );
    }
}

// ======================================================================
// QA (ресурсный ресайз заметок): действия, история и отмена
// ======================================================================

mod note_resize_qa_tests {
    use super::*;

    fn long_text() -> String {
        "Длинный текст заметки для проверки переносов и требуемой высоты. ".repeat(10)
    }

    #[test]
    fn qa_resize_note_clamps_validates_noop_and_single_history() {
        let mut tab = self::tab();
        let id = note_id("note-1");
        let original = find_note(&tab, "note-1").clone();
        let original_required = note_height(&original);
        tab.selection = Selection::Note(id.clone());
        tab.history.clear();

        // Явный ресайз: ширина и высота меняются, позиция и текст — нет.
        assert!(resize_note(&mut tab, &id, 360.0, Some(260.0)));
        {
            let note = find_note(&tab, "note-1");
            assert_eq!(note.width, 360.0);
            assert_eq!(note.height, Some(260.0));
            assert_eq!((note.x, note.y), (original.x, original.y));
            assert_eq!(note.title, original.title);
            assert_eq!(note.text, original.text);
            assert_close(note_height(note), 260.0);
        }
        assert_eq!(tab.history.undo_len(), 1);
        assert_eq!(tab.history.redo_len(), 0);

        // Повтор тех же размеров — no-op без записи истории.
        assert!(!resize_note(&mut tab, &id, 360.0, Some(260.0)));
        assert_eq!(tab.history.undo_len(), 1);

        // Клампы min/max для ширины и явной высоты.
        assert!(resize_note(&mut tab, &id, 10.0, Some(10.0)));
        {
            let note = find_note(&tab, "note-1");
            assert_eq!(note.width, MIN_NOTE_WIDTH);
            assert_eq!(note.height, Some(MIN_NOTE_HEIGHT));
            assert!(
                note_height(note) >= original_required - 1.0e-3,
                "эффективная высота не ниже требуемой"
            );
            assert_close(note_height(note), original_required.max(MIN_NOTE_HEIGHT));
        }
        assert_eq!(tab.history.undo_len(), 2);

        assert!(resize_note(&mut tab, &id, 10_000.0, Some(10_000.0)));
        {
            let note = find_note(&tab, "note-1");
            assert_eq!(note.width, MAX_NOTE_WIDTH);
            assert_eq!(note.height, Some(MAX_NOTE_HEIGHT));
            assert_close(note_height(note), MAX_NOTE_HEIGHT);
        }
        assert_eq!(tab.history.undo_len(), 3);

        // Явная высота меньше требуемой: карточка всё равно не ниже требуемой.
        assert!(resize_note(
            &mut tab,
            &id,
            NOTE_DEFAULT_WIDTH,
            Some(MIN_NOTE_HEIGHT)
        ));
        {
            let note = find_note(&tab, "note-1");
            assert_eq!(note.height, Some(MIN_NOTE_HEIGHT));
            assert_close(note_height(note), original_required.max(MIN_NOTE_HEIGHT));
        }
        assert_eq!(tab.history.undo_len(), 4);

        // None возвращает автоматическую высоту.
        assert!(resize_note(&mut tab, &id, NOTE_DEFAULT_WIDTH, None));
        {
            let note = find_note(&tab, "note-1");
            assert_eq!(note.width, NOTE_DEFAULT_WIDTH);
            assert_eq!(note.height, None);
            assert_eq!(*note, original);
        }
        assert_eq!(tab.history.undo_len(), 5);

        // Неконечные значения и отсутствующая заметка отклоняются без истории.
        for (width, height) in [
            (f32::NAN, None),
            (f32::INFINITY, None),
            (f32::NEG_INFINITY, None),
            (300.0, Some(f32::NAN)),
            (300.0, Some(f32::INFINITY)),
            (300.0, Some(f32::NEG_INFINITY)),
        ] {
            assert!(
                !resize_note(&mut tab, &id, width, height),
                "width={width}, height={height:?} must be rejected"
            );
        }
        assert!(!resize_note(&mut tab, &note_id("missing"), 300.0, None));
        assert_eq!(tab.history.undo_len(), 5);
        assert_eq!(*find_note(&tab, "note-1"), original);

        // Undo/Redo — по одной записи на ресайз.
        assert!(tab.undo());
        assert_eq!(find_note(&tab, "note-1").height, Some(MIN_NOTE_HEIGHT));
        assert_eq!(find_note(&tab, "note-1").width, NOTE_DEFAULT_WIDTH);
        assert_eq!(tab.history.undo_len(), 4);
        assert_eq!(tab.history.redo_len(), 1);
        assert!(tab.undo());
        assert_eq!(find_note(&tab, "note-1").width, MAX_NOTE_WIDTH);
        assert_eq!(find_note(&tab, "note-1").height, Some(MAX_NOTE_HEIGHT));
        assert!(tab.redo());
        assert_eq!(find_note(&tab, "note-1").height, Some(MIN_NOTE_HEIGHT));
        assert!(tab.redo());
        assert_eq!(*find_note(&tab, "note-1"), original);
        assert_eq!(tab.history.redo_len(), 0);
    }

    #[test]
    fn qa_begin_note_resize_drag_clamps_required_height_and_is_one_history_entry() {
        let mut tab = self::tab();
        let id = note_id("note-1");
        tab.project.notes[0].text = long_text();
        let original = find_note(&tab, "note-1").clone();
        let start_height = note_height(&original);
        let initial_required = note_height(&original);
        assert_eq!(original.height, None);
        tab.selection = Selection::Note(id.clone());
        tab.history.clear();

        assert!(begin_note_resize(&mut tab, &id, start_height));
        {
            let session = tab.drag.as_ref().expect("drag session");
            assert_eq!(session.kind, DragKind::ResizeNote(id.clone()));
            assert_close(session.start_height, start_height);
            assert!(!session.moved);
        }
        assert!(tab.history.in_transaction());

        // Второй begin во время активного drag отклоняется.
        assert!(!begin_note_resize(&mut tab, &id, start_height));
        assert!(!begin_drag(&mut tab, DragKind::ResizeNote(id.clone())));

        // Суммарная дельта: ширина от исходной, высота — от start_height, не ниже требуемой.
        assert!(update_drag(&mut tab, 100.0, 50.0));
        {
            let note = find_note(&tab, "note-1");
            assert_eq!(note.width, NOTE_DEFAULT_WIDTH + 100.0);
            assert_eq!(note.height, Some(start_height + 50.0));
            assert_eq!((note.x, note.y), (original.x, original.y));
            let auto = Note {
                width: note.width,
                height: None,
                ..note.clone()
            };
            assert!(note_height(note) >= note_height(&auto) - 1.0e-3);
        }
        // Повтор с той же суммарной дельтой не накапливает дрейф.
        assert!(update_drag(&mut tab, 100.0, 50.0));
        assert_eq!(find_note(&tab, "note-1").width, NOTE_DEFAULT_WIDTH + 100.0);
        assert_eq!(find_note(&tab, "note-1").height, Some(start_height + 50.0));

        // Сильное сужение: ширина clamp MIN, высота вырастает до требуемой.
        assert!(update_drag(&mut tab, -10_000.0, -10_000.0));
        let narrow_required = {
            let mut auto = original.clone();
            auto.width = MIN_NOTE_WIDTH;
            auto.height = None;
            note_height(&auto)
        };
        {
            let note = find_note(&tab, "note-1");
            assert_eq!(note.width, MIN_NOTE_WIDTH);
            assert!(
                note.height.expect("explicit height") >= narrow_required - 1.0e-3,
                "height {} must be at least required {}",
                note.height.unwrap(),
                narrow_required
            );
            assert!(
                narrow_required > initial_required,
                "narrow note needs more lines"
            );
            assert_close(note_height(note), narrow_required);
        }

        // Сильное расширение/растяжение: клампы MAX_NOTE_WIDTH/MAX_NOTE_HEIGHT.
        assert!(update_drag(&mut tab, 10_000.0, 10_000.0));
        {
            let note = find_note(&tab, "note-1");
            assert_eq!(note.width, MAX_NOTE_WIDTH);
            assert_eq!(note.height, Some(MAX_NOTE_HEIGHT));
        }

        // Возврат к минимуму: высота снова не ниже требуемой для узкой ширины.
        assert!(update_drag(&mut tab, -10_000.0, -10_000.0));
        let final_width = find_note(&tab, "note-1").width;
        let final_height = find_note(&tab, "note-1").height;
        assert_eq!(final_width, MIN_NOTE_WIDTH);
        assert_close(final_height.expect("explicit height"), narrow_required);

        // Конец drag: ровно одна запись истории на всю сессию.
        assert!(end_drag(&mut tab));
        assert!(tab.drag.is_none());
        assert!(!tab.history.in_transaction());
        assert_eq!(tab.history.undo_len(), 1);
        assert_eq!(tab.history.redo_len(), 0);

        assert!(tab.undo());
        assert_eq!(*find_note(&tab, "note-1"), original);
        assert_eq!(tab.history.undo_len(), 0);
        assert!(tab.redo());
        assert_eq!(find_note(&tab, "note-1").width, final_width);
        assert_eq!(find_note(&tab, "note-1").height, final_height);
        assert_eq!(tab.history.undo_len(), 1);
        assert!(!end_drag(&mut tab), "no active drag after end");
    }

    #[test]
    fn qa_begin_note_resize_rejects_invalid_state_and_cancel_restores() {
        let mut tab = self::tab();
        let id = note_id("note-1");
        let original = tab.project.clone();
        tab.selection = Selection::Note(id.clone());
        tab.history.clear();

        // Неконечная стартовая высота / отсутствующая заметка / чужой drag.
        assert!(!begin_note_resize(&mut tab, &id, f32::NAN));
        assert!(!begin_note_resize(&mut tab, &id, f32::INFINITY));
        assert!(!begin_note_resize(&mut tab, &note_id("missing"), 120.0));
        assert!(tab.drag.is_none());
        assert!(!tab.history.in_transaction());
        assert_eq!(tab.history.undo_len(), 0);

        // Активное inline-редактирование блокирует начало ресайза заметки.
        assert!(begin_inline_edit(
            &mut tab,
            InlineTarget::NoteTitle(id.clone())
        ));
        assert!(!begin_note_resize(&mut tab, &id, 120.0));
        assert!(tab.drag.is_none());
        assert!(tab.inline_edit.is_some());
        let _ = cancel_inline_edit(&mut tab);
        assert!(tab.inline_edit.is_none());
        assert!(!tab.history.in_transaction());

        // Drag без движения завершается no-op и не пишет историю.
        let estimated_height = note_height(find_note(&tab, "note-1"));
        assert!(begin_note_resize(&mut tab, &id, estimated_height));
        assert!(!end_drag(&mut tab));
        assert_eq!(tab.history.undo_len(), 0);
        assert_eq!(tab.project, original);

        // Esc/cancel_drag после изменения восстанавливает проект и не пишет историю.
        assert!(begin_note_resize(&mut tab, &id, estimated_height));
        assert!(update_drag(&mut tab, 80.0, 40.0));
        assert_ne!(tab.project, original);
        assert!(cancel_drag(&mut tab));
        assert_eq!(tab.project, original);
        assert!(tab.drag.is_none());
        assert!(!tab.history.in_transaction());
        assert_eq!(tab.history.undo_len(), 0);
        assert_eq!(tab.history.redo_len(), 0);
        assert!(!cancel_drag(&mut tab), "double cancel is a no-op");

        // begin_drag(ResizeNote) тоже работает и берёт стартовую высоту из геометрии.
        let estimated = note_height(find_note(&tab, "note-1"));
        assert!(begin_drag(&mut tab, DragKind::ResizeNote(id.clone())));
        assert_close(tab.drag.as_ref().expect("drag").start_height, estimated);
        assert!(update_drag(&mut tab, 20.0, 10.0));
        assert_eq!(find_note(&tab, "note-1").width, NOTE_DEFAULT_WIDTH + 20.0);
        assert!(cancel_drag(&mut tab));
        assert_eq!(tab.project, original);
        assert_eq!(tab.history.undo_len(), 0);

        // Отсутствующая заметка в begin_drag отклоняется.
        assert!(!begin_drag(
            &mut tab,
            DragKind::ResizeNote(note_id("missing"))
        ));
        assert!(!tab.history.in_transaction());
    }

    #[test]
    fn qa_update_drag_with_note_metrics_uses_measured_required_height() {
        let mut tab = self::tab();
        let id = note_id("note-1");
        let project_before = tab.project.clone();
        let original = find_note(&tab, "note-1").clone();
        tab.selection = Selection::Note(id.clone());
        tab.history.clear();

        // Нулевая дельта при измеренной требуемой высоте ниже start_height — no-op:
        // автоматическая высота Note не превращается в Some.
        assert!(begin_note_resize(&mut tab, &id, 130.0));
        let low = |_: &str, _: f32| 100.0_f32;
        assert!(!update_drag_with_note_metrics(
            &mut tab,
            0.0,
            0.0,
            Some(&low)
        ));
        let note = find_note(&tab, "note-1");
        assert_eq!(note.height, None, "no-op drag must keep auto height");
        assert_eq!(note.width, NOTE_DEFAULT_WIDTH);
        let _ = cancel_drag(&mut tab);
        assert!(tab.drag.is_none());
        assert!(!tab.history.in_transaction());

        // Измеренная метрика: высота = max(start_height + dy, measured_required).
        assert!(begin_note_resize(&mut tab, &id, 130.0));
        let calls = std::cell::RefCell::new(Vec::<(String, f32)>::new());
        let measured = |text: &str, width: f32| -> f32 {
            calls.borrow_mut().push((text.to_owned(), width));
            300.0
        };
        assert!(update_drag_with_note_metrics(
            &mut tab,
            40.0,
            0.0,
            Some(&measured)
        ));
        {
            let note = find_note(&tab, "note-1");
            assert_eq!(note.width, NOTE_DEFAULT_WIDTH + 40.0);
            assert_eq!(
                note.height,
                Some(300.0),
                "measured required height 300 must win over start_height 130"
            );
        }
        assert_eq!(
            calls.borrow().clone(),
            vec![(original.text.clone(), NOTE_DEFAULT_WIDTH + 40.0)],
            "metric closure receives the note text and the new width"
        );

        // start_height + dy = 180 < 300: высота остаётся измеренной требуемой.
        assert!(update_drag_with_note_metrics(
            &mut tab,
            40.0,
            50.0,
            Some(&measured)
        ));
        assert_eq!(find_note(&tab, "note-1").height, Some(300.0));

        // Суммарная дельта (40, 250): start + 250 = 380 > 300 -> 380.
        assert!(update_drag_with_note_metrics(
            &mut tab,
            40.0,
            250.0,
            Some(&measured)
        ));
        {
            let note = find_note(&tab, "note-1");
            assert_eq!(note.width, NOTE_DEFAULT_WIDTH + 40.0);
            assert_eq!(note.height, Some(380.0));
            assert_eq!((note.x, note.y), (original.x, original.y));
        }
        assert!(end_drag(&mut tab));
        assert_eq!(tab.history.undo_len(), 1);
        assert!(tab.undo());
        assert_eq!(*find_note(&tab, "note-1"), original);

        // None делегирует к оценке geometry::note_height (как старый update_drag).
        assert!(begin_note_resize(&mut tab, &id, 130.0));
        assert!(update_drag_with_note_metrics(&mut tab, 20.0, 0.0, None));
        {
            let note = find_note(&tab, "note-1");
            assert_eq!(note.width, NOTE_DEFAULT_WIDTH + 20.0);
            let auto = Note {
                width: note.width,
                height: None,
                ..note.clone()
            };
            assert_eq!(note.height, Some(130.0_f32.max(note_height(&auto))));
        }
        assert!(cancel_drag(&mut tab));
        assert_eq!(tab.project, project_before);
        assert_eq!(tab.history.undo_len(), 0);
    }
}
