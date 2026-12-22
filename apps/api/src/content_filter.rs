//! Refuses slurs and the terms used to trade abuse material, in every text
//! people write: messages, names, profiles, servers, channels and roles.
//!
//! The lists are short on purpose. They hold whole words and phrases with no
//! innocent use in Portuguese, English or Spanish; whatever depends on context
//! (swearing, "macaco", "crioulo", "chink in the armor") is left to reports
//! and moderation. Nothing leaves the API: there is no external service.

use super::*;

/// Hate slurs, already folded (lowercase, no accents).
const SLURS: &[&str] = &[
    // English
    "nigger",
    "niggers",
    "sandnigger",
    "sandniggers",
    "faggot",
    "faggots",
    "kike",
    "kikes",
    "wetback",
    "wetbacks",
    "towelhead",
    "towelheads",
    "raghead",
    "ragheads",
    "tranny",
    "trannies",
    // Portuguese
    "traveco",
    "travecos",
    "boiola",
    "boiolas",
    "preto imundo",
    "preta imunda",
    "negro imundo",
    "negra imunda",
    "macaco imundo",
    "macaca imunda",
    "judeu imundo",
    "judia imunda",
    "nordestino imundo",
    "nordestina imunda",
    // Spanish
    "maricon",
    "maricones",
    "sudaca",
    "sudacas",
    "travelo",
    "travelos",
    "negro de mierda",
    "negra de mierda",
    "judio de mierda",
    "judia de mierda",
];

/// Offers and requests of child abuse material. Naming the crime
/// ("pornografia infantil é crime") is not refused.
const ABUSE: &[&str] = &[
    "childporn",
    "kidporn",
    "kiddieporn",
    "kiddie porn",
    "pedoporn",
    "pedo porn",
    "preteen porn",
    "jailbait",
    "pack de menores",
    "packs de menores",
];

/// The letter a character stands for, without accents. With `swaps`, usual
/// digit and symbol swaps are undone (`4` for `a`); without it, they separate
/// words, like everything that is not a letter (`None`).
fn fold(c: char, swaps: bool) -> Option<char> {
    Some(match c {
        '0'..='9' | '@' | '!' | '$' if !swaps => return None,
        'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' | '4' | '@' => 'a',
        'é' | 'è' | 'ê' | 'ë' | '3' => 'e',
        'í' | 'ì' | 'î' | 'ï' | '1' | '!' => 'i',
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' | '0' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        'ñ' => 'n',
        '5' | '$' => 's',
        '7' => 't',
        c if c.is_alphanumeric() => c,
        _ => return None,
    })
}

/// The words of a text, one space around each: ` ola mundo `.
fn words(text: &str, swaps: bool) -> String {
    let mut out = String::from(" ");
    for c in text.chars().flat_map(char::to_lowercase) {
        // Combining accents and invisible characters don't split a word.
        if matches!(c, '\u{0300}'..='\u{036f}' | '\u{200b}'..='\u{200d}' | '\u{2060}' | '\u{feff}' | '\u{00ad}')
        {
            continue;
        }
        match fold(c, swaps) {
            Some(letter) => {
                out.push(letter);
            }
            None => {
                if !out.ends_with(' ') {
                    out.push(' ');
                }
            }
        }
    }
    if !out.ends_with(' ') {
        out.push(' ');
    }
    out
}

/// Three or more of the same letter in a row become `keep` of them: "maricooon"
/// is still the same word, whether it is written with one or two.
fn squeezed(words: &str, keep: usize) -> String {
    let letters: Vec<char> = words.chars().collect();
    letters
        .chunk_by(|a, b| a == b)
        .flat_map(|run| &run[..if run.len() > 2 { keep } else { run.len() }])
        .collect()
}

/// Words spelled letter by letter ("p a l a v r a"), put together.
fn spelled(words: &str) -> String {
    let mut out = String::from(" ");
    let mut single = false;
    for word in words.split_whitespace() {
        let one = word.chars().count() == 1;
        if one && single {
            out.pop();
        }
        out.push_str(word);
        out.push(' ');
        single = one;
    }
    out
}

fn refused(text: &str) -> bool {
    [true, false].into_iter().any(|swaps| {
        let words = words(text, swaps);
        [squeezed(&words, 1), squeezed(&words, 2), spelled(&words)]
            .iter()
            .any(|words| {
                SLURS
                    .iter()
                    .chain(ABUSE)
                    .any(|term| words.contains(&format!(" {term} ")))
            })
    })
}

/// 400 when the text has a refused term. The term is not repeated back.
pub(crate) fn check(text: &str) -> ApiResult<()> {
    if refused(text) {
        return Err(ApiError::bad(
            "O texto tem um termo que não é permitido no Noxxie. Mude o texto e tente de novo.",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_the_terms_and_their_disguises() {
        for text in [
            "seu Maricón!",
            "SUDACA",
            "boiola1",
            "@sudaca",
            "que tr4v3c0",
            "f@ggot",
            "maricooooon",
            "b o i o l a",
            "b.o.i.o.l.a",
            "trav\u{200b}eco",
            "marico\u{301}n",
            "negro   de\nmierda",
            "pack de MENORES, chama",
        ] {
            assert!(refused(text), "{text}");
        }
    }

    #[test]
    fn leaves_innocent_words_alone() {
        for text in [
            "",
            // They contain a listed term, or are close to one.
            "Níger e Nigéria",
            "niggardly",
            "o maricultor",
            "travelogue",
            "travel o quê",
            "atravecou",
            "boiolando",
            "sudacal",
            "snigger",
            // Depend on context: left to reports.
            "o macaco no zoológico",
            "um gato preto",
            "camisa negra de algodão",
            "língua crioula",
            "chink in the armor",
            "pornografia infantil é crime, denuncie",
            "vendo cp de cod e o cp do canal",
            "copie com cp -r pasta destino",
            "puta merda, que jogo bom",
            // Ids, links and numbers.
            "<@7f3a1c9e-1111-4a4a-8b8b-000000000000>",
            "https://noxxie.io/?invite=1a2b3c4d",
            "1000 x 3000 = 3000000",
            "a b c d e f",
        ] {
            assert!(!refused(text), "{text}");
        }
    }

    #[test]
    fn every_term_is_written_folded() {
        for term in SLURS.iter().chain(ABUSE) {
            assert_eq!(words(term, true), format!(" {term} "));
        }
    }
}
