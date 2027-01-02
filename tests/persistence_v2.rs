//! Регрессии `.gridmap` v2 (CBOR): контракт формата, статическая фикстура,
//! roundtrip всех полей, AVIF, дедупликация, ошибки, миграция v1 → v2 и
//! определение формата по сигнатуре.

use std::fs;
use std::io::Cursor;
use std::path::PathBuf;

use chrono::DateTime;
use ciborium::Value as CborValue;
use gridmap_helper::assets::{
    AVIF_QUALITY, AssetStatus, AssetStore, asset_id_for_bytes, asset_id_from_hash, content_hash,
    decode_data_url, decode_image, encode_avif_rgba, encode_data_url, insert_image_from_bytes,
    sniff_image_media_type,
};
use gridmap_helper::model::*;
use gridmap_helper::persistence::*;
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
use tempfile::tempdir;

fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

fn png_bytes(width: u32, height: u32, color: [u8; 4]) -> Vec<u8> {
    let image = RgbaImage::from_pixel(width, height, Rgba(color));
    let mut cursor = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(image)
        .write_to(&mut cursor, ImageFormat::Png)
        .expect("test PNG must encode");
    cursor.into_inner()
}

fn avif_bytes(width: u32, height: u32, color: [u8; 4]) -> Vec<u8> {
    let pixels = (0..width * height).flat_map(|_| color).collect::<Vec<u8>>();
    encode_avif_rgba(&pixels, width, height, AVIF_QUALITY).expect("test AVIF must encode")
}

fn insert_asset(store: &mut AssetStore, bytes: &[u8]) -> AssetId {
    let media_type = sniff_image_media_type(bytes).expect("test image must be recognized");
    let url = encode_data_url(media_type, bytes);
    insert_image_from_bytes(store, &url, bytes).expect("test image must insert into asset store")
}

fn anchor(id: &str, name: &str, u: f32, v: f32, size: Option<f32>) -> Anchor {
    Anchor {
        id: AnchorId::from(id),
        name: name.to_owned(),
        u,
        v,
        size,
    }
}

fn group(
    id: &str,
    name: &str,
    color: GroupColor,
    parent: Option<&str>,
    hidden: bool,
    locked: bool,
) -> Group {
    Group {
        id: GroupId::from(id),
        name: name.to_owned(),
        color,
        parent_id: parent.map(GroupId::from),
        hidden,
        locked,
    }
}

fn note(
    id: &str,
    title: &str,
    tone: NoteTone,
    dimensions: (f32, Option<f32>),
    attachment: Option<NoteAttachment>,
    group_id: Option<&str>,
    flags: (bool, bool),
) -> Note {
    let (width, height) = dimensions;
    let (hidden, locked) = flags;
    Note {
        id: NoteId::from(id),
        x: -12.5,
        y: 24.0,
        width,
        height,
        tone,
        title: title.to_owned(),
        text: format!("Текст заметки {title}."),
        z_index: 12,
        group_id: group_id.map(GroupId::from),
        attachment,
        hidden,
        locked,
    }
}

struct RichFixture {
    project: Project,
    assets: AssetStore,
    viewport: Viewport,
}

/// Полный проект, покрывающий все поля модели: вложенные группы с
/// hidden/locked, локации с якорями/размерами, пути всех форм/маршрутизации с
/// waypoints/bidirectional, заметки всех целей привязки/размеров/тонов.
fn rich_fixture() -> RichFixture {
    let red_png = png_bytes(4, 3, [200, 60, 40, 255]);
    let blue_avif = avif_bytes(16, 16, [40, 110, 210, 255]);
    let mut assets = AssetStore::default();
    let red_id = insert_asset(&mut assets, &red_png);
    let blue_id = insert_asset(&mut assets, &blue_avif);
    assert_eq!(
        assets.get(&red_id).map(|a| a.status),
        Some(AssetStatus::Pending)
    );
    assert_eq!(
        assets.get(&blue_id).map(|a| a.status),
        Some(AssetStatus::Ready)
    );

    let project = Project {
        title: "Полный атлас v2".to_owned(),
        locations: vec![
            Location {
                id: LocationId::from("loc-pass"),
                title: "Старый перевал".to_owned(),
                description: "Горный тракт и застава.".to_owned(),
                image: red_id.clone(),
                x: -600.5,
                y: -250.25,
                width: 372.0,
                aspect: 1.407_407_4,
                anchors: vec![
                    anchor(
                        "pin-pass-north",
                        "Северные ворота",
                        0.84,
                        0.3,
                        Some(MIN_ANCHOR_SIZE),
                    ),
                    anchor("pin-pass-view", "Смотровая площадка", 0.64, 0.8, Some(16.5)),
                ],
                z_index: 3,
                group_id: Some(GroupId::from("grp-child")),
                hidden: true,
                locked: true,
            },
            Location {
                id: LocationId::from("loc-harbor"),
                title: "Северная гавань".to_owned(),
                description: "Вольный порт.".to_owned(),
                image: blue_id,
                x: 120.0,
                y: -300.0,
                width: 318.0,
                aspect: 0.794_871_8,
                anchors: vec![anchor(
                    "pin-harbor-market",
                    "Рыночная площадь",
                    0.73,
                    0.55,
                    None,
                )],
                z_index: 0,
                group_id: None,
                hidden: false,
                locked: false,
            },
            Location {
                id: LocationId::from("loc-observatory"),
                title: "Обсерватория".to_owned(),
                description: "Башня на холме.".to_owned(),
                image: red_id,
                x: 520.0,
                y: 140.0,
                width: 280.0,
                aspect: 1.25,
                anchors: vec![anchor(
                    "pin-observatory-scope",
                    "Телескоп",
                    0.2,
                    0.9,
                    Some(MAX_ANCHOR_SIZE),
                )],
                z_index: -2,
                group_id: Some(GroupId::from("grp-root")),
                hidden: false,
                locked: true,
            },
        ],
        paths: vec![
            Path {
                id: PathId::from("way-salt"),
                from: AnchorId::from("pin-pass-north"),
                to: AnchorId::from("pin-harbor-market"),
                name: "Соляной тракт".to_owned(),
                duration: "3 дня".to_owned(),
                travel_hours: 72.0,
                kind: PathKind::Road,
                shape: PathShape::Curved,
                routing: PathRouting::Over,
                bidirectional: false,
                bend: -0.2,
                waypoints: vec![PathWaypoint {
                    along: 0.25,
                    across: 0.125,
                }],
                description: "Караванная дорога.".to_owned(),
                z_index: 9,
                hidden: false,
                locked: false,
            },
            Path {
                id: PathId::from("way-secret"),
                from: AnchorId::from("pin-pass-view"),
                to: AnchorId::from("pin-harbor-market"),
                name: "Тайная тропа".to_owned(),
                duration: "1 ночь".to_owned(),
                travel_hours: 8.0,
                kind: PathKind::Secret,
                shape: PathShape::Flex,
                routing: PathRouting::Around,
                bidirectional: true,
                bend: 0.4,
                waypoints: vec![
                    PathWaypoint {
                        along: 0.33,
                        across: -0.5,
                    },
                    PathWaypoint {
                        along: 0.66,
                        across: 0.75,
                    },
                ],
                description: "Скрытый обход.".to_owned(),
                z_index: DEFAULT_PATH_Z,
                hidden: true,
                locked: true,
            },
            Path {
                id: PathId::from("way-third"),
                from: AnchorId::from("pin-harbor-market"),
                to: AnchorId::from("pin-observatory-scope"),
                name: "Подъём к башне".to_owned(),
                duration: "30 мин".to_owned(),
                travel_hours: 0.5,
                kind: PathKind::Trail,
                shape: PathShape::Angular,
                routing: PathRouting::Over,
                bidirectional: false,
                bend: 0.0,
                waypoints: Vec::new(),
                description: String::new(),
                z_index: DEFAULT_PATH_Z,
                hidden: false,
                locked: false,
            },
        ],
        notes: vec![
            note(
                "note-location",
                "Слух из таверны",
                NoteTone::Ink,
                (360.0, Some(240.0)),
                Some(NoteAttachment::Location {
                    location_id: LocationId::from("loc-pass"),
                    u: 0.25,
                    v: -1.5,
                }),
                Some("grp-child"),
                (false, false),
            ),
            note(
                "note-anchor",
                "Метка у ворот",
                NoteTone::Parchment,
                (NOTE_DEFAULT_WIDTH, None),
                Some(NoteAttachment::Anchor {
                    anchor_id: AnchorId::from("pin-pass-north"),
                    offset_x: 42.5,
                    offset_y: -17.25,
                }),
                None,
                (false, false),
            ),
            note(
                "note-path",
                "Опасный участок",
                NoteTone::Wine,
                (300.0, Some(120.0)),
                Some(NoteAttachment::Path {
                    path_id: PathId::from("way-salt"),
                }),
                Some("grp-root"),
                (true, true),
            ),
            note(
                "note-group",
                "Северный путь",
                NoteTone::Parchment,
                (NOTE_DEFAULT_WIDTH, None),
                Some(NoteAttachment::Group {
                    group_id: GroupId::from("grp-child"),
                }),
                None,
                (false, false),
            ),
            note(
                "note-free",
                "Свободная заметка",
                NoteTone::Wine,
                (NOTE_DEFAULT_WIDTH, None),
                None,
                None,
                (false, false),
            ),
        ],
        groups: vec![
            group(
                "grp-root",
                "Северный путь",
                GroupColor::Gold,
                None,
                false,
                false,
            ),
            group(
                "grp-child",
                "Дочерняя группа",
                GroupColor::Sky,
                Some("grp-root"),
                true,
                false,
            ),
            group(
                "grp-grand",
                "Внучатая группа",
                GroupColor::Violet,
                Some("grp-child"),
                false,
                true,
            ),
            group(
                "grp-locked",
                "Закрытая группа",
                GroupColor::Rose,
                None,
                true,
                true,
            ),
        ],
    };
    RichFixture {
        project,
        assets,
        viewport: Viewport {
            x: 644.97,
            y: 290.48,
            zoom: 0.8159,
        },
    }
}

fn single_location_project(title: &str, image: AssetId) -> Project {
    Project {
        title: title.to_owned(),
        locations: vec![Location {
            id: LocationId::from("loc-single"),
            title: "Одинокая локация".to_owned(),
            description: "Проверка изображения.".to_owned(),
            image,
            x: 10.0,
            y: 20.0,
            width: 300.0,
            aspect: 1.0,
            anchors: vec![anchor("pin-single", "Вход", 0.5, 0.5, None)],
            z_index: 0,
            group_id: None,
            hidden: false,
            locked: false,
        }],
        paths: Vec::new(),
        notes: Vec::new(),
        groups: Vec::new(),
    }
}

fn dto_v2(project: &Project, assets: &AssetStore, viewport: Option<Viewport>) -> ProjectFileV2 {
    ProjectFileV2::from_domain(project, assets, viewport).expect("v2 DTO must be built")
}

fn assert_dto_valid(file: &ProjectFileV2) {
    validate_project_file_v2(file).expect("v2 DTO must pass validation");
}

fn cbor_map_get<'a>(map: &'a [(CborValue, CborValue)], key: &str) -> &'a CborValue {
    map.iter()
        .find(|(candidate, _)| matches!(candidate, CborValue::Text(text) if text == key))
        .map(|(_, value)| value)
        .unwrap_or_else(|| panic!("CBOR map must contain key «{key}»"))
}

fn cbor_map_get_mut<'a>(map: &'a mut [(CborValue, CborValue)], key: &str) -> &'a mut CborValue {
    map.iter_mut()
        .find(|(candidate, _)| matches!(candidate, CborValue::Text(text) if text == key))
        .map(|(_, value)| value)
        .unwrap_or_else(|| panic!("CBOR map must contain key «{key}»"))
}

fn decode_cbor_root(bytes: &[u8]) -> CborValue {
    let payload = bytes
        .strip_prefix(FORMAT_MAGIC.as_slice())
        .expect("v2 bytes must start with the magic");
    let mut reader = payload;
    let value: CborValue = ciborium::de::from_reader(&mut reader).expect("payload must be CBOR");
    assert!(
        reader.is_empty(),
        "CBOR payload must contain exactly one item"
    );
    value
}

fn encode_with_magic(value: &CborValue) -> Vec<u8> {
    let mut bytes = FORMAT_MAGIC.to_vec();
    ciborium::ser::into_writer(value, &mut bytes).expect("mutated CBOR must encode");
    bytes
}

fn dir_entry_names(dir: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .expect("directory must be readable")
        .map(|entry| {
            entry
                .expect("dir entry must be readable")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

// ----------------------------------------------------------------------
// Константы и статическая фикстура
// ----------------------------------------------------------------------

#[test]
fn v2_constants_match_the_contract() {
    assert_eq!(FORMAT_ID, "gridmap-helper/project");
    assert_eq!(FORMAT_VERSION_V1, 1);
    assert_eq!(FORMAT_VERSION_V2, 2);
    assert_eq!(FORMAT_MAGIC, b"GRIDMAP\0");
    assert_eq!(
        &FORMAT_MAGIC[..],
        &[0x47, 0x52, 0x49, 0x44, 0x4D, 0x41, 0x50, 0x00]
    );
}

#[test]
fn static_v2_fixture_is_cbor_with_magic_byte_strings_and_no_data_urls() {
    let path = fixture_path("v2_sample.gridmap");
    let raw = fs::read(&path).expect("static v2 fixture must be readable");
    assert!(
        raw.starts_with(FORMAT_MAGIC),
        "fixture must start with GRIDMAP\\0; first bytes: {:?}",
        &raw[..raw.len().min(16)]
    );
    assert_eq!(&raw[..FORMAT_MAGIC.len()], FORMAT_MAGIC);
    for forbidden in [b"data:".as_slice(), b"base64".as_slice()] {
        assert!(
            !raw.windows(forbidden.len())
                .any(|window| window == forbidden),
            "binary CBOR fixture must not contain «{}»",
            String::from_utf8_lossy(forbidden)
        );
    }

    let root = decode_cbor_root(&raw);
    let map = root.as_map().expect("v2 root must be a CBOR map");
    let mut keys: Vec<&str> = map
        .iter()
        .map(|(key, _)| key.as_text().expect("root keys must be text"))
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        vec![
            "assets", "format", "project", "savedAt", "version", "viewport"
        ]
    );
    assert_eq!(
        cbor_map_get(map, "format").as_text(),
        Some("gridmap-helper/project")
    );
    let version = cbor_map_get(map, "version")
        .as_integer()
        .expect("version must be an integer");
    assert_eq!(i128::from(version), 2);
    let saved_at = cbor_map_get(map, "savedAt")
        .as_text()
        .expect("savedAt must be text");
    assert!(DateTime::parse_from_rfc3339(saved_at).is_ok());

    let project = cbor_map_get(map, "project")
        .as_map()
        .expect("project must be a CBOR map");
    let project_keys: Vec<&str> = project
        .iter()
        .map(|(key, _)| key.as_text().expect("project keys must be text"))
        .collect();
    for expected in ["title", "groups", "nodes", "roads", "notes"] {
        assert!(
            project_keys.contains(&expected),
            "missing project.{expected}"
        );
    }
    let nodes = cbor_map_get(project, "nodes")
        .as_array()
        .expect("project.nodes must be an array");
    assert_eq!(nodes.len(), 2);
    for node in nodes {
        let node_map = node.as_map().expect("node must be a map");
        assert!(
            node_map
                .iter()
                .any(|(key, _)| key.as_text() == Some("imageId")),
            "v2 node must reference imageId"
        );
        assert!(
            !node_map.iter().any(|(key, _)| key.as_text() == Some("src")),
            "v2 node must not contain v1 src"
        );
    }

    let assets = cbor_map_get(map, "assets")
        .as_array()
        .expect("assets must be an array");
    assert_eq!(assets.len(), 2, "fixture contains two distinct images");
    let mut previous_id: Option<String> = None;
    for asset in assets {
        let asset_map = asset.as_map().expect("asset must be a map");
        let mut asset_keys: Vec<&str> = asset_map
            .iter()
            .map(|(key, _)| key.as_text().expect("asset keys must be text"))
            .collect();
        asset_keys.sort_unstable();
        assert_eq!(asset_keys, vec!["data", "id", "mediaType", "sha256"]);
        let id = cbor_map_get(asset_map, "id")
            .as_text()
            .expect("asset.id must be text");
        let sha256 = cbor_map_get(asset_map, "sha256")
            .as_text()
            .expect("asset.sha256 must be text");
        let media_type = cbor_map_get(asset_map, "mediaType")
            .as_text()
            .expect("asset.mediaType must be text");
        let data = cbor_map_get(asset_map, "data");
        assert!(
            data.is_bytes(),
            "asset.data must be a CBOR byte string, got {data:?}"
        );
        let bytes = data.as_bytes().expect("byte string payload");
        assert!(!bytes.is_empty());
        assert!(
            bytes.starts_with(&[0x89, b'P', b'N', b'G'])
                || sniff_image_media_type(bytes) == Some("image/svg+xml")
        );
        assert_eq!(content_hash(bytes), sha256);
        assert_eq!(asset_id_from_hash(sha256).as_str(), id);
        assert_eq!(sniff_image_media_type(bytes), Some(media_type));
        if let Some(previous) = &previous_id {
            assert!(previous.as_str() < id, "assets must be sorted by id");
        }
        previous_id = Some(id.to_owned());
    }

    let loaded = read_project_file(&path).expect("static v2 fixture must load");
    assert_eq!(loaded.format, FileFormat::V2Cbor);
    assert_eq!(loaded.project.title, "Статичная фикстура v2");
    assert_eq!(loaded.project.locations.len(), 2);
    assert_eq!(loaded.project.paths.len(), 1);
    assert_eq!(loaded.project.notes.len(), 1);
    assert_eq!(loaded.project.groups.len(), 1);
    assert_eq!(loaded.assets.len(), 2);
    assert_eq!(
        loaded.viewport,
        Some(Viewport {
            x: 12.5,
            y: -7.5,
            zoom: 1.25,
        })
    );
    let raw_after = fs::read(&path).expect("fixture must still be readable");
    assert_eq!(raw, raw_after, "reading must not modify the fixture");
}

// ----------------------------------------------------------------------
// Roundtrip, дедупликация, AVIF
// ----------------------------------------------------------------------

#[test]
fn v2_roundtrip_preserves_all_fields_groups_paths_notes_anchors_and_viewport() {
    let fixture = rich_fixture();
    assert_eq!(fixture.project.groups.len(), 4);
    assert!(fixture.project.groups[1].hidden && fixture.project.groups[2].locked);
    assert_eq!(fixture.project.paths.len(), 3);
    assert!(fixture.project.paths.iter().any(|path| path.bidirectional
        && path.kind == PathKind::Secret
        && path.shape == PathShape::Flex
        && path.routing == PathRouting::Around
        && path.waypoints.len() == 2));
    assert!(
        fixture
            .project
            .paths
            .iter()
            .any(|path| path.kind == PathKind::Trail && path.shape == PathShape::Angular)
    );
    assert!(
        fixture
            .project
            .notes
            .iter()
            .any(|note| note.attachment.is_some()
                && note.width == 360.0
                && note.height == Some(240.0)
                && note.tone == NoteTone::Ink)
    );
    assert_eq!(
        fixture.project.locations[0].anchors[0].size,
        Some(MIN_ANCHOR_SIZE)
    );
    assert_eq!(
        fixture.project.locations[2].anchors[0].size,
        Some(MAX_ANCHOR_SIZE)
    );

    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("full-v2.gridmap");
    write_project_file(
        &path,
        &fixture.project,
        &fixture.assets,
        Some(fixture.viewport),
        FileFormat::V2Cbor,
    )
    .expect("v2 project must be written");
    let raw = fs::read(&path).expect("written v2 file must be readable");
    assert!(
        raw.starts_with(FORMAT_MAGIC),
        "v2 file must start with magic"
    );

    let loaded = read_project_file(&path).expect("written v2 project must load");
    assert_eq!(loaded.format, FileFormat::V2Cbor);
    assert_eq!(loaded.project, fixture.project);
    assert_eq!(loaded.viewport, Some(fixture.viewport));
    assert_eq!(loaded.assets, fixture.assets);
    assert_eq!(loaded.saved_at, {
        let parsed =
            DateTime::parse_from_rfc3339(&loaded.saved_at).expect("savedAt must be RFC3339");
        parsed
            .with_timezone(&chrono::Utc)
            .to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
    });
    assert!(loaded.saved_at.ends_with('Z'));

    let dto = ProjectFileV2::decode(&raw).expect("written bytes must decode as v2 DTO");
    assert_eq!(dto.format, FORMAT_ID);
    assert_eq!(dto.version, FORMAT_VERSION_V2);
    assert_eq!(dto.project.groups, fixture.project.groups);
    assert_eq!(dto.project.title, fixture.project.title);
    assert_eq!(dto.project.nodes.len(), 3);
    assert_eq!(dto.project.roads.len(), 3);
    assert_eq!(dto.project.notes.len(), 5);
    assert_eq!(dto.assets.len(), 2);
    assert_eq!(dto.viewport, Some(fixture.viewport));
    for node in &dto.project.nodes {
        assert!(
            loaded.assets.contains_key(&node.image_id),
            "node {} must reference a loaded asset",
            node.id
        );
    }
}

#[test]
fn v2_deduplicates_identical_saved_bytes_orders_assets_by_id_and_keeps_location_order() {
    let first_png = png_bytes(4, 3, [10, 200, 30, 255]);
    let second_png = png_bytes(5, 4, [220, 10, 30, 255]);
    let third_png = png_bytes(6, 5, [30, 40, 230, 255]);
    let mut assets = AssetStore::default();
    let first_id = insert_asset(&mut assets, &first_png);
    let second_id = insert_asset(&mut assets, &second_png);
    let third_id = insert_asset(&mut assets, &third_png);
    let legacy_copy_id = AssetId::from("legacy-copy-with-same-bytes");
    let mut legacy_copy = assets.get(&first_id).expect("first asset").clone();
    legacy_copy.id = legacy_copy_id.clone();
    assets.insert(legacy_copy_id.clone(), legacy_copy);

    let make_location = |id: &str, image: AssetId| Location {
        id: LocationId::from(id),
        title: format!("Локация {id}"),
        description: String::new(),
        image,
        x: 0.0,
        y: 0.0,
        width: 200.0,
        aspect: 1.0,
        anchors: Vec::new(),
        z_index: 0,
        group_id: None,
        hidden: false,
        locked: false,
    };
    let project = Project {
        title: "Дедупликация v2".to_owned(),
        locations: vec![
            make_location("loc-1-legacy-copy", legacy_copy_id.clone()),
            make_location("loc-2-second", second_id.clone()),
            make_location("loc-3-first", first_id.clone()),
            make_location("loc-4-third", third_id.clone()),
        ],
        paths: Vec::new(),
        notes: Vec::new(),
        groups: Vec::new(),
    };
    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("dedup.gridmap");
    write_project_file(&path, &project, &assets, None, FileFormat::V2Cbor)
        .expect("dedup project must write");
    let raw = fs::read(&path).expect("written dedup file must be readable");
    let dto = ProjectFileV2::decode(&raw).expect("dedup bytes must decode");
    assert_eq!(
        dto.assets.len(),
        3,
        "two locations with identical saved bytes must share one asset record"
    );
    let ids: Vec<&str> = dto.assets.iter().map(|asset| asset.id.as_str()).collect();
    let mut sorted = ids.clone();
    sorted.sort_unstable();
    assert_eq!(ids, sorted, "assets must be sorted by id");
    let expected_first = asset_id_for_bytes(&first_png);
    let expected_second = asset_id_for_bytes(&second_png);
    let expected_third = asset_id_for_bytes(&third_png);
    assert_ne!(expected_first, legacy_copy_id);
    let image_ids: Vec<&AssetId> = dto
        .project
        .nodes
        .iter()
        .map(|node| &node.image_id)
        .collect();
    assert_eq!(
        image_ids,
        vec![
            &expected_first,
            &expected_second,
            &expected_first,
            &expected_third
        ],
        "both locations with identical bytes must resolve to the canonical asset id"
    );
    let node_ids: Vec<&str> = dto
        .project
        .nodes
        .iter()
        .map(|node| node.id.as_str())
        .collect();
    assert_eq!(
        node_ids,
        vec![
            "loc-1-legacy-copy",
            "loc-2-second",
            "loc-3-first",
            "loc-4-third"
        ],
        "location order must be preserved independently of asset sorting"
    );

    let loaded = read_project_file(&path).expect("dedup project must load");
    assert_eq!(loaded.format, FileFormat::V2Cbor);
    assert_eq!(loaded.assets.len(), 3);
    assert_eq!(loaded.project.locations.len(), 4);
    for (location, expected_image) in loaded.project.locations.iter().zip([
        &expected_first,
        &expected_second,
        &expected_first,
        &expected_third,
    ]) {
        assert_eq!(&location.image, expected_image);
        assert!(
            loaded.assets.contains_key(expected_image),
            "asset for {} must be present",
            location.id
        );
    }
    assert!(loaded.assets.contains_key(&expected_first));
    assert!(loaded.assets.contains_key(&expected_second));
    assert!(loaded.assets.contains_key(&expected_third));
}

#[test]
fn v2_avif_ready_asset_is_saved_as_avif_bytes_with_derived_id_and_reloads_ready() {
    let mut assets = AssetStore::default();
    let png = png_bytes(8, 6, [240, 20, 20, 255]);
    let png_url = encode_data_url("image/png", &png);
    let original_id = insert_image_from_bytes(&mut assets, &png_url, &png).expect("PNG asset");
    let avif = avif_bytes(16, 16, [20, 210, 60, 255]);
    let avif_url = encode_data_url("image/avif", &avif);
    let expected_id = asset_id_for_bytes(&avif);
    assert_ne!(expected_id, original_id);
    assert_ne!(content_hash(&avif), content_hash(&png));
    {
        let asset = assets.get_mut(&original_id).expect("PNG asset exists");
        asset.avif_data_url = Some(avif_url.clone());
        asset.status = AssetStatus::Ready;
    }
    let project = single_location_project("AVIF v2", original_id.clone());
    let viewport = Some(Viewport {
        x: 1.0,
        y: 2.0,
        zoom: 1.5,
    });
    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("avif-v2.gridmap");
    write_project_file(&path, &project, &assets, viewport, FileFormat::V2Cbor)
        .expect("ready AVIF project must write");

    let raw = fs::read(&path).expect("AVIF v2 file must be readable");
    let root = decode_cbor_root(&raw);
    let map = root.as_map().expect("root map");
    let assets_cbor = cbor_map_get(map, "assets")
        .as_array()
        .expect("assets array");
    assert_eq!(assets_cbor.len(), 1);
    let asset_map = assets_cbor[0].as_map().expect("asset map");
    let data = cbor_map_get(asset_map, "data");
    assert!(data.is_bytes(), "asset.data must be a byte string");
    assert_eq!(data.as_bytes().expect("asset bytes"), &avif);
    assert_eq!(
        cbor_map_get(asset_map, "id").as_text(),
        Some(expected_id.as_str())
    );
    assert_eq!(
        cbor_map_get(asset_map, "sha256").as_text(),
        Some(content_hash(&avif).as_str())
    );
    assert_eq!(
        cbor_map_get(asset_map, "mediaType").as_text(),
        Some("image/avif")
    );
    let project_map = cbor_map_get(map, "project").as_map().expect("project map");
    let nodes = cbor_map_get(project_map, "nodes")
        .as_array()
        .expect("nodes array");
    let node_map = nodes[0].as_map().expect("node map");
    assert_eq!(
        cbor_map_get(node_map, "imageId").as_text(),
        Some(expected_id.as_str()),
        "node imageId must reference AVIF bytes, not the in-memory source asset"
    );

    let loaded = read_project_file(&path).expect("AVIF v2 project must load");
    assert_eq!(loaded.format, FileFormat::V2Cbor);
    assert_eq!(loaded.viewport, viewport);
    assert_eq!(loaded.project.locations[0].image, expected_id);
    assert_ne!(loaded.project.locations[0].image, original_id);
    assert_eq!(loaded.assets.len(), 1);
    let asset = loaded.assets.get(&expected_id).expect("AVIF asset loaded");
    assert_eq!(asset.id, expected_id);
    assert_eq!(asset.status, AssetStatus::Ready);
    assert_eq!(asset.content_hash, content_hash(&avif));
    assert_eq!(asset.avif_data_url.as_deref(), Some(avif_url.as_str()));
    assert_eq!(asset.original_data_url, avif_url);
    assert_eq!((asset.width, asset.height), (16, 16));
    assert!(asset.thumbnail.is_none());
    let decoded = decode_image(&avif).expect("stored AVIF bytes must decode");
    assert_eq!((decoded.width, decoded.height), (16, 16));
    assert_eq!(decoded.rgba.len(), 16 * 16 * 4);
    assert_eq!(
        decode_data_url(&asset.original_data_url)
            .expect("loaded data URL must parse")
            .bytes,
        avif
    );

    // read -> write -> read: уже прочитанный AVIF-ассет остаётся каноничным и Ready.
    let second_path = dir.path().join("avif-v2-rewrite.gridmap");
    write_project_file(
        &second_path,
        &loaded.project,
        &loaded.assets,
        loaded.viewport,
        FileFormat::V2Cbor,
    )
    .expect("re-read AVIF project must write again");
    let second_raw = fs::read(&second_path).expect("rewritten AVIF file must be readable");
    let second_root = decode_cbor_root(&second_raw);
    let second_map = second_root.as_map().expect("root map");
    let second_assets = cbor_map_get(second_map, "assets")
        .as_array()
        .expect("assets array");
    assert_eq!(second_assets.len(), 1);
    let second_asset = second_assets[0].as_map().expect("asset map");
    assert_eq!(
        cbor_map_get(second_asset, "data")
            .as_bytes()
            .expect("asset bytes"),
        &avif,
        "rewriting a loaded AVIF asset must keep the same AVIF bytes"
    );
    assert_eq!(
        cbor_map_get(second_asset, "id").as_text(),
        Some(expected_id.as_str())
    );
    assert_eq!(
        cbor_map_get(second_asset, "sha256").as_text(),
        Some(content_hash(&avif).as_str())
    );
    assert_eq!(
        cbor_map_get(second_asset, "mediaType").as_text(),
        Some("image/avif")
    );
    let second_nodes = cbor_map_get(
        cbor_map_get(second_map, "project")
            .as_map()
            .expect("project map"),
        "nodes",
    )
    .as_array()
    .expect("nodes array");
    assert_eq!(
        cbor_map_get(second_nodes[0].as_map().expect("node map"), "imageId").as_text(),
        Some(expected_id.as_str()),
        "rewritten node must keep the canonical AVIF imageId"
    );
    let loaded_again = read_project_file(&second_path).expect("rewritten AVIF must load");
    assert_eq!(loaded_again.format, FileFormat::V2Cbor);
    assert_eq!(loaded_again.project, loaded.project);
    assert_eq!(loaded_again.assets, loaded.assets);
    assert_eq!(loaded_again.viewport, viewport);
    let again_asset = loaded_again
        .assets
        .get(&expected_id)
        .expect("AVIF asset must still be loaded");
    assert_eq!(again_asset.id, expected_id);
    assert_eq!(again_asset.status, AssetStatus::Ready);
    assert_eq!(again_asset.content_hash, content_hash(&avif));
    assert_eq!(
        again_asset.avif_data_url.as_deref(),
        Some(avif_url.as_str())
    );
    assert_eq!(again_asset.original_data_url, avif_url);
    assert_eq!((again_asset.width, again_asset.height), (16, 16));
    assert_ne!(loaded_again.project.locations[0].image, original_id);
    assert_eq!(loaded_again.project.locations[0].image, expected_id);
}

#[test]
fn v2_uses_original_bytes_unless_asset_is_ready_with_avif_url() {
    let png = png_bytes(4, 3, [5, 90, 200, 255]);
    let png_url = encode_data_url("image/png", &png);
    let avif = avif_bytes(16, 16, [200, 90, 5, 255]);
    let avif_url = encode_data_url("image/avif", &avif);
    let mut assets = AssetStore::default();
    let original_id = insert_image_from_bytes(&mut assets, &png_url, &png).expect("PNG asset");
    let project = single_location_project("Fallback v2", original_id.clone());
    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("fallback-v2.gridmap");

    // Pending asset with a stray avif_data_url must still save the original PNG.
    {
        let asset = assets.get_mut(&original_id).expect("PNG asset");
        asset.avif_data_url = Some(avif_url.clone());
        asset.status = AssetStatus::Pending;
    }
    write_project_file(&path, &project, &assets, None, FileFormat::V2Cbor)
        .expect("pending project must write");
    let loaded = read_project_file(&path).expect("pending project must load");
    assert_eq!(loaded.format, FileFormat::V2Cbor);
    assert_eq!(loaded.project.locations[0].image, original_id);
    let asset = loaded.assets.get(&original_id).expect("PNG asset loaded");
    assert_eq!(asset.status, AssetStatus::Pending);
    assert_eq!(asset.avif_data_url, None);
    assert_eq!(asset.original_data_url, png_url);
    assert_eq!((asset.width, asset.height), (4, 3));
    assert_eq!(
        decode_data_url(&asset.original_data_url)
            .expect("PNG data URL")
            .bytes,
        png
    );

    // Failed asset falls back to the original as well.
    {
        let asset = assets.get_mut(&original_id).expect("PNG asset");
        asset.status = AssetStatus::Failed;
        asset.avif_data_url = None;
    }
    write_project_file(&path, &project, &assets, None, FileFormat::V2Cbor)
        .expect("failed project must write");
    let loaded = read_project_file(&path).expect("failed project must load");
    assert_eq!(loaded.project.locations[0].image, original_id);
    let asset = loaded.assets.get(&original_id).expect("PNG asset loaded");
    assert_eq!(asset.status, AssetStatus::Pending);
    assert_eq!(asset.original_data_url, png_url);

    // Ready without an AVIF derivative also saves the original.
    {
        let asset = assets.get_mut(&original_id).expect("PNG asset");
        asset.status = AssetStatus::Ready;
        asset.avif_data_url = None;
    }
    write_project_file(&path, &project, &assets, None, FileFormat::V2Cbor)
        .expect("ready without AVIF must write");
    let loaded = read_project_file(&path).expect("ready without AVIF must load");
    assert_eq!(loaded.project.locations[0].image, original_id);
    let asset = loaded.assets.get(&original_id).expect("PNG asset loaded");
    assert_eq!(asset.original_data_url, png_url);
    assert_eq!(asset.avif_data_url, None);
}

// ----------------------------------------------------------------------
// v1-совместимость и миграция v1 → v2
// ----------------------------------------------------------------------

#[test]
fn legacy_fixture_reads_as_v1_json_without_modifying_the_file() {
    let path = fixture_path("legacy_layout.gridmap");
    let before = fs::read(&path).expect("legacy fixture must be readable");
    let loaded = read_project_file(&path).expect("legacy fixture must load");
    assert_eq!(loaded.format, FileFormat::V1Json);
    assert_eq!(loaded.project.title, "Земли Семи Ветров");
    assert_eq!(loaded.assets.len(), 2);
    let after = fs::read(&path).expect("legacy fixture must still be readable");
    assert_eq!(before, after, "reading a v1 file must not modify it");
}

#[test]
fn v1_write_remains_pretty_json_with_trailing_newline_and_reads_as_v1() {
    let fixture = rich_fixture();
    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("legacy-v1.gridmap");
    write_project_file(
        &path,
        &fixture.project,
        &fixture.assets,
        Some(fixture.viewport),
        FileFormat::V1Json,
    )
    .expect("v1 project must write");
    let raw = fs::read(&path).expect("written v1 file must be readable");
    assert!(
        !raw.starts_with(FORMAT_MAGIC),
        "v1 write must not emit the v2 magic"
    );
    let text = String::from_utf8(raw.clone()).expect("v1 file must be UTF-8 JSON");
    assert!(text.ends_with('\n'), "v1 JSON must end with a newline");
    assert!(text.contains("\n  \"format\": \"gridmap-helper/project\""));
    let value: serde_json::Value = serde_json::from_str(&text).expect("v1 must be valid JSON");
    assert_eq!(value["version"], serde_json::json!(1));
    assert!(
        value["project"]["nodes"][0]["src"]
            .as_str()
            .is_some_and(|src| src.starts_with("data:image/png;base64,")),
        "v1 nodes keep the src data URL"
    );
    let before = raw.clone();
    let loaded = read_project_file(&path).expect("v1 file must load");
    assert_eq!(loaded.format, FileFormat::V1Json);
    assert_eq!(loaded.project, fixture.project);
    assert_eq!(
        fs::read(&path).expect("v1 file must remain readable"),
        before
    );
}

#[test]
fn migration_v1_fixture_to_v2_preserves_project_viewport_and_image_assets() {
    let fixture_path = fixture_path("legacy_layout.gridmap");
    let fixture_before = fs::read(&fixture_path).expect("legacy fixture must be readable");
    let loaded_v1 = read_project_file(&fixture_path).expect("v1 fixture must load");
    assert_eq!(loaded_v1.format, FileFormat::V1Json);
    let dir = tempdir().expect("tempdir");
    let v2_path = dir.path().join("migrated.gridmap");
    write_project_file(
        &v2_path,
        &loaded_v1.project,
        &loaded_v1.assets,
        loaded_v1.viewport,
        FileFormat::V2Cbor,
    )
    .expect("migrated v2 file must write");
    let loaded_v2 = read_project_file(&v2_path).expect("migrated v2 file must load");
    assert_eq!(loaded_v2.format, FileFormat::V2Cbor);
    assert_eq!(loaded_v2.project, loaded_v1.project);
    assert_eq!(loaded_v2.viewport, loaded_v1.viewport);
    assert_eq!(loaded_v2.assets, loaded_v1.assets);
    assert_eq!(loaded_v2.project.locations.len(), 2);
    for location in &loaded_v2.project.locations {
        let asset_v2 = loaded_v2
            .assets
            .get(&location.image)
            .expect("location asset must be available after migration");
        let payload_v2 = decode_data_url(&asset_v2.original_data_url).expect("v2 data URL");
        assert_eq!(payload_v2.media_type, "image/svg+xml");
        assert_eq!(
            sniff_image_media_type(&payload_v2.bytes),
            Some("image/svg+xml")
        );
        assert_eq!(asset_v2.content_hash, content_hash(&payload_v2.bytes));
        assert_eq!(asset_v2.id, asset_id_for_bytes(&payload_v2.bytes));
        assert_eq!(
            (asset_v2.width, asset_v2.height),
            if location.id.as_str() == "loc-pass" {
                (1024, 768)
            } else {
                (1024, 1280)
            }
        );
        assert_eq!(asset_v2.status, AssetStatus::Pending);
    }
    assert_eq!(
        fs::read(&fixture_path).expect("legacy fixture must stay readable"),
        fixture_before,
        "migration must not modify the legacy v1 fixture"
    );
}

#[test]
fn migration_full_v1_project_to_v2_preserves_project_viewport_and_actual_images() {
    let fixture = rich_fixture();
    let dir = tempdir().expect("tempdir");
    let v1_path = dir.path().join("full-v1.gridmap");
    write_project_file(
        &v1_path,
        &fixture.project,
        &fixture.assets,
        Some(fixture.viewport),
        FileFormat::V1Json,
    )
    .expect("v1 source must write");
    let loaded_v1 = read_project_file(&v1_path).expect("v1 source must load");
    assert_eq!(loaded_v1.format, FileFormat::V1Json);
    assert_eq!(loaded_v1.project, fixture.project);
    let v2_path = dir.path().join("full-v2-from-v1.gridmap");
    write_project_file(
        &v2_path,
        &loaded_v1.project,
        &loaded_v1.assets,
        loaded_v1.viewport,
        FileFormat::V2Cbor,
    )
    .expect("v2 migrated file must write");
    let loaded_v2 = read_project_file(&v2_path).expect("v2 migrated file must load");
    assert_eq!(loaded_v2.format, FileFormat::V2Cbor);
    assert_eq!(loaded_v2.project, loaded_v1.project);
    assert_eq!(loaded_v2.viewport, loaded_v1.viewport);
    assert_eq!(loaded_v2.saved_at.len(), loaded_v1.saved_at.len());
    assert!(DateTime::parse_from_rfc3339(&loaded_v2.saved_at).is_ok());
    assert_eq!(loaded_v2.assets.len(), loaded_v1.assets.len());
    for location in &loaded_v2.project.locations {
        let asset_v1 = loaded_v1
            .assets
            .get(&location.image)
            .expect("v1 asset must exist");
        let asset_v2 = loaded_v2
            .assets
            .get(&location.image)
            .expect("v2 asset must exist");
        let saved_url_v1 = if asset_v1.status == AssetStatus::Ready {
            asset_v1
                .avif_data_url
                .as_deref()
                .unwrap_or(&asset_v1.original_data_url)
        } else {
            &asset_v1.original_data_url
        };
        let saved_url_v2 = if asset_v2.status == AssetStatus::Ready {
            asset_v2
                .avif_data_url
                .as_deref()
                .unwrap_or(&asset_v2.original_data_url)
        } else {
            &asset_v2.original_data_url
        };
        let payload_v1 = decode_data_url(saved_url_v1).expect("v1 saved bytes");
        let payload_v2 = decode_data_url(saved_url_v2).expect("v2 saved bytes");
        assert_eq!(
            payload_v1.bytes, payload_v2.bytes,
            "image bytes must survive migration"
        );
        assert_eq!(
            (asset_v1.width, asset_v1.height),
            (asset_v2.width, asset_v2.height)
        );
        assert_eq!(asset_v1.status, asset_v2.status);
        assert_eq!(asset_v1.content_hash, asset_v2.content_hash);
        assert_eq!(asset_v1.id, asset_v2.id);
    }
    // Both source files stay intact after reading.
    assert_eq!(
        read_project_file(&v1_path).expect("v1 reread").format,
        FileFormat::V1Json
    );
    assert_eq!(
        read_project_file(&v2_path).expect("v2 reread").format,
        FileFormat::V2Cbor
    );
}

#[test]
fn v1_to_v2_migration_allows_asset_id_change_for_avif_derivative() {
    let png = png_bytes(8, 6, [10, 20, 30, 255]);
    let png_url = encode_data_url("image/png", &png);
    let avif = avif_bytes(16, 16, [30, 20, 10, 255]);
    let avif_url = encode_data_url("image/avif", &avif);
    let mut assets = AssetStore::default();
    let source_id = insert_image_from_bytes(&mut assets, &png_url, &png).expect("PNG asset");
    {
        let asset = assets.get_mut(&source_id).expect("PNG asset");
        asset.avif_data_url = Some(avif_url.clone());
        asset.status = AssetStatus::Ready;
    }
    let project = single_location_project("Миграция с AVIF", source_id.clone());
    let expected_avif_id = asset_id_for_bytes(&avif);
    assert_ne!(source_id, expected_avif_id);
    let dir = tempdir().expect("tempdir");
    let v1_path = dir.path().join("avif-v1.gridmap");
    let v2_path = dir.path().join("avif-v2-migrated.gridmap");
    write_project_file(&v1_path, &project, &assets, None, FileFormat::V1Json)
        .expect("v1 with AVIF must write");
    let loaded_v1 = read_project_file(&v1_path).expect("v1 with AVIF must load");
    assert_eq!(loaded_v1.format, FileFormat::V1Json);
    write_project_file(
        &v2_path,
        &loaded_v1.project,
        &loaded_v1.assets,
        loaded_v1.viewport,
        FileFormat::V2Cbor,
    )
    .expect("v2 migrated AVIF must write");
    let loaded_v2 = read_project_file(&v2_path).expect("v2 migrated AVIF must load");
    assert_eq!(loaded_v2.format, FileFormat::V2Cbor);
    assert_eq!(loaded_v2.project, loaded_v1.project);
    assert_eq!(loaded_v2.assets, loaded_v1.assets);
    assert_eq!(loaded_v1.project.locations[0].image, expected_avif_id);
    assert_eq!(loaded_v2.project.locations[0].image, expected_avif_id);
    for loaded in [&loaded_v1, &loaded_v2] {
        let asset = loaded
            .assets
            .get(&expected_avif_id)
            .expect("AVIF asset must exist");
        assert_eq!(asset.status, AssetStatus::Ready);
        assert_eq!(asset.content_hash, content_hash(&avif));
        assert_eq!(asset.avif_data_url.as_deref(), Some(avif_url.as_str()));
        assert_eq!((asset.width, asset.height), (16, 16));
    }
    // In-memory AssetId referred to the source PNG; file/domain after reading refers to AVIF bytes.
    let mut expected_domain = project.clone();
    expected_domain.locations[0].image = expected_avif_id;
    assert_eq!(loaded_v2.project, expected_domain);
}

// ----------------------------------------------------------------------
// Ошибки v2 и атомарность записи
// ----------------------------------------------------------------------

#[test]
fn v2_envelope_rejects_unknown_format_version_and_saved_at() {
    let fixture = rich_fixture();
    let base = dto_v2(&fixture.project, &fixture.assets, Some(fixture.viewport));
    assert_dto_valid(&base);

    let mut wrong_format = base.clone();
    wrong_format.format = "other/project".to_owned();
    let error = validate_project_file_v2(&wrong_format).expect_err("wrong format must fail");
    assert!(
        matches!(&error, LoadError::UnsupportedFormat { found, expected } if found == "other/project" && *expected == FORMAT_ID),
        "{error:?}"
    );

    for version in [0_u32, 1, 3] {
        let mut wrong_version = base.clone();
        wrong_version.version = version;
        let error = validate_project_file_v2(&wrong_version).expect_err("wrong version must fail");
        assert!(
            matches!(
                &error,
                LoadError::UnsupportedVersion {
                    found,
                    supported: FORMAT_VERSION_V2
                } if *found == version
            ),
            "version={version}: {error:?}"
        );
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("wrong-version.gridmap");
        fs::write(
            &path,
            wrong_version.encode().expect("encode wrong version DTO"),
        )
        .expect("write wrong version file");
        let error = read_project_file(&path).expect_err("read wrong version must fail");
        assert!(
            matches!(&error, LoadError::UnsupportedVersion { found, supported: 2 } if *found == version),
            "version={version}: {error:?}"
        );
    }

    let mut bad_saved_at = base.clone();
    bad_saved_at.saved_at = "not-a-timestamp".to_owned();
    let error = validate_project_file_v2(&bad_saved_at).expect_err("bad savedAt must fail");
    assert!(
        matches!(&error, LoadError::InvalidSavedAt(value) if value == "not-a-timestamp"),
        "{error:?}"
    );
}

#[test]
fn v2_cbor_encode_error_variant_is_typed_and_descriptive() {
    let error = LoadError::CborEncode(ciborium::ser::Error::Value(
        "unsupported value for test".to_owned(),
    ));
    let message = error.to_string();
    assert!(message.contains("CBOR"), "{message}");
    assert!(message.contains("unsupported value for test"), "{message}");
    assert!(matches!(error, LoadError::CborEncode(_)));
}

#[test]
fn v2_decode_rejects_magic_cbor_truncation_trailing_bytes_and_non_byte_data() {
    let fixture = rich_fixture();
    let file = dto_v2(&fixture.project, &fixture.assets, Some(fixture.viewport));
    let bytes = file.encode().expect("valid v2 bytes");
    assert!(bytes.starts_with(FORMAT_MAGIC));

    let mut wrong_magic = bytes.clone();
    wrong_magic[0] = b'X';
    let error = ProjectFileV2::decode(&wrong_magic).expect_err("wrong magic must fail");
    assert!(matches!(error, LoadError::InvalidMagic), "{error:?}");
    assert!(error.to_string().contains("GRIDMAP"));
    let dir = tempdir().expect("tempdir");
    let wrong_magic_path = dir.path().join("wrong-magic.gridmap");
    fs::write(&wrong_magic_path, &wrong_magic).expect("write wrong magic file");
    let error = read_project_file(&wrong_magic_path).expect_err("wrong magic file must fail");
    assert!(
        matches!(&error, LoadError::IoRead { source, .. } if source.kind() == std::io::ErrorKind::InvalidData)
            || matches!(&error, LoadError::Json(_)),
        "wrong magic must not be read as v2: {error:?}"
    );

    for truncated in [
        &bytes[..FORMAT_MAGIC.len()],
        &bytes[..bytes.len() - 1],
        &bytes[..bytes.len() - 5],
    ] {
        let error = ProjectFileV2::decode(truncated).expect_err("truncated CBOR must fail");
        assert!(matches!(error, LoadError::CborDecode(_)), "{error:?}");
        assert!(error.to_string().contains("CBOR"));
    }
    let truncated_path = dir.path().join("truncated.gridmap");
    fs::write(&truncated_path, &bytes[..bytes.len() - 1]).expect("write truncated file");
    let error = read_project_file(&truncated_path).expect_err("truncated file must fail");
    assert!(matches!(error, LoadError::CborDecode(_)), "{error:?}");

    for extra in [vec![0x00_u8], vec![0xFF_u8, 0x00]] {
        let mut trailing = bytes.clone();
        trailing.extend_from_slice(&extra);
        let error = ProjectFileV2::decode(&trailing).expect_err("trailing bytes must fail");
        assert!(
            matches!(&error, LoadError::TrailingCborData { found } if *found == extra.len()),
            "{error:?}"
        );
        let trailing_path = dir.path().join(format!("trailing-{}.gridmap", extra.len()));
        fs::write(&trailing_path, &trailing).expect("write trailing file");
        let error = read_project_file(&trailing_path).expect_err("trailing data file must fail");
        assert!(
            matches!(&error, LoadError::TrailingCborData { found } if *found == extra.len()),
            "{error:?}"
        );
    }

    // data как массив чисел вместо CBOR byte string.
    let mut root = decode_cbor_root(&bytes);
    {
        let map = root.as_map_mut().expect("root map");
        let assets = cbor_map_get_mut(map, "assets")
            .as_array_mut()
            .expect("assets array");
        let asset = assets[0].as_map_mut().expect("asset map");
        let data = cbor_map_get_mut(asset, "data");
        let raw_bytes = data.as_bytes().expect("valid asset bytes").clone();
        *data = CborValue::Array(
            raw_bytes
                .into_iter()
                .map(|byte| CborValue::Integer(u64::from(byte).into()))
                .collect(),
        );
    }
    let array_data = encode_with_magic(&root);
    let error = ProjectFileV2::decode(&array_data).expect_err("array data must fail");
    assert!(matches!(error, LoadError::CborDecode(_)), "{error:?}");
    let array_path = dir.path().join("array-data.gridmap");
    fs::write(&array_path, &array_data).expect("write array data file");
    let error = read_project_file(&array_path).expect_err("array data file must fail");
    assert!(matches!(error, LoadError::CborDecode(_)), "{error:?}");

    // data как текстовая строка (base64) тоже не byte string.
    let mut root = decode_cbor_root(&bytes);
    {
        let map = root.as_map_mut().expect("root map");
        let assets = cbor_map_get_mut(map, "assets")
            .as_array_mut()
            .expect("assets array");
        let asset = assets[0].as_map_mut().expect("asset map");
        *cbor_map_get_mut(asset, "data") = CborValue::Text("base64-not-allowed".to_owned());
    }
    let text_data = encode_with_magic(&root);
    let error = ProjectFileV2::decode(&text_data).expect_err("text data must fail");
    assert!(matches!(error, LoadError::CborDecode(_)), "{error:?}");

    // Отсутствующий обязательный imageId в CBOR-узле — ошибка декодирования.
    let mut root = decode_cbor_root(&bytes);
    {
        let map = root.as_map_mut().expect("root map");
        let project = cbor_map_get_mut(map, "project")
            .as_map_mut()
            .expect("project map");
        let nodes = cbor_map_get_mut(project, "nodes")
            .as_array_mut()
            .expect("nodes array");
        let node = nodes[0].as_map_mut().expect("node map");
        let position = node
            .iter()
            .position(|(key, _)| key.as_text() == Some("imageId"))
            .expect("fixture node must have imageId");
        node.remove(position);
    }
    let missing_image_id = encode_with_magic(&root);
    let error = ProjectFileV2::decode(&missing_image_id).expect_err("missing imageId must fail");
    assert!(matches!(error, LoadError::CborDecode(_)), "{error:?}");
}

#[test]
fn v2_validation_rejects_asset_hash_id_media_type_size_mismatches_and_unused_assets() {
    let fixture = rich_fixture();
    let base = dto_v2(&fixture.project, &fixture.assets, Some(fixture.viewport));
    assert_dto_valid(&base);
    let png_index = base
        .assets
        .iter()
        .position(|asset| asset.media_type == "image/png")
        .expect("rich fixture must contain a PNG asset");
    let canonical = base.assets[png_index].id.clone();
    let computed = content_hash(&base.assets[png_index].data);

    let mut wrong_hash = base.clone();
    wrong_hash.assets[png_index].sha256 = "0".repeat(64);
    let error = validate_project_file_v2(&wrong_hash).expect_err("hash mismatch must fail");
    assert!(
        matches!(&error, LoadError::AssetHashMismatch { asset_id, declared, computed: actual }
            if asset_id == canonical.as_str() && declared == &"0".repeat(64) && actual == &computed),
        "{error:?}"
    );

    let mut wrong_id = base.clone();
    wrong_id.assets[png_index].id = AssetId::from("asset-deadbeef");
    let error = validate_project_file_v2(&wrong_id).expect_err("id mismatch must fail");
    assert!(
        matches!(&error, LoadError::AssetIdMismatch { asset_id, expected }
            if asset_id == "asset-deadbeef" && expected == canonical.as_str()),
        "{error:?}"
    );

    let mut wrong_media = base.clone();
    wrong_media.assets[png_index].media_type = "image/jpeg".to_owned();
    let error = validate_project_file_v2(&wrong_media).expect_err("media mismatch must fail");
    assert!(
        matches!(&error, LoadError::AssetMediaTypeMismatch { asset_id, declared, detected }
            if asset_id == canonical.as_str() && declared == "image/jpeg" && detected == "image/png"),
        "{error:?}"
    );
    let dir = tempdir().expect("tempdir");
    let bad_media_path = dir.path().join("bad-media.gridmap");
    fs::write(
        &bad_media_path,
        wrong_media.encode().expect("encode wrong media DTO"),
    )
    .expect("write wrong media file");
    let error = read_project_file(&bad_media_path).expect_err("wrong media file must fail");
    assert!(
        matches!(&error, LoadError::AssetMediaTypeMismatch { declared, detected, .. }
            if declared == "image/jpeg" && detected == "image/png"),
        "{error:?}"
    );

    let mut huge = base.clone();
    let huge_bytes = MAX_IMAGE_BYTES + 1;
    huge.assets = vec![AssetDto {
        id: AssetId::from("asset-huge"),
        sha256: String::new(),
        media_type: "image/png".to_owned(),
        data: vec![0_u8; huge_bytes],
    }];
    let error = validate_project_file_v2(&huge).expect_err("too large asset must fail");
    assert!(
        matches!(&error, LoadError::AssetTooLarge { asset_id, size, max }
            if asset_id == "asset-huge" && *size == huge_bytes && *max == MAX_IMAGE_BYTES),
        "{error:?}"
    );

    let mut missing_asset = base.clone();
    missing_asset.project.nodes[0].image_id = AssetId::from("asset-missing");
    let error = validate_project_file_v2(&missing_asset).expect_err("missing asset must fail");
    assert!(
        matches!(&error, LoadError::MissingAsset { location_id, asset_id }
            if location_id == "loc-pass" && asset_id == "asset-missing"),
        "{error:?}"
    );

    let mut unused = base.clone();
    let extra_bytes = png_bytes(2, 2, [1, 2, 3, 255]);
    let extra_hash = content_hash(&extra_bytes);
    let extra_id = asset_id_from_hash(&extra_hash);
    unused.assets.push(AssetDto {
        id: extra_id.clone(),
        sha256: extra_hash,
        media_type: "image/png".to_owned(),
        data: extra_bytes,
    });
    unused
        .assets
        .sort_by(|left, right| left.id.as_str().cmp(right.id.as_str()));
    let error = validate_project_file_v2(&unused).expect_err("unused asset must fail");
    assert!(
        matches!(&error, LoadError::UnusedAsset { asset_id } if asset_id == extra_id.as_str()),
        "{error:?}"
    );
    let unused_path = dir.path().join("unused.gridmap");
    fs::write(&unused_path, unused.encode().expect("encode unused DTO"))
        .expect("write unused file");
    let error = read_project_file(&unused_path).expect_err("unused asset file must fail");
    assert!(
        matches!(&error, LoadError::UnusedAsset { asset_id } if asset_id == extra_id.as_str()),
        "{error:?}"
    );

    let mut duplicate_asset = base.clone();
    let duplicate = duplicate_asset.assets[png_index].clone();
    let duplicate_id = duplicate.id.clone();
    duplicate_asset.assets.push(duplicate);
    let error = validate_project_file_v2(&duplicate_asset).expect_err("duplicate asset must fail");
    assert!(
        matches!(&error, LoadError::DuplicateId { entity, id } if *entity == "assets" && *id == duplicate_id.as_str()),
        "{error:?}"
    );

    let mut duplicate_node = base.clone();
    duplicate_node.project.nodes[1].id = duplicate_node.project.nodes[0].id.clone();
    let error = validate_project_file_v2(&duplicate_node).expect_err("duplicate node must fail");
    assert!(
        matches!(&error, LoadError::DuplicateId { entity, id } if *entity == "nodes" && id == "loc-pass"),
        "{error:?}"
    );
}

#[test]
fn v2_decode_rejects_deeply_nested_garbage_and_random_cbor_without_panic() {
    let mut nested_after_magic = FORMAT_MAGIC.to_vec();
    nested_after_magic.extend(std::iter::repeat_n(0x81, 300)); // CBOR arrays of length 1
    nested_after_magic.push(0x00); // integer 0 at the innermost level
    let error = ProjectFileV2::decode(&nested_after_magic)
        .expect_err("300 nested arrays after magic must be rejected");
    assert!(matches!(error, LoadError::CborDecode(_)), "{error:?}");
    assert!(error.to_string().contains("CBOR"));
    let dir = tempdir().expect("tempdir");
    let nested_path = dir.path().join("nested.gridmap");
    fs::write(&nested_path, &nested_after_magic).expect("write nested file");
    let error = read_project_file(&nested_path).expect_err("nested file must be rejected");
    assert!(matches!(error, LoadError::CborDecode(_)), "{error:?}");

    // Глубокая вложенность внутри корректного корневого конверта (поле assets)
    // тоже отклоняется типизированной ошибкой без паники.
    let mut nested = CborValue::Null;
    for _ in 0..300 {
        nested = CborValue::Array(vec![nested]);
    }
    let root = CborValue::Map(vec![
        (
            CborValue::Text("format".to_owned()),
            CborValue::Text(FORMAT_ID.to_owned()),
        ),
        (
            CborValue::Text("version".to_owned()),
            CborValue::Integer(2_u64.into()),
        ),
        (
            CborValue::Text("savedAt".to_owned()),
            CborValue::Text("2027-01-01T00:00:00Z".to_owned()),
        ),
        (
            CborValue::Text("project".to_owned()),
            CborValue::Map(vec![
                (
                    CborValue::Text("title".to_owned()),
                    CborValue::Text("Nested".to_owned()),
                ),
                (
                    CborValue::Text("groups".to_owned()),
                    CborValue::Array(Vec::new()),
                ),
                (
                    CborValue::Text("nodes".to_owned()),
                    CborValue::Array(Vec::new()),
                ),
                (
                    CborValue::Text("roads".to_owned()),
                    CborValue::Array(Vec::new()),
                ),
                (
                    CborValue::Text("notes".to_owned()),
                    CborValue::Array(Vec::new()),
                ),
            ]),
        ),
        (CborValue::Text("assets".to_owned()), nested),
    ]);
    let mut nested_in_envelope = FORMAT_MAGIC.to_vec();
    ciborium::ser::into_writer(&root, &mut nested_in_envelope).expect("encode nested envelope");
    let error = ProjectFileV2::decode(&nested_in_envelope).expect_err("nested assets must fail");
    assert!(matches!(error, LoadError::CborDecode(_)), "{error:?}");

    // Мусорные/случайные/оборванные последовательности после magic.
    for (index, garbage) in [
        vec![0xFF_u8],
        vec![0xFF, 0xFF, 0xFF, 0xFF],
        vec![0x00],
        vec![0xDE, 0xAD, 0xBE, 0xEF],
        vec![0x9F, 0x81],
        vec![0xA0],
    ]
    .into_iter()
    .enumerate()
    {
        let mut bytes = FORMAT_MAGIC.to_vec();
        bytes.extend_from_slice(&garbage);
        let error = ProjectFileV2::decode(&bytes).expect_err("garbage CBOR must be rejected");
        assert!(
            matches!(error, LoadError::CborDecode(_)),
            "garbage {garbage:?}: {error:?}"
        );
        let path = dir.path().join(format!("garbage-{index}.gridmap"));
        fs::write(&path, &bytes).expect("write garbage file");
        let error = read_project_file(&path).expect_err("garbage file must be rejected");
        assert!(
            matches!(error, LoadError::CborDecode(_)),
            "garbage {garbage:?}: {error:?}"
        );
    }
}

#[test]
fn encode_project_file_matches_write_bytes_for_v1_and_v2_and_reports_errors() {
    let fixture = rich_fixture();
    let dir = tempdir().expect("tempdir");
    let formats = [FileFormat::V1Json, FileFormat::V2Cbor];
    for format in formats {
        let mut matched = false;
        let mut mismatch = String::new();
        for attempt in 0..4_u8 {
            let encoded = encode_project_file(
                &fixture.project,
                &fixture.assets,
                Some(fixture.viewport),
                format,
            )
            .expect("encode_project_file must succeed");
            let parsed = DateTime::parse_from_rfc3339(&encoded.saved_at)
                .expect("encoded saved_at must be RFC3339");
            assert_eq!(parsed.offset().local_minus_utc(), 0, "savedAt must be UTC");
            assert!(encoded.saved_at.ends_with('Z'));
            assert!(!encoded.bytes.is_empty());
            match format {
                FileFormat::V1Json => {
                    assert!(!encoded.bytes.starts_with(FORMAT_MAGIC));
                    assert!(encoded.bytes.ends_with(b"\n"));
                    let dto: ProjectFile =
                        serde_json::from_slice(&encoded.bytes).expect("encoded v1 JSON must parse");
                    assert_eq!(dto.saved_at, encoded.saved_at);
                    assert_eq!(dto.format, FORMAT_ID);
                    assert_eq!(dto.version, FORMAT_VERSION_V1);
                    validate_project_file(&dto).expect("encoded v1 must validate");
                }
                FileFormat::V2Cbor => {
                    assert!(encoded.bytes.starts_with(FORMAT_MAGIC));
                    let dto =
                        ProjectFileV2::decode(&encoded.bytes).expect("encoded v2 CBOR must decode");
                    assert_eq!(dto.saved_at, encoded.saved_at);
                    assert_eq!(dto.format, FORMAT_ID);
                    assert_eq!(dto.version, FORMAT_VERSION_V2);
                    validate_project_file_v2(&dto).expect("encoded v2 must validate");
                }
            }
            let path = dir
                .path()
                .join(format!("encode-{format:?}-{attempt}.gridmap"));
            write_project_file(
                &path,
                &fixture.project,
                &fixture.assets,
                Some(fixture.viewport),
                format,
            )
            .expect("write_project_file must succeed");
            let written = fs::read(&path).expect("written file must be readable");
            if written == encoded.bytes {
                matched = true;
                break;
            }
            mismatch = format!(
                "encoded savedAt {} did not match written bytes (attempt {attempt})",
                encoded.saved_at
            );
        }
        assert!(
            matched,
            "encode_project_file bytes must match write_project_file for {format:?}: {mismatch}"
        );

        let encoded = encode_project_file(
            &fixture.project,
            &fixture.assets,
            Some(fixture.viewport),
            format,
        )
        .expect("encode again");
        let direct_path = dir.path().join(format!("direct-{format:?}.gridmap"));
        fs::write(&direct_path, &encoded.bytes).expect("write encoded bytes directly");
        let loaded = read_project_file(&direct_path).expect("encoded bytes must load");
        assert_eq!(loaded.format, format);
        assert_eq!(loaded.project, fixture.project);
        assert_eq!(loaded.assets, fixture.assets);
        assert_eq!(loaded.viewport, Some(fixture.viewport));
        assert_eq!(loaded.saved_at, encoded.saved_at);
    }

    let empty_assets = AssetStore::default();
    for format in formats {
        let error = encode_project_file(&fixture.project, &empty_assets, None, format)
            .expect_err("missing assets must fail encode_project_file");
        assert!(
            matches!(&error, LoadError::MissingAsset { location_id, .. } if location_id == "loc-pass"),
            "{format:?}: {error:?}"
        );
        let mut long_title = fixture.project.clone();
        long_title.title = "я".repeat(MAX_TITLE_CHARS + 1);
        let error = encode_project_file(&long_title, &fixture.assets, None, format)
            .expect_err("too long title must fail encode_project_file");
        assert!(
            matches!(&error, LoadError::TextTooLong { field, .. } if *field == "project.title"),
            "{format:?}: {error:?}"
        );
        let mut cyclic = fixture.project.clone();
        let root_pos = cyclic
            .groups
            .iter()
            .position(|group| group.id == GroupId::from("grp-root"))
            .expect("grp-root exists");
        cyclic.groups[root_pos].parent_id = Some(GroupId::from("grp-grand"));
        let error = encode_project_file(&cyclic, &fixture.assets, None, format)
            .expect_err("group cycle must fail encode_project_file");
        assert!(
            matches!(&error, LoadError::InvalidGroupParent { reason, .. } if reason.contains("цикл")),
            "{format:?}: {error:?}"
        );
    }
}

#[test]
fn v2_validation_rejects_too_many_assets_before_hash_checks() {
    let fixture = rich_fixture();
    let mut file = dto_v2(&fixture.project, &fixture.assets, Some(fixture.viewport));
    file.assets = (0..=MAX_LOCATIONS)
        .map(|index| AssetDto {
            id: AssetId::from(format!("asset-dummy-{index}")),
            sha256: format!("definitely-not-a-sha256-{index}"),
            media_type: "image/png".to_owned(),
            data: vec![0],
        })
        .collect();
    assert_eq!(file.assets.len(), MAX_LOCATIONS + 1);
    let error = validate_project_file_v2(&file).expect_err("too many assets must fail");
    assert!(
        matches!(
            &error,
            LoadError::TooManyItems { field, found, max }
                if *field == "assets" && *found == MAX_LOCATIONS + 1 && *max == MAX_LOCATIONS
        ),
        "asset count check must run before hashes/ids: {error:?}"
    );
    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("too-many-assets.gridmap");
    fs::write(&path, file.encode().expect("encode too-many-assets DTO"))
        .expect("write too-many-assets file");
    let error = read_project_file(&path).expect_err("too many assets file must fail");
    assert!(
        matches!(
            &error,
            LoadError::TooManyItems { field, found, max }
                if *field == "assets" && *found == MAX_LOCATIONS + 1 && *max == MAX_LOCATIONS
        ),
        "{error:?}"
    );
}

#[test]
fn v2_applies_common_rules_for_references_group_cycles_and_limits() {
    let fixture = rich_fixture();
    let base = dto_v2(&fixture.project, &fixture.assets, Some(fixture.viewport));
    assert_dto_valid(&base);

    let mut unknown_ref = base.clone();
    let note = unknown_ref
        .project
        .notes
        .iter_mut()
        .find(|note| note.id == NoteId::from("note-free"))
        .expect("note-free exists");
    note.attached_to = Some("loc-missing".to_owned());
    let error = validate_project_file_v2(&unknown_ref).expect_err("unknown note target must fail");
    assert!(
        matches!(&error, LoadError::UnknownReference { field, id } if *field == "notes.attachedTo" && id == "loc-missing"),
        "{error:?}"
    );
    let dir = tempdir().expect("tempdir");
    let unknown_path = dir.path().join("unknown-ref.gridmap");
    fs::write(
        &unknown_path,
        unknown_ref.encode().expect("encode unknown ref DTO"),
    )
    .expect("write unknown ref file");
    let error = read_project_file(&unknown_path).expect_err("unknown ref file must fail");
    assert!(
        matches!(&error, LoadError::UnknownReference { field, id } if *field == "notes.attachedTo" && id == "loc-missing"),
        "{error:?}"
    );

    let mut unknown_road = base.clone();
    unknown_road.project.roads[0].from = AnchorId::from("pin-missing");
    let error = validate_project_file_v2(&unknown_road).expect_err("unknown road anchor must fail");
    assert!(
        matches!(&error, LoadError::UnknownReference { field, id } if *field == "roads.from" && id == "pin-missing"),
        "{error:?}"
    );

    let mut cycle = base.clone();
    let root_pos = cycle
        .project
        .groups
        .iter()
        .position(|group| group.id == GroupId::from("grp-root"))
        .expect("grp-root exists");
    cycle.project.groups[root_pos].parent_id = Some(GroupId::from("grp-grand"));
    let error = validate_project_file_v2(&cycle).expect_err("group cycle must fail");
    assert!(
        matches!(&error, LoadError::InvalidGroupParent { group, reason } if group == "grp-root" && reason.contains("цикл")),
        "{error:?}"
    );
    let cycle_path = dir.path().join("group-cycle.gridmap");
    fs::write(&cycle_path, cycle.encode().expect("encode cycle DTO")).expect("write cycle file");
    let error = read_project_file(&cycle_path).expect_err("group cycle file must fail");
    assert!(
        matches!(&error, LoadError::InvalidGroupParent { reason, .. } if reason.contains("цикл")),
        "{error:?}"
    );

    let mut self_parent = base.clone();
    self_parent.project.groups[root_pos].parent_id = Some(GroupId::from("grp-root"));
    let error = validate_project_file_v2(&self_parent).expect_err("self parent must fail");
    assert!(
        matches!(&error, LoadError::InvalidGroupParent { group, reason } if group == "grp-root" && reason.contains("сам")),
        "{error:?}"
    );

    let mut long_title = base.clone();
    long_title.project.title = "я".repeat(MAX_TITLE_CHARS + 1);
    let error = validate_project_file_v2(&long_title).expect_err("long title must fail");
    assert!(
        matches!(&error, LoadError::TextTooLong { field, found, max }
            if *field == "project.title" && *found == MAX_TITLE_CHARS + 1 && *max == MAX_TITLE_CHARS),
        "{error:?}"
    );

    let mut too_many_waypoints = base.clone();
    let road = &mut too_many_waypoints.project.roads[0];
    road.waypoints = vec![
        PathWaypoint {
            along: 0.5,
            across: 0.0
        };
        MAX_WAYPOINTS + 1
    ];
    let error =
        validate_project_file_v2(&too_many_waypoints).expect_err("too many waypoints must fail");
    assert!(
        matches!(&error, LoadError::TooManyItems { field, found, max }
            if *field == "roads.waypoints" && *found == MAX_WAYPOINTS + 1 && *max == MAX_WAYPOINTS),
        "{error:?}"
    );

    let mut too_many_nodes = base.clone();
    let template = too_many_nodes.project.nodes[0].clone();
    too_many_nodes.project.nodes = (0..=MAX_LOCATIONS)
        .map(|index| {
            let mut node = template.clone();
            node.id = LocationId::from(format!("loc-overflow-{index}"));
            node
        })
        .collect();
    let error = validate_project_file_v2(&too_many_nodes).expect_err("too many nodes must fail");
    assert!(
        matches!(&error, LoadError::TooManyItems { field, found, max }
            if *field == "project.nodes" && *found == MAX_LOCATIONS + 1 && *max == MAX_LOCATIONS),
        "{error:?}"
    );

    let mut bad_viewport = base.clone();
    bad_viewport.viewport = Some(Viewport {
        x: 0.0,
        y: 0.0,
        zoom: 0.0,
    });
    let error = validate_project_file_v2(&bad_viewport).expect_err("zero zoom must fail");
    assert!(
        matches!(&error, LoadError::NotPositive { field, .. } if field == "viewport.zoom"),
        "{error:?}"
    );
}

#[test]
fn v2_failed_write_preserves_existing_file_and_leaves_no_temp_files() {
    let fixture = rich_fixture();
    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("atlas-v2.gridmap");
    write_project_file(
        &path,
        &fixture.project,
        &fixture.assets,
        Some(fixture.viewport),
        FileFormat::V2Cbor,
    )
    .expect("baseline v2 write must succeed");
    let original = fs::read(&path).expect("baseline file must be readable");
    assert!(original.starts_with(FORMAT_MAGIC));

    let removed_id = fixture.project.locations[0].image.clone();
    let mut missing_assets = fixture.assets.clone();
    assert!(missing_assets.remove(&removed_id).is_some());
    let error = write_project_file(
        &path,
        &fixture.project,
        &missing_assets,
        Some(fixture.viewport),
        FileFormat::V2Cbor,
    )
    .expect_err("missing asset must fail v2 write");
    assert!(
        matches!(&error, LoadError::MissingAsset { location_id, asset_id }
            if location_id == "loc-pass" && asset_id == removed_id.as_str()),
        "{error:?}"
    );
    assert_eq!(fs::read(&path).expect("existing file readable"), original);
    assert_eq!(dir_entry_names(dir.path()), vec!["atlas-v2.gridmap"]);

    let mut bad_assets = fixture.assets.clone();
    bad_assets
        .get_mut(&removed_id)
        .expect("asset exists")
        .original_data_url = "data:image/png;base64,bm90IGEgcG5n".to_owned();
    let error = write_project_file(
        &path,
        &fixture.project,
        &bad_assets,
        Some(fixture.viewport),
        FileFormat::V2Cbor,
    )
    .expect_err("undecodable image must fail v2 write");
    assert!(
        matches!(&error, LoadError::ImageDecode { field, .. } if field == "locations[0].image"),
        "{error:?}"
    );
    assert_eq!(fs::read(&path).expect("existing file readable"), original);

    let mut bad_project = fixture.project.clone();
    bad_project.title = "я".repeat(MAX_TITLE_CHARS + 1);
    let error = write_project_file(
        &path,
        &bad_project,
        &fixture.assets,
        Some(fixture.viewport),
        FileFormat::V2Cbor,
    )
    .expect_err("too long title must fail v2 write");
    assert!(
        matches!(&error, LoadError::TextTooLong { field, .. } if *field == "project.title"),
        "{error:?}"
    );
    assert_eq!(fs::read(&path).expect("existing file readable"), original);

    let mut cyclic = fixture.project.clone();
    let root = cyclic
        .groups
        .iter()
        .position(|group| group.id == GroupId::from("grp-root"))
        .expect("grp-root exists");
    cyclic.groups[root].parent_id = Some(GroupId::from("grp-grand"));
    let error = write_project_file(
        &path,
        &cyclic,
        &fixture.assets,
        Some(fixture.viewport),
        FileFormat::V2Cbor,
    )
    .expect_err("group cycle must fail v2 write");
    assert!(
        matches!(&error, LoadError::InvalidGroupParent { reason, .. } if reason.contains("цикл")),
        "{error:?}"
    );
    assert_eq!(fs::read(&path).expect("existing file readable"), original);
    assert_eq!(
        dir_entry_names(dir.path()),
        vec!["atlas-v2.gridmap"],
        "failed v2 writes must leave no temp files"
    );

    let error = write_project_file(
        "",
        &fixture.project,
        &fixture.assets,
        None,
        FileFormat::V2Cbor,
    )
    .expect_err("empty path must fail");
    assert!(
        matches!(&error, LoadError::InvalidPath(path) if path.as_os_str().is_empty()),
        "{error:?}"
    );
    let missing_parent = dir.path().join("no-such-subdir").join("atlas.gridmap");
    let error = write_project_file(
        &missing_parent,
        &fixture.project,
        &fixture.assets,
        None,
        FileFormat::V2Cbor,
    )
    .expect_err("missing parent must fail v2 write");
    assert!(
        matches!(&error, LoadError::IoWrite { path, .. } if path == &missing_parent),
        "{error:?}"
    );
    assert!(!missing_parent.exists());
}

// ----------------------------------------------------------------------
// Определение формата по сигнатуре, а не по расширению
// ----------------------------------------------------------------------

#[test]
fn format_is_detected_by_magic_not_by_extension() {
    let fixture = rich_fixture();
    let dir = tempdir().expect("tempdir");
    let v2_custom = dir.path().join("atlas.custom");
    let v2_json_name = dir.path().join("atlas.json");
    let v2_no_extension = dir.path().join("atlas-v2");
    for path in [&v2_custom, &v2_json_name, &v2_no_extension] {
        write_project_file(
            path,
            &fixture.project,
            &fixture.assets,
            Some(fixture.viewport),
            FileFormat::V2Cbor,
        )
        .expect("v2 write with arbitrary extension must succeed");
        assert!(
            fs::read(path)
                .expect("v2 file readable")
                .starts_with(FORMAT_MAGIC)
        );
        let loaded = read_project_file(path).expect("v2 file must be detected by magic");
        assert_eq!(
            loaded.format,
            FileFormat::V2Cbor,
            "file {} must load as V2Cbor by magic",
            path.display()
        );
        assert_eq!(loaded.project, fixture.project);
    }
    let v1_custom = dir.path().join("legacy.dat");
    write_project_file(
        &v1_custom,
        &fixture.project,
        &fixture.assets,
        Some(fixture.viewport),
        FileFormat::V1Json,
    )
    .expect("v1 write with arbitrary extension must succeed");
    let raw_v1 = fs::read(&v1_custom).expect("v1 file readable");
    assert!(!raw_v1.starts_with(FORMAT_MAGIC));
    assert!(raw_v1.ends_with(b"\n"));
    let loaded_v1 = read_project_file(&v1_custom).expect("v1 file must be detected as JSON");
    assert_eq!(loaded_v1.format, FileFormat::V1Json);
    assert_eq!(loaded_v1.project, fixture.project);
}

#[test]
fn empty_v2_project_without_viewport_roundtrips() {
    let project = Project {
        title: "Пустой v2".to_owned(),
        locations: Vec::new(),
        paths: Vec::new(),
        notes: Vec::new(),
        groups: Vec::new(),
    };
    let assets = AssetStore::default();
    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("empty.gridmap");
    write_project_file(&path, &project, &assets, None, FileFormat::V2Cbor)
        .expect("empty v2 project must write");
    let raw = fs::read(&path).expect("empty file readable");
    assert!(raw.starts_with(FORMAT_MAGIC));
    let dto = ProjectFileV2::decode(&raw).expect("empty v2 must decode");
    assert_eq!(dto.assets.len(), 0);
    assert_eq!(dto.viewport, None);
    let loaded = read_project_file(&path).expect("empty v2 must load");
    assert_eq!(loaded.format, FileFormat::V2Cbor);
    assert_eq!(loaded.project, project);
    assert!(loaded.viewport.is_none());
    assert!(loaded.assets.is_empty());
}
