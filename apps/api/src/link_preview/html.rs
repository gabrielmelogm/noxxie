//! The little of a page the previews need: its title, `<meta>` and `<link>`.
//! Reads the source once from start to end, so a hostile page costs no more
//! than its size, and never builds a tree.

/// Most `<meta>` and `<link>` kept from one page.
const MAX_TAGS: usize = 400;

#[derive(Debug, Default)]
pub(super) struct Page {
    title: Option<String>,
    /// `property`, `name` or `itemprop` (lowercase) and `content`.
    metas: Vec<(String, String)>,
    pub links: Vec<Link>,
}

#[derive(Debug, Default)]
pub(super) struct Link {
    /// Lowercase.
    pub rel: String,
    pub href: String,
    /// The first number of `sizes`; 0 when absent.
    pub size: u32,
}

impl Page {
    /// The first of these `<meta>` that says something.
    pub fn meta(&self, names: &[&str]) -> Option<&str> {
        names.iter().find_map(|name| {
            self.metas
                .iter()
                .find(|(key, value)| key == name && !value.trim().is_empty())
                .map(|(_, value)| value.as_str())
        })
    }

    pub fn title(&self) -> Option<&str> {
        self.title.as_deref().filter(|t| !t.trim().is_empty())
    }
}

/// The bytes as text, in the charset of the header or of the page itself.
pub(super) fn decode(bytes: &[u8], charset: Option<&str>) -> String {
    let declared = || {
        let start = String::from_utf8_lossy(&bytes[..bytes.len().min(1024)]).to_ascii_lowercase();
        let (_, rest) = start.split_once("charset=")?;
        let label: String = rest
            .trim_start_matches(['"', '\''])
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':'))
            .collect();
        encoding_rs::Encoding::for_label(label.as_bytes())
    };
    let encoding = charset
        .and_then(|label| encoding_rs::Encoding::for_label(label.as_bytes()))
        .or_else(declared)
        .unwrap_or(encoding_rs::UTF_8);
    encoding.decode(bytes).0.into_owned()
}

/// Where `</name` starts, in any case.
fn closing(html: &str, name: &str) -> Option<usize> {
    let mut from = 0;
    while let Some(at) = html[from..].find("</") {
        let start = from + at;
        let tag = html.as_bytes().get(start + 2..start + 2 + name.len());
        if tag.is_some_and(|tag| tag.eq_ignore_ascii_case(name.as_bytes())) {
            return Some(start);
        }
        from = start + 2;
    }
    None
}

/// The attributes after a tag's name, and what comes after its `>`.
fn attributes(mut rest: &str) -> (Vec<(String, String)>, &str) {
    let mut found = Vec::new();
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '/');
        if rest.is_empty() {
            return (found, "");
        }
        if let Some(after) = rest.strip_prefix('>') {
            return (found, after);
        }
        // A stray `=` is part of the name, so each turn always advances.
        let end = rest
            .char_indices()
            .find(|&(i, c)| {
                (i > 0 && c == '=') || c.is_ascii_whitespace() || matches!(c, '>' | '/')
            })
            .map_or(rest.len(), |(i, _)| i);
        let name = rest[..end].to_ascii_lowercase();
        rest = rest[end..].trim_start();
        let mut value = "";
        if let Some(after) = rest.strip_prefix('=') {
            let after = after.trim_start();
            match after.chars().next() {
                Some(quote @ ('"' | '\'')) => {
                    let inside = &after[1..];
                    let end = inside.find(quote).unwrap_or(inside.len());
                    value = &inside[..end];
                    rest = inside.get(end + 1..).unwrap_or("");
                }
                _ => {
                    let end = after
                        .find(|c: char| c.is_ascii_whitespace() || c == '>')
                        .unwrap_or(after.len());
                    value = &after[..end];
                    rest = &after[end..];
                }
            }
        }
        if found.len() < 32 {
            found.push((name, value.to_owned()));
        }
    }
}

pub(super) fn parse(html: &str) -> Page {
    let mut page = Page::default();
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        rest = &rest[at + 1..];
        if let Some(comment) = rest.strip_prefix("!--") {
            let Some(end) = comment.find("-->") else {
                break;
            };
            rest = &comment[end + 3..];
            continue;
        }
        let end = rest
            .find(|c: char| !c.is_ascii_alphanumeric())
            .unwrap_or(rest.len());
        let name = rest[..end].to_ascii_lowercase();
        if name.is_empty() {
            continue;
        }
        let (attributes, after) = attributes(&rest[end..]);
        rest = after;
        let get = |name: &str| {
            attributes
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| unescape(value))
        };
        match name.as_str() {
            "meta" if page.metas.len() < MAX_TAGS => {
                if let Some(content) = get("content") {
                    // Some sites write Open Graph in `name`.
                    for key in ["property", "name", "itemprop"] {
                        if let Some(key) = get(key) {
                            page.metas
                                .push((key.trim().to_ascii_lowercase(), content.clone()));
                        }
                    }
                }
            }
            "link" if page.links.len() < MAX_TAGS => {
                if let (Some(rel), Some(href)) = (get("rel"), get("href")) {
                    let sizes = get("sizes").unwrap_or_default();
                    page.links.push(Link {
                        rel: rel.to_ascii_lowercase(),
                        href: href.trim().to_owned(),
                        size: sizes
                            .to_ascii_lowercase()
                            .split('x')
                            .next()
                            .and_then(|side| side.trim().parse().ok())
                            .unwrap_or(0),
                    });
                }
            }
            // What is inside is not HTML, or has a <title> of its own.
            "script" | "style" | "textarea" | "svg" | "title" => {
                let Some(end) = closing(rest, &name) else {
                    break;
                };
                if name == "title" && page.title.is_none() {
                    page.title = Some(unescape(&rest[..end]));
                }
                rest = &rest[end..];
            }
            _ => {}
        }
    }
    page
}

/// The text of a piece of HTML: no tags, `<br>` as a line break.
pub(super) fn text(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        let tag = &rest[at + 1..];
        if tag
            .get(..2)
            .is_some_and(|name| name.eq_ignore_ascii_case("br"))
        {
            out.push('\n');
        }
        rest = tag.find('>').map_or("", |end| &tag[end + 1..]);
    }
    out.push_str(rest);
    unescape(&out)
}

/// Named entities found in titles; the rest stays as written.
const ENTITIES: &[(&str, &str)] = &[
    ("amp", "&"),
    ("lt", "<"),
    ("gt", ">"),
    ("quot", "\""),
    ("apos", "'"),
    ("nbsp", " "),
    ("ndash", "–"),
    ("mdash", "—"),
    ("hellip", "…"),
    ("lsquo", "‘"),
    ("rsquo", "’"),
    ("ldquo", "“"),
    ("rdquo", "”"),
    ("laquo", "«"),
    ("raquo", "»"),
    ("middot", "·"),
    ("bull", "•"),
    ("copy", "©"),
    ("reg", "®"),
    ("trade", "™"),
    ("euro", "€"),
    ("ordf", "ª"),
    ("ordm", "º"),
    ("deg", "°"),
    ("aacute", "á"),
    ("agrave", "à"),
    ("acirc", "â"),
    ("atilde", "ã"),
    ("eacute", "é"),
    ("ecirc", "ê"),
    ("iacute", "í"),
    ("oacute", "ó"),
    ("ocirc", "ô"),
    ("otilde", "õ"),
    ("uacute", "ú"),
    ("uuml", "ü"),
    ("ccedil", "ç"),
    ("ntilde", "ñ"),
    ("Aacute", "Á"),
    ("Agrave", "À"),
    ("Acirc", "Â"),
    ("Atilde", "Ã"),
    ("Eacute", "É"),
    ("Ecirc", "Ê"),
    ("Iacute", "Í"),
    ("Oacute", "Ó"),
    ("Ocirc", "Ô"),
    ("Otilde", "Õ"),
    ("Uacute", "Ú"),
    ("Ccedil", "Ç"),
    ("Ntilde", "Ñ"),
];

pub(super) fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        // The longest entity known here is short.
        let end = rest.bytes().take(12).position(|b| b == b';');
        let decoded = end.and_then(|end| {
            let name = &rest[1..end];
            let found = match name.strip_prefix('#') {
                Some(number) => {
                    let code = match number.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok(),
                        None => number.parse().ok(),
                    };
                    code.and_then(char::from_u32).map(String::from)
                }
                None => ENTITIES
                    .iter()
                    .find(|(key, _)| *key == name)
                    .map(|(_, text)| (*text).to_owned()),
            };
            found.map(|text| (text, end + 1))
        });
        match decoded {
            Some((text, used)) => {
                out.push_str(&text);
                rest = &rest[used..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_the_preview_needs() {
        let page = parse(
            r#"<!DOCTYPE html><html><head>
            <!-- <meta property="og:title" content="comentário"> -->
            <script>var a = '<meta property="og:title" content="script">';</script>
            <TITLE lang=pt>P&aacute;gina &amp; cia</TITLE>
            <META content='Um "título"' property=og:title />
            <meta name=description content="Tudo &#x2014; aqui&#33;">
            <meta property="og:image" content="/a.png?x=1&amp;y=2">
            <link rel="Shortcut Icon" href="/i.png" sizes="32x32">
            </head><body><svg><title>Ícone</title></svg>
            <meta itemprop="duration" content="PT3M34S"></body>"#,
        );
        assert_eq!(page.title(), Some("Página & cia"));
        assert_eq!(page.meta(&["og:title"]), Some("Um \"título\""));
        assert_eq!(
            page.meta(&["og:description", "description"]),
            Some("Tudo — aqui!")
        );
        assert_eq!(page.meta(&["og:image"]), Some("/a.png?x=1&y=2"));
        assert_eq!(page.meta(&["duration"]), Some("PT3M34S"));
        assert_eq!(page.links[0].rel, "shortcut icon");
        assert_eq!(
            (page.links[0].href.as_str(), page.links[0].size),
            ("/i.png", 32)
        );
    }

    #[test]
    fn survives_broken_pages() {
        for html in [
            "",
            "<",
            "<<<",
            "<meta",
            "<meta content",
            "<meta content=",
            "<meta content=\"é",
            "<meta =é= ==>",
            "<title>sem fim",
            "<script>",
            "<!--",
            "</",
            "<a é='ç\u{1F600}'><title>ok</title",
            "&#xffffffff; &#; &;",
        ] {
            let page = parse(html);
            assert!(page.meta(&["og:title"]).is_none(), "{html}");
            text(html);
            unescape(html);
        }
        let started = std::time::Instant::now();
        parse(&"<meta ".repeat(300_000));
        parse(&"</a".repeat(300_000));
        parse(&"<!--".repeat(300_000));
        parse(&"<title>".repeat(300_000));
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
    }

    #[test]
    fn decodes_older_charsets() {
        let latin = b"<meta charset=\"iso-8859-1\"><title>Not\xedcia</title>";
        assert_eq!(parse(&decode(latin, None)).title(), Some("Notícia"));
        assert_eq!(decode(b"\xe7", Some("windows-1252")), "ç");
        assert_eq!(decode("ç".as_bytes(), None), "ç");
    }

    #[test]
    fn text_has_no_tags() {
        assert_eq!(
            text("oi <a href=\"x\">@ana</a><br>tudo &lt;b&gt;"),
            "oi @ana\ntudo <b>"
        );
    }
}
