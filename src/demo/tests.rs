//! Модульные тесты демо-проекта «Земли Семи Ветров».

use std::collections::HashSet;

use crate::app::{Selection, TabId, Tool};
use crate::assets::{
    AssetStatus, asset_id_for_bytes, asset_id_from_hash, content_hash, decode_data_url,
    decode_image, encode_data_url, sniff_image_media_type,
};
use crate::demo::*;
use crate::geometry::{
    Camera, LABEL_MARGIN, estimate_label_size, label_obstacles, layout_path_labels,
    layout_path_labels_with,
};
use crate::model::*;
use crate::persistence::{
    FORMAT_ID, FORMAT_MAGIC, FORMAT_VERSION_V1, FORMAT_VERSION_V2, FileFormat, ProjectFile,
    ProjectFileV2, validate_project_file, validate_project_file_v2,
};

fn assert_close(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() <= 1.0e-4,
        "expected {expected}, got {actual}"
    );
}

#[test]
fn demo_project_has_expected_composition() {
    let project = demo_project();
    assert_eq!(project.title, DEMO_TITLE);
    assert_eq!(project.title, "Земли Семи Ветров");
    assert_eq!(project.locations.len(), 3);
    assert_eq!(project.paths.len(), 3);
    assert_eq!(project.notes.len(), 2);
    assert_eq!(project.groups.len(), 1);

    // Локации: ID, названия, описания, координаты, ширина и пропорции макета.
    let pass = &project.locations[0];
    assert_eq!(pass.id.as_str(), DEMO_PASS_ID);
    assert_eq!(pass.id.as_str(), "loc-pass");
    assert_eq!(pass.title, "Старый перевал");
    assert_eq!(
        pass.description,
        "Горный тракт и застава на границе королевства."
    );
    assert_close(pass.x, -600.0);
    assert_close(pass.y, -250.0);
    assert_close(pass.width, 372.0);
    assert_close(pass.aspect, 760.0 / 540.0);
    assert_eq!(pass.z_index, DEFAULT_BLOCK_Z);
    assert_eq!(
        pass.group_id.as_ref().map(GroupId::as_str),
        Some(DEMO_GROUP_ID)
    );
    assert_eq!(pass.image, asset_id_for_bytes(OLD_PASS_SVG.as_bytes()));

    let harbor = &project.locations[1];
    assert_eq!(harbor.id.as_str(), DEMO_HARBOR_ID);
    assert_eq!(harbor.id.as_str(), "loc-harbor");
    assert_eq!(harbor.title, "Северная гавань");
    assert_eq!(
        harbor.description,
        "Вольный порт, где начинаются все слухи."
    );
    assert_close(harbor.x, 120.0);
    assert_close(harbor.y, -300.0);
    assert_close(harbor.width, 318.0);
    assert_close(harbor.aspect, 620.0 / 780.0);
    assert_eq!(harbor.z_index, DEFAULT_BLOCK_Z);
    assert_eq!(harbor.group_id, None);
    assert_eq!(
        harbor.image,
        asset_id_for_bytes(NORTHERN_HARBOR_SVG.as_bytes())
    );

    let observatory = &project.locations[2];
    assert_eq!(observatory.id.as_str(), DEMO_OBSERVATORY_ID);
    assert_eq!(observatory.id.as_str(), "loc-observatory");
    assert_eq!(observatory.title, "Обсерватория");
    assert_eq!(
        observatory.description,
        "Башня астронома-отступника над туманными холмами."
    );
    assert_close(observatory.x, -180.0);
    assert_close(observatory.y, 230.0);
    assert_close(observatory.width, 360.0);
    assert_close(observatory.aspect, 720.0 / 560.0);
    assert_eq!(observatory.z_index, DEFAULT_BLOCK_Z);
    assert_eq!(observatory.group_id, None);
    assert_eq!(
        observatory.image,
        asset_id_for_bytes(OBSERVATORY_SVG.as_bytes())
    );

    // Шесть якорей: по два на локацию, координаты нормализованы в [0, 1].
    let expected_anchors: [(&str, &str, &str, f32, f32); 6] = [
        ("loc-pass", "pin-pass-north", "Северные ворота", 0.84, 0.30),
        (
            "loc-pass",
            "pin-pass-view",
            "Смотровая площадка",
            0.64,
            0.80,
        ),
        ("loc-harbor", "pin-harbor-pier", "Причал", 0.35, 0.398),
        (
            "loc-harbor",
            "pin-harbor-market",
            "Рыночная площадь",
            0.73,
            0.55,
        ),
        (
            "loc-observatory",
            "pin-obs-entry",
            "Вход в башню",
            0.30,
            0.76,
        ),
        (
            "loc-observatory",
            "pin-obs-garden",
            "Сад камней",
            0.77,
            0.73,
        ),
    ];
    let mut total_anchors = 0;
    for location in &project.locations {
        assert_eq!(location.anchors.len(), 2, "{}", location.id);
        total_anchors += location.anchors.len();
    }
    assert_eq!(total_anchors, 6);
    for (location_id, anchor_id, name, u, v) in expected_anchors {
        let location = project
            .locations
            .iter()
            .find(|location| location.id.as_str() == location_id)
            .expect("демо-локация из макета должна существовать");
        let anchor = location
            .anchors
            .iter()
            .find(|anchor| anchor.id.as_str() == anchor_id)
            .expect("демо-якорь из макета должен существовать");
        assert_eq!(anchor.name, name);
        assert_close(anchor.u, u);
        assert_close(anchor.v, v);
        assert!((0.0..=1.0).contains(&anchor.u));
        assert!((0.0..=1.0).contains(&anchor.v));
    }

    // Три пути: часы 72/48/8, виды и формы/прохождение из макета и Task 12.
    let salt = &project.paths[0];
    assert_eq!(salt.id.as_str(), DEMO_SALT_ROAD_ID);
    assert_eq!(salt.id.as_str(), "way-salt");
    assert_eq!(salt.from.as_str(), "pin-pass-north");
    assert_eq!(salt.to.as_str(), "pin-harbor-market");
    assert_eq!(salt.name, "Соляной тракт");
    assert_eq!(salt.duration, "3 дня");
    assert_close(salt.travel_hours, 72.0);
    assert_eq!(salt.travel_hours, 72.0);
    assert_eq!(salt.kind, PathKind::Road);
    assert_eq!(salt.shape, PathShape::Curved);
    assert_eq!(salt.routing, PathRouting::Over);
    assert_close(salt.bend, -0.2);
    assert!(salt.waypoints.is_empty());
    assert_eq!(
        salt.description,
        "Караванная дорога вдоль северных ворот. На заставе берут пошлину — 5 золотых с повозки."
    );
    assert_eq!(salt.z_index, DEFAULT_PATH_Z);

    let smugglers = &project.paths[1];
    assert_eq!(smugglers.id.as_str(), DEMO_SMUGGLERS_TRAIL_ID);
    assert_eq!(smugglers.id.as_str(), "way-smugglers");
    assert_eq!(smugglers.from.as_str(), "pin-pass-view");
    assert_eq!(smugglers.to.as_str(), "pin-obs-entry");
    assert_eq!(smugglers.name, "Тропа контрабандистов");
    assert_eq!(smugglers.duration, "2 дня");
    assert_close(smugglers.travel_hours, 48.0);
    assert_eq!(smugglers.travel_hours, 48.0);
    assert_eq!(smugglers.kind, PathKind::Trail);
    assert_eq!(smugglers.shape, PathShape::Flex);
    assert_eq!(smugglers.routing, PathRouting::Over);
    assert_close(smugglers.bend, 0.16);
    assert!(smugglers.waypoints.is_empty());
    assert_eq!(
        smugglers.description,
        "Ночной спуск по скалам. Без проводника легко сбиться с пути."
    );
    assert_eq!(smugglers.z_index, DEFAULT_PATH_Z);

    let forgotten = &project.paths[2];
    assert_eq!(forgotten.id.as_str(), DEMO_FORGOTTEN_TRAIL_ID);
    assert_eq!(forgotten.id.as_str(), "way-forgotten");
    assert_eq!(forgotten.from.as_str(), "pin-harbor-pier");
    assert_eq!(forgotten.to.as_str(), "pin-obs-garden");
    assert_eq!(forgotten.name, "Забытая тропа");
    assert_eq!(forgotten.duration, "1 ночь");
    assert_close(forgotten.travel_hours, 8.0);
    assert_eq!(forgotten.travel_hours, 8.0);
    assert_eq!(forgotten.kind, PathKind::Secret);
    assert_eq!(forgotten.shape, PathShape::Angular);
    assert_eq!(forgotten.routing, PathRouting::Around);
    assert_close(forgotten.bend, 0.5);
    assert!(forgotten.waypoints.is_empty());
    assert_eq!(
        forgotten.description,
        "Видна только при свете луны. Астроном ждёт гостей к полнолунию."
    );
    assert_eq!(forgotten.z_index, DEFAULT_PATH_Z);

    // Подписи времени в путях согласованы с travel_hours.
    assert_eq!(parse_duration_hours(&salt.duration), Some(72.0));
    assert_eq!(parse_duration_hours(&smugglers.duration), Some(48.0));
    assert_eq!(parse_duration_hours(&forgotten.duration), Some(8.0));

    // Две заметки: пергамент прикреплён к перевалу, ночная — свободна.
    let rumor = &project.notes[0];
    assert_eq!(rumor.id.as_str(), DEMO_RUMOR_NOTE_ID);
    assert_eq!(rumor.id.as_str(), "note-rumor");
    assert_close(rumor.x, -604.0);
    assert_close(rumor.y, 96.0);
    assert_eq!(rumor.tone, NoteTone::Parchment);
    assert_eq!(rumor.title, "Слух из таверны");
    assert_eq!(
        rumor.text,
        "На перевале снова видели огни. Старый тракт перекрыт до рассвета — караван задержится на два дня."
    );
    assert_eq!(rumor.z_index, DEFAULT_BLOCK_Z);
    assert_eq!(
        rumor.group_id.as_ref().map(GroupId::as_str),
        Some(DEMO_GROUP_ID)
    );
    let attachment = rumor
        .attachment
        .as_ref()
        .expect("заметка note-rumor должна быть прикреплена к локации");
    let NoteAttachment::Location { location_id, u, v } = attachment else {
        panic!("демо-заметка note-rumor должна иметь Location-привязку, получено {attachment:?}");
    };
    assert_eq!(location_id, &pass.id);
    assert_eq!(location_id.as_str(), DEMO_PASS_ID);
    assert!(u.is_finite() && v.is_finite());
    assert!((MIN_ATTACH..=MAX_ATTACH).contains(u));
    assert!((MIN_ATTACH..=MAX_ATTACH).contains(v));
    let pass_height = pass.width / pass.aspect;
    assert_close(rumor.x, pass.x + u * pass.width);
    assert_close(rumor.y, pass.y + v * pass_height);

    let secret = &project.notes[1];
    assert_eq!(secret.id.as_str(), DEMO_SECRET_NOTE_ID);
    assert_eq!(secret.id.as_str(), "note-secret");
    assert_close(secret.x, 224.0);
    assert_close(secret.y, 188.0);
    assert_eq!(secret.tone, NoteTone::Ink);
    assert_eq!(secret.title, "Тайна обсерватории");
    assert_eq!(
        secret.text,
        "Астроном не отвечает на письма. В гавани его ждут к полнолунию — и платят золотом."
    );
    assert_eq!(secret.z_index, DEFAULT_BLOCK_Z);
    assert_eq!(secret.group_id, None);
    assert_eq!(secret.attachment, None);

    // Группа «Северный путь»: золотая, только loc-pass и note-rumor.
    let group = &project.groups[0];
    assert_eq!(group.id.as_str(), DEMO_GROUP_ID);
    assert_eq!(group.id.as_str(), "grp-north");
    assert_eq!(group.name, DEMO_GROUP_NAME);
    assert_eq!(group.name, "Северный путь");
    assert_eq!(group.color, GroupColor::Gold);
    assert_eq!(group.parent_id, None, "демо-группа должна быть корневой");
    assert!(
        !group.hidden,
        "демо-группа не должна быть скрыта по умолчанию"
    );
    assert!(
        !group.locked,
        "демо-группа не должна быть заблокирована по умолчанию"
    );
    for location in &project.locations {
        assert!(
            !location.hidden,
            "демо-локация {} не должна быть скрыта",
            location.id
        );
        assert!(
            !location.locked,
            "демо-локация {} не должна быть заблокирована",
            location.id
        );
        for anchor in &location.anchors {
            assert_eq!(
                anchor.size, None,
                "демо-якорь {} должен использовать стандартный размер",
                anchor.id
            );
        }
    }
    for path in &project.paths {
        assert!(!path.hidden, "демо-путь {} не должен быть скрыт", path.id);
        assert!(
            !path.locked,
            "демо-путь {} не должен быть заблокирован",
            path.id
        );
    }
    for note in &project.notes {
        assert!(
            !note.hidden,
            "демо-заметка {} не должна быть скрыта",
            note.id
        );
        assert!(
            !note.locked,
            "демо-заметка {} не должна быть заблокирована",
            note.id
        );
    }
    let grouped_locations: Vec<&str> = project
        .locations
        .iter()
        .filter(|location| location.group_id.as_ref() == Some(&group.id))
        .map(|location| location.id.as_str())
        .collect();
    assert_eq!(grouped_locations, [DEMO_PASS_ID]);
    let grouped_notes: Vec<&str> = project
        .notes
        .iter()
        .filter(|note| note.group_id.as_ref() == Some(&group.id))
        .map(|note| note.id.as_str())
        .collect();
    assert_eq!(grouped_notes, [DEMO_RUMOR_NOTE_ID]);
}

#[test]
fn demo_ids_are_unique_across_all_entities() {
    let project = demo_project();
    let mut ids: HashSet<&str> = HashSet::new();
    for group in &project.groups {
        assert!(ids.insert(group.id.as_str()), "дубликат ID: {}", group.id);
    }
    for location in &project.locations {
        assert!(
            ids.insert(location.id.as_str()),
            "дубликат ID: {}",
            location.id
        );
        for anchor in &location.anchors {
            assert!(ids.insert(anchor.id.as_str()), "дубликат ID: {}", anchor.id);
        }
    }
    for path in &project.paths {
        assert!(ids.insert(path.id.as_str()), "дубликат ID: {}", path.id);
    }
    for note in &project.notes {
        assert!(ids.insert(note.id.as_str()), "дубликат ID: {}", note.id);
    }
    assert_eq!(ids.len(), 1 + 3 + 6 + 3 + 2);
}

#[test]
fn demo_svg_constants_are_nonempty_and_distinct() {
    let svgs = [
        ("old_pass", OLD_PASS_SVG, 760, 540),
        ("northern_harbor", NORTHERN_HARBOR_SVG, 620, 780),
        ("observatory", OBSERVATORY_SVG, 720, 560),
    ];
    for (name, svg, width, height) in svgs {
        assert!(!svg.trim().is_empty(), "{name}: SVG пуст");
        assert!(svg.starts_with("<svg"), "{name}: нет корневого <svg>");
        assert!(svg.trim_end().ends_with("</svg>"), "{name}: нет </svg>");
        assert!(
            svg.contains("xmlns=\"http://www.w3.org/2000/svg\""),
            "{name}: нет xmlns"
        );
        let size_attr = format!("viewBox=\"0 0 {width} {height}\"");
        assert!(svg.contains(&size_attr), "{name}: неожиданный viewBox");
        let dimension_attr = format!("width=\"{width}\" height=\"{height}\"");
        assert!(
            svg.contains(&dimension_attr),
            "{name}: размеры SVG не совпадают с макетом"
        );
    }
    assert_ne!(OLD_PASS_SVG, NORTHERN_HARBOR_SVG);
    assert_ne!(OLD_PASS_SVG, OBSERVATORY_SVG);
    assert_ne!(NORTHERN_HARBOR_SVG, OBSERVATORY_SVG);
}

#[test]
fn demo_assets_decode_embedded_svgs_with_clamped_width() {
    let project = demo_project();
    let assets = demo_assets();
    assert_eq!(assets.len(), 3);

    let expected = [
        (OLD_PASS_SVG, 760_u32, 540_u32, DEMO_PASS_ID),
        (NORTHERN_HARBOR_SVG, 620, 780, DEMO_HARBOR_ID),
        (OBSERVATORY_SVG, 720, 560, DEMO_OBSERVATORY_ID),
    ];
    for (svg, source_width, source_height, location_id) in expected {
        let location = project
            .locations
            .iter()
            .find(|location| location.id.as_str() == location_id)
            .expect("локация демо-проекта должна существовать");
        let asset = assets
            .get(&location.image)
            .expect("локация должна ссылаться на существующий AssetId");

        let hash = content_hash(svg.as_bytes());
        let expected_id = asset_id_from_hash(&hash);
        assert_eq!(expected_id, asset_id_for_bytes(svg.as_bytes()));
        assert_eq!(expected_id.as_str(), format!("asset-{hash}"));
        assert_eq!(asset.id, location.image);
        assert_eq!(asset.id, expected_id);
        assert_eq!(location.image, expected_id);
        assert_eq!(asset.content_hash, hash);
        assert_eq!(asset.status, AssetStatus::Pending);
        assert!(asset.avif_data_url.is_none());
        assert!(asset.thumbnail.is_none());

        let data_url = encode_data_url("image/svg+xml", svg.as_bytes());
        assert_eq!(asset.original_data_url, data_url);
        assert!(
            asset
                .original_data_url
                .starts_with("data:image/svg+xml;base64,")
        );
        let parsed = decode_data_url(&asset.original_data_url).expect("корректный SVG data URL");
        assert_eq!(parsed.media_type, "image/svg+xml");
        assert_eq!(parsed.bytes, svg.as_bytes());

        let decoded =
            decode_image(&parsed.bytes).expect("встроенный SVG должен декодироваться resvg");
        let target_width = (source_width * 2).clamp(1024, 2048);
        let target_height =
            ((source_height as f32) * target_width as f32 / source_width as f32).round() as u32;
        assert_eq!(decoded.width, target_width);
        assert_eq!(decoded.height, target_height);
        assert!((1024..=2048).contains(&decoded.width));
        assert_eq!(asset.width, decoded.width);
        assert_eq!(asset.height, decoded.height);
        assert_eq!(
            decoded.rgba.len(),
            decoded.width as usize * decoded.height as usize * 4
        );
        assert!(
            decoded
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[3] > 0),
            "растр демо-SVG не должен быть полностью прозрачным"
        );
    }

    // Каждая локация ссылается на существующий ассет, лишних ассетов нет.
    for location in &project.locations {
        assert!(assets.contains_key(&location.image), "{}", location.id);
    }
    let referenced: HashSet<&AssetId> = project
        .locations
        .iter()
        .map(|location| &location.image)
        .collect();
    assert_eq!(referenced.len(), assets.len());
}

#[test]
fn demo_tab_carries_project_assets_and_saved_camera() {
    let tab_id = TabId::new(7);
    let tab = demo_tab(tab_id);
    assert_eq!(tab.tab_id, tab_id);
    assert_eq!(tab.project, demo_project());

    let expected_assets = demo_assets();
    assert_eq!(tab.assets.len(), expected_assets.len());
    assert_eq!(tab.assets.len(), 3);
    for (asset_id, expected) in &expected_assets {
        let actual = tab
            .assets
            .get(asset_id)
            .expect("вкладка демо должна содержать все демо-ассеты");
        assert_eq!(actual.id, expected.id);
        assert_eq!(actual.content_hash, expected.content_hash);
        assert_eq!(actual.original_data_url, expected.original_data_url);
        assert_eq!(actual.width, expected.width);
        assert_eq!(actual.height, expected.height);
        assert_eq!(actual.status, expected.status);
    }
    for location in &tab.project.locations {
        assert!(tab.assets.contains_key(&location.image));
    }

    let viewport = demo_viewport();
    assert_close(viewport.x, 644.97);
    assert_close(viewport.y, 290.48);
    assert_close(viewport.zoom, 0.8159);
    let expected_camera = Camera::from_viewport(&viewport);
    assert_eq!(tab.camera, expected_camera);
    assert_close(tab.camera.x, viewport.x);
    assert_close(tab.camera.y, viewport.y);
    assert_close(tab.camera.zoom, viewport.zoom);

    assert_eq!(tab.tool, Tool::Select);
    assert_eq!(tab.selection, Selection::None);
    assert!(tab.drag.is_none());
    assert!(tab.inline_edit.is_none());
    assert!(tab.current_path.is_none());
    assert_eq!(
        tab.format,
        FileFormat::V2Cbor,
        "the demo tab must default to the v2 CBOR format"
    );
    assert!(tab.saved_snapshot.is_none());
    assert!(tab.route_highlight.is_none());
    assert!(!tab.history.can_undo());
    assert!(!tab.history.can_redo());
    assert!(!tab.history.in_transaction());
}

#[test]
fn demo_project_is_a_valid_gridmap_v2_document() {
    let project = demo_project();
    let assets = demo_assets();
    let viewport = demo_viewport();
    let file = ProjectFileV2::from_domain(&project, &assets, Some(viewport))
        .expect("демо-проект должен преобразовываться в DTO .gridmap v2");
    assert_eq!(file.format, FORMAT_ID);
    assert_eq!(file.version, FORMAT_VERSION_V2);
    assert_eq!(file.project.title, DEMO_TITLE);
    assert_eq!(file.project.nodes.len(), 3);
    assert_eq!(file.project.roads.len(), 3);
    assert_eq!(file.project.notes.len(), 2);
    assert_eq!(file.project.groups.len(), 1);
    assert_eq!(file.assets.len(), 3, "три разных SVG дают три ассета");
    let ids: Vec<&str> = file.assets.iter().map(|asset| asset.id.as_str()).collect();
    let sorted = {
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        sorted
    };
    assert_eq!(ids, sorted, "ассеты v2 должны быть отсортированы по id");
    for asset in &file.assets {
        assert_eq!(asset.media_type, "image/svg+xml");
        assert_eq!(asset.sha256, content_hash(&asset.data));
        assert_eq!(asset.id, asset_id_from_hash(&asset.sha256));
        assert!(!asset.data.is_empty());
        assert!(
            sniff_image_media_type(&asset.data) == Some("image/svg+xml"),
            "данные ассета должны быть исходными SVG-байтами"
        );
    }
    for node in &file.project.nodes {
        assert!(
            file.assets.iter().any(|asset| asset.id == node.image_id),
            "узел {} должен ссылаться на существующий ассет",
            node.id
        );
    }
    validate_project_file_v2(&file).expect("демо-файл v2 должен проходить полную валидацию");
    let bytes = file
        .encode()
        .expect("демо-файл v2 должен кодироваться в CBOR");
    assert!(bytes.starts_with(FORMAT_MAGIC));
    let decoded = ProjectFileV2::decode(&bytes).expect("демо-файл v2 должен декодироваться");
    assert_eq!(decoded, file);
}

#[test]
fn demo_project_is_a_valid_gridmap_v1_document() {
    let project = demo_project();
    let assets = demo_assets();
    let viewport = demo_viewport();
    let file = ProjectFile::from_domain(&project, &assets, Some(viewport))
        .expect("демо-проект должен преобразовываться в DTO .gridmap");
    assert_eq!(file.format, FORMAT_ID);
    assert_eq!(file.version, FORMAT_VERSION_V1);
    assert!(!file.saved_at.trim().is_empty());
    assert_eq!(file.viewport, Some(viewport));
    assert_eq!(file.project.title, DEMO_TITLE);
    assert_eq!(file.project.nodes.len(), 3);
    assert_eq!(file.project.roads.len(), 3);
    assert_eq!(file.project.notes.len(), 2);
    assert_eq!(file.project.groups.len(), 1);

    validate_project_file(&file).expect("демо-файл должен проходить полную валидацию .gridmap");

    // Ассеты ещё Pending, поэтому в src записываются исходные SVG data URL.
    for node in &file.project.nodes {
        assert!(node.src.starts_with("data:image/svg+xml;base64,"));
        let location = project
            .locations
            .iter()
            .find(|location| location.id == node.id)
            .expect("узел DTO должен соответствовать локации");
        let asset = assets
            .get(&location.image)
            .expect("локация должна ссылаться на существующий ассет");
        assert_eq!(node.src, asset.original_data_url);
        assert_eq!(node.group_id, location.group_id);
        assert_eq!(node.anchors.len(), 2);
        for anchor in &node.anchors {
            assert_eq!(anchor.size, None);
        }
    }

    // Новые поля путей и привязка заметок попадают в wire-формат.
    assert_eq!(file.project.roads[0].travel_hours, Some(72.0));
    assert_eq!(file.project.roads[1].travel_hours, Some(48.0));
    assert_eq!(file.project.roads[2].travel_hours, Some(8.0));
    assert_eq!(file.project.roads[0].shape, PathShape::Curved);
    assert_eq!(file.project.roads[1].shape, PathShape::Flex);
    assert_eq!(file.project.roads[2].shape, PathShape::Angular);
    assert_eq!(file.project.roads[2].routing, PathRouting::Around);
    let rumor_note = &file.project.notes[0];
    let rumor_attached_to = rumor_note.attached_to.as_deref();
    assert_eq!(rumor_attached_to, Some(DEMO_PASS_ID));
    let rumor = project
        .notes
        .iter()
        .find(|note| note.id.as_str() == DEMO_RUMOR_NOTE_ID)
        .expect("демо-заметка note-rumor должна существовать");
    let NoteAttachment::Location { u, v, .. } = rumor
        .attachment
        .as_ref()
        .expect("демо-заметка должна иметь привязку к локации")
    else {
        panic!("демо-заметка должна иметь Location-привязку");
    };
    assert_eq!(rumor_note.attach_u, *u);
    assert_eq!(rumor_note.attach_v, *v);
    assert_eq!(rumor_note.offset_x, 0.0);
    assert_eq!(rumor_note.offset_y, 0.0);
    assert_eq!(file.project.notes[1].attached_to, None);
    assert_eq!(file.project.notes[1].attach_u, 0.0);
    assert_eq!(file.project.notes[1].attach_v, 0.0);
    assert_eq!(file.project.notes[1].offset_x, 0.0);
    assert_eq!(file.project.notes[1].offset_y, 0.0);
    assert_eq!(file.project.groups[0].id.as_str(), DEMO_GROUP_ID);
    assert_eq!(file.project.groups[0].color, GroupColor::Gold);
    assert_eq!(file.project.groups[0].parent_id, None);
    assert!(!file.project.groups[0].hidden);
    assert!(!file.project.groups[0].locked);
    for node in &file.project.nodes {
        assert!(!node.hidden && !node.locked);
    }
    for road in &file.project.roads {
        assert!(!road.hidden && !road.locked);
    }
    for note in &file.project.notes {
        assert!(!note.hidden && !note.locked);
    }

    // JSON wire-roundtrip и обратное преобразование в домен сохраняют демо-данные.
    let json = serde_json::to_string(&file).expect("DTO должен сериализоваться в JSON");
    let parsed: ProjectFile =
        serde_json::from_str(&json).expect("JSON демо-проекта должен разбираться обратно в DTO");
    assert_eq!(parsed, file);
    validate_project_file(&parsed).expect("разобранный DTO должен проходить валидацию");

    let loaded = parsed
        .to_domain()
        .expect("демо-DTO должен преобразовываться обратно в домен");
    assert_eq!(loaded.project, project);
    assert_eq!(loaded.viewport, Some(viewport));
    assert_eq!(loaded.saved_at, file.saved_at);
    assert_eq!(loaded.assets.len(), 3);
    for location in &loaded.project.locations {
        assert!(
            loaded.assets.contains_key(&location.image),
            "после загрузки локация {} должна ссылаться на декодированный ассет",
            location.id
        );
    }
}

#[test]
fn demo_new_fields_are_default_and_omitted_from_wire_json() {
    let project = demo_project();
    for location in &project.locations {
        assert!(!location.hidden, "{}", location.id);
        assert!(!location.locked, "{}", location.id);
    }
    for path in &project.paths {
        assert!(!path.hidden, "{}", path.id);
        assert!(!path.locked, "{}", path.id);
    }
    for note in &project.notes {
        assert!(!note.hidden, "{}", note.id);
        assert!(!note.locked, "{}", note.id);
    }
    for group in &project.groups {
        assert!(!group.hidden, "{}", group.id);
        assert!(!group.locked, "{}", group.id);
        assert_eq!(group.parent_id, None, "{}", group.id);
    }
    for location in &project.locations {
        for anchor in &location.anchors {
            assert_eq!(
                anchor.size, None,
                "демо-якорь {} должен быть стандартного размера",
                anchor.id
            );
        }
    }

    let file = ProjectFile::from_domain(&project, &demo_assets(), Some(demo_viewport()))
        .expect("демо-проект должен преобразовываться в DTO");
    validate_project_file(&file).expect("демо-DTO с дефолтными новыми полями должен быть валиден");
    let value = serde_json::to_value(&file).expect("демо-DTO должен сериализоваться");
    for collection in ["nodes", "roads", "notes", "groups"] {
        for entity in value["project"][collection]
            .as_array()
            .expect("коллекция демо-DTO должна быть массивом")
        {
            assert!(
                entity.get("hidden").is_none(),
                "hidden=false не должен писаться в JSON демо: {entity}"
            );
            assert!(
                entity.get("locked").is_none(),
                "locked=false не должен писаться в JSON демо: {entity}"
            );
            assert!(
                entity.get("parentId").is_none(),
                "parentId=null не должен писаться в JSON демо: {entity}"
            );
        }
    }
    for node in value["project"]["nodes"]
        .as_array()
        .expect("демо-узлы должны быть массивом")
    {
        for anchor in node["anchors"]
            .as_array()
            .expect("демо-якоря должны быть массивом")
        {
            assert!(
                anchor.get("size").is_none(),
                "size=null не должен писаться в JSON якоря демо: {anchor}"
            );
        }
    }
    let notes = value["project"]["notes"]
        .as_array()
        .expect("демо-заметки должны быть массивом");
    let rumor_json = notes
        .iter()
        .find(|note| note["id"] == serde_json::json!(DEMO_RUMOR_NOTE_ID))
        .expect("note-rumor должен быть в JSON");
    assert_eq!(rumor_json["attachedTo"], serde_json::json!(DEMO_PASS_ID));
    let NoteAttachment::Location { u, v, .. } = project.notes[0]
        .attachment
        .as_ref()
        .expect("note-rumor должна иметь Location-привязку")
    else {
        panic!("note-rumor должна иметь Location-привязку");
    };
    assert_eq!(rumor_json["attachU"], serde_json::json!(u.to_owned()));
    assert_eq!(rumor_json["attachV"], serde_json::json!(v.to_owned()));
    assert!(rumor_json.get("offsetX").is_none());
    assert!(rumor_json.get("offsetY").is_none());
    let secret_json = notes
        .iter()
        .find(|note| note["id"] == serde_json::json!(DEMO_SECRET_NOTE_ID))
        .expect("note-secret должен быть в JSON");
    assert_eq!(secret_json["attachedTo"], serde_json::Value::Null);
    for key in ["attachU", "attachV", "offsetX", "offsetY"] {
        assert!(
            secret_json.get(key).is_none(),
            "свободная заметка демо не должна писать {key}: {secret_json}"
        );
    }

    let parsed: ProjectFile =
        serde_json::from_value(value).expect("JSON демо-проекта должен разбираться обратно");
    let loaded = parsed
        .to_domain()
        .expect("разобранный демо-DTO должен преобразовываться в домен");
    assert_eq!(loaded.project, project);
    for location in &loaded.project.locations {
        assert!(!location.hidden && !location.locked);
    }
    for path in &loaded.project.paths {
        assert!(!path.hidden && !path.locked);
    }
    for note in &loaded.project.notes {
        assert!(!note.hidden && !note.locked);
    }
    for location in &loaded.project.locations {
        for anchor in &location.anchors {
            assert_eq!(anchor.size, None);
        }
    }
    for group in &loaded.project.groups {
        assert!(!group.hidden && !group.locked);
        assert_eq!(group.parent_id, None);
    }
}

#[test]
fn demo_labels_are_free_of_cards_notes_and_each_other() {
    let project = demo_project();
    let obstacles = label_obstacles(&project);
    assert_eq!(
        obstacles.len(),
        project.locations.len() + project.notes.len()
    );
    assert_eq!(obstacles.len(), 5);

    let labels = layout_path_labels_with(&project, |path| {
        estimate_label_size(&path.name, &path.duration)
    });
    assert_eq!(labels.len(), project.paths.len());
    assert_eq!(labels.len(), 3);

    for (label, path) in labels.iter().zip(&project.paths) {
        assert_eq!(label.path_id, path.id);
        assert!(
            label.is_free(),
            "подпись пути {} пересекает препятствия (площадь {})",
            path.id,
            label.overlap_area
        );
        assert!(label.overlap_area <= 0.0);
        assert!(label.rect.width > 0.0 && label.rect.height > 0.0);
        assert_eq!(label.size[1], label.rect.height);
        assert_close(label.rect.width, label.size[0]);
        assert!(label.center[0].is_finite() && label.center[1].is_finite());
        assert_close(label.rect.x + label.rect.width * 0.5, label.center[0]);
        assert_close(label.rect.y + label.rect.height * 0.5, label.center[1]);
        for obstacle in &obstacles {
            let overlap = label.rect.overlap_area(obstacle, LABEL_MARGIN);
            assert_eq!(
                overlap, 0.0,
                "подпись пути {} пересекает карточку или заметку",
                path.id
            );
        }
    }

    for (index, first) in labels.iter().enumerate() {
        for second in &labels[index + 1..] {
            let overlap = first.rect.overlap_area(&second.rect, LABEL_MARGIN);
            assert_eq!(
                overlap, 0.0,
                "подписи путей {} и {} пересекаются",
                first.path_id, second.path_id
            );
        }
    }

    // Раскладка по умолчанию использует те же оценки размеров и тоже свободна.
    let default_labels = layout_path_labels(&project);
    assert_eq!(default_labels.len(), labels.len());
    for (label, default) in labels.iter().zip(&default_labels) {
        assert_eq!(default.path_id, label.path_id);
        assert_eq!(default.rect, label.rect);
        assert_eq!(default.size, label.size);
        assert!(default.is_free());
    }
}
