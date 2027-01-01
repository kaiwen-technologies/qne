//! Numbers that were said, in digits. Only where nothing else can be meant: "bir", "yedi" and "yüz"
//! are also other words, so a number of one word stays one. In doubt nothing changes.

struct Language {
    ones: &'static [&'static str],
    /// Ten to nineteen, where they have names of their own.
    teens: &'static [&'static str],
    /// Ten, twenty and so on.
    tens: &'static [&'static str],
    hundred: &'static str,
    /// Billion, million, thousand.
    scales: [&'static str; 3],
    /// Can stand after "hundred".
    and: Option<&'static str>,
    /// Whether a hundred and a thousand are said without "one", and endings belong to the word.
    turkish: bool,
    /// Between groups of three digits.
    separator: char,
}

const TURKISH: Language = Language {
    ones: &[
        "bir", "iki", "üç", "dört", "beş", "altı", "yedi", "sekiz", "dokuz",
    ],
    teens: &[],
    tens: &[
        "on", "yirmi", "otuz", "kırk", "elli", "altmış", "yetmiş", "seksen", "doksan",
    ],
    hundred: "yüz",
    scales: ["milyar", "milyon", "bin"],
    and: None,
    turkish: true,
    separator: '.',
};

const ENGLISH: Language = Language {
    ones: &[
        "one", "two", "three", "four", "five", "six", "seven", "eight", "nine",
    ],
    teens: &[
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
    ],
    tens: &[
        "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
    ],
    hundred: "hundred",
    scales: ["billion", "million", "thousand"],
    and: Some("and"),
    turkish: false,
    separator: ',',
};

/// Numbers that follow each other directly.
pub struct Run {
    /// In words.
    pub length: usize,
    /// Nothing, if they are better left as they were said.
    pub written: Option<String>,
}

/// The numbers at the start of `said`, which is in small letters.
pub fn run(said: &[String]) -> Option<Run> {
    [TURKISH, ENGLISH]
        .iter()
        .find_map(|language| language.run(said))
}

/// The time of day at the start of `said`, as in "saat on dört otuzda", and how many words it has.
/// Only Turkish, and only after "saat", because "at two thirty people came" is no time.
pub fn time(before: &[String], said: &[String]) -> Option<(usize, String)> {
    let (last, earlier) = before.split_last()?;
    // "İki saat on beş yirmi dakika" is how long something takes, and "bu saat" may be a watch.
    const OTHER: &[&str] = &[
        "buçuk", "yarım", "kaç", "birkaç", "çeyrek", "her", "bu", "şu", "o",
    ];
    let counted = earlier.last().is_some_and(|word| {
        TURKISH.names(Some(word))
            || OTHER.contains(&word.as_str())
            || ["ar", "er", "şar", "şer"].iter().any(|each| {
                // "İkişer saat", "dörder saat".
                let word = word.replacen("dörd", "dört", 1);
                word.strip_suffix(each)
                    .is_some_and(|name| TURKISH.ones.contains(&name))
            })
            || word.contains(|letter: char| letter.is_ascii_digit())
    });
    if last != "saat" || counted {
        return None;
    }
    let (hours, hour) = TURKISH.below_hundred(said)?;
    let rest = &said[hours..];
    // With an ending, the last word is not the name of a number.
    let (minutes, minute, ending) = (1..=2.min(rest.len())).rev().find_map(|length| {
        let (name, ending) = TURKISH.without_ending(&rest[length - 1])?;
        let mut words = rest[..length].to_vec();
        words[length - 1] = name.to_owned();
        let (all, minute) = TURKISH.below_hundred(&words)?;
        (all == length).then_some((length, minute, ending))
    })?;
    // "Saat üç beş" may be about three to five hours, and "saat on on bir gibi" about ten or eleven.
    if hour > 23 || !(10..60).contains(&minute) || minute == hour + 1 {
        return None;
    }
    let length = hours + minutes;
    // Without an ending it may count what follows: "saat on beş yirmi lira eder".
    if ending.is_empty() && !ends_a_time(&said[length..]) {
        return None;
    }
    let mark = if ending.is_empty() { "" } else { "'" };
    Some((length, format!("{hour}:{minute}{mark}{ending}")))
}

/// Whether a time can end before these words.
fn ends_a_time(next: &[String]) -> bool {
    const WORDS: &[&str] = &["virgül", "noktalı", "gibi", "için", "diye"];
    // "Civarında", "sularında", "olmadan", "itibarıyla".
    const STEMS: &[&str] = &["civar", "sular", "olm", "olun", "oldu", "itibar"];
    let Some(first) = next.first() else {
        return true;
    };
    match first.as_str() {
        // "Soru çözdük", "yeni araç", "iki nokta üst üste" are something else.
        "nokta" => !is(next, 1, "üst"),
        "soru" | "ünlem" => is(next, 1, "işareti"),
        "yeni" => is(next, 1, "satır") || is(next, 1, "paragraf"),
        word => WORDS.contains(&word) || STEMS.iter().any(|stem| word.starts_with(stem)),
    }
}

impl Language {
    /// The name of a number, and what a time can have after it: "otuzda", "kırk beşten".
    fn without_ending<'a>(&self, word: &'a str) -> Option<(&'static str, &'a str)> {
        const ENDINGS: &[&str] = &[
            "", "da", "de", "ta", "te", "dan", "den", "tan", "ten", "a", "e", "ya", "ye",
        ];
        let plain = word.replacen("dörd", "dört", 1);
        let mut names = self.ones.iter().chain(self.tens);
        let name = names.find(|name| {
            (plain.strip_prefix(**name)).is_some_and(|ending| ENDINGS.contains(&ending))
        })?;
        // Both spellings of "dört" have the same length.
        Some((name, word.get(name.len()..)?))
    }

    fn run(&self, said: &[String]) -> Option<Run> {
        let mut length = 0;
        let mut written = Some(Vec::new());
        let mut ended = false;
        while let Some((words, value)) = self.number(&said[length..]) {
            length += words;
            // "Güzel yüz bir anda soldu", "bin bir zorluk".
            let other = self.turkish && words == 2 && matches!(value, 101 | 1001);
            if let Some((more, decimals)) = self.decimals(&said[length..], value) {
                length += more;
                ended = true; // `decimals` has looked at what follows.
                // "On iki buçuk" may be half past twelve.
                let time = self.turkish && value <= 24;
                // Beside another number nobody knows which one it belongs to.
                let alone = words == length - more;
                written = decimals
                    .filter(|_| alone && !time && !other && (!self.turkish || words > 1))
                    .map(|decimals| vec![self.digits(value) + &decimals]);
                break;
            }
            // "Altı yedi yüz" is about 650, and "bir yirmi beş" may be a price or a time.
            written = written.filter(|_| words > 1 && !other).map(|mut all| {
                all.push(self.digits(value));
                all
            });
        }
        if length == 0 {
            return None;
        }
        // The "iki" of a colon is no part of a number.
        const COLON: [&str; 4] = ["iki", "nokta", "üst", "üste"];
        if let Some(at) = (0..length).find(|at| said[*at..].iter().take(4).eq(COLON)) {
            return self.run(&said[..at]);
        }
        // "Yirmi beşte" goes on with a number that has an ending.
        if !ended && self.goes_on(said, length) {
            written = None;
            // "Fifteen hundred and fifty five" stays as a whole.
            while self.names(said.get(length))
                || (self.and.is_some_and(|and| is(said, length, and))
                    && self.names(said.get(length + 1)))
            {
                length += 1;
            }
        }
        let written = written.map(|all| all.join(" "));
        Some(Run { length, written })
    }

    /// What follows a number and is less than one, with its sign, and how many words that has. No
    /// text, if it has an ending, as in "yirmi beş buçukta".
    fn decimals(&self, said: &[String], whole: u64) -> Option<(usize, Option<String>)> {
        let first = said.first()?;
        if self.turkish {
            let half = first.starts_with("buçuk") || first.starts_with("buçuğ");
            return half.then(|| (1, (first == "buçuk").then(|| ",5".to_owned())));
        }
        // "At this one point two of them left."
        if first != "point" || whole == 1 {
            return None;
        }
        let digit = |word: &String| match word.as_str() {
            "zero" => Some(0),
            _ => position(self.ones, Some(word)),
        };
        let digits: String = (said[1..].iter().map_while(digit))
            .map(|digit| digit.to_string())
            .collect();
        let mut length = 1 + digits.len();
        // "Two point five million", but not "two point five hundred", "two point five twenty" or
        // "two point five three point five".
        let scaled = self.scales.iter().any(|name| is(said, length, name));
        let part = |at| {
            self.names(said.get(at))
                || ["point", "zero", "oh"]
                    .iter()
                    .any(|name| is(said, at, name))
        };
        let more = !scaled && (part(length) || self.goes_on(said, length));
        while more && part(length) {
            length += 1;
        }
        (!digits.is_empty()).then(|| (length, (!more).then(|| format!(".{digits}"))))
    }

    /// The longest number at the start, and how many words it has.
    fn number(&self, said: &[String]) -> Option<(usize, u64)> {
        let (mut length, mut value) = (0, 0);
        let mut scale = 1_000_000_000;
        for name in self.scales {
            let rest = &said[length..];
            let (words, count) = self.below_thousand(rest).unwrap_or((0, 0));
            let bare = words == 0 && self.turkish && name == "bin";
            let counted = words > 0 && !(self.turkish && name == "bin" && count == 1);
            if (bare || counted) && is(rest, words, name) {
                length += words + 1;
                value += count.max(1) * scale;
            }
            scale /= 1000;
        }
        let and = usize::from(length > 0 && self.and.is_some_and(|and| is(said, length, and)));
        if let Some((words, rest)) = self.below_thousand(&said[length + and..])
            && (and == 0 || rest < 100)
        {
            length += and + words;
            value += rest;
        }
        (length > 0).then_some((length, value))
    }

    fn below_thousand(&self, said: &[String]) -> Option<(usize, u64)> {
        let (mut length, mut value) = (0, 0);
        match position(self.ones, said.first()) {
            Some(count) if is(said, 1, self.hundred) && !(self.turkish && count == 1) => {
                (length, value) = (2, count * 100);
            }
            None if self.turkish && is(said, 0, self.hundred) => (length, value) = (1, 100),
            _ => {}
        }
        let and = usize::from(length > 0 && self.and.is_some_and(|and| is(said, length, and)));
        if let Some((words, rest)) = self.below_hundred(&said[length + and..]) {
            length += and + words;
            value += rest;
        }
        (length > 0).then_some((length, value))
    }

    fn below_hundred(&self, said: &[String]) -> Option<(usize, u64)> {
        if let Some(teen) = position(self.teens, said.first()) {
            return Some((1, teen + 9));
        }
        let ten = position(self.tens, said.first());
        let one = position(self.ones, said.get(usize::from(ten.is_some())));
        let length = usize::from(ten.is_some()) + usize::from(one.is_some());
        (length > 0).then(|| (length, ten.unwrap_or(0) * 10 + one.unwrap_or(0)))
    }

    /// Whether the word is part of a number.
    fn names(&self, word: Option<&String>) -> bool {
        let mut names = (self.ones.iter().chain(self.teens).chain(self.tens))
            .chain(&self.scales)
            .chain([&self.hundred]);
        names.any(|name| word.is_some_and(|word| word == name))
    }

    /// Whether the word after the first `length` ones is a number with an ending that would have
    /// belonged to them.
    fn goes_on(&self, said: &[String], length: usize) -> bool {
        let Some(next) = said.get(length) else {
            return false;
        };
        if !self.turkish {
            // "One hundred twenty fifth", "twenty five hundred".
            const ORDINALS: &[&str] = &[
                "first", "second", "third", "fifth", "eighth", "ninth", "twelfth",
            ];
            let regular = next.strip_suffix("th").is_some_and(|stem| {
                self.ones.contains(&stem) || self.teens.contains(&stem) || stem.ends_with("tie")
            });
            let larger = [self.hundred].into_iter().chain(self.scales);
            return regular
                || ORDINALS.contains(&next.as_str())
                || larger.into_iter().any(|name| next.starts_with(name));
        }
        let names = (self.ones.iter().chain(self.tens))
            .chain(&self.scales)
            .chain([&self.hundred]);
        // "Dört" is "dörd" before a vowel.
        let next = next.replacen("dörd", "dört", 1);
        let mut stems = names.filter(|name| next.starts_with(**name));
        stems.any(|stem| {
            let mut all = said[..length].to_vec();
            all.push((*stem).to_owned());
            // The last number of the run would be longer.
            (0..length).any(|from| {
                self.number(&all[from..])
                    .is_some_and(|(words, _)| from + words == all.len())
            })
        })
    }

    fn digits(&self, value: u64) -> String {
        let plain = value.to_string();
        // Up to four digits it may be a year.
        if value < 10_000 {
            return plain;
        }
        let mut text = String::new();
        for (index, digit) in plain.chars().enumerate() {
            if index > 0 && (plain.len() - index).is_multiple_of(3) {
                text.push(self.separator);
            }
            text.push(digit);
        }
        text
    }
}

fn is(said: &[String], at: usize, name: &str) -> bool {
    said.get(at).is_some_and(|word| word == name)
}

/// From one.
fn position(names: &[&str], word: Option<&String>) -> Option<u64> {
    let at = names
        .iter()
        .position(|name| word.is_some_and(|word| word == name))?;
    u64::try_from(at + 1).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(said: &str) -> Option<String> {
        let words: Vec<String> = said.split(' ').map(Into::into).collect();
        run(&words)?.written
    }

    #[test]
    fn numbers_of_several_words_are_digits() {
        for (said, digits) in [
            ("yirmi beş", "25"),
            ("on iki", "12"),
            ("yüz elli", "150"),
            ("iki yüz bir", "201"),
            ("on iki nokta", "12"),
            ("üç yüz", "300"),
            ("bin dokuz yüz yirmi üç", "1923"),
            ("iki bin yirmi altı yılında", "2026"),
            ("on iki bin beş yüz", "12.500"),
            ("yüz bin", "100.000"),
            ("iki milyon üç yüz bin kırk", "2.300.040"),
            ("dokuz yüz doksan dokuz milyar", "999.000.000.000"),
            ("beş yüz otuz iki altı yüz on", "532 610"),
            ("twenty five", "25"),
            ("two hundred and six", "206"),
            ("two thousand twenty six", "2026"),
            ("fifteen thousand", "15,000"),
            ("two thousand and twenty six", "2026"),
            ("one thousand and five", "1005"),
            ("two thousand and two hundred", "2000"),
            ("twenty five with", "25"),
            ("yirmi beş buçuk", "25,5"),
            ("yüz elli buçuk milyon", "150,5"),
            ("on iki bin beş yüz buçuk lira", "12.500,5"),
            ("two point five", "2.5"),
            ("twenty five point zero three percent", "25.03"),
            ("five point two million", "5.2"),
        ] {
            assert_eq!(written(said).as_deref(), Some(digits), "{said}");
        }
    }

    #[test]
    fn what_may_mean_something_else_stays() {
        for said in [
            "bir",
            "yedi",
            "yüz",
            "on",
            "bir iki",
            "altı yedi yüz",
            "bir yirmi beş",
            "bir yüz",
            "bir bin",
            "yirmi otuz",
            "yirmi beşte",
            "yirmi beşinci",
            "iki bin yirmi dördüncü",
            "iki bin yirmi dörde kadar",
            "yüz bir anda",
            "bin bir gece",
            "on iki nokta üst üste",
            "iki bin yirmi beşte",
            "iki yüz binlerce",
            "one hundred and",
            "nineteen ninety nine",
            "one hundred twenty fifth",
            "two hundred sixth",
            "two hundred thirtieth",
            "twenty five hundred",
            "ten",
            "elma",
            "üç buçuk",
            "bir buçuk",
            "on iki buçuk",
            "yirmi beş buçukta",
            "yirmi beş buçuğa",
            "beş yüz otuz iki altı yüz on buçuk",
            "one point two",
            "two point",
            "two point fifth",
            "two point five hundred",
            "two point five twenty five",
            "two point five fifth",
            "two point five three point five",
            "two point five point one",
            "two point five oh",
            "yüz bir buçuk",
            "bin bir buçuk",
        ] {
            let expected = (said == "one hundred and").then(|| "100".to_owned());
            assert_eq!(written(said), expected, "{said}");
        }
    }

    #[test]
    fn times_are_written_after_their_word() {
        let split = |text: &str| -> Vec<String> { text.split(' ').map(Into::into).collect() };
        let at = |before, said| time(&split(before), &split(said)).map(|(_, written)| written);
        for (said, written) in [
            ("on dört otuz", "14:30"),
            ("dokuz on beş", "9:15"),
            ("on otuz beş", "10:35"),
            ("yirmi üç elli dokuz olmadan", "23:59"),
            ("dokuz kırk soru işareti", "9:40"),
            ("dokuz kırk gibi", "9:40"),
            ("on dört otuzda iki toplantı var", "14:30'da"),
            ("on dört otuzda", "14:30'da"),
            ("on kırk beşte", "10:45'te"),
            ("sekiz kırk dörde kadar", "8:44'e"),
            ("yedi yirmiden sonra", "7:20'den"),
            ("sekiz onda", "8:10'da"),
            ("on dört otuz iki nokta", "14:32"),
        ] {
            assert_eq!(at("saat", said).as_deref(), Some(written), "{said}");
        }
        for said in [
            "on dört",
            "on dörtte",
            "üç beş",
            "yirmi beş otuz",
            "on dört altmış",
            "on dört otuzuncu",
            "on beş yirmi dakika",
            "iki yirmi kişi",
            "iki yirmi bin",
            "iki yirmi binlerce",
            "on on iki nokta üst üste",
            "geldi",
            "on on bir gibi gelirim",
            "on bir on iki gibi",
            "dokuz on arası",
            "dokuz ona kadar",
            "on beş yirmi lira eder",
            "on beş yirmi soru çözdük",
            "",
        ] {
            assert_eq!(at("saat", said), None, "{said}");
        }
        for before in [
            "iki saat",
            "25 saat",
            "her saat",
            "bu saat",
            "ikişer saat",
            "dörder saat",
            "saatte",
        ] {
            assert_eq!(at(before, "on beş yirmi"), None, "{before}");
        }
        assert_eq!(time(&[], &split("on beş yirmi")), None);
    }

    /// Every number up to 3000, and every seventh up to a million.
    #[test]
    fn all_numbers_come_back() {
        let small = |n: u64, first: bool| {
            let mut words = Vec::new();
            let name =
                |names: &[&str], at: u64| names[usize::try_from(at - 1).expect("small")].to_owned();
            if n >= 200 {
                words.push(name(TURKISH.ones, n / 100));
            }
            if n >= 100 {
                words.push("yüz".to_owned());
            }
            if !(n / 10).is_multiple_of(10) {
                words.push(name(TURKISH.tens, n / 10 % 10));
            }
            if !n.is_multiple_of(10) && !(first && n == 1) {
                words.push(name(TURKISH.ones, n % 10));
            }
            words
        };
        for n in (1..1_000_000).step_by(7).chain(1..3000) {
            let mut words = Vec::new();
            if n >= 1000 {
                words = small(n / 1000, true);
                words.push("bin".to_owned());
            }
            words.extend(small(n % 1000, false));
            assert_eq!(TURKISH.number(&words), Some((words.len(), n)), "{words:?}");
        }
    }
}
