//! Группы блоков (локаций и заметок).

use std::collections::{HashSet, VecDeque};

use serde::{Deserialize, Serialize};

use super::ids::GroupId;
use super::project::Project;

/// Группа блоков атласа.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    pub id: GroupId,
    pub name: String,
    pub color: GroupColor,
    /// Родительская группа в дереве групп; None — корень.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<GroupId>,
    /// Группа скрыта (наследуется вложенными группами и участниками).
    #[serde(default, skip_serializing_if = "crate::model::is_false")]
    pub hidden: bool,
    /// Группа заблокирована для изменений (наследуется участниками).
    #[serde(default, skip_serializing_if = "crate::model::is_false")]
    pub locked: bool,
}

/// Цвет группы.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GroupColor {
    #[default]
    Gold,
    Mint,
    Rose,
    Sky,
    Violet,
    Slate,
}

/// Цепочка предков группы: сама группа, затем родитель, его родитель и так до корня.
///
/// Для неизвестной группы возвращает пустой список. При цикле в дереве
/// останавливается, не повторяя уже посещённые идентификаторы.
#[must_use]
pub fn group_ancestor_ids(project: &Project, group_id: &GroupId) -> Vec<GroupId> {
    let mut result = Vec::new();
    let mut seen: HashSet<&str> = HashSet::new();
    let mut current = Some(group_id);
    while let Some(id) = current {
        if !seen.insert(id.as_str()) {
            break;
        }
        let Some(group) = project.groups.iter().find(|group| &group.id == id) else {
            break;
        };
        result.push(group.id.clone());
        current = group.parent_id.as_ref();
    }
    result
}

/// Корень дерева для группы: последний элемент цепочки предков.
///
/// Для неизвестной группы возвращает None.
#[must_use]
pub fn group_root_id(project: &Project, group_id: &GroupId) -> Option<GroupId> {
    group_ancestor_ids(project, group_id).last().cloned()
}

/// Все группы поддерева, включая саму group_id: сначала корень поддерева,
/// затем потомки в ширину в порядке проекта. Защищено от циклов; для
/// неизвестной группы возвращает пустой список.
#[must_use]
pub fn group_descendant_ids(project: &Project, group_id: &GroupId) -> Vec<GroupId> {
    if !project.groups.iter().any(|group| &group.id == group_id) {
        return Vec::new();
    }
    let mut result = Vec::new();
    let mut visited: HashSet<&str> = HashSet::new();
    let mut queue: VecDeque<&GroupId> = VecDeque::new();
    visited.insert(group_id.as_str());
    queue.push_back(group_id);
    while let Some(current) = queue.pop_front() {
        result.push(current.clone());
        for group in &project.groups {
            if group.parent_id.as_ref() == Some(current) && visited.insert(group.id.as_str()) {
                queue.push_back(&group.id);
            }
        }
    }
    result
}

/// Эффективно скрыта ли группа: собственный флаг или флаг любого предка.
#[must_use]
pub fn effective_group_hidden(project: &Project, group_id: &GroupId) -> bool {
    group_ancestor_ids(project, group_id)
        .iter()
        .filter_map(|id| project.groups.iter().find(|group| &group.id == id))
        .any(|group| group.hidden)
}

/// Эффективно заблокирована ли группа: собственный флаг или флаг любого предка.
#[must_use]
pub fn effective_group_locked(project: &Project, group_id: &GroupId) -> bool {
    group_ancestor_ids(project, group_id)
        .iter()
        .filter_map(|id| project.groups.iter().find(|group| &group.id == id))
        .any(|group| group.locked)
}
