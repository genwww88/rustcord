//! Сборка скрипта, который внедряется в страницу Discord.
//!
//! Скрипт — обычный JS-файл с плейсхолдером `__RC_SETTINGS__`, вместо которого
//! подставляется JSON настроек. Так не нужно экранировать фигурные скобки.

use crate::settings::Settings;

const TEMPLATE: &str = include_str!("injection.js");

pub fn script(settings: &Settings) -> String {
    let json = serde_json::to_string(settings).unwrap_or_else(|_| "null".to_string());
    TEMPLATE
        .replace("__RC_SETTINGS__", &json)
        .replace(
            "__RC_PLATFORM__",
            if cfg!(windows) { "windows" } else { "linux" },
        )
}
