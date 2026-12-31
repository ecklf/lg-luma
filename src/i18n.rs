//! Bundled translations, including Simplified and Traditional Chinese.
use serde::{Deserialize, Deserializer, Serialize};
use std::{collections::BTreeMap, sync::OnceLock};
use time::OffsetDateTime;

const CHINESE_WEEKDAYS: [&str; 7] = ["一", "二", "三", "四", "五", "六", "日"];

type Messages = BTreeMap<String, BTreeMap<String, String>>;
fn messages() -> &'static Messages {
    static CATALOG: OnceLock<Messages> = OnceLock::new();
    CATALOG.get_or_init(|| {
        serde_json::from_slice(&crate::bundle::translations())
            .expect("Bundled translations must be valid")
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    En,
    De,
    Zh,
    #[serde(rename = "zh-tw", alias = "zh-TW", alias = "zh-Hant")]
    ZhTw,
    Es,
    Pt,
    It,
    Ru,
    Pl,
    Fr,
    Vi,
    Nl,
    Sv,
    Tr,
    Cs,
    Ca,
    Hu,
    El,
    Bg,
    Uk,
    He,
    Ko,
    Hr,
}
impl Language {
    pub const ALL: [Self; 23] = [
        Self::Ca,
        Self::De,
        Self::En,
        Self::Es,
        Self::Fr,
        Self::Hr,
        Self::It,
        Self::Hu,
        Self::Nl,
        Self::Pl,
        Self::Pt,
        Self::Sv,
        Self::Vi,
        Self::Tr,
        Self::Cs,
        Self::El,
        Self::Bg,
        Self::Ru,
        Self::Uk,
        Self::He,
        Self::Zh,
        Self::ZhTw,
        Self::Ko,
    ];
    pub fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::De => "de",
            Self::Zh => "zh",
            Self::ZhTw => "zh-tw",
            Self::Es => "es",
            Self::Pt => "pt",
            Self::It => "it",
            Self::Ru => "ru",
            Self::Pl => "pl",
            Self::Fr => "fr",
            Self::Vi => "vi",
            Self::Nl => "nl",
            Self::Sv => "sv",
            Self::Tr => "tr",
            Self::Cs => "cs",
            Self::Ca => "ca",
            Self::Hu => "hu",
            Self::El => "el",
            Self::Bg => "bg",
            Self::Uk => "uk",
            Self::He => "he",
            Self::Ko => "ko",
            Self::Hr => "hr",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::De => "Deutsch",
            Self::Zh => "简体中文",
            Self::ZhTw => "繁體中文",
            Self::Es => "Español",
            Self::Pt => "Português (Brasil)",
            Self::It => "Italiano",
            Self::Ru => "Русский",
            Self::Pl => "Polski",
            Self::Fr => "Français",
            Self::Vi => "Tiếng Việt",
            Self::Nl => "Nederlands",
            Self::Sv => "Svenska",
            Self::Tr => "Türkçe",
            Self::Cs => "Čeština",
            Self::Ca => "Català",
            Self::Hu => "Magyar",
            Self::El => "Ελληνικά",
            Self::Bg => "Български",
            Self::Uk => "Українська",
            Self::He => "עברית",
            Self::Ko => "한국어",
            Self::Hr => "Hrvatski",
        }
    }
    /// Languages whose interface is laid out right to left.
    pub fn is_rtl(self) -> bool {
        self == Self::He
    }
    pub fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|language| *language == self)
            .unwrap()
    }
    /// Open-Meteo geocoding exposes one Chinese locale, not a script-specific variant.
    pub fn geocoding_code(self) -> &'static str {
        if self == Self::ZhTw {
            "zh"
        } else {
            self.code()
        }
    }
    pub fn t(self, key: &str) -> &str {
        messages()
            .get(key)
            .and_then(|entry| entry.get(self.code()).or_else(|| entry.get("en")))
            .map(String::as_str)
            .unwrap_or(key)
    }
    pub fn format(self, key: &str, values: &[(&str, &str)]) -> String {
        let mut value = self.t(key).to_owned();
        for (name, replacement) in values {
            value = value.replace(&format!("{{{name}}}"), replacement);
        }
        value
    }
    pub fn greeting(self, hour: u8, name: &str) -> String {
        let key = match hour {
            0..=4 => "greetingNight",
            5..=11 => "morning",
            12..=17 => "afternoon",
            _ => "evening",
        };
        let name = name.trim();
        if name.is_empty() {
            self.t(key).to_owned()
        } else {
            self.format(&format!("{key}Named"), &[("name", name)])
        }
    }
    /// All-caps Greek drops the tonos but retains dialytika, including ΐ and ΰ.
    /// Meant for dates and short labels: it keeps no accent on the word «ή» and adds no
    /// dialytika where a dropped tonos separated two vowels (ρολόι).
    pub fn uppercase(self, text: &str) -> String {
        match self {
            Self::Tr => text.replace('i', "İ").to_uppercase(),
            Self::El => text
                .chars()
                .filter_map(|c| {
                    Some(match c {
                        'ά' | 'Ά' => 'Α',
                        'έ' | 'Έ' => 'Ε',
                        'ή' | 'Ή' => 'Η',
                        'ί' | 'Ί' => 'Ι',
                        'ό' | 'Ό' => 'Ο',
                        'ύ' | 'Ύ' => 'Υ',
                        'ώ' | 'Ώ' => 'Ω',
                        'ΐ' => 'Ϊ',
                        'ΰ' => 'Ϋ',
                        '\u{301}' | '\u{341}' => return None,
                        '\u{344}' => '\u{308}',
                        c => c,
                    })
                })
                .flat_map(char::to_uppercase)
                .collect(),
            _ => text.to_uppercase(),
        }
    }
    pub fn date(self, now: OffsetDateTime) -> String {
        let weekday = now.weekday().number_days_from_monday() as usize;
        let month = now.month() as usize - 1;
        match self {
            Self::En => format!(
                "{}, {} {}",
                [
                    "Monday",
                    "Tuesday",
                    "Wednesday",
                    "Thursday",
                    "Friday",
                    "Saturday",
                    "Sunday"
                ][weekday],
                [
                    "January",
                    "February",
                    "March",
                    "April",
                    "May",
                    "June",
                    "July",
                    "August",
                    "September",
                    "October",
                    "November",
                    "December"
                ][month],
                now.day()
            )
            .to_uppercase(),
            Self::Hu => format!(
                "{}. {} {}., {}",
                now.year(),
                [
                    "január",
                    "február",
                    "március",
                    "április",
                    "május",
                    "június",
                    "július",
                    "augusztus",
                    "szeptember",
                    "október",
                    "november",
                    "december"
                ][month],
                now.day(),
                [
                    "hétfő",
                    "kedd",
                    "szerda",
                    "csütörtök",
                    "péntek",
                    "szombat",
                    "vasárnap"
                ][weekday]
            )
            .to_uppercase(),
            Self::De => format!(
                "{}, {}. {}",
                [
                    "Montag",
                    "Dienstag",
                    "Mittwoch",
                    "Donnerstag",
                    "Freitag",
                    "Samstag",
                    "Sonntag"
                ][weekday],
                now.day(),
                [
                    "Januar",
                    "Februar",
                    "März",
                    "April",
                    "Mai",
                    "Juni",
                    "Juli",
                    "August",
                    "September",
                    "Oktober",
                    "November",
                    "Dezember"
                ][month]
            )
            .to_uppercase(),
            Self::Zh | Self::ZhTw => format!(
                "{}月{}日星期{}",
                now.month() as u8,
                now.day(),
                CHINESE_WEEKDAYS[weekday]
            ),
            Self::Ko => format!(
                "{}월 {}일 {}",
                now.month() as u8,
                now.day(),
                [
                    "월요일",
                    "화요일",
                    "수요일",
                    "목요일",
                    "금요일",
                    "토요일",
                    "일요일"
                ][weekday]
            ),
            Self::Es => format!(
                "{}, {} de {}",
                [
                    "lunes",
                    "martes",
                    "miércoles",
                    "jueves",
                    "viernes",
                    "sábado",
                    "domingo"
                ][weekday],
                now.day(),
                [
                    "enero",
                    "febrero",
                    "marzo",
                    "abril",
                    "mayo",
                    "junio",
                    "julio",
                    "agosto",
                    "septiembre",
                    "octubre",
                    "noviembre",
                    "diciembre"
                ][month]
            )
            .to_uppercase(),
            Self::Pt => format!(
                "{}, {} de {}",
                [
                    "segunda-feira",
                    "terça-feira",
                    "quarta-feira",
                    "quinta-feira",
                    "sexta-feira",
                    "sábado",
                    "domingo"
                ][weekday],
                now.day(),
                [
                    "janeiro",
                    "fevereiro",
                    "março",
                    "abril",
                    "maio",
                    "junho",
                    "julho",
                    "agosto",
                    "setembro",
                    "outubro",
                    "novembro",
                    "dezembro"
                ][month]
            )
            .to_uppercase(),
            Self::It => format!(
                "{} {} {}",
                [
                    "lunedì",
                    "martedì",
                    "mercoledì",
                    "giovedì",
                    "venerdì",
                    "sabato",
                    "domenica"
                ][weekday],
                now.day(),
                [
                    "gennaio",
                    "febbraio",
                    "marzo",
                    "aprile",
                    "maggio",
                    "giugno",
                    "luglio",
                    "agosto",
                    "settembre",
                    "ottobre",
                    "novembre",
                    "dicembre"
                ][month]
            )
            .to_uppercase(),
            Self::He => format!(
                "יום {}, {} ב{}",
                ["שני", "שלישי", "רביעי", "חמישי", "שישי", "שבת", "ראשון"][weekday],
                now.day(),
                [
                    "ינואר",
                    "פברואר",
                    "מרץ",
                    "אפריל",
                    "מאי",
                    "יוני",
                    "יולי",
                    "אוגוסט",
                    "ספטמבר",
                    "אוקטובר",
                    "נובמבר",
                    "דצמבר"
                ][month]
            ),
            Self::Ru => format!(
                "{}, {} {}",
                [
                    "понедельник",
                    "вторник",
                    "среда",
                    "четверг",
                    "пятница",
                    "суббота",
                    "воскресенье"
                ][weekday],
                now.day(),
                [
                    "января",
                    "февраля",
                    "марта",
                    "апреля",
                    "мая",
                    "июня",
                    "июля",
                    "августа",
                    "сентября",
                    "октября",
                    "ноября",
                    "декабря"
                ][month]
            )
            .to_uppercase(),
            Self::Uk => format!(
                "{}, {} {}",
                [
                    "понеділок",
                    "вівторок",
                    "середа",
                    "четвер",
                    "п’ятниця",
                    "субота",
                    "неділя"
                ][weekday],
                now.day(),
                [
                    "січня",
                    "лютого",
                    "березня",
                    "квітня",
                    "травня",
                    "червня",
                    "липня",
                    "серпня",
                    "вересня",
                    "жовтня",
                    "листопада",
                    "грудня"
                ][month]
            )
            .to_uppercase(),
            Self::Pl => format!(
                "{}, {} {}",
                [
                    "poniedziałek",
                    "wtorek",
                    "środa",
                    "czwartek",
                    "piątek",
                    "sobota",
                    "niedziela"
                ][weekday],
                now.day(),
                [
                    "stycznia",
                    "lutego",
                    "marca",
                    "kwietnia",
                    "maja",
                    "czerwca",
                    "lipca",
                    "sierpnia",
                    "września",
                    "października",
                    "listopada",
                    "grudnia"
                ][month]
            )
            .to_uppercase(),
            Self::Fr => format!(
                "{} {} {}",
                [
                    "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"
                ][weekday],
                match now.day() {
                    1 => "1er".to_owned(),
                    day => day.to_string(),
                },
                [
                    "janvier",
                    "février",
                    "mars",
                    "avril",
                    "mai",
                    "juin",
                    "juillet",
                    "août",
                    "septembre",
                    "octobre",
                    "novembre",
                    "décembre"
                ][month]
            )
            .to_uppercase(),
            Self::Vi => format!(
                "{}, {} {}",
                [
                    "thứ hai",
                    "thứ ba",
                    "thứ tư",
                    "thứ năm",
                    "thứ sáu",
                    "thứ bảy",
                    "chủ nhật"
                ][weekday],
                now.day(),
                [
                    "tháng 1",
                    "tháng 2",
                    "tháng 3",
                    "tháng 4",
                    "tháng 5",
                    "tháng 6",
                    "tháng 7",
                    "tháng 8",
                    "tháng 9",
                    "tháng 10",
                    "tháng 11",
                    "tháng 12"
                ][month]
            )
            .to_uppercase(),
            Self::Nl => format!(
                "{} {} {}",
                [
                    "maandag",
                    "dinsdag",
                    "woensdag",
                    "donderdag",
                    "vrijdag",
                    "zaterdag",
                    "zondag"
                ][weekday],
                now.day(),
                [
                    "januari",
                    "februari",
                    "maart",
                    "april",
                    "mei",
                    "juni",
                    "juli",
                    "augustus",
                    "september",
                    "oktober",
                    "november",
                    "december"
                ][month]
            )
            .to_uppercase(),
            // Turkish distinguishes dotted İ from dotless I, even in all-caps dates.
            Self::Tr => format!(
                "{} {} {}",
                now.day(),
                [
                    "OCAK", "ŞUBAT", "MART", "NİSAN", "MAYIS", "HAZİRAN", "TEMMUZ", "AĞUSTOS",
                    "EYLÜL", "EKİM", "KASIM", "ARALIK"
                ][month],
                [
                    "PAZARTESİ",
                    "SALI",
                    "ÇARŞAMBA",
                    "PERŞEMBE",
                    "CUMA",
                    "CUMARTESİ",
                    "PAZAR"
                ][weekday]
            ),
            Self::Sv => format!(
                "{} {} {}",
                [
                    "måndag", "tisdag", "onsdag", "torsdag", "fredag", "lördag", "söndag"
                ][weekday],
                now.day(),
                [
                    "januari",
                    "februari",
                    "mars",
                    "april",
                    "maj",
                    "juni",
                    "juli",
                    "augusti",
                    "september",
                    "oktober",
                    "november",
                    "december"
                ][month]
            )
            .to_uppercase(),
            Self::Cs => format!(
                "{} {}. {}",
                [
                    "pondělí",
                    "úterý",
                    "středa",
                    "čtvrtek",
                    "pátek",
                    "sobota",
                    "neděle"
                ][weekday],
                now.day(),
                [
                    "ledna",
                    "února",
                    "března",
                    "dubna",
                    "května",
                    "června",
                    "července",
                    "srpna",
                    "září",
                    "října",
                    "listopadu",
                    "prosince"
                ][month]
            )
            .to_uppercase(),
            Self::Ca => format!(
                "{}, {} {}",
                [
                    "dilluns",
                    "dimarts",
                    "dimecres",
                    "dijous",
                    "divendres",
                    "dissabte",
                    "diumenge"
                ][weekday],
                now.day(),
                [
                    "de gener",
                    "de febrer",
                    "de març",
                    "d’abril",
                    "de maig",
                    "de juny",
                    "de juliol",
                    "d’agost",
                    "de setembre",
                    "d’octubre",
                    "de novembre",
                    "de desembre"
                ][month]
            )
            .to_uppercase(),
            Self::El => self.uppercase(&format!(
                "{} {} {}",
                [
                    "Δευτέρα",
                    "Τρίτη",
                    "Τετάρτη",
                    "Πέμπτη",
                    "Παρασκευή",
                    "Σάββατο",
                    "Κυριακή"
                ][weekday],
                now.day(),
                [
                    "Ιανουαρίου",
                    "Φεβρουαρίου",
                    "Μαρτίου",
                    "Απριλίου",
                    "Μαΐου",
                    "Ιουνίου",
                    "Ιουλίου",
                    "Αυγούστου",
                    "Σεπτεμβρίου",
                    "Οκτωβρίου",
                    "Νοεμβρίου",
                    "Δεκεμβρίου"
                ][month]
            )),
            Self::Bg => format!(
                "{}, {} {}",
                [
                    "понеделник",
                    "вторник",
                    "сряда",
                    "четвъртък",
                    "петък",
                    "събота",
                    "неделя"
                ][weekday],
                now.day(),
                [
                    "януари",
                    "февруари",
                    "март",
                    "април",
                    "май",
                    "юни",
                    "юли",
                    "август",
                    "септември",
                    "октомври",
                    "ноември",
                    "декември"
                ][month]
            )
            .to_uppercase(),
            Self::Hr => format!(
                "{}, {}. {}",
                [
                    "ponedjeljak",
                    "utorak",
                    "srijeda",
                    "četvrtak",
                    "petak",
                    "subota",
                    "nedjelja"
                ][weekday],
                now.day(),
                [
                    "siječnja",
                    "veljače",
                    "ožujka",
                    "travnja",
                    "svibnja",
                    "lipnja",
                    "srpnja",
                    "kolovoza",
                    "rujna",
                    "listopada",
                    "studenoga",
                    "prosinca"
                ][month]
            )
            .to_uppercase(),
        }
    }
    /// Compact switcher date, in local calendar order and without the year.
    pub fn short_date(self, now: OffsetDateTime) -> String {
        let weekday = now.weekday().number_days_from_monday() as usize;
        let day = now.day();
        let month = now.month() as u8;
        // CLDR short forms (weekday: short, day: numeric, month: short). Many
        // abbreviations and their punctuation aren't prefixes of the full names.
        let weekday = match self {
            Self::En => ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"],
            Self::De => ["Mo.", "Di.", "Mi.", "Do.", "Fr.", "Sa.", "So."],
            Self::Zh | Self::ZhTw => CHINESE_WEEKDAYS,
            Self::Es => ["lun", "mar", "mié", "jue", "vie", "sáb", "dom"],
            Self::Pt => ["seg.", "ter.", "qua.", "qui.", "sex.", "sáb.", "dom."],
            Self::It => ["lun", "mar", "mer", "gio", "ven", "sab", "dom"],
            Self::Ru => ["пн", "вт", "ср", "чт", "пт", "сб", "вс"],
            Self::Pl => ["pon.", "wt.", "śr.", "czw.", "pt.", "sob.", "niedz."],
            Self::Fr => ["lun.", "mar.", "mer.", "jeu.", "ven.", "sam.", "dim."],
            Self::Vi => ["Thứ 2", "Thứ 3", "Thứ 4", "Thứ 5", "Thứ 6", "Thứ 7", "CN"],
            Self::Nl => ["ma", "di", "wo", "do", "vr", "za", "zo"],
            Self::Sv => ["mån", "tis", "ons", "tors", "fre", "lör", "sön"],
            Self::Tr => ["Pzt", "Sal", "Çar", "Per", "Cum", "Cmt", "Paz"],
            Self::Cs => ["po", "út", "st", "čt", "pá", "so", "ne"],
            Self::Ca => ["dl.", "dt.", "dc.", "dj.", "dv.", "ds.", "dg."],
            Self::Hu => ["H", "K", "Sze", "Cs", "P", "Szo", "V"],
            Self::El => ["Δευ", "Τρί", "Τετ", "Πέμ", "Παρ", "Σάβ", "Κυρ"],
            Self::Bg | Self::Uk => ["пн", "вт", "ср", "чт", "пт", "сб", "нд"],
            Self::He => [
                "יום ב׳",
                "יום ג׳",
                "יום ד׳",
                "יום ה׳",
                "יום ו׳",
                "שבת",
                "יום א׳",
            ],
            Self::Ko => ["월", "화", "수", "목", "금", "토", "일"],
            Self::Hr => ["pon", "uto", "sri", "čet", "pet", "sub", "ned"],
        }[weekday];
        match self {
            Self::Zh => return format!("{month}月{day}日周{weekday}"),
            Self::ZhTw => return format!("{month}月{day}日週{weekday}"),
            Self::Ko => return format!("{month}월 {day}일 ({weekday})"),
            Self::Vi => return format!("{weekday}, {day} thg {month}"),
            Self::Cs => return format!("{weekday} {day}. {month}."),
            Self::Bg => return format!("{weekday}, {day}.{month:02}"),
            Self::Hr => return format!("{weekday}, {day}. {month}."),
            _ => {}
        }
        let month = self.short_month(now.month());
        match self {
            Self::En => format!("{weekday}, {month} {day}"),
            Self::De => format!("{weekday}, {day}. {month}"),
            Self::Pt => format!("{weekday}, {day} de {month}"),
            Self::Fr if day == 1 => format!("{weekday} 1er {month}"),
            Self::El | Self::Fr | Self::It | Self::Nl | Self::Sv => {
                format!("{weekday} {day} {month}")
            }
            Self::Hu => format!("{month} {day}., {weekday}"),
            Self::Tr => format!("{day} {month} {weekday}"),
            Self::He => format!("{weekday}, {day} ב{month}"),
            _ => format!("{weekday}, {day} {month}"),
        }
    }

    pub fn short_month(self, month: time::Month) -> &'static str {
        let names = match self {
            Self::En => [
                "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
            ],
            Self::De => [
                "Jan.", "Feb.", "März", "Apr.", "Mai", "Juni", "Juli", "Aug.", "Sept.", "Okt.",
                "Nov.", "Dez.",
            ],
            Self::Zh | Self::ZhTw => [
                "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月",
                "12月",
            ],
            Self::Ko => [
                "1월", "2월", "3월", "4월", "5월", "6월", "7월", "8월", "9월", "10월", "11월",
                "12월",
            ],
            Self::Es => [
                "ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sept", "oct", "nov", "dic",
            ],
            Self::Pt => [
                "jan.", "fev.", "mar.", "abr.", "mai.", "jun.", "jul.", "ago.", "set.", "out.",
                "nov.", "dez.",
            ],
            Self::It => [
                "gen", "feb", "mar", "apr", "mag", "giu", "lug", "ago", "set", "ott", "nov", "dic",
            ],
            Self::Ru => [
                "янв.",
                "февр.",
                "мар.",
                "апр.",
                "мая",
                "июн.",
                "июл.",
                "авг.",
                "сент.",
                "окт.",
                "нояб.",
                "дек.",
            ],
            Self::Pl => [
                "sty", "lut", "mar", "kwi", "maj", "cze", "lip", "sie", "wrz", "paź", "lis", "gru",
            ],
            Self::Fr => [
                "janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.",
                "nov.", "déc.",
            ],
            Self::Vi => [
                "Th1", "Th2", "Th3", "Th4", "Th5", "Th6", "Th7", "Th8", "Th9", "Th10", "Th11",
                "Th12",
            ],
            Self::Nl => [
                "jan", "feb", "mrt", "apr", "mei", "jun", "jul", "aug", "sep", "okt", "nov", "dec",
            ],
            Self::Sv => [
                "jan.", "feb.", "mars", "apr.", "maj", "juni", "juli", "aug.", "sep.", "okt.",
                "nov.", "dec.",
            ],
            Self::Tr => [
                "Oca", "Şub", "Mar", "Nis", "May", "Haz", "Tem", "Ağu", "Eyl", "Eki", "Kas", "Ara",
            ],
            Self::Cs | Self::Bg | Self::Hr => [
                "01", "02", "03", "04", "05", "06", "07", "08", "09", "10", "11", "12",
            ],
            Self::Ca => [
                "de gen.", "de febr.", "de març", "d’abr.", "de maig", "de juny", "de jul.",
                "d’ag.", "de set.", "d’oct.", "de nov.", "de des.",
            ],
            Self::Hu => [
                "jan.", "febr.", "márc.", "ápr.", "máj.", "jún.", "júl.", "aug.", "szept.", "okt.",
                "nov.", "dec.",
            ],
            Self::El => [
                "Ιαν", "Φεβ", "Μαρ", "Απρ", "Μαΐ", "Ιουν", "Ιουλ", "Αυγ", "Σεπ", "Οκτ", "Νοε",
                "Δεκ",
            ],
            Self::Uk => [
                "січ.",
                "лют.",
                "бер.",
                "квіт.",
                "трав.",
                "черв.",
                "лип.",
                "серп.",
                "вер.",
                "жовт.",
                "лист.",
                "груд.",
            ],
            Self::He => [
                "ינו׳", "פבר׳", "מרץ", "אפר׳", "מאי", "יוני", "יולי", "אוג׳", "ספט׳", "אוק׳",
                "נוב׳", "דצמ׳",
            ],
        };
        names[month as usize - 1]
    }
    pub fn clock(self, now: OffsetDateTime, hour24: bool, seconds: bool) -> String {
        let base = self.clock_base(now, hour24);
        if !seconds {
            return base;
        }
        let tail = format!(":{:02}", now.second());
        match base.find(' ') {
            // Turkish and Korean put the period before the time.
            Some(space) if !matches!(self, Self::Tr | Self::Ko) => {
                format!("{}{tail}{}", &base[..space], &base[space..])
            }
            _ => format!("{base}{tail}"),
        }
    }
    fn clock_base(self, now: OffsetDateTime, hour24: bool) -> String {
        if hour24 {
            return if matches!(self, Self::En | Self::Tr) {
                format!("{:02}:{:02}", now.hour(), now.minute())
            } else {
                format!("{}:{:02}", now.hour(), now.minute())
            };
        }
        let hour = match now.hour() % 12 {
            0 => 12,
            value => value,
        };
        if self == Self::Tr {
            let period = if now.hour() >= 12 { "ÖS" } else { "ÖÖ" };
            format!("{period} {hour}:{:02}", now.minute())
        } else if self == Self::Ko {
            let period = if now.hour() >= 12 { "오후" } else { "오전" };
            format!("{period} {hour}:{:02}", now.minute())
        } else if matches!(self, Self::Zh | Self::ZhTw) {
            format!(
                "{}{hour}:{:02}",
                if now.hour() >= 12 { "下午" } else { "上午" },
                now.minute()
            )
        } else {
            let period = match (self, now.hour() >= 12) {
                (Self::Ca, false) => "a. m.",
                (Self::Ca, true) => "p. m.",
                (Self::Hu, false) => "de.",
                (Self::Hu, true) => "du.",
                (Self::El, false) => "π.μ.",
                (Self::El, true) => "μ.μ.",
                (Self::Bg, false) => "пр.об.",
                (Self::Bg, true) => "сл.об.",
                (Self::Uk, false) => "дп",
                (Self::Uk, true) => "пп",
                (Self::He, false) => "לפנה״צ",
                (Self::He, true) => "אחה״צ",
                (_, false) => "AM",
                (_, true) => "PM",
            };
            format!("{hour}:{:02} {period}", now.minute())
        }
    }
}
pub fn deserialize_language<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Language, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    // Only string preferences are language codes; tolerate old or malformed values.
    Ok(match value {
        serde_json::Value::String(_) => Language::deserialize(value).unwrap_or_default(),
        _ => Language::default(),
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn traditional_chinese_follows_simplified_and_preserves_locale_preferences() {
        use super::Language;
        assert_eq!(Language::ALL[Language::Zh.index() + 1], Language::ZhTw);
        assert_eq!(Language::ZhTw.name(), "繁體中文");
        assert_eq!(Language::ZhTw.code(), "zh-tw");
        assert_eq!(Language::ZhTw.geocoding_code(), "zh");
        for code in ["zh-tw", "zh-TW", "zh-Hant"] {
            let preferences: crate::model::Preferences =
                serde_json::from_value(serde_json::json!({"language": code})).unwrap();
            assert_eq!(preferences.language, Language::ZhTw);
            assert_eq!(
                serde_json::to_value(&preferences).unwrap()["language"],
                "zh-tw"
            );
        }
        let now = time::OffsetDateTime::parse(
            "2026-10-21T20:41:00Z",
            &time::format_description::well_known::Rfc3339,
        )
        .unwrap();
        assert_eq!(Language::ZhTw.date(now), "10月21日星期三");
        assert_eq!(Language::ZhTw.clock(now, false, false), "下午8:41");
        assert_eq!(Language::ZhTw.clock(now, false, true), "下午8:41:00");
        assert_eq!(Language::ZhTw.greeting(20, "小明"), "小明，晚安。");
    }

    #[test]
    fn bundled_cjk_font_covers_every_traditional_chinese_message() {
        let bytes = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/assets/fonts/noto-sans-sc.ttf"
        ))
        .unwrap();
        let font = crate::font::Font::from_bytes(bytes).unwrap();
        let extra = "繁體中文一二三四五六日月星期上午下午";
        for character in super::messages()
            .values()
            .flat_map(|entry| entry["zh-tw"].chars())
            .chain(extra.chars())
        {
            if ('\u{3000}'..='\u{9fff}').contains(&character) {
                assert_ne!(
                    font.lookup_glyph_index(character),
                    0,
                    "Missing Traditional Chinese glyph {character}"
                );
            }
        }
    }

    #[test]
    fn homebrew_description_lists_every_supported_language() {
        let description = include_str!("../assets/homebrew-description.html")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        for language in super::Language::ALL {
            let name = match language {
                super::Language::En => "English",
                super::Language::De => "German",
                super::Language::Zh | super::Language::ZhTw => "Simplified / Traditional Chinese",
                super::Language::Es => "Spanish",
                super::Language::Pt => "Portuguese (Brazil)",
                super::Language::It => "Italian",
                super::Language::Ru => "Russian",
                super::Language::Pl => "Polish",
                super::Language::Fr => "French",
                super::Language::Vi => "Vietnamese",
                super::Language::Nl => "Dutch",
                super::Language::Sv => "Swedish",
                super::Language::Tr => "Turkish",
                super::Language::Cs => "Czech",
                super::Language::Ca => "Catalan",
                super::Language::Hu => "Hungarian",
                super::Language::El => "Greek",
                super::Language::Bg => "Bulgarian",
                super::Language::Uk => "Ukrainian",
                super::Language::He => "Hebrew",
                super::Language::Ko => "Korean",
                super::Language::Hr => "Croatian",
            };
            assert!(
                description.contains(name),
                "Homebrew description is missing {name}"
            );
        }
    }
    use super::*;
    #[test]
    fn every_message_has_all_languages_and_no_empty_values() {
        for (key, entry) in messages() {
            for language in Language::ALL {
                assert!(
                    !entry
                        .get(language.code())
                        .unwrap_or_else(|| panic!("Missing {key} / {}", language.code()))
                        .is_empty()
                );
            }
        }
    }
    #[test]
    fn every_translation_preserves_the_english_message_placeholders() {
        fn placeholders(message: &str) -> std::collections::BTreeSet<&str> {
            message
                .split('{')
                .skip(1)
                .map(|part| {
                    part.split_once('}')
                        .expect("Unclosed message placeholder")
                        .0
                })
                .collect()
        }

        for (key, entry) in messages() {
            let expected = placeholders(&entry["en"]);
            for language in Language::ALL {
                assert_eq!(
                    placeholders(&entry[language.code()]),
                    expected,
                    "Mismatched placeholders in {key} / {}",
                    language.code()
                );
            }
        }
    }
    #[test]
    fn localization_keeps_user_provided_names_intact() {
        assert_eq!(
            Language::De.format("favoriteAdded", &[("app", "Netflix")]),
            "Netflix zu Favoriten hinzugefügt."
        );
        assert_eq!(
            Language::Es.format("favoriteAdded", &[("app", "Netflix")]),
            "Netflix añadida a favoritos."
        );
        assert_eq!(
            Language::Pt.format("favoriteAdded", &[("app", "Netflix")]),
            "Netflix adicionado aos favoritos."
        );
        assert_eq!(
            Language::Zh.format("hidden", &[("count", "3")]),
            "已隐藏（3）"
        );
        assert_eq!(
            Language::Ru.format("favoriteAdded", &[("app", "Netflix")]),
            "Netflix: добавлено в избранное."
        );
        assert_eq!(
            Language::Pl.format("favoriteAdded", &[("app", "Netflix")]),
            "Dodano Netflix do ulubionych."
        );
        assert_eq!(
            Language::Fr.format("favoriteAdded", &[("app", "Netflix")]),
            "Netflix fait maintenant partie de vos favoris."
        );
        assert_eq!(Language::Fr.greeting(2, "Ana"), "Bon retour, Ana.");
        assert_eq!(
            Language::Vi.format("favoriteAdded", &[("app", "Netflix")]),
            "Đã thêm Netflix vào mục ưa thích."
        );
        assert_eq!(Language::Vi.greeting(2, "Ana"), "Chào mừng Ana trở lại.");
        assert_eq!(
            Language::Nl.format("favoriteAdded", &[("app", "Netflix")]),
            "Netflix toegevoegd aan favorieten."
        );
        assert_eq!(Language::Nl.greeting(2, "Ana"), "Welkom terug, Ana.");
        assert_eq!(Language::Nl.t("apps"), "Apps");
        assert_eq!(
            Language::Sv.format("favoriteAdded", &[("app", "Netflix")]),
            "Netflix har lagts till bland favoriterna."
        );
        assert_eq!(Language::Sv.greeting(2, "Ana"), "Välkommen tillbaka, Ana.");
        assert_eq!(Language::Sv.t("apps"), "Appar");
        assert_eq!(
            Language::Cs.format("favoriteAdded", &[("app", "Netflix")]),
            "Přidáno do oblíbených: Netflix."
        );
        assert_eq!(Language::Cs.greeting(2, "Ana"), "Vítejte zpět, Ana.");
        assert_eq!(Language::Cs.t("apps"), "Aplikace");
        assert_eq!(
            Language::Bg.format("favoriteAdded", &[("app", "Netflix")]),
            "Netflix вече е в любими."
        );
        assert_eq!(Language::Bg.greeting(2, "Ана"), "Добре дошли отново, Ана.");
        assert_eq!(Language::Bg.t("apps"), "Приложения");
        assert_eq!(Language::De.t("apps"), "Apps");
        assert_eq!(
            Language::He.format("favoriteAdded", &[("app", "Netflix")]),
            "Netflix נוסף למועדפים."
        );
        assert_eq!(Language::He.greeting(2, "Ana"), "טוב שחזרת, Ana.");
        assert_eq!(Language::He.greeting(9, ""), "בוקר טוב.");
        assert_eq!(Language::He.t("apps"), "אפליקציות");
        assert_eq!(
            Language::Ko.format("favoriteAdded", &[("app", "Netflix")]),
            "Netflix 앱을 즐겨찾기에 추가했습니다."
        );
        assert_eq!(Language::Ko.greeting(2, "Ana"), "Ana님, 다시 오셨군요.");
        assert_eq!(Language::Ko.greeting(9, ""), "좋은 아침입니다.");
        assert_eq!(Language::Ko.t("apps"), "앱");
        assert_eq!(
            Language::Hr.format("favoriteAdded", &[("app", "Netflix")]),
            "Netflix je dodana u favorite."
        );
        assert_eq!(Language::Hr.greeting(2, "Ana"), "Dobro došli natrag, Ana.");
        assert_eq!(Language::Hr.t("apps"), "Aplikacije");
        assert_eq!(Language::En.greeting(15, ""), "Good afternoon.");
        assert_eq!(Language::En.greeting(15, "  Ana "), "Good afternoon, Ana.");
        assert_eq!(
            Language::Es.greeting(2, "Ana"),
            "Qué bueno verte de nuevo, Ana."
        );
        assert_eq!(Language::Zh.greeting(20, "小明"), "小明，晚上好。");
    }

    #[test]
    fn overnight_welcome_changes_to_good_morning_at_five() {
        assert_eq!(Language::En.greeting(0, ""), "Welcome back.");
        assert_eq!(Language::En.greeting(4, "Ana"), "Welcome back, Ana.");
        assert_eq!(Language::En.greeting(5, "Ana"), "Good morning, Ana.");
        for language in Language::ALL {
            assert_eq!(language.greeting(0, ""), language.greeting(4, ""));
            assert_ne!(language.greeting(4, ""), language.greeting(5, ""));
            assert!(language.greeting(2, "Ana").contains("Ana"));
            for name in ["", "Ana"] {
                assert!(!language.greeting(2, name).ends_with(['?', '？']));
            }
        }
    }
    #[test]
    fn clock_and_date_follow_the_selected_locale() {
        let now = OffsetDateTime::parse(
            "2026-10-21T20:41:00+02:00",
            &time::format_description::well_known::Rfc3339,
        )
        .unwrap();
        assert_eq!(Language::De.date(now), "MITTWOCH, 21. OKTOBER");
        assert_eq!(Language::Es.date(now), "MIÉRCOLES, 21 DE OCTUBRE");
        assert_eq!(Language::Pt.date(now), "QUARTA-FEIRA, 21 DE OUTUBRO");
        assert_eq!(Language::Zh.date(now), "10月21日星期三");
        assert_eq!(Language::Ru.date(now), "СРЕДА, 21 ОКТЯБРЯ");
        assert_eq!(Language::Ru.clock(now, true, false), "20:41");
        assert_eq!(Language::Pl.date(now), "ŚRODA, 21 PAŹDZIERNIKA");
        assert_eq!(Language::Pl.clock(now, true, false), "20:41");
        assert_eq!(Language::Fr.date(now), "MERCREDI 21 OCTOBRE");
        assert_eq!(Language::Fr.clock(now, true, false), "20:41");
        assert_eq!(Language::Vi.date(now), "THỨ TƯ, 21 THÁNG 10");
        assert_eq!(Language::Vi.clock(now, true, false), "20:41");
        assert_eq!(Language::Nl.date(now), "WOENSDAG 21 OKTOBER");
        assert_eq!(Language::Nl.clock(now, true, false), "20:41");
        assert_eq!(Language::Sv.date(now), "ONSDAG 21 OKTOBER");
        assert_eq!(Language::Sv.clock(now, true, false), "20:41");
        assert_eq!(Language::Cs.date(now), "STŘEDA 21. ŘÍJNA");
        assert_eq!(Language::Cs.clock(now, true, false), "20:41");
        assert_eq!(Language::Bg.date(now), "СРЯДА, 21 ОКТОМВРИ");
        assert_eq!(Language::Bg.clock(now, true, false), "20:41");
        assert_eq!(Language::Bg.clock(now, false, true), "8:41:00 сл.об.");
        assert_eq!(Language::Uk.date(now), "СЕРЕДА, 21 ЖОВТНЯ");
        assert_eq!(Language::Uk.clock(now, true, false), "20:41");
        assert_eq!(Language::Uk.clock(now, false, true), "8:41:00 пп");
        assert_eq!(
            Language::Uk.clock(now.replace_hour(8).unwrap(), false, false),
            "8:41 дп"
        );
        assert_eq!(Language::Zh.clock(now, false, false), "下午8:41");
        assert_eq!(Language::Zh.clock(now, false, true), "下午8:41:00");
        assert_eq!(Language::En.clock(now, true, false), "20:41");
        assert_eq!(Language::En.clock(now, true, true), "20:41:00");
        assert_eq!(Language::En.clock(now, false, true), "8:41:00 PM");
        assert_eq!(Language::Hu.date(now), "2026. OKTÓBER 21., SZERDA");
        assert_eq!(Language::Hu.clock(now, true, false), "20:41");
        assert_eq!(Language::Hu.clock(now, false, true), "8:41:00 du.");
        assert_eq!(Language::He.date(now), "יום רביעי, 21 באוקטובר");
        assert_eq!(Language::He.clock(now, true, false), "20:41");
        assert_eq!(Language::He.clock(now, false, true), "8:41:00 אחה״צ");
        assert_eq!(Language::Ko.date(now), "10월 21일 수요일");
        assert_eq!(Language::Ko.clock(now, true, false), "20:41");
        assert_eq!(Language::Ko.clock(now, false, false), "오후 8:41");
        assert_eq!(Language::Ko.clock(now, false, true), "오후 8:41:00");
        assert_eq!(Language::Hr.date(now), "SRIJEDA, 21. LISTOPADA");
        assert_eq!(Language::Hr.clock(now, true, false), "20:41");
    }
    #[test]
    fn short_dates_follow_local_order_and_use_the_supplied_offset() {
        let now = OffsetDateTime::parse(
            "2026-10-22T00:05:00+02:00",
            &time::format_description::well_known::Rfc3339,
        )
        .unwrap();
        for language in Language::ALL {
            let expected = match language {
                Language::En => "Thu, Oct 22",
                Language::De => "Do., 22. Okt.",
                Language::Zh => "10月22日周四",
                Language::ZhTw => "10月22日週四",
                Language::Es => "jue, 22 oct",
                Language::Pt => "qui., 22 de out.",
                Language::It => "gio 22 ott",
                Language::Ru => "чт, 22 окт.",
                Language::Pl => "czw., 22 paź",
                Language::Fr => "jeu. 22 oct.",
                Language::Vi => "Thứ 5, 22 thg 10",
                Language::Nl => "do 22 okt",
                Language::Sv => "tors 22 okt.",
                Language::Tr => "22 Eki Per",
                Language::Cs => "čt 22. 10.",
                Language::Ca => "dj., 22 d’oct.",
                Language::Hu => "okt. 22., Cs",
                Language::El => "Πέμ 22 Οκτ",
                Language::Bg => "чт, 22.10",
                Language::Uk => "чт, 22 жовт.",
                Language::He => "יום ה׳, 22 באוק׳",
                Language::Ko => "10월 22일 (목)",
                Language::Hr => "čet, 22. 10.",
            };
            assert_eq!(language.short_date(now), expected, "{language:?}");
        }
    }

    #[test]
    fn short_dates_handle_weekends_and_month_boundaries() {
        let first = OffsetDateTime::parse(
            "2026-08-01T12:00:00Z",
            &time::format_description::well_known::Rfc3339,
        )
        .unwrap();
        assert_eq!(Language::Fr.short_date(first), "sam. 1er août");
        assert_eq!(Language::He.short_date(first), "שבת, 1 באוג׳");
        assert_eq!(Language::Bg.short_date(first), "сб, 1.08");
        let sunday = first + time::Duration::DAY;
        assert_eq!(Language::Vi.short_date(sunday), "CN, 2 thg 8");
        assert_eq!(Language::Ru.short_date(sunday), "вс, 2 авг.");
        assert_eq!(Language::Uk.short_date(sunday), "нд, 2 серп.");
    }

    #[test]
    fn portuguese_dates_include_accented_names_and_handle_leap_days() {
        for (date, expected) in [
            ("2024-02-29T00:05:00-03:00", "QUINTA-FEIRA, 29 DE FEVEREIRO"),
            ("2026-03-03T12:00:00-03:00", "TERÇA-FEIRA, 3 DE MARÇO"),
            ("2026-10-24T20:41:00-03:00", "SÁBADO, 24 DE OUTUBRO"),
        ] {
            let now = OffsetDateTime::parse(date, &time::format_description::well_known::Rfc3339)
                .unwrap();
            assert_eq!(Language::Pt.date(now), expected);
        }
    }
    #[test]
    fn french_dates_use_the_ordinal_first_day_and_accented_months() {
        for (date, expected) in [
            ("2026-08-01T09:00:00+02:00", "SAMEDI 1ER AOÛT"),
            ("2026-02-14T12:00:00+01:00", "SAMEDI 14 FÉVRIER"),
            ("2026-12-25T20:41:00+01:00", "VENDREDI 25 DÉCEMBRE"),
        ] {
            let now = OffsetDateTime::parse(date, &time::format_description::well_known::Rfc3339)
                .unwrap();
            assert_eq!(Language::Fr.date(now), expected);
        }
    }

    #[test]
    fn vietnamese_dates_cover_leap_days_and_weekend_names() {
        for (date, expected) in [
            ("2024-02-29T00:05:00+07:00", "THỨ NĂM, 29 THÁNG 2"),
            ("2026-10-24T12:00:00+07:00", "THỨ BẢY, 24 THÁNG 10"),
            ("2026-11-01T20:41:00+07:00", "CHỦ NHẬT, 1 THÁNG 11"),
        ] {
            let now = OffsetDateTime::parse(date, &time::format_description::well_known::Rfc3339)
                .unwrap();
            assert_eq!(Language::Vi.date(now), expected);
        }
    }

    #[test]
    fn dutch_dates_cover_leap_days_and_month_boundaries() {
        for (date, expected) in [
            ("2024-02-29T00:05:00+01:00", "DONDERDAG 29 FEBRUARI"),
            ("2026-05-01T12:00:00+02:00", "VRIJDAG 1 MEI"),
            ("2026-12-27T20:41:00+01:00", "ZONDAG 27 DECEMBER"),
        ] {
            let now = OffsetDateTime::parse(date, &time::format_description::well_known::Rfc3339)
                .unwrap();
            assert_eq!(Language::Nl.date(now), expected);
        }
    }

    #[test]
    fn czech_dates_use_genitive_months_and_accented_names() {
        for (date, expected) in [
            ("2024-02-29T00:05:00+01:00", "ČTVRTEK 29. ÚNORA"),
            ("2026-05-01T12:00:00+02:00", "PÁTEK 1. KVĚTNA"),
            ("2026-09-29T09:00:00+02:00", "ÚTERÝ 29. ZÁŘÍ"),
            ("2026-12-27T20:41:00+01:00", "NEDĚLE 27. PROSINCE"),
        ] {
            let now = OffsetDateTime::parse(date, &time::format_description::well_known::Rfc3339)
                .unwrap();
            assert_eq!(Language::Cs.date(now), expected);
        }
    }

    #[test]
    fn catalan_dates_and_clock_use_local_conventions() {
        for (date, expected) in [
            ("2026-03-03T09:05:04+01:00", "DIMARTS, 3 DE MARÇ"),
            ("2026-04-01T09:05:04+02:00", "DIMECRES, 1 D’ABRIL"),
            ("2026-08-01T09:05:04+02:00", "DISSABTE, 1 D’AGOST"),
            ("2026-10-21T20:41:00+02:00", "DIMECRES, 21 D’OCTUBRE"),
        ] {
            let now = OffsetDateTime::parse(date, &time::format_description::well_known::Rfc3339)
                .unwrap();
            assert_eq!(Language::Ca.date(now), expected);
        }
        let now = OffsetDateTime::parse(
            "2026-10-21T20:41:00+02:00",
            &time::format_description::well_known::Rfc3339,
        )
        .unwrap();
        assert_eq!(Language::Ca.clock(now, true, false), "20:41");
        assert_eq!(Language::Ca.clock(now, false, true), "8:41:00 p. m.");
    }

    #[test]
    fn greek_dates_use_genitive_months_and_local_abbreviations() {
        for (day, long, short) in [
            ("2026-01-21", "ΤΕΤΑΡΤΗ 21 ΙΑΝΟΥΑΡΙΟΥ", "Τετ 21 Ιαν"),
            ("2024-02-29", "ΠΕΜΠΤΗ 29 ΦΕΒΡΟΥΑΡΙΟΥ", "Πέμ 29 Φεβ"),
            ("2026-03-21", "ΣΑΒΒΑΤΟ 21 ΜΑΡΤΙΟΥ", "Σάβ 21 Μαρ"),
            ("2026-04-21", "ΤΡΙΤΗ 21 ΑΠΡΙΛΙΟΥ", "Τρί 21 Απρ"),
            ("2026-05-21", "ΠΕΜΠΤΗ 21 ΜΑΪΟΥ", "Πέμ 21 Μαΐ"),
            ("2026-06-21", "ΚΥΡΙΑΚΗ 21 ΙΟΥΝΙΟΥ", "Κυρ 21 Ιουν"),
            ("2026-07-21", "ΤΡΙΤΗ 21 ΙΟΥΛΙΟΥ", "Τρί 21 Ιουλ"),
            ("2026-08-21", "ΠΑΡΑΣΚΕΥΗ 21 ΑΥΓΟΥΣΤΟΥ", "Παρ 21 Αυγ"),
            ("2026-09-21", "ΔΕΥΤΕΡΑ 21 ΣΕΠΤΕΜΒΡΙΟΥ", "Δευ 21 Σεπ"),
            ("2026-10-21", "ΤΕΤΑΡΤΗ 21 ΟΚΤΩΒΡΙΟΥ", "Τετ 21 Οκτ"),
            ("2026-11-21", "ΣΑΒΒΑΤΟ 21 ΝΟΕΜΒΡΙΟΥ", "Σάβ 21 Νοε"),
            ("2026-12-21", "ΔΕΥΤΕΡΑ 21 ΔΕΚΕΜΒΡΙΟΥ", "Δευ 21 Δεκ"),
        ] {
            let now = OffsetDateTime::parse(
                &format!("{day}T08:05:04+02:00"),
                &time::format_description::well_known::Rfc3339,
            )
            .unwrap();
            assert_eq!(Language::El.date(now), long);
            assert_eq!(Language::El.short_date(now), short);
        }
    }

    #[test]
    fn greek_capitals_keep_dialytika_without_tonos() {
        let el = Language::El;
        assert_eq!(el.uppercase("Τετάρτη Μαΐου"), "ΤΕΤΑΡΤΗ ΜΑΪΟΥ");
        assert_eq!(el.uppercase("άέήίόύώ ΆΈΉΊΌΎΏ"), "ΑΕΗΙΟΥΩ ΑΕΗΙΟΥΩ");
        assert_eq!(el.uppercase("ϊϋΐΰ ςσ"), "ΪΫΪΫ ΣΣ");
        assert_eq!(el.uppercase("ε\u{301} ι\u{308}\u{301}"), "Ε Ι\u{308}");
    }

    #[test]
    fn greek_clock_and_saved_language_use_the_greek_locale() {
        let preferences: crate::model::Preferences =
            serde_json::from_value(serde_json::json!({"language": "el"})).unwrap();
        let el = preferences.language;
        assert_eq!(el, Language::El);
        assert_eq!(el.name(), "Ελληνικά");
        assert_eq!(el.geocoding_code(), "el");
        assert_eq!(
            serde_json::to_value(&preferences).unwrap()["language"],
            "el"
        );
        let midnight = OffsetDateTime::UNIX_EPOCH
            .replace_minute(5)
            .unwrap()
            .replace_second(4)
            .unwrap();
        assert_eq!(el.clock(midnight, false, false), "12:05 π.μ.");
        assert_eq!(el.clock(midnight, false, true), "12:05:04 π.μ.");
        assert_eq!(
            el.clock(midnight.replace_hour(12).unwrap(), false, true),
            "12:05:04 μ.μ."
        );
        let evening = midnight.replace_hour(20).unwrap();
        assert_eq!(el.clock(evening, false, false), "8:05 μ.μ.");
        assert_eq!(el.clock(evening, true, true), "20:05:04");
        assert_eq!(el.clock(evening, true, false), "20:05");
    }

    #[test]
    fn inter_covers_greek_messages_dates_and_clock() {
        // Unit tests run before pnpm assets in CI. Decode the actual web font,
        // which also supplies every native Inter weight.
        let dir = std::env::temp_dir().join(format!("luma-inter-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("inter.woff2");
        std::fs::copy(
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/assets/fonts/inter-latin.woff2"
            ),
            &source,
        )
        .unwrap();
        let status = std::process::Command::new("woff2_decompress")
            .arg(source)
            .status();
        let decoded = std::fs::read(dir.join("inter.ttf"));
        std::fs::remove_dir_all(dir).unwrap();
        assert!(status.expect("woff2_decompress is required").success());
        let inter = crate::font::Font::from_bytes(decoded.unwrap()).unwrap();
        let fallback = crate::font::Font::from_bytes(
            std::fs::read(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/assets/fonts/noto-sans-sc.ttf"
            ))
            .unwrap(),
        )
        .unwrap();
        let el = Language::El;
        let mut text: String = ('΄'..='ώ')
            .filter(|c| !matches!(c, '\u{38b}' | '\u{38d}' | '\u{3a2}'))
            .collect();
        text.push_str(el.name());
        let start = OffsetDateTime::parse(
            "2024-01-01T00:05:04+02:00",
            &time::format_description::well_known::Rfc3339,
        )
        .unwrap();
        for day in 0..366 {
            let now = start + time::Duration::days(day);
            text.push_str(&el.date(now));
            text.push_str(&el.short_date(now));
        }
        for hour in 0..24 {
            for hour24 in [false, true] {
                for seconds in [false, true] {
                    text.push_str(&el.clock(start.replace_hour(hour).unwrap(), hour24, seconds));
                }
            }
        }
        let mapper: BTreeMap<String, String> =
            serde_json::from_str(include_str!("../assets/mapper-el.json")).unwrap();
        for value in messages()
            .keys()
            .map(|key| el.t(key))
            .chain(mapper.values().map(String::as_str))
        {
            text.push_str(value);
            text.push_str(&el.uppercase(value));
        }
        for c in text.chars().filter(|c| !c.is_control()) {
            if inter.lookup_glyph_index(c) == 0 {
                // Some messages include non-Greek symbols or Chinese names.
                assert!(
                    !('\u{370}'..='\u{3ff}').contains(&c) && fallback.lookup_glyph_index(c) != 0,
                    "Missing glyph {c} (U+{:04X})",
                    c as u32
                );
            }
        }
    }

    #[test]
    fn bulgarian_dates_and_clock_use_local_conventions() {
        for (date, expected) in [
            ("2024-02-29T00:05:00+02:00", "ЧЕТВЪРТЪК, 29 ФЕВРУАРИ"),
            ("2026-03-03T09:05:04+02:00", "ВТОРНИК, 3 МАРТ"),
            ("2026-05-24T12:00:00+03:00", "НЕДЕЛЯ, 24 МАЙ"),
            ("2026-09-26T20:41:00+03:00", "СЪБОТА, 26 СЕПТЕМВРИ"),
        ] {
            let now = OffsetDateTime::parse(date, &time::format_description::well_known::Rfc3339)
                .unwrap();
            assert_eq!(Language::Bg.date(now), expected);
        }
        let morning = OffsetDateTime::parse(
            "2026-03-03T09:05:04+02:00",
            &time::format_description::well_known::Rfc3339,
        )
        .unwrap();
        assert_eq!(Language::Bg.clock(morning, true, true), "9:05:04");
        assert_eq!(Language::Bg.clock(morning, false, false), "9:05 пр.об.");
        assert_eq!(Language::Bg.clock(morning, false, true), "9:05:04 пр.об.");
        let preferences: crate::model::Preferences =
            serde_json::from_value(serde_json::json!({"language": "bg"})).unwrap();
        assert_eq!(preferences.language, Language::Bg);
        assert_eq!(
            serde_json::to_value(&preferences).unwrap()["language"],
            "bg"
        );
    }

    #[test]
    fn bundled_fallback_font_covers_every_bulgarian_message_and_date() {
        let bytes = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/assets/fonts/noto-sans-sc.ttf"
        ))
        .unwrap();
        let font = crate::font::Font::from_bytes(bytes).unwrap();
        let start = OffsetDateTime::parse(
            "2026-01-01T09:05:00+02:00",
            &time::format_description::well_known::Rfc3339,
        )
        .unwrap();
        let mut text: String = messages()
            .values()
            .map(|entry| entry["bg"].as_str())
            .collect();
        for day in 0..365 {
            text.push_str(&Language::Bg.date(start + time::Duration::days(day)));
        }
        for hour in [9, 21] {
            text.push_str(&Language::Bg.clock(start.replace_hour(hour).unwrap(), false, true));
        }
        text.push_str(Language::Bg.name());
        // Inter ships as WOFF2 and covers Cyrillic; anything it lacks falls back to
        // this font's bundled subset (code points below U+A000), which must cover it.
        for character in text.chars().filter(|character| !character.is_ascii()) {
            assert_ne!(
                font.lookup_glyph_index(character),
                0,
                "Missing Bulgarian glyph {character}"
            );
        }
    }

    #[test]
    fn turkish_preserves_dotted_and_dotless_i_and_prefixes_the_period() {
        let tr = Language::Tr;
        assert_eq!(tr.name(), "Türkçe");
        assert_eq!(tr.geocoding_code(), "tr");
        assert_eq!(tr.greeting(18, "Işıl"), "İyi akşamlar, Işıl.");
        assert_eq!(
            tr.format("favoriteAdded", &[("app", "YouTube")]),
            "YouTube favorilere eklendi."
        );
        for (date, expected) in [
            ("2024-02-29", "29 ŞUBAT PERŞEMBE"),
            ("2026-05-05", "5 MAYIS SALI"),
            ("2026-06-01", "1 HAZİRAN PAZARTESİ"),
            ("2026-10-21", "21 EKİM ÇARŞAMBA"),
        ] {
            let now = OffsetDateTime::parse(
                &format!("{date}T00:05:09+03:00"),
                &time::format_description::well_known::Rfc3339,
            )
            .unwrap();
            assert_eq!(tr.date(now), expected);
        }
        let midnight = OffsetDateTime::UNIX_EPOCH;
        assert_eq!(tr.clock(midnight, true, false), "00:00");
        assert_eq!(tr.clock(midnight, false, false), "ÖÖ 12:00");
        assert_eq!(
            tr.clock(midnight.replace_hour(12).unwrap(), false, true),
            "ÖS 12:00:00"
        );
    }

    #[test]
    fn hebrew_dates_cover_leap_days_and_the_week_starting_sunday() {
        for (date, expected) in [
            ("2024-02-29T00:05:00+02:00", "יום חמישי, 29 בפברואר"),
            ("2026-05-01T12:00:00+03:00", "יום שישי, 1 במאי"),
            ("2026-09-19T09:00:00+03:00", "יום שבת, 19 בספטמבר"),
            ("2026-12-27T20:41:00+02:00", "יום ראשון, 27 בדצמבר"),
        ] {
            let now = OffsetDateTime::parse(date, &time::format_description::well_known::Rfc3339)
                .unwrap();
            assert_eq!(Language::He.date(now), expected);
        }
        assert_eq!(Language::He.code(), "he");
        assert_eq!(Language::He.name(), "עברית");
        let preferences: crate::model::Preferences =
            serde_json::from_value(serde_json::json!({"language": "he"})).unwrap();
        assert_eq!(preferences.language, Language::He);
        assert_eq!(
            serde_json::to_value(&preferences).unwrap()["language"],
            "he"
        );
    }

    #[test]
    fn korean_dates_clock_and_preferences_use_local_conventions() {
        for (date, expected) in [
            ("2024-02-29T00:05:00+09:00", "2월 29일 목요일"),
            ("2026-05-01T12:00:00+09:00", "5월 1일 금요일"),
            ("2026-09-19T09:00:00+09:00", "9월 19일 토요일"),
            ("2026-12-27T20:41:00+09:00", "12월 27일 일요일"),
        ] {
            let now = OffsetDateTime::parse(date, &time::format_description::well_known::Rfc3339)
                .unwrap();
            assert_eq!(Language::Ko.date(now), expected);
        }
        let morning = OffsetDateTime::parse(
            "2026-03-03T09:05:04+09:00",
            &time::format_description::well_known::Rfc3339,
        )
        .unwrap();
        assert_eq!(Language::Ko.short_date(morning), "3월 3일 (화)");
        assert_eq!(Language::Ko.short_month(time::Month::January), "1월");
        assert_eq!(Language::Ko.short_month(time::Month::December), "12월");
        assert_eq!(Language::Ko.clock(morning, true, false), "9:05");
        assert_eq!(Language::Ko.clock(morning, true, true), "9:05:04");
        assert_eq!(Language::Ko.clock(morning, false, false), "오전 9:05");
        assert_eq!(Language::Ko.clock(morning, false, true), "오전 9:05:04");
        assert_eq!(Language::Ko.code(), "ko");
        assert_eq!(Language::Ko.name(), "한국어");
        assert_eq!(Language::Ko.geocoding_code(), "ko");
        assert!(!Language::Ko.is_rtl());
        let preferences: crate::model::Preferences =
            serde_json::from_value(serde_json::json!({"language": "ko"})).unwrap();
        assert_eq!(preferences.language, Language::Ko);
        assert_eq!(
            serde_json::to_value(&preferences).unwrap()["language"],
            "ko"
        );
    }

    #[test]
    fn bundled_kr_font_covers_every_korean_message_and_date() {
        let bytes = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/assets/fonts/noto-sans-kr.ttf"
        ))
        .unwrap();
        let font = crate::font::Font::from_bytes(bytes).unwrap();
        let start = OffsetDateTime::parse(
            "2026-01-01T09:05:00+09:00",
            &time::format_description::well_known::Rfc3339,
        )
        .unwrap();
        let mut text: String = messages()
            .values()
            .map(|entry| entry["ko"].as_str())
            .collect();
        for day in 0..365 {
            let dt = start + time::Duration::days(day);
            text.push_str(&Language::Ko.date(dt));
            text.push_str(&Language::Ko.short_date(dt));
        }
        for hour in [9, 21] {
            text.push_str(&Language::Ko.clock(start.replace_hour(hour).unwrap(), false, true));
        }
        text.push_str(Language::Ko.name());
        for character in text.chars() {
            if matches!(
                character,
                '\u{1100}'..='\u{11FF}'
                    | '\u{3130}'..='\u{318F}'
                    | '\u{A960}'..='\u{A97F}'
                    | '\u{AC00}'..='\u{D7A3}'
                    | '\u{D7B0}'..='\u{D7FF}'
            ) {
                assert_ne!(
                    font.lookup_glyph_index(character),
                    0,
                    "Missing Korean glyph {character}"
                );
            }
        }
    }
}
