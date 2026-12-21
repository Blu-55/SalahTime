//! Runtime localization backed by Fluent catalogs (`en.ftl`, `ar.ftl`).
//!
//! Catalog keys are preserved verbatim from the original `.resx` files. Placeholders `{0}`,
//! `{1}` became Fluent variables `{ $arg1 }`, `{ $arg2 }`; digits are therefore inserted exactly
//! as given (Western digits), independent of the UI language.

use std::collections::BTreeSet;

use fluent_bundle::{FluentArgs, FluentBundle, FluentResource, FluentValue};
use fluent_syntax::ast::Entry;
use fluent_syntax::parser::parse as parse_fluent;
use prayer_engine::Lang;
use unic_langid::LanguageIdentifier;

/// Embedded catalog sources (English and Arabic).
pub const EN_FTL: &str = include_str!("../../../resources/locales/en.ftl");
pub const AR_FTL: &str = include_str!("../../../resources/locales/ar.ftl");

/// Returns the catalog source for a language.
pub fn source(lang: Lang) -> &'static str {
    match lang {
        Lang::En => EN_FTL,
        Lang::Ar => AR_FTL,
    }
}

/// All message identifiers defined in the catalog for `lang`.
pub fn catalog_keys(lang: Lang) -> BTreeSet<String> {
    let parsed = parse_fluent(source(lang)).unwrap_or_else(|(resource, _errors)| resource);
    parsed
        .body
        .into_iter()
        .filter_map(|entry| match entry {
            Entry::Message(message) => Some(message.id.name.to_string()),
            _ => None,
        })
        .collect()
}

/// Localized message store for one active language.
pub struct Localizer {
    bundle: FluentBundle<FluentResource>,
    lang: Lang,
    generation: u64,
}

impl Localizer {
    /// Creates a localizer for `lang` with its embedded catalog loaded.
    pub fn new(lang: Lang) -> Self {
        let mut localizer = Self {
            bundle: FluentBundle::new(vec![lang_id(lang)]),
            lang,
            generation: 0,
        };
        // No bidi isolating marks around inserted arguments: the text layer handles direction, and
        // compact countdowns must stay in logical order without U+2066/U+2069.
        localizer.bundle.set_use_isolating(false);
        localizer.load(lang);
        localizer
    }

    fn load(&mut self, lang: Lang) {
        let resource =
            FluentResource::try_new(source(lang).to_string()).unwrap_or_else(|(_, errors)| {
                panic!("embedded {lang:?} catalog failed to parse: {errors:?}");
            });
        let mut bundle = FluentBundle::new(vec![lang_id(lang)]);
        bundle.set_use_isolating(false);
        bundle.add_resource(resource).unwrap_or_else(|errors| {
            panic!("embedded {lang:?} catalog failed to load: {errors:?}")
        });
        self.bundle = bundle;
    }

    /// Switches the active language immediately (live refresh). Returns true when it changed.
    pub fn set_language(&mut self, lang: Lang) -> bool {
        if self.lang == lang {
            return false;
        }
        self.lang = lang;
        self.load(lang);
        self.generation += 1;
        true
    }

    /// Monotonic counter incremented on every language change.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn language(&self) -> Lang {
        self.lang
    }

    /// True when the active language is written right-to-left.
    pub fn is_rtl(&self) -> bool {
        self.lang.is_rtl()
    }

    /// True when the active catalog defines `key`.
    pub fn has_key(&self, key: &str) -> bool {
        self.bundle.get_message(key).is_some()
    }

    /// Looks up `key` without arguments. Unknown keys return the key itself so UI text is never
    /// empty during development.
    pub fn text(&self, key: &str) -> String {
        self.format(key, &[])
    }

    /// Looks up `key` and substitutes up to six positional arguments (`arg1` … `arg6`, which
    /// replaced `{0}` … `{5}` from the original catalogs).
    pub fn format(&self, key: &str, args: &[&str]) -> String {
        let Some(message) = self.bundle.get_message(key) else {
            return key.to_string();
        };
        let Some(pattern) = message.value() else {
            return key.to_string();
        };

        let mut fluent_args = FluentArgs::new();
        for (index, value) in args.iter().enumerate() {
            fluent_args.set(
                format!("arg{}", index + 1),
                FluentValue::from((*value).to_string()),
            );
        }
        let mut errors = Vec::new();
        // Missing optional arguments are left as `{ $argN }` placeholders (like the original
        // `string.Format` with too few arguments leaves `{N}`), so the message text is still shown.
        let formatted = self
            .bundle
            .format_pattern(pattern, Some(&fluent_args), &mut errors);
        formatted.into_owned()
    }
}

impl Clone for Localizer {
    fn clone(&self) -> Self {
        Self::new(self.lang)
    }
}

fn lang_id(lang: Lang) -> LanguageIdentifier {
    match lang {
        Lang::En => "en".parse().expect("valid language id 'en'"),
        Lang::Ar => "ar".parse().expect("valid language id 'ar'"),
    }
}
