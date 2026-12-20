//! Строковые идентификаторы доменной модели.

use std::fmt;

use serde::{Deserialize, Serialize};

/// Объявляет newtype-обёртку над `String` с прозрачной сериализацией.
macro_rules! define_id {
    ($($name:ident),+ $(,)?) => {
        $(
            #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
            #[serde(transparent)]
            pub struct $name(pub String);

            impl $name {
                /// Создаёт идентификатор из строки или `&str`.
                pub fn new(value: impl Into<String>) -> Self {
                    Self(value.into())
                }

                /// Возвращает строку идентификатора.
                pub fn as_str(&self) -> &str {
                    &self.0
                }
            }

            impl fmt::Display for $name {
                fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                    f.write_str(&self.0)
                }
            }

            impl From<&str> for $name {
                fn from(value: &str) -> Self {
                    Self(value.to_owned())
                }
            }

            impl From<String> for $name {
                fn from(value: String) -> Self {
                    Self(value)
                }
            }

            impl AsRef<str> for $name {
                fn as_ref(&self) -> &str {
                    &self.0
                }
            }
        )+
    };
}

define_id!(LocationId, AnchorId, PathId, NoteId, GroupId, AssetId);

/// Идентификатор открытой вкладки атласа (в `.gridmap` не сохраняется).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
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
