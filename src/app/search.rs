//! Поиск по атласу: чистая функция над `Project` и фокус цели без `egui` и файлового I/O.
//!
//! Поиск идёт без учёта регистра по названиям и описаниям локаций, заголовкам и
//! тексту заметок, названию/времени/описанию путей и названиям групп. Скрытые и
//! заблокированные объекты находятся, но получают соответствующие пометки через
//! эффективные model-хелперы (с учётом наследования групп и концов путей).

use crate::geometry::{Rect, location_card_rect, note_rect, path_geometry};
use crate::model::{
    GroupId, LocationId, NoteId, PathId, Project, effective_group_hidden, effective_group_locked,
    effective_location_hidden, effective_location_locked, effective_note_hidden,
    effective_note_locked, effective_path_hidden, effective_path_locked, group_descendant_ids,
};

/// Максимальное число результатов поиска.
pub const MAX_SEARCH_RESULTS: usize = 50;

/// Максимальная длина текстового сниппета в символах (без учёта многоточий).
const SNIPPET_MAX_CHARS: usize = 140;

/// Цель поиска и перехода.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SearchTarget {
    /// Локация.
    Location(LocationId),
    /// Заметка.
    Note(NoteId),
    /// Путь.
    Path(PathId),
    /// Группа (включая вложенные группы её поддерева).
    Group(GroupId),
}

/// Найденный объект атласа для палитры поиска.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchResult {
    /// Цель перехода.
    pub target: SearchTarget,
    /// Название/заголовок объекта.
    pub title: String,
    /// Однострочный сниппет содержимого (для групп — пустой).
    pub snippet: String,
    /// Объект эффективно скрыт (сам, через группу или скрытую локацию конца пути).
    pub hidden: bool,
    /// Объект эффективно заблокирован (сам или через группу).
    pub locked: bool,
}

/// Ищет объекты атласа по запросу.
///
/// Запрос обрезается по краям и сравнивается без учёта регистра; пустой запрос
/// (или только пробелы) возвращает пустой список. Порядок результатов:
/// локации → заметки → пути → группы, не больше [`MAX_SEARCH_RESULTS`].
/// Скрытые и заблокированные объекты не исключаются, а помечаются.
pub fn search_project(project: &Project, query: &str) -> Vec<SearchResult> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }
    let mut results = Vec::new();

    for location in &project.locations {
        if results.len() >= MAX_SEARCH_RESULTS {
            break;
        }
        let title_matches = contains_ci(&location.title, &needle);
        let description_matches = contains_ci(&location.description, &needle);
        if title_matches || description_matches {
            results.push(SearchResult {
                target: SearchTarget::Location(location.id.clone()),
                title: location.title.clone(),
                snippet: snippet_around(&location.description, &needle),
                hidden: effective_location_hidden(project, location),
                locked: effective_location_locked(project, location),
            });
        }
    }

    for note in &project.notes {
        if results.len() >= MAX_SEARCH_RESULTS {
            break;
        }
        let title_matches = contains_ci(&note.title, &needle);
        let text_matches = contains_ci(&note.text, &needle);
        if title_matches || text_matches {
            results.push(SearchResult {
                target: SearchTarget::Note(note.id.clone()),
                title: note.title.clone(),
                snippet: snippet_around(&note.text, &needle),
                hidden: effective_note_hidden(project, note),
                locked: effective_note_locked(project, note),
            });
        }
    }

    for path in &project.paths {
        if results.len() >= MAX_SEARCH_RESULTS {
            break;
        }
        let name_matches = contains_ci(&path.name, &needle);
        let duration_matches = contains_ci(&path.duration, &needle);
        let description_matches = contains_ci(&path.description, &needle);
        let hours_match = !(name_matches || duration_matches || description_matches)
            && path.travel_hours.is_finite()
            && hours_match_text(path.travel_hours).contains(&needle);
        if name_matches || duration_matches || description_matches || hours_match {
            results.push(SearchResult {
                target: SearchTarget::Path(path.id.clone()),
                title: path.name.clone(),
                snippet: path_snippet(&path.duration, &path.description, &needle),
                hidden: effective_path_hidden(project, path),
                locked: effective_path_locked(project, path),
            });
        }
    }

    for group in &project.groups {
        if results.len() >= MAX_SEARCH_RESULTS {
            break;
        }
        if contains_ci(&group.name, &needle) {
            results.push(SearchResult {
                target: SearchTarget::Group(group.id.clone()),
                title: group.name.clone(),
                snippet: String::new(),
                hidden: effective_group_hidden(project, &group.id),
                locked: effective_group_locked(project, &group.id),
            });
        }
    }

    results
}

/// Мировая точка фокуса цели: центр карточки, заметки, середины пути или
/// объединяющего прямоугольника участников группы (с учётом вложенных групп).
///
/// Использует существующую геометрию `geometry`; `None`, если объект не найден
/// или путь вырожден (нет якорей/геометрии). `hidden`/`locked` не влияют на
/// результат — переход к скрытому объекту включает его показ в `App`.
pub fn target_focus(project: &Project, target: &SearchTarget) -> Option<[f32; 2]> {
    match target {
        SearchTarget::Location(id) => project
            .locations
            .iter()
            .find(|location| &location.id == id)
            .map(|location| location_card_rect(location).center()),
        SearchTarget::Note(id) => project
            .notes
            .iter()
            .find(|note| &note.id == id)
            .map(|note| note_rect(note).center()),
        SearchTarget::Path(id) => {
            let path = project.paths.iter().find(|path| &path.id == id)?;
            path_geometry(project, path).map(|geometry| geometry.midpoint())
        }
        SearchTarget::Group(id) => group_focus(project, id),
    }
}

fn group_focus(project: &Project, group_id: &GroupId) -> Option<[f32; 2]> {
    if !project.groups.iter().any(|group| &group.id == group_id) {
        return None;
    }
    let group_ids = group_descendant_ids(project, group_id);
    let in_group = |candidate: &Option<GroupId>| {
        candidate
            .as_ref()
            .is_some_and(|id| group_ids.iter().any(|descendant| descendant == id))
    };
    let mut bounds: Option<Rect> = None;
    for location in &project.locations {
        if in_group(&location.group_id) {
            let rect = location_card_rect(location);
            bounds = Some(bounds.map_or(rect, |existing| existing.union(&rect)));
        }
    }
    for note in &project.notes {
        if in_group(&note.group_id) {
            let rect = note_rect(note);
            bounds = Some(bounds.map_or(rect, |existing| existing.union(&rect)));
        }
    }
    bounds.map(|rect| rect.center())
}

/// Есть ли `needle` (уже в нижнем регистре) в `haystack` без учёта регистра.
fn contains_ci(haystack: &str, needle: &str) -> bool {
    if haystack.is_empty() || needle.is_empty() {
        return false;
    }
    haystack.to_lowercase().contains(needle)
}

/// Текст пути для поиска по времени: исходные часы и округлённое значение с «ч»,
/// чтобы запросы «48» и «48 ч» находили один и тот же путь.
fn hours_match_text(hours: f32) -> String {
    if !hours.is_finite() {
        return String::new();
    }
    let raw = format!("{hours}");
    let rounded = (hours * 100.0).round() / 100.0;
    let number = if (rounded - rounded.round()).abs() < 0.005 {
        (rounded.round() as i64).to_string()
    } else {
        let text = format!("{rounded:.2}");
        text.trim_end_matches('0')
            .trim_end_matches('.')
            .replace('.', ",")
    };
    format!("{raw} {number} ч")
}

/// Сниппет пути: подпись времени и однострочный фрагмент описания через « · ».
fn path_snippet(duration: &str, description: &str, needle: &str) -> String {
    let duration = duration.trim();
    let description = snippet_around(description, needle);
    match (duration.is_empty(), description.is_empty()) {
        (true, true) => String::new(),
        (true, false) => description,
        (false, true) => duration.to_owned(),
        (false, false) => format!("{duration} · {description}"),
    }
}

/// Однострочный сниппет поля: схлопывает пробелы/переносы, при длине больше
/// [`SNIPPET_MAX_CHARS`] вырезает окно вокруг первого вхождения `needle`
/// (или начало текста, если вхождение не найдено) с многоточиями.
fn snippet_around(text: &str, needle: &str) -> String {
    let normalized = normalize_whitespace(text);
    if normalized.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = normalized.chars().collect();
    if chars.len() <= SNIPPET_MAX_CHARS {
        return normalized;
    }
    let needle_len = needle.chars().count().max(1);
    let (content_start, content_end) = match find_char_index(&normalized, needle) {
        Some(index) if index + needle_len > SNIPPET_MAX_CHARS => {
            let lead = ((SNIPPET_MAX_CHARS - needle_len.min(SNIPPET_MAX_CHARS)) / 3).max(12);
            let max_start = chars.len().saturating_sub(SNIPPET_MAX_CHARS);
            let start = index.saturating_sub(lead).min(max_start);
            (start, (start + SNIPPET_MAX_CHARS).min(chars.len()))
        }
        _ => (0, SNIPPET_MAX_CHARS.min(chars.len())),
    };
    let mut snippet = String::with_capacity(SNIPPET_MAX_CHARS + 4);
    if content_start > 0 {
        snippet.push('…');
    }
    snippet.extend(&chars[content_start..content_end]);
    if content_end < chars.len() {
        snippet.push('…');
    }
    snippet
}

fn normalize_whitespace(text: &str) -> String {
    let mut normalized = String::with_capacity(text.len());
    for word in text.split_whitespace() {
        if !normalized.is_empty() {
            normalized.push(' ');
        }
        normalized.push_str(word);
    }
    normalized
}

/// Индекс символа в `text`, с которого начинается первое вхождение `needle`
/// (оба — в нижнем регистре для сравнения; `text` может быть в любом регистре).
fn find_char_index(text: &str, needle: &str) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    let mut lowered = String::with_capacity(text.len());
    let mut boundaries: Vec<(usize, usize)> = Vec::new();
    for (char_index, ch) in text.chars().enumerate() {
        boundaries.push((lowered.len(), char_index));
        for lower in ch.to_lowercase() {
            lowered.push(lower);
        }
    }
    let byte_index = lowered.find(needle)?;
    let boundary = boundaries.partition_point(|&(offset, _)| offset <= byte_index);
    boundary
        .checked_sub(1)
        .map(|boundary_index| boundaries[boundary_index].1)
}
