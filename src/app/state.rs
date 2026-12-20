//! Состояние вкладки: инструмент, выделение, перетаскивание, inline-редактирование,
//! подтверждения, тосты и подсветка маршрута.

use std::collections::HashSet;
use std::fmt;

use crate::model::{AnchorId, GroupId, LocationId, NoteId, PathId, Project};

/// Идентификатор открытой вкладки атласа.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TabId(pub u64);

impl TabId {
    /// Создаёт идентификатор вкладки из числа.
    pub const fn new(raw: u64) -> Self {
        Self(raw)
    }

    /// Возвращает числовое значение идентификатора.
    pub const fn get(self) -> u64 {
        self.0
    }
}

impl fmt::Display for TabId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl From<u64> for TabId {
    fn from(raw: u64) -> Self {
        Self(raw)
    }
}

/// Активный инструмент полотна.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Tool {
    /// Выделение и перетаскивание.
    #[default]
    Select,
    /// Панорама полотна.
    Hand,
    /// Постановка точки привязки на локацию.
    Point,
    /// Проведение пути между точками.
    Road,
    /// Создание заметки.
    Note,
}

/// Ссылка на блок атласа — локацию или заметку.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum BlockRef {
    Location(LocationId),
    Note(NoteId),
}

impl BlockRef {
    /// Идентификатор локации, если блок — локация.
    pub fn location_id(&self) -> Option<&LocationId> {
        match self {
            Self::Location(id) => Some(id),
            Self::Note(_) => None,
        }
    }

    /// Идентификатор заметки, если блок — заметка.
    pub fn note_id(&self) -> Option<&NoteId> {
        match self {
            Self::Location(_) => None,
            Self::Note(id) => Some(id),
        }
    }
}

impl From<LocationId> for BlockRef {
    fn from(id: LocationId) -> Self {
        Self::Location(id)
    }
}

impl From<NoteId> for BlockRef {
    fn from(id: NoteId) -> Self {
        Self::Note(id)
    }
}

/// Текущее выделение вкладки.
///
/// Одиночные объекты (`Location`, `Anchor`, `Path`, `Note`) выбираются по одному;
/// `Group` — группа целиком; `Multi` — множество блоков (только локации и заметки).
/// Пути и якоря в `Multi` не входят.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Selection {
    /// Ничего не выбрано.
    #[default]
    None,
    /// Одна локация.
    Location(LocationId),
    /// Одна точка привязки.
    Anchor(AnchorId),
    /// Один путь.
    Path(PathId),
    /// Одна заметка.
    Note(NoteId),
    /// Группа блоков.
    Group(GroupId),
    /// Множественное выделение блоков (локации и заметки).
    Multi(HashSet<BlockRef>),
}

impl Selection {
    /// Строит выделение из блоков: пусто → `None`, один блок → одиночный, иначе `Multi`.
    pub fn from_blocks(blocks: impl IntoIterator<Item = BlockRef>) -> Self {
        let set: HashSet<BlockRef> = blocks.into_iter().collect();
        match set.len() {
            0 => Self::None,
            1 => match set.into_iter().next() {
                Some(BlockRef::Location(id)) => Self::Location(id),
                Some(BlockRef::Note(id)) => Self::Note(id),
                None => Self::None,
            },
            _ => Self::Multi(set),
        }
    }

    /// Выделение пусто.
    pub fn is_empty(&self) -> bool {
        matches!(self, Self::None)
    }

    /// Блоки, входящие в выделение.
    ///
    /// Для `Group` — участники в порядке проекта (локации, затем заметки);
    /// для `Multi` — в стабильном порядке. Пути, якоря и `None` блоков не содержат.
    pub fn blocks(&self, project: &Project) -> Vec<BlockRef> {
        match self {
            Self::Location(id) => vec![BlockRef::Location(id.clone())],
            Self::Note(id) => vec![BlockRef::Note(id.clone())],
            Self::Group(group_id) => group_members(project, group_id),
            Self::Multi(set) => {
                let mut blocks: Vec<BlockRef> = set.iter().cloned().collect();
                blocks.sort();
                blocks
            }
            Self::None | Self::Anchor(_) | Self::Path(_) => Vec::new(),
        }
    }

    /// Идентификатор выбранной группы, если выбрана группа.
    pub fn group_id(&self) -> Option<&GroupId> {
        match self {
            Self::Group(id) => Some(id),
            _ => None,
        }
    }
}

/// Модификаторы клика по блоку.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SelectModifiers {
    /// `Shift` — добавить/убрать блок в множественном выделении.
    pub shift: bool,
    /// `Ctrl` — добавить/убрать блок в множественном выделении.
    pub ctrl: bool,
    /// `Alt` — выбрать отдельный блок вместо его группы.
    pub alt: bool,
}

impl SelectModifiers {
    /// Клик без модификаторов.
    pub const NONE: Self = Self::new(false, false, false);
    /// Клик с `Shift`.
    pub const SHIFT: Self = Self::new(true, false, false);
    /// Клик с `Ctrl`.
    pub const CTRL: Self = Self::new(false, true, false);
    /// Клик с `Alt`.
    pub const ALT: Self = Self::new(false, false, true);

    const fn new(shift: bool, ctrl: bool, alt: bool) -> Self {
        Self { shift, ctrl, alt }
    }

    /// `Shift` или `Ctrl` — множественное выделение.
    pub fn additive(self) -> bool {
        self.shift || self.ctrl
    }
}

/// Что перетаскивает активная сессия.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DragKind {
    /// Перемещение текущего выделения (локация, заметка, группа или множество блоков).
    Move,
    /// Изменение ширины локации.
    Resize(LocationId),
    /// Перетаскивание точки-изгиба пути.
    Waypoint {
        /// Путь, чей изгиб перетаскивается.
        path_id: PathId,
        /// Индекс точки в `Path.waypoints`.
        index: usize,
    },
}

/// Активное перетаскивание: одна транзакция истории от pointer down до pointer up.
#[derive(Debug, Clone, PartialEq)]
pub struct DragSession {
    /// Вид перетаскивания.
    pub kind: DragKind,
    /// Суммарное смещение указателя в мировых координатах от pointer down.
    pub dx: f32,
    /// Суммарное смещение указателя по вертикали в мировых координатах.
    pub dy: f32,
    /// Указатель сдвинулся (сессия изменила проект).
    pub moved: bool,
}

/// Текстовое поле, редактируемое поверх полотна.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum InlineTarget {
    /// Заголовок локации на табличке.
    LocationTitle(LocationId),
    /// Название пути на подписи.
    PathName(PathId),
    /// Время в пути на подписи.
    PathDuration(PathId),
    /// Заголовок заметки.
    NoteTitle(NoteId),
    /// Текст заметки.
    NoteText(NoteId),
}

/// Состояние inline-редактирования: одна транзакция истории на фокус → коммит.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineEdit {
    /// Редактируемое поле.
    pub target: InlineTarget,
    /// Исходный текст на момент фокуса (для отмены).
    pub original: String,
    /// Текущий текст; синхронизируется с проектом на каждом вводе.
    pub text: String,
}

impl InlineEdit {
    /// Многострочное ли поле (текст заметки).
    pub fn is_multiline(&self) -> bool {
        matches!(self.target, InlineTarget::NoteText(_))
    }
}

/// Действие, ожидающее подтверждения пользователя.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfirmAction {
    /// Закрыть одну вкладку: после подтверждения «Закрыть без сохранения» или
    /// после сохранения по кнопке `save_label`.
    CloseTab(TabId),
    /// Закрыть окно: после подтверждения «Закрыть без сохранения» или после сохранения
    /// активной вкладки по кнопке `save_label`; перечислены грязные вкладки (активная —
    /// первой).
    CloseWindow {
        /// Заголовки грязных вкладок: активная — первой, остальные — в порядке вкладок.
        dirty_titles: Vec<String>,
    },
}

/// Модальный диалог подтверждения.
///
/// Три действия для грязных вкладок: `save_label` — кнопка сохранения (например,
/// «Сохранить активную…» или «Сохранить…»), `confirm_label` — закрытие без сохранения,
/// `cancel_label` — отмена. Если `save_label` равен `None`, кнопка сохранения не
/// показывается.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfirmDialog {
    /// Заголовок диалога.
    pub title: String,
    /// Текст подтверждения.
    pub message: String,
    /// Подпись третьей кнопки «Сохранить…»; `None` — без неё.
    pub save_label: Option<String>,
    /// Подпись кнопки подтверждения.
    pub confirm_label: String,
    /// Подпись кнопки отмены.
    pub cancel_label: String,
    /// Действие, выполняемое после подтверждения.
    pub action: ConfirmAction,
}

/// Вид тоста.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ToastKind {
    /// Нейтральное сообщение.
    #[default]
    Info,
    /// Успешное действие.
    Success,
    /// Предупреждение или ошибка.
    Alert,
}

/// Короткое всплывающее уведомление.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toast {
    /// Текст сообщения.
    pub message: String,
    /// Вид тоста.
    pub kind: ToastKind,
}

impl Toast {
    /// Создаёт тост с сообщением и видом.
    pub fn new(message: impl Into<String>, kind: ToastKind) -> Self {
        Self {
            message: message.into(),
            kind,
        }
    }

    /// Информационный тост.
    pub fn info(message: impl Into<String>) -> Self {
        Self::new(message, ToastKind::Info)
    }

    /// Тост об успешном действии.
    pub fn success(message: impl Into<String>) -> Self {
        Self::new(message, ToastKind::Success)
    }

    /// Тост-предупреждение.
    pub fn alert(message: impl Into<String>) -> Self {
        Self::new(message, ToastKind::Alert)
    }
}

/// Набор подсвеченных путей выбранного маршрута.
pub type RouteHighlight = HashSet<PathId>;

/// Проверяет, что блок существует в проекте.
pub(crate) fn block_exists(project: &Project, block: &BlockRef) -> bool {
    match block {
        BlockRef::Location(id) => project.locations.iter().any(|l| &l.id == id),
        BlockRef::Note(id) => project.notes.iter().any(|n| &n.id == id),
    }
}

/// Участники группы в порядке проекта: сначала локации, затем заметки.
pub(crate) fn group_members(project: &Project, group_id: &GroupId) -> Vec<BlockRef> {
    let mut members = Vec::new();
    for location in &project.locations {
        if location.group_id.as_ref() == Some(group_id) {
            members.push(BlockRef::Location(location.id.clone()));
        }
    }
    for note in &project.notes {
        if note.group_id.as_ref() == Some(group_id) {
            members.push(BlockRef::Note(note.id.clone()));
        }
    }
    members
}

/// Группа, в которой состоит блок (если группа существует в проекте).
pub(crate) fn group_of_block(project: &Project, block: &BlockRef) -> Option<GroupId> {
    let group_id = match block {
        BlockRef::Location(id) => {
            let mut found = None;
            for location in &project.locations {
                if &location.id == id {
                    found = location.group_id.clone();
                    break;
                }
            }
            found?
        }
        BlockRef::Note(id) => {
            let mut found = None;
            for note in &project.notes {
                if &note.id == id {
                    found = note.group_id.clone();
                    break;
                }
            }
            found?
        }
    };
    if project.groups.iter().any(|g| g.id == group_id) {
        Some(group_id)
    } else {
        None
    }
}
