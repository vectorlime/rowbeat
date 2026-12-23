//! Russian.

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
        Text::Untitled => "Без имени",
        Text::MenuFile => "Файл",
        Text::MenuEdit => "Правка",
        Text::MenuPlay => "Звук",
        Text::New => "Новый",
        Text::Open => "Открыть…",
        Text::Save => "Сохранить",
        Text::SaveAs => "Сохранить как…",
        Text::Export => "Экспорт…",
        Text::Quit => "Завершить",
        Text::Undo => "Отменить",
        Text::Redo => "Повторить",
        Text::Cut => "Вырезать",
        Text::Copy => "Скопировать",
        Text::Paste => "Вставить",
        Text::SelectAll => "Выделить паттерн",
        Text::InsertRow => "Вставить строку",
        Text::DeleteRow => "Удалить строку",
        Text::SemitoneUp => "На полутон выше",
        Text::SemitoneDown => "На полутон ниже",
        Text::OctaveUp => "На октаву выше",
        Text::OctaveDown => "На октаву ниже",
        Text::PlaySong => "Песня",
        Text::PlayPattern => "Паттерн",
        Text::Stop => "Стоп",
        Text::Record => "Запись",
        Text::Octave => "Октава",
        Text::Step => "Шаг",
        Text::Channels => "Каналы",
        Text::Title => "Название",
        Text::Orders => "Порядок",
        Text::AddPattern => "Новый",
        Text::RepeatPattern => "Повтор",
        Text::CopyPattern => "Копия",
        Text::Remove => "Убрать",
        Text::Compose => "Сочинить",
        Text::ComposeHint => "Опишите музыку: стиль, настроение, темп",
        Text::Composing => "Сочиняю…",
        Text::Access => "Доступ",
        Text::AddKey => "Ключ API…",
        Text::KeyHint => "Вставьте ключ API",
        Text::KeyUnknown => "Это не ключ API Claude: он начинается с sk-ant-api",
        Text::KeyLoading => "Читаю ключ из Связки ключей…",
        Text::Samples => "Сэмплы",
        Text::Kit => "Звуки",
        Text::KitTitle => "Готовые звуки",
        Text::TakeFromMod => "Из файла…",
        Text::ClearSample => "Очистить",
        Text::Take => "Взять",
        Text::Close => "Закрыть",
        Text::DonorEmpty => "В этом файле нет сэмплов",
        Text::WaveLength => "Длина волны",
        Text::DrawHint => "Волну можно править мышью",
        Text::EmptySample => "Пусто: выберите волну или готовый звук",
        Text::UnsavedTitle => "Сохранить изменения?",
        Text::UnsavedDetail => "Иначе они пропадут.",
        Text::Discard => "Не сохранять",
        Text::Cancel => "Отмена",
        Text::LatinOnly => "Только латинские буквы, цифры и знаки",
        Text::SongFull => "Больше нельзя: в песне предел мест или паттернов",
        Text::OutOfOctaves => "Ноты выйдут за октавы формата",
        Text::NotOpened => "Файл не открыт",
        Text::Understood => "Понятно",
        Text::Listening => "Громкость прослушивания",
        Text::Language => "Язык",
        Text::Theme => "Тема",
        Text::Generator => "Генератор",
        Text::Listen => "Послушать",
        Text::SoundHint => "Опишите звук: глухая бочка, яркий бас",
        Text::Invent => "Подобрать",
        Text::Inventing => "Подбираю…",
        Text::Done => "Готово",
    }
}

pub fn shape(shape: Shape) -> &'static str {
    match shape {
        Shape::Sine => "Синус",
        Shape::Triangle => "Треугольник",
        Shape::Saw => "Пила",
        Shape::Square => "Квадрат",
        Shape::Noise => "Шум",
    }
}

pub fn theme(theme: Theme) -> &'static str {
    match theme {
        Theme::Dark => "Тёмная",
        Theme::Light => "Светлая",
        Theme::Blue => "Синяя",
        Theme::Green => "Зелёная",
        Theme::Violet => "Фиолетовая",
        Theme::Rose => "Розовая",
    }
}

pub fn preset(preset: Preset) -> &'static str {
    match preset {
        Preset::Kick => "Бочка",
        Preset::Snare => "Малый",
        Preset::Hat => "Хэт",
        Preset::Tom => "Том",
        Preset::Bass => "Бас",
        Preset::Pluck => "Щипок",
        Preset::Lead => "Соло",
        Preset::Pad => "Подклад",
    }
}

pub fn setting(setting: Setting) -> &'static str {
    match setting {
        Setting::Pitch => "Высота",
        Setting::Bend => "Изгиб",
        Setting::BendTime => "Время изгиба",
        Setting::Noise => "Шум",
        Setting::Attack => "Атака",
        Setting::Decay => "Затухание",
        Setting::Hold => "Удержание",
    }
}

pub fn milliseconds(value: i32) -> SharedString {
    format!("{value} мс").into()
}

pub fn writes_into(number: &str, instrument: bool) -> String {
    if instrument {
        format!("Звук пишется в инструмент {number}")
    } else {
        format!("Звук пишется в сэмпл {number}")
    }
}

pub fn recording_failed(error: &impl std::fmt::Display) -> String {
    format!("Не удалось прочитать звук: {error}")
}

pub fn recording_cut(seconds: u32) -> String {
    format!("Запись длинная: взяты первые {seconds} с")
}

pub fn exported(name: &str) -> String {
    format!("Экспортировано: {name}")
}

pub fn field(field: Field) -> &'static str {
    match field {
        Field::Title => t(Text::Title),
        Field::Rows => "Строк",
        Field::InstrumentName => "Инструмент",
        Field::SampleName => "Сэмпл",
        Field::Volume => "Громкость",
        Field::Finetune => "Подстройка",
        Field::Panning => "Панорама",
        Field::Relative => "Полутоны",
        Field::Rate => "Частота",
        Field::LoopStart => "Начало петли",
        Field::LoopLength => "Длина петли",
    }
}

pub fn channel(number: usize) -> SharedString {
    format!("Канал {number}").into()
}

pub fn sample_size(bytes: usize) -> SharedString {
    format!("{bytes} байт").into()
}

pub fn format_error(error: FormatError) -> &'static str {
    match error {
        FormatError::UnknownTag => "Это не MOD, XM, S3M или IT либо их редкая разновидность",
        FormatError::Adlib => "В песне звуки синтезатора AdLib, они не поддержаны",
        FormatError::TooManySounds => "В песне больше 99 сэмплов или инструментов",
        FormatError::Channels => "В песне слишком много каналов",
        FormatError::Compressed => "Сэмплы сжаты, такие файлы не поддержаны",
        FormatError::Damaged => "Файл повреждён",
        FormatError::TooDense => "Не сохранить: в паттерне слишком много нот",
        FormatError::Truncated => "Файл обрезан: паттерны не целиком",
        FormatError::BadLength => "Файл повреждён: неверная длина песни",
        FormatError::UnreachablePattern => {
            "Не сохранить: есть паттерн вне порядка. Добавьте его или сократите порядок"
        }
        FormatError::Newer => "Файл из более новой версии Rowbeat: обновите программу",
    }
}

pub fn read_failed(error: &std::io::Error) -> String {
    format!("Не удалось прочитать файл: {error}")
}

pub fn write_failed(error: &std::io::Error) -> String {
    format!("Не удалось сохранить файл: {error}")
}

pub fn settings_failed(error: &std::io::Error) -> String {
    format!("Не удалось сохранить настройки: {error}")
}

pub fn dialog_failed(error: &impl std::fmt::Display) -> String {
    format!("Не открылось окно выбора файла: {error}")
}

pub fn audio_error(error: &AudioError) -> String {
    match error {
        AudioError::NoDevice => "Нет устройства для вывода звука".to_owned(),
        AudioError::Format(format) => format!("Устройство требует неподдерживаемый звук: {format}"),
        AudioError::Device(error) => format!("Ошибка звука: {error}"),
        AudioError::Stuck => "Звук не отвечает".to_owned(),
    }
}

pub fn composer_error(error: &ComposerError) -> String {
    match error {
        ComposerError::Missing => "Не найден Claude Code: установите его и войдите".to_owned(),
        ComposerError::Broken(error) => format!("Claude Code не запустился: {error}"),
        ComposerError::Refused(reason) => format!("Claude Code отказал: {reason}"),
        ComposerError::Nonsense(_) => {
            "Claude Code ответил непонятно. Попробуйте ещё раз".to_owned()
        }
    }
}

pub fn access(key: Option<&ApiKey>) -> String {
    key.map_or_else(
        || "вход Claude Code".to_owned(),
        |key| format!("ключ API …{}", key.ending()),
    )
}

pub fn key_store_failed(error: &impl std::fmt::Display) -> String {
    format!("Связка ключей недоступна: {error}")
}

pub fn no_room(reason: NoRoom) -> &'static str {
    match reason {
        NoRoom::Orders => t(Text::SongFull),
        NoRoom::Samples => "Не хватает пустых сэмплов: очистите ненужные",
    }
}

pub fn effect(effect: u8, param: u8, kind: Kind) -> Option<&'static str> {
    if kind.has_letters() {
        return letter_effect(effect, param, kind.is_it());
    }
    Some(match (effect, param >> 4) {
        (0x0, _) if param == 0 => return None,
        (0x0, _) => "0xy — арпеджио: полутоны x и y",
        (0x1, _) => "1xx — скольжение вверх",
        (0x2, _) => "2xx — скольжение вниз",
        (0x3, _) => "3xx — скольжение к ноте",
        (0x4, _) => "4xy — вибрато: скорость x, глубина y",
        (0x5, _) => "5xy — к ноте и громкость: +x или −y",
        (0x6, _) => "6xy — вибрато и громкость: +x или −y",
        (0x7, _) => "7xy — тремоло: скорость x, глубина y",
        (0x8, _) => "8xx — панорама: 00 слева, FF справа",
        (0x9, _) => "9xx — начать сэмпл с места xx00",
        (0xA, _) => "Axy — громкость: +x или −y",
        (0xB, _) => "Bxx — перейти к месту xx в порядке",
        (0xC, _) => "Cxx — громкость, до 40",
        (0xD, _) => "Dxx — следующий паттерн со строки xx",
        (0xE, 0x0) => "E0x — фильтр Amiga: не звучит",
        (0xE, 0x1) => "E1x — чуть вверх",
        (0xE, 0x2) => "E2x — чуть вниз",
        (0xE, 0x3) => "E3x — скольжение 3xx по полутонам",
        (0xE, 0x4) => "E4x — форма вибрато",
        (0xE, 0x5) => "E5x — подстройка",
        (0xE, 0x6) => "E6x — петля: E60 начало, повторить x раз",
        (0xE, 0x7) => "E7x — форма тремоло",
        (0xE, 0x8) => "E8x — панорама: 0 слева, F справа",
        (0xE, 0x9) => "E9x — повторять ноту каждые x тиков",
        (0xE, 0xA) => "EAx — громкость +x",
        (0xE, 0xB) => "EBx — громкость −x",
        (0xE, 0xC) => "ECx — оборвать ноту через x тиков",
        (0xE, 0xD) => "EDx — начать ноту через x тиков",
        (0xE, 0xE) => "EEx — задержать строку x раз",
        (0xE, _) => "EFx — обращение петли: не звучит",
        (0xF, _) => "Fxx — до 1F тиков в строке, с 20 — темп",
        (16, _) => "Gxx — общая громкость, до 40",
        (17, _) => "Hxy — общая громкость: +x или −y",
        (20, _) => "Kxx — отпустить ноту через xx тиков",
        (21, _) => "Lxx — место в огибающей",
        (25, _) => "Pxy — панорама: вправо x или влево y",
        (27, _) => "Rxy — повторять ноту каждые y тиков, x меняет громкость",
        (29, _) => "Txy — дрожание: звук x, тишина y тиков",
        (33, 0x1) => "X1x — едва вверх",
        (33, 0x2) => "X2x — едва вниз",
        _ => return None,
    })
}

fn letter_effect(effect: u8, param: u8, it: bool) -> Option<&'static str> {
    let name = char::from((b'A' - 1).saturating_add(effect));
    Some(match (name, param >> 4) {
        ('A', _) => "Axx — тиков в строке",
        ('B', _) => "Bxx — перейти к месту xx в порядке",
        ('C', _) => "Cxx — следующий паттерн со строки xx",
        ('D', _) => "Dxy — громкость: +x или −y, с F — сразу",
        ('E', _) => "Exx — скольжение вниз, EFx и EEx — чуть",
        ('F', _) => "Fxx — скольжение вверх, FFx и FEx — чуть",
        ('G', _) => "Gxx — скольжение к ноте",
        ('H', _) => "Hxy — вибрато: скорость x, глубина y",
        ('I', _) => "Ixy — дрожание: звук x, тишина y тиков",
        ('J', _) => "Jxy — арпеджио: полутоны x и y",
        ('K', _) => "Kxy — вибрато и громкость: +x или −y",
        ('L', _) => "Lxy — к ноте и громкость: +x или −y",
        ('M', _) => "Mxx — громкость канала, до 40",
        ('N', _) => "Nxy — громкость канала: +x или −y",
        ('O', _) => "Oxx — начать сэмпл с места xx00",
        ('P', _) => "Pxy — панорама: влево x или вправо y",
        ('Q', _) => "Qxy — повторять ноту каждые y тиков, x меняет громкость",
        ('R', _) => "Rxy — тремоло: скорость x, глубина y",
        ('S', 0x1) => "S1x — скольжение Gxx по полутонам",
        ('S', 0x2) => "S2x — подстройка",
        ('S', 0x3) => "S3x — форма вибрато",
        ('S', 0x4) => "S4x — форма тремоло",
        ('S', 0x5) => "S5x — форма панбрелло",
        ('S', 0x6) if it => "S6x — продлить строку на x тиков",
        ('S', 0x7) if it => "S7x — судьба прежних нот, огибающие",
        ('S', 0x8) => "S8x — панорама: 0 слева, F справа",
        ('S', 0x9) if it => "S91 — звук со всех сторон",
        ('S', 0xA) if it => "SAx — место для Oxx: ещё x0000",
        ('S', 0xB) => "SBx — петля: SB0 начало, повторить x раз",
        ('S', 0xC) => "SCx — оборвать ноту через x тиков",
        ('S', 0xD) => "SDx — начать ноту через x тиков",
        ('S', 0xE) => "SEx — задержать строку x раз",
        ('S', 0xF) if it => "SFx — выбрать макрос для Zxx",
        ('T', 0x0 | 0x1) if it => "T0x, T1x — темп медленнее, быстрее",
        ('T', _) => "Txx — темп, с 20",
        ('U', _) => "Uxy — тонкое вибрато: скорость x, глубина y",
        ('V', _) if it => "Vxx — общая громкость, до 80",
        ('V', _) => "Vxx — общая громкость, до 40",
        ('W', _) => "Wxy — общая громкость: +x или −y",
        ('X', _) if it => "Xxx — панорама: 00 слева, FF справа",
        ('X', _) => "Xxx — панорама: 00 слева, 80 справа",
        ('Y', _) => "Yxy — панбрелло: скорость x, глубина y",
        ('Z', _) if it => "Zxx — фильтр: до 7F частота, 80–8F резонанс",
        _ => return None,
    })
}

pub fn volume_command(volume: u8, kind: Kind) -> Option<&'static str> {
    if kind.has_letters() {
        return Some(match volume.checked_sub(1)? {
            0..=64 => "v — громкость, до 64",
            65..=74 => "a — громкость сразу вверх",
            75..=84 => "b — громкость сразу вниз",
            85..=94 => "c — громкость вверх",
            95..=104 => "d — громкость вниз",
            105..=114 => "e — скольжение вниз",
            115..=124 => "f — скольжение вверх",
            128..=192 => "p — панорама: 0 слева, 64 справа",
            193..=202 => "g — скольжение к ноте",
            203..=212 => "h — вибрато",
            _ => return None,
        });
    }
    Some(match volume >> 4 {
        0x1..=0x5 => "00–40 — громкость",
        0x6 => "−x — громкость вниз",
        0x7 => "+x — громкость вверх",
        0x8 => "Dx — громкость сразу −x",
        0x9 => "Ux — громкость сразу +x",
        0xA => "Sx — скорость вибрато",
        0xB => "Vx — вибрато глубиной x",
        0xC => "Px — панорама: 0 слева, F справа",
        0xD => "Lx — панорама влево",
        0xE => "Rx — панорама вправо",
        0xF => "Mx — скольжение к ноте",
        _ => return None,
    })
}
