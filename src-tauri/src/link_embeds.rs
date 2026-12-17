use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::time::Duration;
use tokio::task::JoinSet;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinkEmbed {
    pub url: String,
    pub title: String,
    pub description: String,
    pub domain: String,
    pub image_url: Option<String>,
    pub embed_kind: String, // "youtube" | "spotify" | "article"
    pub embed_url: Option<String>,
}

/// Extracts clean http/https URLs from prose and markdown links `[label](url)`,
/// excluding direct image URLs already handled by visual recon, capped at 3 unique URLs.
pub fn extract_urls(text: &str) -> Vec<String> {
    let mut urls = Vec::new();
    let mut seen = HashSet::new();

    for token in text.split_whitespace() {
        // Handle markdown `[label](https://...)` or bare `https://...`
        let mut rest = token;
        while let Some(idx) = rest.find("http://").or_else(|| rest.find("https://")) {
            let candidate_slice = &rest[idx..];
            let end_idx = candidate_slice
                .find(|c: char| matches!(c, ')' | ']' | '"' | '\'' | '<' | '>' | '`' | '\n' | '\r'))
                .unwrap_or(candidate_slice.len());
            let cleaned = candidate_slice[..end_idx]
                .trim_end_matches(|c: char| matches!(c, '.' | ',' | ';' | ':' | '!' | '?' | ')'));

            if (cleaned.starts_with("https://") || cleaned.starts_with("http://"))
                && cleaned.len() > 10
                && !is_direct_image_url(cleaned)
                && seen.insert(cleaned.to_string())
            {
                urls.push(cleaned.to_string());
                if urls.len() >= 3 {
                    return urls;
                }
            }

            if end_idx >= candidate_slice.len() {
                break;
            }
            rest = &candidate_slice[end_idx..];
        }
    }

    urls
}

fn is_direct_image_url(url: &str) -> bool {
    let base = url.split('?').next().unwrap_or(url).to_lowercase();
    base.ends_with(".jpg")
        || base.ends_with(".jpeg")
        || base.ends_with(".png")
        || base.ends_with(".webp")
        || base.ends_with(".gif")
        || base.ends_with(".svg")
}

pub fn extract_domain(url: &str) -> String {
    let without_scheme = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    let host = without_scheme.split('/').next().unwrap_or(without_scheme);
    host.strip_prefix("www.").unwrap_or(host).to_string()
}

pub fn parse_youtube_id(url: &str) -> Option<String> {
    let lower = url.to_lowercase();
    if !(lower.contains("youtube.com") || lower.contains("youtu.be")) {
        return None;
    }

    if let Some(idx) = lower.find("youtu.be/") {
        let rest = &url[idx + "youtu.be/".len()..];
        let id = rest.split(['?', '&', '#', '/']).next().unwrap_or("").trim();
        if is_valid_yt_id(id) {
            return Some(id.to_string());
        }
    }

    for marker in ["/shorts/", "/embed/", "/live/"] {
        if let Some(idx) = lower.find(marker) {
            let rest = &url[idx + marker.len()..];
            let id = rest.split(['?', '&', '#', '/']).next().unwrap_or("").trim();
            if is_valid_yt_id(id) {
                return Some(id.to_string());
            }
        }
    }

    if let Some((_, query)) = url.split_once('?') {
        for pair in query.split('&') {
            if let Some(val) = pair.strip_prefix("v=") {
                let id = val.split('#').next().unwrap_or("").trim();
                if is_valid_yt_id(id) {
                    return Some(id.to_string());
                }
            }
        }
    }

    None
}

fn is_valid_yt_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() >= 8
        && id.len() <= 20
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

pub fn parse_spotify_embed(url: &str) -> Option<String> {
    let idx = url.to_lowercase().find("open.spotify.com/")?;
    let rest = &url[idx + "open.spotify.com/".len()..];
    let clean_path = rest.split(['?', '#']).next().unwrap_or("");
    let mut parts = clean_path.split('/').filter(|p| !p.is_empty());
    let mut kind = parts.next()?;
    if kind.starts_with("intl-") {
        kind = parts.next()?;
    }
    let id = parts.next()?;
    if matches!(kind, "track" | "album" | "playlist" | "episode" | "show") && !id.is_empty() {
        Some(format!(
            "https://open.spotify.com/embed/{}/{}?utm_source=generator&theme=0",
            kind, id
        ))
    } else {
        None
    }
}

/// Resolves up to 3 URLs concurrently into rich LinkEmbed cards within a strict 2.2s timeout per URL.
pub async fn resolve_embeds(client: &reqwest::Client, urls: Vec<String>) -> Vec<LinkEmbed> {
    let mut indexed = Vec::new();
    let mut seen = HashSet::new();
    for u in urls {
        if seen.insert(u.clone()) {
            indexed.push(u);
            if indexed.len() >= 3 {
                break;
            }
        }
    }

    let mut set = JoinSet::new();
    for (idx, url) in indexed.into_iter().enumerate() {
        let c = client.clone();
        set.spawn(async move {
            let resolved = tokio::time::timeout(
                Duration::from_millis(2200),
                resolve_single_embed(&c, url.clone()),
            )
            .await
            .unwrap_or_else(|_| fallback_embed(&url));
            (idx, resolved)
        });
    }

    let mut results = Vec::new();
    while let Some(res) = set.join_next().await {
        if let Ok(pair) = res {
            results.push(pair);
        }
    }
    results.sort_by_key(|(idx, _)| *idx);
    results.into_iter().map(|(_, embed)| embed).collect()
}

fn fallback_embed(url: &str) -> LinkEmbed {
    let domain = extract_domain(url);
    LinkEmbed {
        url: url.to_string(),
        title: domain.clone(),
        description: url.to_string(),
        domain,
        image_url: None,
        embed_kind: "article".to_string(),
        embed_url: None,
    }
}

async fn resolve_single_embed(client: &reqwest::Client, url: String) -> LinkEmbed {
    let domain = extract_domain(&url);

    // 1. YouTube video embed
    if let Some(yt_id) = parse_youtube_id(&url) {
        let oembed_url = format!(
            "https://www.youtube.com/oembed?url={}&format=json",
            urlencoding::encode(&url)
        );
        let mut title = "YouTube Video".to_string();
        let mut author = "youtube.com".to_string();
        if let Ok(resp) = client.get(&oembed_url).send().await {
            if let Ok(val) = resp.json::<serde_json::Value>().await {
                if let Some(t) = val.get("title").and_then(|v| v.as_str()) {
                    if !t.trim().is_empty() {
                        title = t.trim().to_string();
                    }
                }
                if let Some(a) = val.get("author_name").and_then(|v| v.as_str()) {
                    if !a.trim().is_empty() {
                        author = format!("{} · youtube.com", a.trim());
                    }
                }
            }
        }
        return LinkEmbed {
            url,
            title,
            description: author,
            domain: "youtube.com".to_string(),
            image_url: Some(format!("https://i.ytimg.com/vi/{}/hqdefault.jpg", yt_id)),
            embed_kind: "youtube".to_string(),
            embed_url: Some(format!(
                "https://www.youtube-nocookie.com/embed/{}?autoplay=1",
                yt_id
            )),
        };
    }

    // 2. Spotify embed
    if let Some(embed_url) = parse_spotify_embed(&url) {
        let oembed_url = format!(
            "https://open.spotify.com/oembed?url={}",
            urlencoding::encode(&url)
        );
        let mut title = "Spotify Audio".to_string();
        let mut thumb = None;
        if let Ok(resp) = client.get(&oembed_url).send().await {
            if let Ok(val) = resp.json::<serde_json::Value>().await {
                if let Some(t) = val.get("title").and_then(|v| v.as_str()) {
                    if !t.trim().is_empty() {
                        title = t.trim().to_string();
                    }
                }
                thumb = val
                    .get("thumbnail_url")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
            }
        }
        return LinkEmbed {
            url,
            title,
            description: "Embedded Spotify player".to_string(),
            domain: "open.spotify.com".to_string(),
            image_url: thumb,
            embed_kind: "spotify".to_string(),
            embed_url: Some(embed_url),
        };
    }

    // 3. General OpenGraph / HTML Meta Preview
    if let Ok(mut resp) = client.get(&url).send().await {
        if resp.status().is_success() {
            let mut bytes = Vec::with_capacity(65536);
            while bytes.len() < 65536 {
                match resp.chunk().await {
                    Ok(Some(chunk)) => {
                        let remaining = 65536 - bytes.len();
                        let take = chunk.len().min(remaining);
                        bytes.extend_from_slice(&chunk[..take]);
                        if chunk.len() >= remaining {
                            break;
                        }
                    }
                    _ => break,
                }
            }
            let html = String::from_utf8_lossy(&bytes);
            return parse_og_from_html(&url, &domain, &html);
        }
    }

    fallback_embed(&url)
}

pub fn parse_og_from_html(url: &str, domain: &str, html: &str) -> LinkEmbed {
    let og_title = extract_meta_content(html, "property", "og:title")
        .or_else(|| extract_meta_content(html, "name", "twitter:title"))
        .or_else(|| extract_html_title(html));

    let og_desc = extract_meta_content(html, "property", "og:description")
        .or_else(|| extract_meta_content(html, "name", "twitter:description"))
        .or_else(|| extract_meta_content(html, "name", "description"));

    let og_image = extract_meta_content(html, "property", "og:image")
        .or_else(|| extract_meta_content(html, "name", "twitter:image"))
        .map(|img| resolve_relative_url(url, &img));

    LinkEmbed {
        url: url.to_string(),
        title: og_title
            .map(|s| decode_html_entities(&s))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| domain.to_string()),
        description: og_desc
            .map(|s| decode_html_entities(&s))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| url.to_string()),
        domain: domain.to_string(),
        image_url: og_image,
        embed_kind: "article".to_string(),
        embed_url: None,
    }
}

fn resolve_relative_url(base_url: &str, raw_img: &str) -> String {
    let img = decode_html_entities(raw_img).trim().to_string();
    if img.starts_with("http://") || img.starts_with("https://") {
        return img;
    }
    if img.starts_with("//") {
        return format!("https:{}", img);
    }
    if img.starts_with('/') {
        let scheme = if base_url.starts_with("http://") {
            "http://"
        } else {
            "https://"
        };
        let host = base_url
            .strip_prefix("https://")
            .or_else(|| base_url.strip_prefix("http://"))
            .unwrap_or("")
            .split('/')
            .next()
            .unwrap_or("");
        if !host.is_empty() {
            return format!("{}{}{}", scheme, host, img);
        }
    }
    img
}

fn extract_meta_content(html: &str, attr_key: &str, attr_val: &str) -> Option<String> {
    let lower = html.to_lowercase();
    let mut search_pos = 0;
    while let Some(rel_idx) = lower[search_pos..].find("<meta") {
        let tag_start = search_pos + rel_idx;
        let tag_end = match lower[tag_start..].find('>') {
            Some(e) => tag_start + e + 1,
            None => break,
        };
        let tag_raw = &html[tag_start..tag_end];
        let tag_low = &lower[tag_start..tag_end];

        let p1 = format!("{}=\"{}\"", attr_key, attr_val);
        let p2 = format!("{}='{}'", attr_key, attr_val);
        if tag_low.contains(&p1) || tag_low.contains(&p2) {
            if let Some(content) = extract_attr_value(tag_raw, tag_low, "content") {
                if !content.trim().is_empty() {
                    return Some(content.trim().to_string());
                }
            }
        }
        search_pos = tag_end;
    }
    None
}

fn extract_attr_value(tag_raw: &str, tag_low: &str, attr_name: &str) -> Option<String> {
    for quote in ['"', '\''] {
        let needle = format!("{}={}", attr_name, quote);
        if let Some(pos) = tag_low.find(&needle) {
            let val_start = pos + needle.len();
            if let Some(rel_end) = tag_raw[val_start..].find(quote) {
                return Some(tag_raw[val_start..val_start + rel_end].to_string());
            }
        }
    }
    None
}

fn extract_html_title(html: &str) -> Option<String> {
    let lower = html.to_lowercase();
    let start = lower.find("<title")?;
    let gt = lower[start..].find('>')?;
    let content_start = start + gt + 1;
    let end = lower[content_start..].find("</title>")?;
    let title = html[content_start..content_start + end].trim();
    if title.is_empty() {
        None
    } else {
        Some(title.to_string())
    }
}

fn decode_html_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_urls_from_prose_and_markdown_excluding_images() {
        let text = "Check [Tauri Docs](https://v2.tauri.app/start/) and https://youtu.be/dQw4w9WgXcQ. Also ignore https://example.com/pic.png!";
        let urls = extract_urls(text);
        assert_eq!(
            urls,
            vec![
                "https://v2.tauri.app/start/".to_string(),
                "https://youtu.be/dQw4w9WgXcQ".to_string()
            ]
        );
    }

    #[test]
    fn parses_youtube_variants() {
        assert_eq!(
            parse_youtube_id("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=5s"),
            Some("dQw4w9WgXcQ".to_string())
        );
        assert_eq!(
            parse_youtube_id("https://youtu.be/abc123XYZ00"),
            Some("abc123XYZ00".to_string())
        );
        assert_eq!(
            parse_youtube_id("https://youtube.com/shorts/shortVid999"),
            Some("shortVid999".to_string())
        );
        assert_eq!(parse_youtube_id("https://example.com/watch?v=123"), None);
    }

    #[test]
    fn parses_spotify_embeds() {
        assert_eq!(
            parse_spotify_embed("https://open.spotify.com/track/4cOdK2wGLETKBW3PvgPWqT?si=123"),
            Some("https://open.spotify.com/embed/track/4cOdK2wGLETKBW3PvgPWqT?utm_source=generator&theme=0".to_string())
        );
        assert_eq!(
            parse_spotify_embed("https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M"),
            Some("https://open.spotify.com/embed/playlist/37i9dQZF1DXcBWIGoYBM5M?utm_source=generator&theme=0".to_string())
        );
    }

    #[test]
    fn parses_opengraph_meta_from_html() {
        let html = r#"
        <html><head>
        <meta property="og:title" content="Tauri 2.0 &amp; Rust" />
        <meta property="og:description" content="Build smaller, faster apps." />
        <meta property="og:image" content="/assets/og.png" />
        <title>Fallback</title>
        </head></html>
        "#;
        let embed = parse_og_from_html("https://v2.tauri.app/blog", "v2.tauri.app", html);
        assert_eq!(embed.title, "Tauri 2.0 & Rust");
        assert_eq!(embed.description, "Build smaller, faster apps.");
        assert_eq!(
            embed.image_url,
            Some("https://v2.tauri.app/assets/og.png".to_string())
        );
        assert_eq!(embed.embed_kind, "article");
    }
}
