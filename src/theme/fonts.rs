//! Встроенные OFL-шрифты «Атласа Мастера».
//!
//! Inter (интерфейс: оболочка, инспектор, диалоги, меню, описания на полотне
//! и заметки), PT Serif (только названия локаций на полотне и знак бренда) и
//! JetBrains Mono (числа, координаты, проценты масштаба, горячие клавиши)
//! компилируются в бинарник через `include_bytes!`. Сеть и системные шрифты
//! в рантайме не используются; встроенные шрифты egui остаются только
//! запасным звеном для служебных пиктограмм.
//!
//! ## Inter
//!
//! - **Источник:** Google Fonts, каталог `ofl/inter` репозитория
//!   `github.com/google/fonts` (файлы `Inter[opsz,wght].ttf` и `OFL.txt`).
//! - **Срез каталога:** коммит google/fonts
//!   `dbfdcd6cf817c18d0ea706577a40d9c490f2d821` от 2026-12-02, который
//!   указывает на форк `googlefonts/inter` и upstream
//!   `rsms/inter` — коммит `66647c0bbbe41a850d79d9c76fb13add3378940f`,
//!   версия шрифта `Version 4.001;git-66647c0bb`.
//! - **Статические начертания:** `Inter-Regular.ttf` (wght=400),
//!   `Inter-Medium.ttf` (wght=500) и `Inter-SemiBold.ttf` (wght=600)
//!   получены из вариативного шрифта через
//!   `fontTools.varLib.instancer.instantiateVariableFont` (fontTools 4.69.1)
//!   с фиксированной оптической осью `opsz=14`.
//! - **Лицензия:** SIL Open Font License 1.1, текст — `assets/fonts/OFL-Inter.txt`.

use std::collections::BTreeMap;
use std::sync::Arc;

use egui::text::{FontData, FontDefinitions};
use egui::{Context, FontFamily, FontId};

// ----------------------------------------------------------------------
// Байты шрифтов (OFL 1.1, лицензии лежат рядом в assets/fonts/)
// ----------------------------------------------------------------------

/// Inter Regular (wght=400, opsz=14; кириллица + латиница).
pub const INTER_REGULAR: &[u8] = include_bytes!("../../assets/fonts/Inter-Regular.ttf");
/// Inter Medium (wght=500, opsz=14).
pub const INTER_MEDIUM: &[u8] = include_bytes!("../../assets/fonts/Inter-Medium.ttf");
/// Inter SemiBold (wght=600, opsz=14).
pub const INTER_SEMIBOLD: &[u8] = include_bytes!("../../assets/fonts/Inter-SemiBold.ttf");
/// PT Serif Regular (кириллица + латиница).
pub const PT_SERIF_REGULAR: &[u8] = include_bytes!("../../assets/fonts/PT_Serif-Web-Regular.ttf");
/// PT Serif Bold.
pub const PT_SERIF_BOLD: &[u8] = include_bytes!("../../assets/fonts/PT_Serif-Web-Bold.ttf");
/// JetBrains Mono Regular.
pub const JETBRAINS_MONO_REGULAR: &[u8] =
    include_bytes!("../../assets/fonts/JetBrainsMono-Regular.ttf");
/// JetBrains Mono Bold.
pub const JETBRAINS_MONO_BOLD: &[u8] = include_bytes!("../../assets/fonts/JetBrainsMono-Bold.ttf");

// ----------------------------------------------------------------------
// Ключи шрифтов в FontDefinitions и имена семейств
// ----------------------------------------------------------------------

/// Ключ Inter Regular в `FontDefinitions::font_data`.
pub const KEY_SANS: &str = "inter-regular";
/// Ключ Inter Medium в `FontDefinitions::font_data`.
pub const KEY_SANS_MEDIUM: &str = "inter-medium";
/// Ключ Inter SemiBold в `FontDefinitions::font_data`.
pub const KEY_SANS_BOLD: &str = "inter-semibold";
/// Ключ PT Serif Regular в `FontDefinitions::font_data`.
pub const KEY_SERIF: &str = "pt-serif";
/// Ключ PT Serif Bold в `FontDefinitions::font_data`.
pub const KEY_SERIF_BOLD: &str = "pt-serif-bold";
/// Ключ JetBrains Mono Regular в `FontDefinitions::font_data`.
pub const KEY_MONO: &str = "jetbrains-mono";
/// Ключ JetBrains Mono Bold в `FontDefinitions::font_data`.
pub const KEY_MONO_BOLD: &str = "jetbrains-mono-bold";

/// Имя семейства Inter Regular (основной интерфейс).
pub const FAMILY_SANS: &str = "Inter";
/// Имя семейства Inter Medium (акцентные подписи интерфейса).
pub const FAMILY_SANS_MEDIUM: &str = "Inter Medium";
/// Имя семейства Inter SemiBold (полужирные заголовки интерфейса).
pub const FAMILY_SANS_BOLD: &str = "Inter SemiBold";
/// Имя семейства PT Serif Regular.
pub const FAMILY_SERIF: &str = "PT Serif";
/// Имя семейства PT Serif Bold (названия локаций на полотне, бренд).
pub const FAMILY_SERIF_BOLD: &str = "PT Serif Bold";
/// Имя семейства JetBrains Mono Regular.
pub const FAMILY_MONO: &str = "JetBrains Mono";
/// Имя семейства JetBrains Mono Bold.
pub const FAMILY_MONO_BOLD: &str = "JetBrains Mono Bold";

/// Все пользовательские семейства шрифтов.
pub const FAMILIES: [&str; 7] = [
    FAMILY_SANS,
    FAMILY_SANS_MEDIUM,
    FAMILY_SANS_BOLD,
    FAMILY_SERIF,
    FAMILY_SERIF_BOLD,
    FAMILY_MONO,
    FAMILY_MONO_BOLD,
];

/// Роль шрифта в типографике приложения.
///
/// `egui::FontId` не различает насыщенность, поэтому начертания Inter и
/// PT Serif зарегистрированы как отдельные семейства.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FontRole {
    /// Inter Regular — основной интерфейсный текст, описания на полотне и заметки.
    Sans,
    /// Inter Medium — акцентные подписи и подзаголовки интерфейса.
    SansMedium,
    /// Inter SemiBold — полужирные заголовки и кнопки интерфейса.
    SansBold,
    /// PT Serif Regular.
    Serif,
    /// PT Serif Bold — названия локаций на полотне и знак бренда.
    SerifBold,
    /// JetBrains Mono Regular — координаты, числа и служебные метки.
    Mono,
    /// JetBrains Mono Bold — бейджи и акценты моноширинного текста.
    MonoBold,
}

impl FontRole {
    /// Имя семейства в `FontDefinitions::families`.
    pub const fn family_name(self) -> &'static str {
        match self {
            Self::Sans => FAMILY_SANS,
            Self::SansMedium => FAMILY_SANS_MEDIUM,
            Self::SansBold => FAMILY_SANS_BOLD,
            Self::Serif => FAMILY_SERIF,
            Self::SerifBold => FAMILY_SERIF_BOLD,
            Self::Mono => FAMILY_MONO,
            Self::MonoBold => FAMILY_MONO_BOLD,
        }
    }

    /// `FontFamily::Name` для этого начертания.
    pub fn family(self) -> FontFamily {
        FontFamily::Name(self.family_name().into())
    }

    /// `FontId` заданного кегля в этом начертании.
    pub fn font_id(self, size: f32) -> FontId {
        FontId::new(size, self.family())
    }
}

/// Цепочка ключей шрифтов для семейства: основные, затем доступные запасные.
fn family_chain(
    primary: &[&str],
    fallback: &[&str],
    available: &BTreeMap<String, Arc<FontData>>,
) -> Vec<String> {
    primary
        .iter()
        .copied()
        .chain(
            fallback
                .iter()
                .copied()
                .filter(|key| available.contains_key(*key)),
        )
        .map(str::to_owned)
        .collect()
}

/// Собирает `FontDefinitions` с встроенными Inter, PT Serif и JetBrains Mono.
///
/// `FontFamily::Proportional` начинается с Inter Regular, `FontFamily::Monospace` —
/// с JetBrains Mono. Дополнительные семейства (`Inter Medium`, `Inter SemiBold`,
/// `PT Serif`, `PT Serif Bold`, `JetBrains Mono Bold`) доступны через
/// [`FontRole`].
pub fn build_font_definitions() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();

    let custom: [(&str, &'static [u8]); 7] = [
        (KEY_SANS, INTER_REGULAR),
        (KEY_SANS_MEDIUM, INTER_MEDIUM),
        (KEY_SANS_BOLD, INTER_SEMIBOLD),
        (KEY_SERIF, PT_SERIF_REGULAR),
        (KEY_SERIF_BOLD, PT_SERIF_BOLD),
        (KEY_MONO, JETBRAINS_MONO_REGULAR),
        (KEY_MONO_BOLD, JETBRAINS_MONO_BOLD),
    ];
    for (key, bytes) in custom {
        fonts
            .font_data
            .insert(key.to_owned(), Arc::new(FontData::from_static(bytes)));
    }

    // Запасные встроенные шрифты egui (без системных): только если они есть
    // в сборке epaint с фичей `default_fonts`.
    let sans_fallback: &[&str] = &["Ubuntu-Light", "egui-icons"];
    let serif_fallback: &[&str] = &["Ubuntu-Light", "egui-icons"];
    let mono_fallback: &[&str] = &["Hack", "Ubuntu-Light", "egui-icons"];

    let proportional = family_chain(
        &[KEY_SANS, KEY_SANS_MEDIUM, KEY_SANS_BOLD],
        sans_fallback,
        &fonts.font_data,
    );
    let monospace = family_chain(&[KEY_MONO, KEY_MONO_BOLD], mono_fallback, &fonts.font_data);
    fonts
        .families
        .insert(FontFamily::Proportional, proportional);
    fonts.families.insert(FontFamily::Monospace, monospace);

    let named: [(&str, &[&str], &[&str]); 7] = [
        (
            FAMILY_SANS,
            &[KEY_SANS, KEY_SANS_MEDIUM, KEY_SANS_BOLD],
            sans_fallback,
        ),
        (
            FAMILY_SANS_MEDIUM,
            &[KEY_SANS_MEDIUM, KEY_SANS, KEY_SANS_BOLD],
            sans_fallback,
        ),
        (
            FAMILY_SANS_BOLD,
            &[KEY_SANS_BOLD, KEY_SANS, KEY_SANS_MEDIUM],
            sans_fallback,
        ),
        (
            FAMILY_SERIF,
            &[KEY_SERIF, KEY_SERIF_BOLD, KEY_SANS],
            serif_fallback,
        ),
        (
            FAMILY_SERIF_BOLD,
            &[KEY_SERIF_BOLD, KEY_SERIF, KEY_SANS_BOLD],
            serif_fallback,
        ),
        (FAMILY_MONO, &[KEY_MONO, KEY_MONO_BOLD], mono_fallback),
        (FAMILY_MONO_BOLD, &[KEY_MONO_BOLD, KEY_MONO], mono_fallback),
    ];
    for (name, primary, fallback) in named {
        let chain = family_chain(primary, fallback, &fonts.font_data);
        fonts.families.insert(FontFamily::Name(name.into()), chain);
    }

    fonts
}

/// Устанавливает встроенные шрифты в контекст egui.
///
/// Шрифты становятся активными со следующего кадра (или сразу, если текст
/// ещё не раскладывался). Повторный вызов безопасен: `set_fonts` сравнивает
/// определения и не пересоздаёт шрифты без изменений.
pub fn install_fonts(ctx: &Context) {
    ctx.set_fonts(build_font_definitions());
}
