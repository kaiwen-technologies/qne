//! Finds what the content security policy of modules keeps from working. The browser says so only in
//! its console, and the page just does nothing.
//!
//! This is no HTML parser: it reads tags and attributes, which is enough for a hint.

struct Tag<'a> {
    name: String,
    attributes: Vec<(String, &'a str)>,
}

/// Reads one tag after its `<`. Returns what follows it.
fn tag(text: &str) -> Option<(Tag<'_>, &str)> {
    let end = text.find(|c: char| c.is_ascii_whitespace() || matches!(c, '/' | '>'))?;
    let mut tag = Tag {
        name: text[..end].to_ascii_lowercase(),
        attributes: Vec::new(),
    };
    let mut rest = &text[end..];
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '/');
        if let Some(after) = rest.strip_prefix('>') {
            return Some((tag, after));
        }
        let end = rest.find(|c: char| c.is_ascii_whitespace() || matches!(c, '=' | '/' | '>'))?;
        // An `=` where a name should be belongs to the name.
        let end = if end == 0 { 1 } else { end };
        let name = rest[..end].to_ascii_lowercase();
        rest = rest[end..].trim_start();
        let mut value = "";
        if let Some(after) = rest.strip_prefix('=') {
            let after = after.trim_start();
            (value, rest) = match after.chars().next()? {
                quote @ ('"' | '\'') => after[1..].split_once(quote)?,
                _ => after.split_at(after.find(|c: char| c.is_ascii_whitespace() || c == '>')?),
            };
        }
        tag.attributes.push((name, value));
    }
}

/// What the page asks for in vain, each once.
pub fn blocked(page: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut add = |what: String| {
        if !found.contains(&what) {
            found.push(what);
        }
    };
    let mut rest = page;
    while let Some(at) = rest.find('<') {
        rest = &rest[at + 1..];
        if let Some(comment) = rest.strip_prefix("!--") {
            rest = comment.split_once("-->").map_or("", |(_, after)| after);
            continue;
        }
        if !rest.starts_with(|c: char| c.is_ascii_alphabetic()) {
            continue;
        }
        let Some((tag, after)) = tag(rest) else {
            break;
        };
        rest = after;
        let value = |name: &str| {
            (tag.attributes.iter())
                .find(|(n, _)| n == name)
                .map(|(_, v)| *v)
        };
        if tag.name == "script" && value("src").is_none() {
            // Data in a script tag is not run and not blocked.
            let kind = value("type")
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase();
            if matches!(
                kind.as_str(),
                "" | "module" | "text/javascript" | "importmap"
            ) {
                add("scripts inside a page: put them into a file".into());
            }
        }
        if tag.name == "style" || value("style").is_some() {
            add("styles inside a page: put them into a file".into());
        }
        for (name, _) in &tag.attributes {
            if name.len() > 2 && name.starts_with("on") {
                add(format!("the attribute {name}: use addEventListener"));
            }
        }
        // A link to click on is not loaded.
        let loads = match tag.name.as_str() {
            "script" | "img" | "iframe" | "audio" | "video" | "source" => value("src"),
            "link" => {
                let rel = value("rel").unwrap_or_default().to_ascii_lowercase();
                let loaded = ["stylesheet", "icon", "preload", "modulepreload", "manifest"];
                let loads = rel.split_ascii_whitespace().any(|r| loaded.contains(&r));
                value("href").filter(|_| loads)
            }
            _ => None,
        };
        if let Some(address) = loads.map(str::trim) {
            let lower = address.to_ascii_lowercase();
            if ["http:", "https:", "//"]
                .iter()
                .any(|start| lower.starts_with(start))
            {
                add(format!("{address}: files must be in the module"));
            }
        }
        if matches!(tag.name.as_str(), "iframe" | "object" | "embed" | "base") {
            add(format!("<{}>", tag.name));
        }
        // Many forms only group what a script reads, and those work.
        if tag.name == "form" && (value("action").is_some() || value("method").is_some()) {
            add("sending a form: read it in a script".into());
        }
        // What is inside is not HTML.
        if matches!(tag.name.as_str(), "script" | "style" | "textarea" | "title") {
            let end = format!("</{}", tag.name);
            let lower = rest.to_ascii_lowercase();
            rest = lower.find(&end).map_or("", |at| &rest[at..]);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::blocked;

    #[test]
    fn what_works_is_not_reported() {
        let page = r##"<!doctype html><html lang="en"><!-- <script>old()</script> <p onclick="x"> -->
            <title>a <b onclick="x"></title><link rel="stylesheet" href="style.css">
            <script type="module" src="main.js">if (a < b) { "<style>" }</script>
            <script type="application/json">{"a": "<style>"}</script>
            <img src=a.png alt="1 > 0"><input disabled/><br/>
            <link rel="canonical" href="https://example.com"><form><button type="button"></form>
            <a href="https://example.com">1 < 2</a><p data-on="onclick=x">only online</p>"##;
        assert_eq!(blocked(page), [""; 0]);
    }

    #[test]
    fn what_the_policy_blocks_is_reported() {
        for (page, part) in [
            ("<script>x()</script>", "scripts inside"),
            ("<SCRIPT TYPE='module'>x()</SCRIPT>", "scripts inside"),
            ("<style>a{}</style>", "styles inside"),
            ("<p style='color: red'>", "styles inside"),
            ("<button\nonclick = go()>", "onclick"),
            ("<img src='a.png' onerror='x'/>", "onerror"),
            (
                "<script src='https://example.com/a.js'></script>",
                "https://example.com/a.js",
            ),
            (
                "<link href=//example.com/a.css rel=stylesheet>",
                "//example.com/a.css",
            ),
            ("<iframe src='a.html'></iframe>", "<iframe>"),
            ("<form action=a.html><input></form>", "sending a form"),
            ("<form method='post'></form>", "sending a form"),
            ("<title>x</title><script>x()</script>", "scripts inside"),
        ] {
            let found = blocked(page);
            assert!(
                found.len() == 1 && found[0].contains(part),
                "{page}: {found:?}"
            );
        }
    }

    #[test]
    fn broken_pages_end() {
        for page in [
            "<",
            "<a",
            "<a b",
            "<a b=",
            "<a b='",
            "<a = =",
            "<a =>",
            "<!--",
            "<script>",
            "<é",
            "<a é='ş'><script>İ",
        ] {
            blocked(page);
        }
    }
}
