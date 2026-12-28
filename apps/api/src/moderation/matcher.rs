//! Finds a server's blocked words and sites in a text.
//!
//! Words match whole, whatever their case and accents. Sites match by domain:
//! the address itself and its subdomains, with or without `https://` and
//! `www.`, and never a longer name that only contains it ("abit.ly").

use icu_normalizer::DecomposingNormalizerBorrowed;
use reqwest::Url;
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Kind {
    Word,
    Link,
}

/// A blocked word or site found in a text, as the server wrote it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Match {
    pub kind: Kind,
    pub term: String,
}

/// Characters nobody sees, used to split a word or an address.
fn invisible(c: char) -> bool {
    matches!(c, '\u{00ad}' | '\u{034f}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2060}'..='\u{2064}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}')
}

fn accent(c: char) -> bool {
    matches!(c, '\u{0300}'..='\u{036f}' | '\u{1ab0}'..='\u{1aff}' | '\u{1dc0}'..='\u{1dff}' | '\u{20d0}'..='\u{20ff}')
}

/// The words of a text without case or accents, one space around each:
/// ` ola mundo `. Mentions are left out: an id is not a word.
pub(crate) fn fold(text: &str) -> String {
    let plain = DecomposingNormalizerBorrowed::new_nfkd().normalize(text);
    let mut out = String::from(" ");
    let mut rest: &str = &plain;
    while let Some(c) = rest.chars().next() {
        if let Some(end) = mention(rest) {
            rest = &rest[end..];
            if !out.ends_with(' ') {
                out.push(' ');
            }
            continue;
        }
        rest = &rest[c.len_utf8()..];
        if invisible(c) || accent(c) {
            continue;
        }
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase().filter(|c| !accent(*c)));
        } else if !out.ends_with(' ') {
            out.push(' ');
        }
    }
    if !out.ends_with(' ') {
        out.push(' ');
    }
    out
}

/// The length of the mention (`<@user-id>`) the text starts with.
fn mention(text: &str) -> Option<usize> {
    let id = text.strip_prefix("<@")?.get(..36)?;
    (uuid::Uuid::parse_str(id).is_ok() && text[38..].starts_with('>')).then_some(39)
}

/// A domain as browsers compare it: lowercase, punycode, no final dot.
fn canonical(host: &str) -> Option<String> {
    let url = Url::parse(&format!("http://{host}/")).ok()?;
    let host = url.host_str()?.trim_end_matches('.').to_owned();
    (!host.is_empty()).then_some(host)
}

fn host_char(c: char) -> bool {
    c.is_alphanumeric() || accent(c) || matches!(c, '-' | '_') || dot(c)
}

/// The dot and what browsers read as one.
fn dot(c: char) -> bool {
    matches!(c, '.' | '\u{3002}' | '\u{ff0e}' | '\u{ff61}')
}

fn trim_host(host: &str) -> &str {
    host.trim_matches(|c| dot(c) || matches!(c, '-' | '_'))
}

/// The site typed in the list ("https://www.Site.com/page" is `site.com`).
pub(crate) fn site(value: &str) -> Option<String> {
    let value: String = value.trim().chars().filter(|c| !invisible(*c)).collect();
    let rest = match value.split_once("://") {
        Some((scheme, rest)) if ["http", "https"].contains(&&*scheme.to_lowercase()) => rest,
        Some(_) => return None,
        None => &value,
    };
    let authority = rest.split(['/', '\\', '?', '#']).next()?;
    let host = authority.rsplit('@').next()?;
    let host = host.split(':').next()?;
    if host.is_empty() || !host.chars().all(host_char) {
        return None;
    }
    let host = canonical(host)?;
    let host = host.strip_prefix("www.").unwrap_or(&host);
    let labels: Vec<&str> = host.split('.').collect();
    (labels.len() >= 2
        && host.len() <= 253
        && labels.iter().all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        }))
    .then(|| host.to_owned())
}

/// Every domain a text leads to, as browsers compare them: of its links, also
/// inside markdown, and of addresses written without `https://`.
fn hosts(text: &str) -> Vec<String> {
    let text: String = text.chars().filter(|c| !invisible(*c)).collect();
    let mut found = Vec::new();
    let mut rest = text.as_str();
    let mut before = None;
    while let Some(c) = rest.chars().next() {
        // A link: the site is between the user (`user@`) and the port or path.
        if !before.is_some_and(|b: char| b.is_ascii_alphanumeric()) {
            if let Some(authority) = after_scheme(rest) {
                let end = authority
                    .find(|c: char| {
                        c.is_whitespace()
                            || matches!(c, '/' | '\\' | '?' | '#' | '<' | '>' | '"' | '[' | ']')
                    })
                    .unwrap_or(authority.len());
                let host = authority[..end].rsplit('@').next().unwrap_or_default();
                let cut = host
                    .find(|c: char| !host_char(c) && c != '%')
                    .unwrap_or(host.len());
                found.extend(canonical(trim_host(&host[..cut])));
                // Its path is not another address, unless a new link starts.
                rest = skip_path(&authority[end..]);
                before = None;
                continue;
            }
        }
        if !host_char(c) {
            before = Some(c);
            rest = &rest[c.len_utf8()..];
            continue;
        }
        let end = rest.find(|c| !host_char(c)).unwrap_or(rest.len());
        let (run, after) = rest.split_at(end);
        let host = trim_host(run);
        // "ana@site.com" is an e-mail address, not a link.
        let email = before == Some('@') && !after.starts_with(['/', ':', '?', '#']);
        if host.contains(dot) && !email && !after.starts_with('@') {
            found.extend(canonical(host));
            if after.starts_with(['/', '?', '#']) {
                rest = skip_path(after);
                before = None;
                continue;
            }
        }
        before = run.chars().next_back();
        rest = after;
    }
    found
}

/// What follows `http://` or `https://`, in any case and with the slashes
/// browsers forgive (`https:\\`).
fn after_scheme(text: &str) -> Option<&str> {
    let scheme = ["https:", "http:"].into_iter().find(|s| {
        text.get(..s.len())
            .is_some_and(|t| t.eq_ignore_ascii_case(s))
    })?;
    let rest = &text[scheme.len()..];
    let authority = rest.trim_start_matches(['/', '\\']);
    (rest.len() - authority.len() >= 2).then_some(authority)
}

fn skip_path(text: &str) -> &str {
    let mut at = 0;
    for (i, c) in text.char_indices() {
        at = i;
        if c.is_whitespace()
            || matches!(c, '<' | '>' | '"' | '(' | ')' | '[' | ']' | '|' | ',' | ';')
            || after_scheme(&text[i..]).is_some()
        {
            return &text[i..];
        }
        at += c.len_utf8();
    }
    &text[at..]
}

/// Every blocked word and site in the text, in the order of the lists.
pub(crate) fn find(words: &[String], links: &[String], text: &str) -> Vec<Match> {
    if text.trim().is_empty() {
        return Vec::new();
    }
    let folded = fold(text);
    let hosts = if links.is_empty() {
        Vec::new()
    } else {
        hosts(text)
    };
    let word = words
        .iter()
        .filter(|word| {
            let term = fold(word);
            !term.trim().is_empty() && folded.contains(&term)
        })
        .map(|word| (Kind::Word, word));
    let link = links
        .iter()
        .filter(|site| {
            hosts.iter().any(|host| {
                host.strip_suffix(site.as_str())
                    .is_some_and(|sub| sub.is_empty() || sub.ends_with('.'))
            })
        })
        .map(|site| (Kind::Link, site));
    word.chain(link)
        .map(|(kind, term)| Match {
            kind,
            term: term.clone(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(words: &[&str], links: &[&str], text: &str) -> bool {
        let own = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        !find(&own(words), &own(links), text).is_empty()
    }

    #[test]
    fn words_match_whole_without_case_or_accents() {
        for text in [
            "OTARIO",
            "seu otário!",
            "ota\u{301}rio",
            "ot\u{200b}ário",
            "_Otário_",
            "ｏｔａｒｉｏ",
            "(otário)",
            "site.com/otario",
        ] {
            assert!(hit(&["otário"], &[], text), "{text}");
        }
        for text in ["", "otários", "motário", "ota rio", "otario2"] {
            assert!(!hit(&["otário"], &[], text), "{text}");
        }
        assert!(hit(&["otario"], &[], "OTÁRIO"));
        assert!(hit(&["cara de pau"], &[], "Cara  de-pau"));
        assert!(!hit(&["cara de pau"], &[], "cara de paulo"));
        // An id in a mention is not a word.
        let mention = "oi <@7f3a1c9e-cafe-4a4a-8b8b-000000000000>";
        assert!(!hit(&["cafe"], &[], mention));
        assert!(hit(&["cafe"], &[], &format!("{mention} café")));
    }

    #[test]
    fn links_match_by_domain() {
        for text in [
            "bit.ly",
            "entra em bit.ly/premio",
            "BIT.LY/x",
            "https://bit.ly/x",
            "HTTP://WWW.Bit.Ly",
            "https:\\\\bit.ly\\x",
            "https://go.bit.ly/x",
            "www.bit.ly.",
            "https://bit.ly:443/x",
            "bit.ly:443",
            "https://google.com@bit.ly/x",
            "https://user:pass@bit.ly",
            "[clique aqui](https://bit.ly/x)",
            "[https://google.com](https://bit.ly)",
            "(https://bit.ly)",
            "<https://bit.ly>",
            "**bit.ly**",
            "_bit.ly_",
            "veja:bit.ly",
            "https://bit%2Ely/x",
            "https://bit。ly/x",
            "https://ｂｉｔ.ｌｙ/x",
            "https://bi\u{200b}t.ly/x",
            "https://google.com/x https://bit.ly/y",
            "https://google.com/?u=https://bit.ly/y",
            "google.com/x,bit.ly/y",
            "olha...bit.ly",
        ] {
            assert!(hit(&[], &["bit.ly"], text), "{text}");
        }
        for text in [
            "",
            "abit.ly",
            "https://abit.ly/x",
            "bit.lyon",
            "bit.ly.example.com",
            "https://bit.ly.example.com/x",
            "https://bit.ly@google.com/x",
            "https://bit.ly:x@google.com/x",
            "https://google.com/bit.ly",
            "bit ly",
            "fale com ana@bit.ly",
            "https://",
            "http:// bit",
        ] {
            assert!(!hit(&[], &["bit.ly"], text), "{text}");
        }
        // The accented name and its punycode are the same site.
        let site = site("maçã.com").unwrap();
        assert_eq!(site, "xn--ma-tiap.com");
        for text in [
            "https://MAÇÃ.com/x",
            "xn--ma-tiap.com",
            "mac\u{327}a\u{303}.com",
        ] {
            assert!(hit(&[], &[&site], text), "{text}");
        }
        assert!(!hit(&[], &[&site], "maca.com"));
    }

    #[test]
    fn reads_the_site_of_a_list_entry() {
        for value in [
            "site.com",
            " Site.COM ",
            "www.site.com",
            "https://www.site.com/pagina?x=1#y",
            "http://ana@site.com:8080",
            "site.com.",
        ] {
            assert_eq!(site(value).as_deref(), Some("site.com"), "{value}");
        }
        for value in [
            "",
            "site",
            "com.",
            "site .com",
            "ftp://site.com",
            "javascript://site.com",
            "site..com",
            "-a.com",
            "a_b.com",
            "https://",
            "<b>.com",
        ] {
            assert_eq!(site(value), None, "{value}");
        }
    }

    #[test]
    fn long_texts_and_odd_input_are_fine() {
        for text in [
            "a.".repeat(8000),
            "http://".repeat(2000),
            "@".repeat(8000),
            "é.".repeat(4000),
            "<@".repeat(4000),
            "[](https://".repeat(1000),
        ] {
            find(&["x1".into()], &["bit.ly".into()], &text);
        }
    }
}
