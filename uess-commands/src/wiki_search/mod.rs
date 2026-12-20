use reqwest::Url;
use serde_json::Value;
use serenity::all::{
    Colour, CommandInteraction, CommandOptionType, Context, CreateCommand, CreateCommandOption,
    CreateEmbed, EditInteractionResponse,
};
use std::time::Duration;

const API: &str = "https://wiki.archlinux.org/api.php";
const PAGE_BASE: &str = "https://wiki.archlinux.org/title";
// yoohoo! Arch wiki!
const USER_AGENT: &str = "UESS-bot (https://github.com/brysonak/UESS)";
const MAX_SUMMARY: usize = 1000;

pub fn register() -> CreateCommand {
    CreateCommand::new("wiki-search")
        .description("Search the Arch Wiki")
        .add_option(
            CreateCommandOption::new(CommandOptionType::String, "term", "What to search for")
                .required(true)
                .min_length(1)
                .max_length(200),
        )
        .add_option(CreateCommandOption::new(
            CommandOptionType::Boolean,
            "case-sensitive",
            "Only match page titles with the exact casing (default: false)",
        ))
}

fn pick_title<'a>(titles: &'a [String], term: &str, case_sensitive: bool) -> Option<&'a str> {
    let exact = titles.iter().find(|t| {
        if case_sensitive {
            t.as_str() == term
        } else {
            t.to_lowercase() == term.to_lowercase()
        }
    });
    exact
        .or_else(|| {
            if case_sensitive {
                titles.iter().find(|t| t.contains(term))
            } else {
                titles.first()
            }
        })
        .map(String::as_str)
}

fn strip_tags(html: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    let out = out
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#160;", " ")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&");
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

// from: https://wiki.archlinux.org/title/Category:Languages. If somehow, some new lang appears, this will break (but I doubt that will happen ;)
const TRANSLATIONS: &[&str] = &[
    "العربية",
    "বাংলা",
    "Bosanski",
    "Български",
    "粵語",
    "Català",
    "文言文",
    "简体中文",
    "正體中文",
    "Hrvatski",
    "Čeština",
    "Dansk",
    "Nederlands",
    "Esperanto",
    "Suomi",
    "Français",
    "Deutsch",
    "Ελληνικά",
    "עברית",
    "Magyar",
    "Bahasa Indonesia",
    "Italiano",
    "日本語",
    "한국어",
    "Lietuvių",
    "Norsk Bokmål",
    "فارسی",
    "Polski",
    "Português",
    "Română",
    "Русский",
    "Српски",
    "Slovenčina",
    "Español",
    "Svenska",
    "Тоҷикӣ",
    "ไทย",
    "Türkçe",
    "Українська",
    "Tiếng Việt",
    "Runa simi",
];

fn is_english(title: &str) -> bool {
    !TRANSLATIONS
        .iter()
        .any(|lang| title.ends_with(&format!(" ({lang})")))
}

// This is a really shitty "fix," if something else breaks, just switch to using that scraper crate
fn is_scope_note(text: &str) -> bool {
    ["This article", "This page"]
        .iter()
        .any(|p| text.starts_with(p))
}

fn first_paragraph(html: &str) -> Option<String> {
    let mut fallback = None;
    let mut depth = 0;
    let mut rest = html;
    while let Some(i) = rest.find('<') {
        rest = &rest[i..];
        if rest.starts_with("<div") {
            depth += 1;
        } else if rest.starts_with("</div") {
            depth -= 1;
        } else if depth <= 1 && (rest.starts_with("<p>") || rest.starts_with("<p ")) {
            let body = &rest[rest.find('>')? + 1..];
            let text = strip_tags(body.split("</p>").next()?);
            if is_scope_note(&text) {
                fallback.get_or_insert(text);
            } else if !text.is_empty() {
                return Some(text);
            }
        }
        rest = &rest[1..];
    }
    fallback
}

fn truncate(s: String) -> String {
    match s.char_indices().nth(MAX_SUMMARY) {
        Some((i, _)) => format!("{}…", &s[..i]),
        None => s,
    }
}

fn page_url(title: &str) -> String {
    let mut url = Url::parse(PAGE_BASE).expect("valid base url");
    url.path_segments_mut()
        .expect("base url has a path")
        .extend(title.replace(' ', "_").split('/'));
    url.to_string().replace('(', "%28").replace(')', "%29")
}

async fn api_get(client: &reqwest::Client, params: &[(&str, &str)]) -> Result<Value, String> {
    client
        .get(API)
        .query(params)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())
}

async fn lookup(term: &str, case_sensitive: bool) -> Result<Option<(String, String)>, String> {
    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())?;

    let search = api_get(
        &client,
        &[
            ("action", "query"),
            ("list", "search"),
            ("srsearch", term),
            ("srlimit", "50"),
            ("srprop", ""),
            ("format", "json"),
            ("formatversion", "2"),
        ],
    )
    .await?;

    let titles: Vec<String> = search["query"]["search"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|r| r["title"].as_str())
                .filter(|t| is_english(t))
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();

    let Some(title) = pick_title(&titles, term, case_sensitive) else {
        return Ok(None);
    };

    let parsed = api_get(
        &client,
        &[
            ("action", "parse"),
            ("page", title),
            ("prop", "text"),
            ("section", "0"),
            ("redirects", "1"),
            ("disablelimitreport", "1"),
            ("format", "json"),
            ("formatversion", "2"),
        ],
    )
    .await?;

    let title = parsed["parse"]["title"]
        .as_str()
        .unwrap_or(title)
        .to_string();
    let summary = parsed["parse"]["text"]
        .as_str()
        .and_then(first_paragraph)
        .map(truncate)
        .unwrap_or_else(|| "No summary available.".into());

    Ok(Some((title, summary)))
}

pub async fn run(ctx: &Context, command: &CommandInteraction) {
    // defer because the discord API sucks
    let _ = command.defer(&ctx.http).await;

    let opt = |name: &str| command.data.options.iter().find(|o| o.name == name);
    let term: &str = opt("term")
        .and_then(|o: &serenity::all::CommandDataOption| o.value.as_str())
        .unwrap_or("")
        .trim();
    let case_sensitive: bool = opt("case-sensitive")
        .and_then(|o| o.value.as_bool())
        .unwrap_or(false);

    let response = match lookup(term, case_sensitive).await {
        Ok(Some((title, summary))) => {
            let description = format!(
                "{summary}\n\nYou can read the full page of this term [here]({})",
                page_url(&title)
            );
            EditInteractionResponse::new().embed(
                CreateEmbed::new()
                    .title(title)
                    .description(description)
                    .colour(Colour::new(0x1793D1)),
            )
        }
        Ok(None) => {
            EditInteractionResponse::new().content(format!("No Arch Wiki page found for `{term}`."))
        }
        Err(e) => EditInteractionResponse::new().content(format!("Arch Wiki request failed: {e}")),
    };

    let _ = command.edit_response(&ctx.http, response).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn self_check() {
        let html = r#"<div class="mw-parser-output"><div class="archwiki-template-box"><p><strong>Related articles</strong></p><ul><li>x</li></ul></div><pre>x</pre><p></p><p>This article discusses variables.</p><p class="a"><a href="/title/Pacman">pacman</a> is the &quot;package manager&quot; &amp; more.
</p><p>second</p></div>"#;
        assert_eq!(
            first_paragraph(html).as_deref(),
            Some(r#"pacman is the "package manager" & more."#)
        );

        let titles = vec!["NVIDIA/Tips".to_string(), "NVIDIA".to_string()];
        assert_eq!(pick_title(&titles, "nvidia", false), Some("NVIDIA"));
        assert_eq!(pick_title(&titles, "nvidia", true), None);
        assert_eq!(pick_title(&titles, "Tips", true), Some("NVIDIA/Tips"));

        assert_eq!(
            first_paragraph("<p>This page is a stub.</p>").as_deref(),
            Some("This page is a stub.")
        );

        assert!(is_english("Dell XPS 13 (9360)"));
        assert!(!is_english("Pacman (Español)"));
        assert!(!is_english("NVIDIA/Tips (简体中文)"));
    }
}