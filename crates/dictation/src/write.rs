use crate::{MAX_HEARD, Words, numbers, sought};

/// How the user wants it.
#[derive(Debug, Clone, Copy)]
pub struct Style {
    /// Writes "virgül" as a comma and "yirmi beş" as 25, and begins sentences with a capital.
    pub punctuation: bool,
    /// Whether a sentence begins with the first word.
    pub begins: bool,
}

/// What can be said for a sign. Of both languages, because the user may speak the one and read Qne
/// in the other. The longest that fits is taken, so "iki nokta" is no full stop.
const SIGNS: &[(&str, &str)] = &[
    ("nokta", "."),
    ("virgül", ","),
    ("noktalı virgül", ";"),
    ("iki nokta", ":"),
    ("iki nokta üst üste", ":"),
    ("üç nokta", "…"),
    ("soru işareti", "?"),
    ("ünlem işareti", "!"),
    ("yeni satır", "\n"),
    ("yeni paragraf", "\n\n"),
    ("full stop", "."),
    ("comma", ","),
    ("semicolon", ";"),
    ("colon", ":"),
    ("question mark", "?"),
    ("exclamation mark", "!"),
    ("exclamation point", "!"),
    ("new line", "\n"),
    ("new paragraph", "\n\n"),
];

/// Writes down what the model heard. The user's own words win over signs.
pub fn write_down(heard: &str, words: &Words, style: Style) -> String {
    let said: Vec<&str> = heard.split_whitespace().collect();
    let plain: Vec<String> = said.iter().map(|word| sought(word)).collect();
    let mut text = String::with_capacity(heard.len() + 16);
    let mut begins = style.begins;
    let mut next = 0;
    // Up to here numbers stay words.
    let mut worded = 0;
    while next < said.len() {
        if let Some((length, time)) = (style.punctuation && next >= worded)
            .then(|| numbers::time(&plain[..next], &plain[next..]))
            .flatten()
            && !(next..next + length).any(|at| begins_own(&plain[at..], words))
        {
            text.push(' ');
            text.push_str(&time);
            next += length;
            begins = false;
            continue;
        }
        if let Some(run) = (style.punctuation && next >= worded)
            .then(|| numbers::run(&plain[next..]))
            .flatten()
        {
            let end = next + run.length;
            let own = (next..end).any(|at| begins_own(&plain[at..], words));
            if let Some(number) = run.written.filter(|_| !own) {
                if !text.is_empty() && !text.ends_with('\n') {
                    text.push(' ');
                }
                text.push_str(&number);
                next = end;
                begins = false;
                continue;
            }
            worded = end;
        }
        let longest = MAX_HEARD.min(said.len() - next);
        let found = (1..=longest).rev().find_map(|length| {
            let phrase = plain[next..next + length].join(" ");
            let own = words
                .0
                .get(&phrase)
                .map(|written| (written.as_str(), false));
            let sign = || {
                // "iki nokta atışı" has no colon if the user taught "nokta atışı".
                if (1..length).any(|later| begins_own(&plain[next + later..], words)) {
                    return None;
                }
                let mut signs = SIGNS.iter().filter(|_| style.punctuation);
                signs.find(|(name, _)| *name == phrase).map(|s| (s.1, true))
            };
            own.or_else(sign).map(|found| (length, found))
        });
        if let Some((length, (sign, true))) = found {
            text.push_str(sign);
            begins = !matches!(sign, "," | ";" | ":");
            next += length;
            continue;
        }
        if !text.is_empty() && !text.ends_with('\n') {
            text.push(' ');
        }
        if let Some((length, (written, _))) = found {
            // As the user wrote it: "shadcn" stays small.
            text.push_str(written);
            next += length;
        } else {
            let word = said[next];
            if begins && style.punctuation {
                capital(word, is_english(&plain[next..]), &mut text);
            } else {
                text.push_str(word);
            }
            next += 1;
        }
        begins = false;
    }
    text
}

fn begins_own(plain: &[String], words: &Words) -> bool {
    (1..=MAX_HEARD.min(plain.len())).any(|length| words.0.contains_key(&plain[..length].join(" ")))
}

/// Whether the sentence at the start of `plain` looks English, where the capital of i has no dot.
/// The model knows mostly Turkish, so everything else is taken for that.
fn is_english(plain: &[String]) -> bool {
    const WORDS: &[&str] = &[
        "i",
        "i'm",
        "i'll",
        "i've",
        "i'd",
        "it",
        "it's",
        "its",
        "is",
        "isn't",
        "if",
        "in",
        "into",
        "instead",
        "important",
    ];
    let ends = |word: &String| matches!(word.as_str(), "nokta" | "stop" | "işareti" | "mark");
    let sentence = || plain.iter().take_while(|word| !ends(word));
    !sentence().any(|word| word.contains(['ç', 'ğ', 'ı', 'ö', 'ş', 'ü']))
        && (plain
            .first()
            .is_some_and(|word| WORDS.contains(&word.as_str()))
            || sentence().any(|word| word.contains(['q', 'w', 'x'])))
}

fn capital(word: &str, english: bool, text: &mut String) {
    let mut letters = word.chars();
    match letters.next() {
        Some('i') if !english => text.push('İ'),
        Some(first) => text.extend(first.to_uppercase()),
        None => {}
    }
    text.push_str(letters.as_str());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn own(words: &[(&str, &str)]) -> Words {
        let word = |(heard, written): &(&str, &str)| crate::Word {
            heard: (*heard).to_owned(),
            written: (*written).to_owned(),
        };
        Words::new(words.iter().map(word).collect())
    }

    const ALL: Style = Style {
        punctuation: true,
        begins: true,
    };

    #[test]
    fn times_are_written_as_people_write_them() {
        let write = |text| write_down(text, &Words::default(), ALL);
        assert_eq!(
            write("toplantı saat on dört otuzda başlıyor nokta"),
            "Toplantı saat 14:30'da başlıyor."
        );
        assert_eq!(
            write("saat dokuz on beş virgül geç kaldık"),
            "Saat 9:15, geç kaldık"
        );
        assert_eq!(write("iki saat on beş dakika"), "İki saat 15 dakika");
        assert_eq!(
            write("her saat on on beş araç geçiyor"),
            "Her saat on on beş araç geçiyor"
        );
        let words = own(&[("otuz", "Otuz")]);
        assert_eq!(
            write_down("saat on dört otuz", &words, ALL),
            "Saat on dört Otuz"
        );
    }

    #[test]
    fn decimals_are_digits_where_nothing_else_is_meant() {
        let write = |text| write_down(text, &Words::default(), ALL);
        assert_eq!(write("boyu yetmiş iki buçuk santim"), "Boyu 72,5 santim");
        assert_eq!(write("saat on iki buçuk"), "Saat on iki buçuk");
        assert_eq!(write("üç buçuk saat"), "Üç buçuk saat");
        assert_eq!(write("it is two point five million"), "It is 2.5 million");
        assert_eq!(
            write("sizes two point five three point five"),
            "Sizes two point five three point five"
        );
        assert_eq!(
            write("it is two point five exclamation point"),
            "It is 2.5!"
        );
        let words = own(&[("buçuk", "Buçuk")]);
        assert_eq!(
            write_down("yirmi beş buçuk", &words, ALL),
            "Yirmi beş Buçuk"
        );
        // The comma between two things of a list is said the same way.
        assert_eq!(write("yirmi beş virgül otuz iki"), "25, 32");
    }

    #[test]
    fn signs_are_written_and_sentences_begin_with_a_capital() {
        let write = |text| write_down(text, &Words::default(), ALL);
        assert_eq!(
            write("istanbul'a gittim virgül ılık bir gündü nokta iyi miydi soru işareti"),
            "İstanbul'a gittim, ılık bir gündü. İyi miydi?"
        );
        assert_eq!(
            write("liste iki nokta yeni satır süt noktalı virgül ekmek üç nokta"),
            "Liste:\nSüt; ekmek…"
        );
        assert_eq!(write("bitti nokta yeni paragraf ışık"), "Bitti.\n\nIşık");
        assert_eq!(write(""), "");
        assert_eq!(write("nokta"), ".");
        assert_eq!(write("iyi bir gece"), "İyi bir gece");
        assert_eq!(
            write("it works full stop istanbul nokta in the morning"),
            "It works. İstanbul. In the morning"
        );
    }

    #[test]
    fn numbers_are_digits_unless_the_user_taught_them() {
        let write = |text| write_down(text, &Words::default(), ALL);
        assert_eq!(
            write("yirmi beş nokta toplantı iki bin yirmi altı yılında virgül bir gün sürdü"),
            "25. Toplantı 2026 yılında, bir gün sürdü"
        );
        assert_eq!(write("bir yirmi beş oldu"), "Bir yirmi beş oldu");
        assert_eq!(write("yirmi iki nokta elma üç nokta"), "22. Elma…");
        assert_eq!(write("liste iki nokta elma"), "Liste: elma");
        assert_eq!(write("on iki nokta üst üste elma"), "On: elma");
        assert_eq!(
            write("yirmi iki nokta üst üste yüz elli dördüncü"),
            "Yirmi: yüz elli dördüncü"
        );
        assert_eq!(
            write("fifteen hundred and fifty five people"),
            "Fifteen hundred and fifty five people"
        );
        let words = own(&[("kırk beş", "KırkBeş")]);
        assert_eq!(
            write_down("kırk beş yüz kırk beş", &words, ALL),
            "KırkBeş yüz KırkBeş"
        );
        let off = Style {
            punctuation: false,
            ..ALL
        };
        assert_eq!(write_down("yirmi beş", &Words::default(), off), "yirmi beş");
    }

    #[test]
    fn english_and_a_text_that_goes_on() {
        let style = Style {
            begins: false,
            ..ALL
        };
        let write = |text| write_down(text, &Words::default(), style);
        assert_eq!(write("and more full stop it ends"), "and more. It ends");
    }

    #[test]
    fn nothing_changes_without_the_choice_but_own_words() {
        let style = Style {
            punctuation: false,
            ..ALL
        };
        let words = own(&[("kay ven", "Kaiwen"), ("şeytsien", "shadcn")]);
        assert_eq!(
            write_down("kay ven nokta şeytsien", &words, style),
            "Kaiwen nokta shadcn"
        );
    }

    #[test]
    fn own_words_win_the_longest_first_and_only_as_whole_words() {
        let words = own(&[
            ("nokta atışı", "nokta atışı"),
            ("kay", "Kay"),
            ("kay ven", "Kaiwen"),
            ("şeytsien", "shadcn"),
        ]);
        let write = |text| write_down(text, &words, ALL);
        assert_eq!(write("bu bir nokta atışı nokta"), "Bu bir nokta atışı.");
        assert_eq!(write("iki nokta atışı"), "İki nokta atışı");
        assert_eq!(write("kay ven kay kayık"), "Kaiwen Kay kayık");
        assert_eq!(write("şeytsien güzel"), "shadcn güzel");
    }

    #[test]
    fn a_capital_i_is_both_letters_unless_both_were_taught() {
        let words = own(&[("It", "IT"), ("SINIR", "Sınır")]);
        assert_eq!(write_down("it ıt sinir", &words, ALL), "IT IT Sınır");
        let words = own(&[("SINIR", "Sınır"), ("sinir", "Sinir")]);
        assert_eq!(write_down("sınır sinir", &words, ALL), "Sınır Sinir");
    }

    #[test]
    fn every_sign_can_be_found() {
        for (name, sign) in SIGNS {
            assert_eq!(sought(name), *name);
            assert!(name.split(' ').count() <= MAX_HEARD);
            assert_eq!(&write_down(name, &Words::default(), ALL), sign);
        }
    }
}
