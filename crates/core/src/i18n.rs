//! English is the source language. Use the same language in the UI and worker threads.
use crate::config::Lang;
use std::collections::HashMap;
use std::sync::OnceLock;

#[cfg(not(test))]
use std::sync::atomic::{AtomicU8, Ordering};
#[cfg(not(test))]
static SELECTED: AtomicU8 = AtomicU8::new(Lang::En as u8);
// Tests that switch languages must not change the locale of parallel tests.
#[cfg(test)]
thread_local! { static SELECTED: std::cell::Cell<Lang> = const { std::cell::Cell::new(Lang::En) }; }

pub fn set_language(lang: Lang) {
    #[cfg(not(test))]
    SELECTED.store(lang as u8, Ordering::Relaxed);
    #[cfg(test)]
    SELECTED.set(lang);
}

pub fn language() -> Lang {
    #[cfg(not(test))]
    {
        Lang::ALL[SELECTED.load(Ordering::Relaxed) as usize]
    }
    #[cfg(test)]
    {
        SELECTED.get()
    }
}

pub fn code() -> &'static str {
    match language() {
        Lang::Ru => "ru",
        Lang::Pl => "pl",
        _ => "en",
    }
}

pub fn decimal_comma() -> bool {
    matches!(language(), Lang::Ru | Lang::Pl)
}

type Dictionary = HashMap<&'static str, &'static str>;
const POLISH: &str = include_str!("pl.txt");
const RUSSIAN: &str = include_str!("ru.txt");

fn table(lang: Lang) -> &'static Dictionary {
    static PL: OnceLock<Dictionary> = OnceLock::new();
    static RU: OnceLock<Dictionary> = OnceLock::new();
    let (cache, data) = if lang == Lang::Ru { (&RU, RUSSIAN) } else { (&PL, POLISH) };
    cache.get_or_init(|| data.lines().filter_map(|line| line.split_once(" = ")).collect())
}

pub fn tr(en: &'static str) -> &'static str {
    match language() {
        lang @ (Lang::Pl | Lang::Ru) => table(lang).get(en).copied().unwrap_or(en),
        _ => en,
    }
}

pub fn known(en: &str) -> bool {
    table(Lang::Pl).contains_key(en) && table(Lang::Ru).contains_key(en)
}

pub fn plural(n: u64, one: &str, many: &str, pl: [&str; 3], ru: [&str; 3]) -> String {
    fn forms(n: u64, [single, few, other]: [&str; 3], singular: bool) -> &str {
        match (n % 10, n % 100) {
            _ if singular => single,
            (2..=4, t) if !(12..=14).contains(&t) => few,
            _ => other,
        }
    }
    let word = match language() {
        Lang::Ru => forms(n, ru, n % 10 == 1 && n % 100 != 11),
        Lang::Pl => forms(n, pl, n == 1),
        _ if n == 1 => one,
        _ => many,
    };
    format!("{n} {word}")
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const MONTHS_PL: [&str; 12] = ["stycznia", "lutego", "marca", "kwietnia", "maja", "czerwca", "lipca", "sierpnia", "września", "października", "listopada", "grudnia"];
const MONTHS_PL_NOM: [&str; 12] = ["Styczeń", "Luty", "Marzec", "Kwiecień", "Maj", "Czerwiec", "Lipiec", "Sierpień", "Wrzesień", "Październik", "Listopad", "Grudzień"];
const MONTHS_RU: [&str; 12] = ["января", "февраля", "марта", "апреля", "мая", "июня", "июля", "августа", "сентября", "октября", "ноября", "декабря"];
const MONTHS_RU_NOM: [&str; 12] = ["Январь", "Февраль", "Март", "Апрель", "Май", "Июнь", "Июль", "Август", "Сентябрь", "Октябрь", "Ноябрь", "Декабрь"];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const DAYS_PL: [&str; 7] = ["poniedziałek", "wtorek", "środa", "czwartek", "piątek", "sobota", "niedziela"];
const SHORT_PL: [&str; 7] = ["pon.", "wt.", "śr.", "czw.", "pt.", "sob.", "niedz."];
const DAYS_RU: [&str; 7] = ["понедельник", "вторник", "среда", "четверг", "пятница", "суббота", "воскресенье"];
const SHORT_RU: [&str; 7] = ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"];

pub fn weekday(w: usize) -> &'static str {
    match language() {
        Lang::Ru => DAYS_RU[w % 7],
        Lang::Pl => DAYS_PL[w % 7],
        _ => DAYS[w % 7],
    }
}
pub fn weekday_short(w: usize) -> &'static str {
    match language() {
        Lang::Ru => SHORT_RU[w % 7],
        Lang::Pl => SHORT_PL[w % 7],
        _ => &DAYS[w % 7][..3],
    }
}
pub fn month(m: u8) -> &'static str {
    let i = (m.max(1) as usize - 1) % 12;
    match language() {
        Lang::Ru => MONTHS_RU_NOM[i],
        Lang::Pl => MONTHS_PL_NOM[i],
        _ => MONTHS[i],
    }
}
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}
pub fn long_date(d: crate::date::Date) -> String {
    let i = (d.m.max(1) as usize - 1) % 12;
    let day = weekday(d.weekday());
    match language() {
        Lang::Ru => format!("{day}, {} {}", d.d, MONTHS_RU[i]),
        Lang::Pl => format!("{day}, {} {}", d.d, MONTHS_PL[i]),
        _ => format!("{day}, {} {}", MONTHS[i], d.d),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dictionaries_match() {
        for (lang, text) in [(Lang::Pl, POLISH), (Lang::Ru, RUSSIAN)] {
            assert_eq!(table(lang).len(), text.lines().count(), "duplicate or invalid entries for {lang:?}");
            for (key, value) in table(lang) {
                assert!(known(key) && !value.trim().is_empty(), "{lang:?}: {key}");
                assert_eq!(key.matches("{}").count(), value.matches("{}").count(), "{lang:?}: {key}");
            }
        }
    }

    #[test]
    fn plurals_and_dates() {
        let f = |n| plural(n, "file", "files", ["plik", "pliki", "plików"], ["файл", "файла", "файлов"]);
        assert_eq!((f(1), f(2)), ("1 file".into(), "2 files".into()));
        let date = crate::date::Date::new(2026, 12, 24);
        set_language(Lang::Pl);
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "PoniedziałekWtorekŚrodaCzwartekPiątekSobotaNiedziela");
        assert_eq!([f(1), f(3), f(5), f(12), f(22)], ["1 plik", "3 pliki", "5 plików", "12 plików", "22 pliki"].map(String::from));
        assert_eq!(long_date(date), "czwartek, 24 grudnia");
        set_language(Lang::Ru);
        assert_eq!(tr("Settings"), "Настройки");
        assert_eq!(month(12), "Декабрь");
        assert_eq!(weekday_short(date.weekday()), "Чт");
        assert_eq!(long_date(date), "четверг, 24 декабря");
        assert_eq!(
            [0, 1, 2, 5, 11, 14, 21, 22, 111, 121].map(f),
            ["0 файлов", "1 файл", "2 файла", "5 файлов", "11 файлов", "14 файлов", "21 файл", "22 файла", "111 файлов", "121 файл"].map(String::from)
        );
        assert_eq!(crate::date::exact(90), "1 мин 30 с");
        set_language(Lang::En);
        assert_eq!(long_date(date), "Thursday, December 24");
    }
}
