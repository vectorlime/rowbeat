//! Kazakh.

use gpui::SharedString;

use crate::audio::AudioError;
use crate::composer::{ApiKey, ComposerError};
use crate::editor::{Field, NoRoom};
use crate::format::FormatError;
use crate::module::Kind;
use crate::synth::{Preset, Setting};
use crate::theme::Theme;
use crate::wave::Shape;

use super::Text;

pub fn t(text: Text) -> &'static str {
    match text {
        Text::App => "Rowbeat",
        Text::Untitled => "Атаусыз",
        Text::MenuFile => "Файл",
        Text::MenuEdit => "Өңдеу",
        Text::MenuPlay => "Дыбыс",
        Text::New => "Жаңа",
        Text::Open => "Ашу…",
        Text::Save => "Сақтау",
        Text::SaveAs => "Басқаша сақтау…",
        Text::Export => "Экспорт…",
        Text::Quit => "Шығу",
        Text::Undo => "Болдырмау",
        Text::Redo => "Қайталау",
        Text::Cut => "Қию",
        Text::Copy => "Көшіру",
        Text::Paste => "Қою",
        Text::SelectAll => "Паттернді белгілеу",
        Text::InsertRow => "Жол қосу",
        Text::DeleteRow => "Жолды жою",
        Text::SemitoneUp => "Жарты тон жоғары",
        Text::SemitoneDown => "Жарты тон төмен",
        Text::OctaveUp => "Октава жоғары",
        Text::OctaveDown => "Октава төмен",
        Text::PlaySong => "Ән",
        Text::PlayPattern => "Паттерн",
        Text::Stop => "Тоқтату",
        Text::Record => "Жазу",
        Text::Octave => "Октава",
        Text::Step => "Қадам",
        Text::Channels => "Арналар",
        Text::Title => "Атауы",
        Text::Orders => "Реті",
        Text::AddPattern => "Жаңа",
        Text::RepeatPattern => "Қайталау",
        Text::CopyPattern => "Көшірме",
        Text::Remove => "Алып тастау",
        Text::Compose => "Шығару",
        Text::ComposeHint => "Музыканы сипаттаңыз: стилі, көңіл күйі, қарқыны",
        Text::Composing => "Шығарып жатырмын…",
        Text::Access => "Қатынас",
        Text::AddKey => "API кілті…",
        Text::KeyHint => "API кілтін қойыңыз",
        Text::KeyUnknown => "Бұл Claude API кілті емес: ол sk-ant-api деп басталады",
        Text::KeyLoading => "Кілтті кілттер қоймасынан оқып жатырмын…",
        Text::Samples => "Сэмплдер",
        Text::Kit => "Дыбыстар",
        Text::KitTitle => "Дайын дыбыстар",
        Text::TakeFromMod => "Файлдан…",
        Text::ClearSample => "Тазалау",
        Text::Take => "Алу",
        Text::Close => "Жабу",
        Text::DonorEmpty => "Бұл файлда сэмпл жоқ",
        Text::WaveLength => "Толқын ұзындығы",
        Text::DrawHint => "Толқынды тышқанмен өзгертуге болады",
        Text::EmptySample => "Бос: толқынды не дайын дыбысты таңдаңыз",
        Text::UnsavedTitle => "Өзгерістерді сақтау керек пе?",
        Text::UnsavedDetail => "Әйтпесе олар жоғалады.",
        Text::Discard => "Сақтамау",
        Text::Cancel => "Бас тарту",
        Text::LatinOnly => "Тек латын әріптері, сандар және белгілер",
        Text::SongFull => "Бұдан артық болмайды: әндегі орын не паттерн шегіне жетті",
        Text::OutOfOctaves => "Ноталар формат октаваларынан шығып кетеді",
        Text::NotOpened => "Файл ашылмады",
        Text::Understood => "Түсінікті",
        Text::Listening => "Тыңдау қаттылығы",
        Text::Language => "Тіл",
        Text::Theme => "Тема",
        Text::Generator => "Генератор",
        Text::Listen => "Тыңдау",
        Text::SoundHint => "Дыбысты сипаттаңыз: тұйық барабан, ашық бас",
        Text::Invent => "Таңдау",
        Text::Inventing => "Таңдап жатырмын…",
        Text::Done => "Дайын",
    }
}

pub fn shape(shape: Shape) -> &'static str {
    match shape {
        Shape::Sine => "Синус",
        Shape::Triangle => "Үшбұрыш",
        Shape::Saw => "Ара",
        Shape::Square => "Шаршы",
        Shape::Noise => "Шу",
    }
}

pub fn theme(theme: Theme) -> &'static str {
    match theme {
        Theme::Dark => "Қараңғы",
        Theme::Light => "Ашық",
        Theme::Blue => "Көк",
        Theme::Green => "Жасыл",
        Theme::Violet => "Күлгін",
        Theme::Rose => "Қызғылт",
    }
}

pub fn preset(preset: Preset) -> &'static str {
    match preset {
        Preset::Kick => "Үлкен барабан",
        Preset::Snare => "Кіші барабан",
        Preset::Hat => "Хэт",
        Preset::Tom => "Том",
        Preset::Bass => "Бас",
        Preset::Pluck => "Шертпе",
        Preset::Lead => "Соло",
        Preset::Pad => "Фон",
    }
}

pub fn setting(setting: Setting) -> &'static str {
    match setting {
        Setting::Pitch => "Биіктік",
        Setting::Bend => "Иілу",
        Setting::BendTime => "Иілу уақыты",
        Setting::Noise => "Шу",
        Setting::Attack => "Шабуыл",
        Setting::Decay => "Сөну",
        Setting::Hold => "Ұстау",
    }
}

pub fn milliseconds(value: i32) -> SharedString {
    format!("{value} мс").into()
}

pub fn writes_into(number: &str, instrument: bool) -> String {
    if instrument {
        format!("Дыбыс {number} аспабына жазылады")
    } else {
        format!("Дыбыс {number} сэмплына жазылады")
    }
}

pub fn recording_failed(error: &impl std::fmt::Display) -> String {
    format!("Дыбыс оқылмады: {error}")
}

pub fn recording_cut(seconds: u32) -> String {
    format!("Жазба ұзын: алғашқы {seconds} с алынды")
}

pub fn exported(name: &str) -> String {
    format!("Экспортталды: {name}")
}

pub fn field(field: Field) -> &'static str {
    match field {
        Field::Title => t(Text::Title),
        Field::Rows => "Жолдар",
        Field::InstrumentName => "Аспап",
        Field::SampleName => "Сэмпл",
        Field::Volume => "Қаттылық",
        Field::Finetune => "Дәл баптау",
        Field::Panning => "Панорама",
        Field::Relative => "Жарты тондар",
        Field::Rate => "Жиілік",
        Field::LoopStart => "Цикл басы",
        Field::LoopLength => "Цикл ұзындығы",
    }
}

pub fn channel(number: usize) -> SharedString {
    format!("Арна {number}").into()
}

pub fn sample_size(bytes: usize) -> SharedString {
    format!("{bytes} байт").into()
}

pub fn format_error(error: FormatError) -> &'static str {
    match error {
        FormatError::UnknownTag => "Бұл MOD, XM, S3M не IT емес немесе олардың сирек түрі",
        FormatError::Adlib => "Әнде AdLib синтезаторының дыбыстары бар, оларға қолдау жоқ",
        FormatError::TooManySounds => "Әнде 99-дан көп сэмпл не аспап бар",
        FormatError::Channels => "Әнде арналар тым көп",
        FormatError::Compressed => "Сэмплдер қысылған, мұндай файлдарға қолдау жоқ",
        FormatError::Damaged => "Файл бүлінген",
        FormatError::TooDense => "Сақталмайды: паттернде ноталар тым көп",
        FormatError::Truncated => "Файл қиылған: паттерндер толық емес",
        FormatError::BadLength => "Файл бүлінген: ән ұзындығы қате",
        FormatError::UnreachablePattern => {
            "Сақталмайды: реттен тыс паттерн бар. Оны қосыңыз не ретті қысқартыңыз"
        }
        FormatError::Newer => "Файл Rowbeat-тың жаңа нұсқасында жасалған: бағдарламаны жаңартыңыз",
    }
}

pub fn read_failed(error: &std::io::Error) -> String {
    format!("Файлды оқу мүмкін болмады: {error}")
}

pub fn write_failed(error: &std::io::Error) -> String {
    format!("Файлды сақтау мүмкін болмады: {error}")
}

pub fn settings_failed(error: &std::io::Error) -> String {
    format!("Баптауларды сақтау мүмкін болмады: {error}")
}

pub fn dialog_failed(error: &impl std::fmt::Display) -> String {
    format!("Файл таңдау терезесі ашылмады: {error}")
}

pub fn audio_error(error: &AudioError) -> String {
    match error {
        AudioError::NoDevice => "Дыбыс шығаратын құрылғы жоқ".to_owned(),
        AudioError::Format(format) => {
            format!("Құрылғы қолдау жоқ дыбыс пішімін талап етеді: {format}")
        }
        AudioError::Device(error) => format!("Дыбыс қатесі: {error}"),
        AudioError::Stuck => "Дыбыс жауап бермейді".to_owned(),
    }
}

pub fn composer_error(error: &ComposerError) -> String {
    match error {
        ComposerError::Missing => "Claude Code табылмады: оны орнатып, кіріңіз".to_owned(),
        ComposerError::Broken(error) => format!("Claude Code іске қосылмады: {error}"),
        ComposerError::Refused(reason) => format!("Claude Code бас тартты: {reason}"),
        ComposerError::Nonsense(_) => {
            "Claude Code түсініксіз жауап берді. Қайталап көріңіз".to_owned()
        }
    }
}

pub fn access(key: Option<&ApiKey>) -> String {
    key.map_or_else(
        || "Claude Code кіруі".to_owned(),
        |key| format!("API кілті …{}", key.ending()),
    )
}

pub fn key_store_failed(error: &impl std::fmt::Display) -> String {
    format!("Кілттер қоймасы қолжетімсіз: {error}")
}

pub fn no_room(reason: NoRoom) -> &'static str {
    match reason {
        NoRoom::Orders => t(Text::SongFull),
        NoRoom::Samples => "Бос сэмплдер жетпейді: керексіздерін тазалаңыз",
    }
}

pub fn effect(effect: u8, param: u8, kind: Kind) -> Option<&'static str> {
    if kind.has_letters() {
        return letter_effect(effect, param, kind.is_it());
    }
    Some(match (effect, param >> 4) {
        (0x0, _) if param == 0 => return None,
        (0x0, _) => "0xy — арпеджио: x және y жарты тон",
        (0x1, _) => "1xx — жоғары сырғу",
        (0x2, _) => "2xx — төмен сырғу",
        (0x3, _) => "3xx — нотаға сырғу",
        (0x4, _) => "4xy — вибрато: жылдамдығы x, тереңдігі y",
        (0x5, _) => "5xy — нотаға және қаттылық: +x не −y",
        (0x6, _) => "6xy — вибрато және қаттылық: +x не −y",
        (0x7, _) => "7xy — тремоло: жылдамдығы x, тереңдігі y",
        (0x8, _) => "8xx — панорама: 00 сол жақ, FF оң жақ",
        (0x9, _) => "9xx — сэмплді xx00 орнынан бастау",
        (0xA, _) => "Axy — қаттылық: +x не −y",
        (0xB, _) => "Bxx — реттегі xx орнына өту",
        (0xC, _) => "Cxx — қаттылық, 40-қа дейін",
        (0xD, _) => "Dxx — келесі паттерн, xx жолынан",
        (0xE, 0x0) => "E0x — Amiga сүзгісі: дыбысталмайды",
        (0xE, 0x1) => "E1x — сәл жоғары",
        (0xE, 0x2) => "E2x — сәл төмен",
        (0xE, 0x3) => "E3x — 3xx жарты тонмен сырғиды",
        (0xE, 0x4) => "E4x — вибрато пішіні",
        (0xE, 0x5) => "E5x — дәл баптау",
        (0xE, 0x6) => "E6x — цикл: E60 басы, x рет қайталау",
        (0xE, 0x7) => "E7x — тремоло пішіні",
        (0xE, 0x8) => "E8x — панорама: 0 сол жақ, F оң жақ",
        (0xE, 0x9) => "E9x — нотаны әр x тик сайын қайталау",
        (0xE, 0xA) => "EAx — қаттылық +x",
        (0xE, 0xB) => "EBx — қаттылық −x",
        (0xE, 0xC) => "ECx — нотаны x тиктен кейін үзу",
        (0xE, 0xD) => "EDx — нотаны x тиктен кейін бастау",
        (0xE, 0xE) => "EEx — жолды x рет кідірту",
        (0xE, _) => "EFx — циклді аудару: дыбысталмайды",
        (0xF, _) => "Fxx — жолдағы тик саны 1F-ке дейін, 20-дан бастап қарқын",
        (16, _) => "Gxx — жалпы қаттылық, 40-қа дейін",
        (17, _) => "Hxy — жалпы қаттылық: +x не −y",
        (20, _) => "Kxx — нотаны xx тиктен кейін босату",
        (21, _) => "Lxx — қисықтағы орын",
        (25, _) => "Pxy — панорама: оңға x не солға y",
        (27, _) => "Rxy — нотаны әр y тик сайын қайталау, x қаттылықты өзгертеді",
        (29, _) => "Txy — діріл: дыбыс x, үнсіздік y тик",
        (33, 0x1) => "X1x — өте сәл жоғары",
        (33, 0x2) => "X2x — өте сәл төмен",
        _ => return None,
    })
}

fn letter_effect(effect: u8, param: u8, it: bool) -> Option<&'static str> {
    let name = char::from((b'A' - 1).saturating_add(effect));
    Some(match (name, param >> 4) {
        ('A', _) => "Axx — жолдағы тик саны",
        ('B', _) => "Bxx — реттегі xx орнына өту",
        ('C', _) => "Cxx — келесі паттерн, xx жолынан",
        ('D', _) => "Dxy — қаттылық: +x не −y, F-пен бірден",
        ('E', _) => "Exx — төмен сырғу, EFx және EEx — сәл",
        ('F', _) => "Fxx — жоғары сырғу, FFx және FEx — сәл",
        ('G', _) => "Gxx — нотаға сырғу",
        ('H', _) => "Hxy — вибрато: жылдамдығы x, тереңдігі y",
        ('I', _) => "Ixy — діріл: дыбыс x, үнсіздік y тик",
        ('J', _) => "Jxy — арпеджио: x және y жарты тон",
        ('K', _) => "Kxy — вибрато және қаттылық: +x не −y",
        ('L', _) => "Lxy — нотаға және қаттылық: +x не −y",
        ('M', _) => "Mxx — арна қаттылығы, 40-қа дейін",
        ('N', _) => "Nxy — арна қаттылығы: +x не −y",
        ('O', _) => "Oxx — сэмплді xx00 орнынан бастау",
        ('P', _) => "Pxy — панорама: солға x не оңға y",
        ('Q', _) => "Qxy — нотаны әр y тик сайын қайталау, x қаттылықты өзгертеді",
        ('R', _) => "Rxy — тремоло: жылдамдығы x, тереңдігі y",
        ('S', 0x1) => "S1x — Gxx жарты тонмен сырғиды",
        ('S', 0x2) => "S2x — дәл баптау",
        ('S', 0x3) => "S3x — вибрато пішіні",
        ('S', 0x4) => "S4x — тремоло пішіні",
        ('S', 0x5) => "S5x — панбрелло пішіні",
        ('S', 0x6) if it => "S6x — жолды x тикке ұзарту",
        ('S', 0x7) if it => "S7x — бұрынғы ноталардың тағдыры, қисықтар",
        ('S', 0x8) => "S8x — панорама: 0 сол жақ, F оң жақ",
        ('S', 0x9) if it => "S91 — дыбыс жан-жақтан",
        ('S', 0xA) if it => "SAx — Oxx үшін орын: тағы x0000",
        ('S', 0xB) => "SBx — цикл: SB0 басы, x рет қайталау",
        ('S', 0xC) => "SCx — нотаны x тиктен кейін үзу",
        ('S', 0xD) => "SDx — нотаны x тиктен кейін бастау",
        ('S', 0xE) => "SEx — жолды x рет кідірту",
        ('S', 0xF) if it => "SFx — Zxx үшін макросты таңдау",
        ('T', 0x0 | 0x1) if it => "T0x, T1x — қарқын баяуырақ, жылдамырақ",
        ('T', _) => "Txx — қарқын, 20-дан бастап",
        ('U', _) => "Uxy — нәзік вибрато: жылдамдығы x, тереңдігі y",
        ('V', _) if it => "Vxx — жалпы қаттылық, 80-ге дейін",
        ('V', _) => "Vxx — жалпы қаттылық, 40-қа дейін",
        ('W', _) => "Wxy — жалпы қаттылық: +x не −y",
        ('X', _) if it => "Xxx — панорама: 00 сол жақ, FF оң жақ",
        ('X', _) => "Xxx — панорама: 00 сол жақ, 80 оң жақ",
        ('Y', _) => "Yxy — панбрелло: жылдамдығы x, тереңдігі y",
        ('Z', _) if it => "Zxx — сүзгі: 7F-ке дейін жиілік, 80–8F резонанс",
        _ => return None,
    })
}

pub fn volume_command(volume: u8, kind: Kind) -> Option<&'static str> {
    if kind.has_letters() {
        return Some(match volume.checked_sub(1)? {
            0..=64 => "v — қаттылық, 64-ке дейін",
            65..=74 => "a — қаттылық бірден жоғары",
            75..=84 => "b — қаттылық бірден төмен",
            85..=94 => "c — қаттылық жоғары",
            95..=104 => "d — қаттылық төмен",
            105..=114 => "e — төмен сырғу",
            115..=124 => "f — жоғары сырғу",
            128..=192 => "p — панорама: 0 сол жақ, 64 оң жақ",
            193..=202 => "g — нотаға сырғу",
            203..=212 => "h — вибрато",
            _ => return None,
        });
    }
    Some(match volume >> 4 {
        0x1..=0x5 => "00–40 — қаттылық",
        0x6 => "−x — қаттылық төмен",
        0x7 => "+x — қаттылық жоғары",
        0x8 => "Dx — қаттылық бірден −x",
        0x9 => "Ux — қаттылық бірден +x",
        0xA => "Sx — вибрато жылдамдығы",
        0xB => "Vx — x тереңдіктегі вибрато",
        0xC => "Px — панорама: 0 сол жақ, F оң жақ",
        0xD => "Lx — панорама солға",
        0xE => "Rx — панорама оңға",
        0xF => "Mx — нотаға сырғу",
        _ => return None,
    })
}
