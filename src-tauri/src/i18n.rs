use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Locale {
    #[serde(rename = "en")]
    En,
    #[serde(rename = "pt-BR")]
    PtBr,
}

const LOCALE_EN: u8 = 0;
const LOCALE_PT_BR: u8 = 1;

static CURRENT_LOCALE: AtomicU8 = AtomicU8::new(LOCALE_PT_BR);

#[cfg(test)]
std::thread_local! {
    static TEST_LOCALE: std::cell::Cell<Option<Locale>> = const { std::cell::Cell::new(None) };
}

impl Locale {
    pub fn from_str_code(code: &str) -> Option<Self> {
        match code {
            "en" => Some(Self::En),
            "pt-BR" => Some(Self::PtBr),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::PtBr => "pt-BR",
        }
    }

    pub fn ai_reply_language(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::PtBr => "Brazilian Portuguese",
        }
    }

    pub fn icon_window_title(self) -> &'static str {
        match self {
            Self::En => "Coplayer · Icon",
            Self::PtBr => "Coplayer · Ícone",
        }
    }

    pub fn pick<'a>(self, en: &'a str, pt_br: &'a str) -> &'a str {
        match self {
            Self::En => en,
            Self::PtBr => pt_br,
        }
    }

    #[cfg(not(test))]
    fn to_u8(self) -> u8 {
        match self {
            Self::En => LOCALE_EN,
            Self::PtBr => LOCALE_PT_BR,
        }
    }

    fn from_u8(value: u8) -> Self {
        match value {
            LOCALE_EN => Self::En,
            _ => Self::PtBr,
        }
    }
}

pub fn current() -> Locale {
    #[cfg(test)]
    if let Some(locale) = TEST_LOCALE.with(|cell| cell.get()) {
        return locale;
    }

    Locale::from_u8(CURRENT_LOCALE.load(Ordering::Relaxed))
}

pub fn set_current(locale: Locale) {
    #[cfg(test)]
    {
        TEST_LOCALE.with(|cell| cell.set(Some(locale)));
    }
    #[cfg(not(test))]
    {
        CURRENT_LOCALE.store(locale.to_u8(), Ordering::Relaxed);
    }
}

pub fn pick<'a>(en: &'a str, pt_br: &'a str) -> &'a str {
    current().pick(en, pt_br)
}

#[cfg(test)]
pub struct TestLocaleGuard(Option<Locale>);

#[cfg(test)]
impl Drop for TestLocaleGuard {
    fn drop(&mut self) {
        TEST_LOCALE.with(|cell| cell.set(self.0));
    }
}

#[cfg(test)]
pub fn set_test_locale(locale: Locale) -> TestLocaleGuard {
    let previous = TEST_LOCALE.with(|cell| cell.replace(Some(locale)));

    TestLocaleGuard(previous)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locale_codes_and_ai_language_round_trip() {
        assert_eq!(Locale::from_str_code("en"), Some(Locale::En));
        assert_eq!(Locale::from_str_code("pt-BR"), Some(Locale::PtBr));
        assert_eq!(Locale::from_str_code("fr"), None);
        assert_eq!(Locale::En.as_str(), "en");
        assert_eq!(Locale::PtBr.as_str(), "pt-BR");
        assert_eq!(Locale::En.ai_reply_language(), "English");
        assert_eq!(Locale::PtBr.ai_reply_language(), "Brazilian Portuguese");
        assert_eq!(Locale::En.icon_window_title(), "Coplayer · Icon");
        assert_eq!(Locale::PtBr.icon_window_title(), "Coplayer · Ícone");
    }

    #[test]
    fn thread_local_override_switches_pick_and_restores_on_drop() {
        let _pt = set_test_locale(Locale::PtBr);
        assert_eq!(pick("Hello", "Olá"), "Olá");

        {
            let _en = set_test_locale(Locale::En);
            assert_eq!(pick("Hello", "Olá"), "Hello");
        }

        assert_eq!(pick("Hello", "Olá"), "Olá");
    }
}
