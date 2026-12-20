//! Встроенные OFL-шрифты «Атласа Мастера».
//!
//! PT Serif (заголовки), PT Sans (интерфейс) и JetBrains Mono (координаты)
//! компилируются в бинарник через `include_bytes!`. Сеть и системные шрифты
//! в рантайме не используются; встроенные шрифты egui остаются только
//! запасным звеном для служебных пиктограмм.

use std::collections::BTreeMap;
use std::sync::Arc;

use egui::text::{FontData, FontDefinitions};
use egui::{Context, FontFamily, FontId};

// ----------------------------------------------------------------------
// Байты шрифтов (OFL 1.1, лицензии лежат рядом в assets/fonts/)
// ----------------------------------------------------------------------

/// PT Serif Regular (кириллица + латиница).
pub const PT_SERIF_REGULAR: &[u8] = include_bytes!("../../assets/fonts/PT_Serif-Web-Regular.ttf");
/// PT Serif Bold.
pub const PT_SERIF_BOLD: &[u8] = include_bytes!("../../assets/fonts/PT_Serif-Web-Bold.ttf");
/// PT Sans Regular.
pub const PT_SANS_REGULAR: &[u8] = include_bytes!("../../assets/fonts/PT_Sans-Web-Regular.ttf");
/// PT Sans Bold.
pub const PT_SANS_BOLD: &[u8] = include_bytes!("../../assets/fonts/PT_Sans-Web-Bold.ttf");
/// JetBrains Mono Regular.
pub const JETBRAINS_MONO_REGULAR: &[u8] =
    include_bytes!("../../assets/fonts/JetBrainsMono-Regular.ttf");
/// JetBrains Mono Bold.
pub const JETBRAINS_MONO_BOLD: &[u8] = include_bytes!("../../assets/fonts/JetBrainsMono-Bold.ttf");

// ----------------------------------------------------------------------
// Ключи шрифтов в FontDefinitions и имена семейств
// ----------------------------------------------------------------------

/// Ключ PT Sans Regular в `FontDefinitions::font_data`.
pub const KEY_SANS: &str = "pt-sans";
/// Ключ PT Sans Bold в `FontDefinitions::font_data`.
pub const KEY_SANS_BOLD: &str = "pt-sans-bold";
/// Ключ PT Serif Regular в `FontDefinitions::font_data`.
pub const KEY_SERIF: &str = "pt-serif";
/// Ключ PT Serif Bold в `FontDefinitions::font_data`.
pub const KEY_SERIF_BOLD: &str = "pt-serif-bold";
/// Ключ JetBrains Mono Regular в `FontDefinitions::font_data`.
pub const KEY_MONO: &str = "jetbrains-mono";
/// Ключ JetBrains Mono Bold в `FontDefinitions::font_data`.
pub const KEY_MONO_BOLD: &str = "jetbrains-mono-bold";

/// Имя семейства PT Sans Regular (интерфейс).
pub const FAMILY_SANS: &str = "PT Sans";
/// Имя семейства PT Sans Bold.
pub const FAMILY_SANS_BOLD: &str = "PT Sans Bold";
/// Имя семейства PT Serif Regular.
pub const FAMILY_SERIF: &str = "PT Serif";
/// Имя семейства PT Serif Bold (заголовки).
pub const FAMILY_SERIF_BOLD: &str = "PT Serif Bold";
/// Имя семейства JetBrains Mono Regular.
pub const FAMILY_MONO: &str = "JetBrains Mono";
/// Имя семейства JetBrains Mono Bold.
pub const FAMILY_MONO_BOLD: &str = "JetBrains Mono Bold";

/// Все пользовательские семейства шрифтов.
pub const FAMILIES: [&str; 6] = [
    FAMILY_SANS,
    FAMILY_SANS_BOLD,
    FAMILY_SERIF,
    FAMILY_SERIF_BOLD,
    FAMILY_MONO,
    FAMILY_MONO_BOLD,
];

/// Роль шрифта в типографике приложения.
///
/// `egui::FontId` не различает насыщенность, поэтому полужирные начертания
/// зарегистрированы как отдельные семейства.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FontRole {
    /// PT Sans Regular — основной интерфейсный текст.
    Sans,
    /// PT Sans Bold — акцентные подписи интерфейса.
    SansBold,
    /// PT Serif Regular.
    Serif,
    /// PT Serif Bold — заголовки локаций, заметок и инспектора.
    SerifBold,
    /// JetBrains Mono Regular — координаты и числовые значения.
    Mono,
    /// JetBrains Mono Bold — бейджи и акценты моноширинного текста.
    MonoBold,
}

impl FontRole {
    /// Имя семейства в `FontDefinitions::families`.
    pub const fn family_name(self) -> &'static str {
        match self {
            Self::Sans => FAMILY_SANS,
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

/// Собирает `FontDefinitions` с встроенными PT Serif, PT Sans и JetBrains Mono.
///
/// `FontFamily::Proportional` начинается с PT Sans, `FontFamily::Monospace` —
/// с JetBrains Mono. Дополнительные семейства (`PT Sans Bold`, `PT Serif`,
/// `PT Serif Bold`, `JetBrains Mono Bold`) доступны через [`FontRole`].
pub fn build_font_definitions() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();

    let custom: [(&str, &'static [u8]); 6] = [
        (KEY_SANS, PT_SANS_REGULAR),
        (KEY_SANS_BOLD, PT_SANS_BOLD),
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

    let proportional = family_chain(&[KEY_SANS, KEY_SANS_BOLD], sans_fallback, &fonts.font_data);
    let monospace = family_chain(&[KEY_MONO, KEY_MONO_BOLD], mono_fallback, &fonts.font_data);
    fonts
        .families
        .insert(FontFamily::Proportional, proportional);
    fonts.families.insert(FontFamily::Monospace, monospace);

    let named: [(&str, &[&str], &[&str]); 6] = [
        (FAMILY_SANS, &[KEY_SANS, KEY_SANS_BOLD], sans_fallback),
        (FAMILY_SANS_BOLD, &[KEY_SANS_BOLD, KEY_SANS], sans_fallback),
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
