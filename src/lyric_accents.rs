use crate::lyrics::Accent;
use std::{collections::HashMap, sync::LazyLock};

const WORDS: &[(Accent, &str, &str)] = &[
    (
        Accent::Bell,
        "bell bells doorbell ring ringing rang chime chimes alarm",
        "زنگ زنگوله زنگ‌خور زنگ‌دار",
    ),
    (
        Accent::Love,
        "love lover beloved heart sweetheart adore romance darling affection",
        "عشق عاشق عاشقی معشوق قلب دل دوستت دوستدار دلباخته دلبر جانان یار محبوب دلداده",
    ),
    (
        Accent::Kiss,
        "kiss kissed kissing kisses",
        "بوس بوسه بوسیدن ببوس می‌بوسم می‌بوسمت",
    ),
    (
        Accent::Hug,
        "hug hugged hugging embrace cuddles cuddle",
        "آغوش بغل بگیرمت بغلم آغوشم",
    ),
    (
        Accent::Night,
        "night nighttime tonight midnight moon moonlight lunar eclipse",
        "شب امشب دیشب نیمه‌شب شبانه مهتاب ماه ماهتاب قمر خسوف",
    ),
    (
        Accent::Dream,
        "dream dreamed dreamt dreaming sleep sleeping asleep wish wishes fantasy",
        "خواب رویا رؤیا رویایی خیال خیالی آرزو کابوس خوابم خوابیدن",
    ),
    (
        Accent::Star,
        "star starlight starry constellation galaxy galaxies cosmos universe",
        "ستاره کهکشان کیهان فلک آسمون آسمان",
    ),
    (
        Accent::Fire,
        "fire fireplace flame burn burned burnt burning ash ashes smoke smoking spark ember blaze",
        "آتش آتیش حریق شعله سوختن سوختم می‌سوزم بسوز دود خاکستر جرقه شمع",
    ),
    (
        Accent::Rain,
        "rain raining rainy rainfall drizzle storm thunder lightning downpour umbrella raindrop",
        "باران بارون بارانی بارونی باریدن طوفان توفان رگبار تندر رعد صاعقه چتر",
    ),
    (
        Accent::Light,
        "light shine shines shining glitter glowing glow bright beam shimmer lamp shadow darkness dark",
        "نور روشن روشنایی درخشش درخشیدن درخشان چراغ سایه تاریکی تاریک",
    ),
    (
        Accent::Heartbreak,
        "goodbye farewell heartbreak heartache heartbroken lonely loneliness broken breakup regret miss missing",
        "خداحافظ خداحافظی بدرود دلتنگ دلتنگی جدایی تنهایی تنهات تنها فراق غصه حسرت افسوس دوری دلشکسته",
    ),
    (
        Accent::Death,
        "death dead die died dying grave ghost skull",
        "مرگ مردن مرده بمیر می‌میرم می‌میره مردنی گور قبر روح جمجمه",
    ),
    (
        Accent::Ocean,
        "sea ocean wave tide coast beach shore river waterfall lake water seafoam",
        "دریا دریایی موج امواج ساحل اقیانوس رود رودخانه آبشار دریاچه آب",
    ),
    (
        Accent::Flower,
        "flower rose blossom blooms bloom petal spring tulip lily garden jasmine violet",
        "گل رز شکوفه بهار باغ باغچه لاله نرگس یاس یاسمین بنفشه گلبرگ",
    ),
    (
        Accent::Tears,
        "tear tears teardrop cry cries crying cried weep wept sob sobbing",
        "اشک گریه گریان گریون می‌گریم اشکبار اشک‌ریزان گریستم",
    ),
    (
        Accent::Sun,
        "sun sunrise sunset sunlit sunlight sunshine dawn dusk morning daylight",
        "خورشید آفتاب افتاب سپیده طلوع غروب سحر صبح روز روشنای",
    ),
    (
        Accent::Music,
        "music song melody melodies rhythm tune piano guitar singer sing sang singing voice",
        "آهنگ ترانه موزیک موسیقی نوا ساز آواز آوازه ملودی ریتم صدا خواننده گیتار پیانو می‌خونه",
    ),
    (
        Accent::Flight,
        "bird fly flies flying flew flight wing feather dove sparrow swallow wings freedom",
        "پرنده پرواز بال کبوتر گنجشک پرستو عقاب پروازم آزادی",
    ),
    (
        Accent::Smile,
        "smile smiled smiling laugh laughed laughing laughter happy happiness joy joyful grin",
        "لبخند خنده خندیدن می‌خندم بخند خندید شادی شاد خوشحال خوشحالی لبخندت",
    ),
    (
        Accent::Pain,
        "pain hurt hurts hurting ache aches aching wound scars scar suffering",
        "درد زخم زخمی رنج عذاب سوزش آزار",
    ),
    (
        Accent::Hope,
        "hope hopeful hoping faith miracle promise promised believe believing courage",
        "امید امیدوار امیدواری ایمان معجزه قول وعده باور",
    ),
    (
        Accent::Peace,
        "peace peaceful calm silence silent quiet serene rest",
        "آرامش آروم آرومم آرام صلح سکوت ساکت",
    ),
    (
        Accent::Home,
        "home house room bedroom window door rooftop",
        "خانه خونه اتاق پنجره درگاه پشت‌بام خونه‌م",
    ),
    (
        Accent::Travel,
        "road journey travel traveling travelling trip path wander wandering train station plane airplane",
        "جاده سفر مسافر مسیر قطار ایستگاه هواپیما راه مسافرت",
    ),
    (
        Accent::Time,
        "time clock hour minute second moment forever yesterday tomorrow always eternity",
        "زمان وقت ساعت دقیقه ثانیه لحظه همیشه دیروز فردا ابد",
    ),
    (
        Accent::Winter,
        "winter snow snowing snowy snowflake frost frozen ice icy cold",
        "زمستان زمستون برف برفی یخ یخ‌زده سرما سرد",
    ),
    (
        Accent::Wind,
        "wind windy breeze gust leaf leaves autumn fall",
        "باد نسیم وزش پاییز پائیز خزان برگ",
    ),
    (
        Accent::City,
        "city cities town street avenue alley skyline boulevard neon downtown",
        "شهر خیابان خیابون کوچه بلوار شهرک",
    ),
    (
        Accent::Dance,
        "dance danced dancing dancer ballet spin twirl disco",
        "رقص رقصیدن برقص می‌رقصی رقصنده پایکوبی",
    ),
    (
        Accent::Mountain,
        "mountain hill peak valley summit desert rocks rock",
        "کوه قله دره کویر صحرا تپه صخره",
    ),
    (
        Accent::Butterfly,
        "butterfly butterflies moth caterpillar cocoon",
        "پروانه شب‌پره کرم‌ابریشم",
    ),
    (
        Accent::Coffee,
        "coffee espresso latte tea café cafe caffeine",
        "قهوه چای کافه اسپرسو",
    ),
    (
        Accent::Memory,
        "memory memories remember remembered reminder photograph picture photo nostalgia",
        "خاطره خاطرات یاد یادم یادگاری عکس تصویر نوستالژی",
    ),
    (
        Accent::Letter,
        "letter letters message messages postcard envelope poem poetry verse",
        "نامه پیام پیامک پاکت شعر غزل",
    ),
];

static KEYWORDS: LazyLock<HashMap<String, Accent>> = LazyLock::new(|| {
    let mut keywords = HashMap::new();
    for &(accent, english, persian) in WORDS {
        for word in english.split_whitespace().chain(persian.split_whitespace()) {
            keywords.entry(normalize(word)).or_insert(accent);
        }
    }
    keywords
});

pub fn trim_word(text: &str) -> &str {
    text.trim_matches(|ch: char| !ch.is_alphabetic() && !is_arabic_mark(ch))
}

fn is_arabic_mark(ch: char) -> bool {
    matches!(ch, '\u{0610}'..='\u{061a}' | '\u{064b}'..='\u{065f}' | '\u{0670}' | '\u{06d6}'..='\u{06ed}')
}

fn normalize(word: &str) -> String {
    trim_word(word)
        .chars()
        .filter(|&ch| !is_arabic_mark(ch) && !matches!(ch, '\u{0640}' | '\u{200c}' | '\u{200d}'))
        .flat_map(|ch| match ch {
            'ي' | 'ى' => 'ی'.to_lowercase(),
            'ك' => 'ک'.to_lowercase(),
            '’' => '\''.to_lowercase(),
            _ => ch.to_lowercase(),
        })
        .collect()
}

pub fn for_word(word: &str) -> Option<Accent> {
    let key = normalize(word);
    if let Some(&accent) = KEYWORDS.get(&key) {
        return Some(accent);
    }
    let suffixes: &[&str] = if key.is_ascii() {
        &["'s", "s", "es", "ed", "ing"]
    } else {
        &[
            "هایمان",
            "هایتان",
            "هایشان",
            "هایم",
            "هایت",
            "هایش",
            "هامون",
            "هاتون",
            "هاشون",
            "هام",
            "هات",
            "هاش",
            "های",
            "ها",
            "ترین",
            "تر",
            "مان",
            "تان",
            "شان",
            "مون",
            "تون",
            "شون",
            "م",
            "ت",
            "ش",
        ]
    };
    suffixes.iter().find_map(|suffix| {
        let stem = key.strip_suffix(suffix)?;
        // Avoid interpreting unrelated short Persian words as a possessive.
        if matches!(*suffix, "م" | "ت" | "ش") && stem.chars().count() < 3 {
            return None;
        }
        KEYWORDS.get(stem).copied()
    })
}

pub fn color_only(word: &str) -> Option<Accent> {
    match normalize(word).as_str() {
        "stay" | "staying" | "hold" | "بمون" | "بمان" | "بمونی" | "بمانم" => {
            Some(Accent::Love)
        }
        "return" | "returning" | "برگرد" | "برگردی" | "بازگشت" => {
            Some(Accent::Dream)
        }
        "breath" | "breathe" | "breathing" | "نفس" | "نفسهام" | "نفسهایم" => {
            Some(Accent::Ocean)
        }
        "wait" | "waiting" | "صبر" | "منتظر" | "انتظار" => Some(Accent::Hope),
        "restless" | "بیقرار" | "بیقراری" => Some(Accent::Heartbreak),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_accents_handle_case_punctuation_and_inflections() {
        assert_eq!(for_word("“BUTTERFLIES!”"), Some(Accent::Butterfly));
        assert_eq!(for_word("ocean’s"), Some(Accent::Ocean));
        assert_eq!(for_word("mountains"), Some(Accent::Mountain));
        assert_eq!(for_word("dancing"), Some(Accent::Dance));
        assert_eq!(for_word("heartland"), None);
    }

    #[test]
    fn persian_accents_handle_variants_and_suffixes() {
        assert_eq!(for_word("«برف‌ها»"), Some(Accent::Winter));
        assert_eq!(for_word("خاطره‌هام"), Some(Accent::Memory));
        assert_eq!(for_word("قَهوه"), Some(Accent::Coffee));
        assert_eq!(for_word("كوه‌هايشان"), Some(Accent::Mountain));
        assert_eq!(for_word("آرومم"), Some(Accent::Peace));
        assert_eq!(for_word("شما"), None);
    }
}
