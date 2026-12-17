use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImageResult {
    pub title: String,
    pub image_url: String,
    pub thumbnail_url: String,
    pub source_url: String,
    pub provider: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

/// Detects whether a user's prompt is asking JARVIS to search for / find / show / pull up an image.
/// Returns `Some(cleaned_query)` if it is an image search request.
pub fn detect_image_search_intent(prompt: &str) -> Option<String> {
    let raw = prompt.trim();
    if raw.is_empty() {
        return None;
    }
    let lower = raw
        .trim_start_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase();

    // Strip optional wake word prefix ("jarvis,", "hey jarvis ")
    let normalized = lower
        .strip_prefix("hey jarvis")
        .or_else(|| lower.strip_prefix("ok jarvis"))
        .or_else(|| lower.strip_prefix("jarvis"))
        .map(|s| s.trim_start_matches([',', ':', '-', ' ']))
        .unwrap_or(&lower)
        .trim();

    let prefixes = [
        "search for an image of ",
        "search for images of ",
        "search for a picture of ",
        "search for pictures of ",
        "search for a photo of ",
        "search for photos of ",
        "search an image of ",
        "search images of ",
        "search image of ",
        "search image for ",
        "search images for ",
        "image search for ",
        "image search ",
        "find me an image of ",
        "find me images of ",
        "find me a picture of ",
        "find me a photo of ",
        "find an image of ",
        "find images of ",
        "find a picture of ",
        "find pictures of ",
        "find a photo of ",
        "find photos of ",
        "show me an image of ",
        "show me images of ",
        "show me a picture of ",
        "show me pictures of ",
        "show me a photo of ",
        "show me photos of ",
        "show an image of ",
        "show images of ",
        "pull up an image of ",
        "pull up images of ",
        "pull up pictures of ",
        "pull up photos of ",
        "pull up schematics of ",
        "get me an image of ",
        "get an image of ",
        "look up an image of ",
        "look up images of ",
        "fetch an image of ",
    ];

    for p in prefixes {
        if let Some(rest) = normalized.strip_prefix(p) {
            let cleaned = clean_query_tail(rest);
            if !cleaned.is_empty() {
                return Some(cleaned);
            }
        }
    }

    // Flexible heuristic: contains both a search/show verb and an image/photo/picture noun
    let has_image_noun = [
        "image",
        "images",
        "picture",
        "pictures",
        "photo",
        "photos",
        "wallpaper",
        "schematic",
        "schematics",
    ]
    .iter()
    .any(|w| contains_word(normalized, w));

    let has_search_verb = [
        "search", "find", "show", "pull up", "lookup", "look up", "fetch", "get", "locate",
    ]
    .iter()
    .any(|v| normalized.contains(v));

    // Exclude local screen capture commands ("take a screenshot", "capture my screen")
    let is_local_screen = normalized.contains("screenshot") || normalized.contains("my screen");

    if has_image_noun && has_search_verb && !is_local_screen {
        // Extract subject after "of " or "for " or "about "
        for marker in [" image of ", " images of ", " picture of ", " pictures of ", " photo of ", " photos of ", " schematics of ", " for "] {
            if let Some(idx) = normalized.find(marker) {
                let candidate = clean_query_tail(&normalized[idx + marker.len()..]);
                if !candidate.is_empty() && candidate != "an image" && candidate != "images" {
                    return Some(candidate);
                }
            }
        }
        // Fallback: strip filler words
        let stripped = normalized
            .replace("can you", "")
            .replace("could you", "")
            .replace("please", "")
            .replace("search for", "")
            .replace("search", "")
            .replace("find me", "")
            .replace("find", "")
            .replace("show me", "")
            .replace("show", "")
            .replace("an image of", "")
            .replace("images of", "")
            .replace("a picture of", "")
            .replace("pictures of", "")
            .replace("a photo of", "")
            .replace("photos of", "")
            .replace("image", "")
            .replace("picture", "")
            .replace("photo", "");
        let cleaned = clean_query_tail(&stripped);
        if !cleaned.is_empty() {
            return Some(cleaned);
        }
    }

    None
}

fn contains_word(haystack: &str, word: &str) -> bool {
    haystack
        .split(|c: char| !c.is_alphanumeric())
        .any(|tok| tok == word)
}

fn clean_query_tail(s: &str) -> String {
    s.trim()
        .trim_end_matches(['?', '.', '!'])
        .trim_end_matches(" please")
        .trim_end_matches(" for me")
        .trim_matches(['"', '\'', ' '])
        .to_string()
}

/// Extracts any Markdown images `![alt](https://...)` from an LLM response so they also render in the widget
/// and trigger image reply notifications if asked to search for an image.
pub fn extract_markdown_images(text: &str) -> Vec<ImageResult> {
    let mut results = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("![") {
        let after_bang = &rest[start + 2..];
        if let Some(close_alt) = after_bang.find("](") {
            let alt = &after_bang[..close_alt];
            let after_paren = &after_bang[close_alt + 2..];
            if let Some(end_paren) = after_paren.find(')') {
                let url = after_paren[..end_paren].trim();
                if url.starts_with("http://") || url.starts_with("https://") {
                    results.push(ImageResult {
                        title: if alt.trim().is_empty() {
                            "AI Visual Result".to_string()
                        } else {
                            alt.trim().to_string()
                        },
                        image_url: url.to_string(),
                        thumbnail_url: url.to_string(),
                        source_url: url.to_string(),
                        provider: "AI Response".to_string(),
                        width: None,
                        height: None,
                    });
                }
                rest = &after_paren[end_paren + 1..];
                continue;
            }
        }
        rest = &after_bang;
    }
    results
}

/// Multi-source high-resolution live web image search (Wikipedia + Openverse + Wikimedia Commons).
/// Requires ZERO API key and executes concurrently for minimal latency.
pub async fn search_images(
    client: &reqwest::Client,
    query: &str,
    limit: usize,
) -> Result<Vec<ImageResult>, String> {
    let q = query.trim();
    if q.is_empty() {
        return Err("Empty image search query".to_string());
    }

    let (wiki_res, openverse_res, commons_res) = tokio::join!(
        search_wikipedia_pageimages(client, q, 4),
        search_openverse(client, q, limit),
        search_wikimedia_commons(client, q, limit),
    );

    let mut combined = Vec::new();
    let mut seen = HashSet::new();

    for list in [wiki_res, openverse_res, commons_res] {
        if let Ok(items) = list {
            for item in items {
                let lower = item.image_url.to_lowercase();
                if lower.ends_with(".svg") || lower.ends_with(".tif") || lower.ends_with(".tiff") || lower.ends_with(".pdf") {
                    continue;
                }
                if seen.insert(item.image_url.clone()) {
                    combined.push(item);
                    if combined.len() >= limit {
                        return Ok(combined);
                    }
                }
            }
        }
    }

    Ok(combined)
}

async fn search_openverse(
    client: &reqwest::Client,
    query: &str,
    limit: usize,
) -> Result<Vec<ImageResult>, String> {
    let encoded = urlencoding::encode(query);
    let url = format!(
        "https://api.openverse.org/v1/images/?q={}&page_size={}",
        encoded,
        limit.min(12)
    );

    let resp = client.get(&url).send().await.map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("Openverse HTTP {}", resp.status()));
    }
    let val: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    if let Some(arr) = val.get("results").and_then(|r| r.as_array()) {
        for item in arr {
            let img_url = item
                .get("url")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            if img_url.is_empty() {
                continue;
            }
            let thumb = item
                .get("thumbnail")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or(img_url);
            let title = item
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or(query);
            let foreign = item
                .get("foreign_landing_url")
                .and_then(|v| v.as_str())
                .unwrap_or(img_url);
            let source = item
                .get("source")
                .and_then(|v| v.as_str())
                .unwrap_or("openverse");
            out.push(ImageResult {
                title: title.to_string(),
                image_url: img_url.to_string(),
                thumbnail_url: thumb.to_string(),
                source_url: foreign.to_string(),
                provider: format!("Openverse ({})", source),
                width: item.get("width").and_then(|v| v.as_u64()).map(|n| n as u32),
                height: item.get("height").and_then(|v| v.as_u64()).map(|n| n as u32),
            });
        }
    }
    Ok(out)
}

async fn search_wikimedia_commons(
    client: &reqwest::Client,
    query: &str,
    limit: usize,
) -> Result<Vec<ImageResult>, String> {
    let encoded = urlencoding::encode(query);
    let url = format!(
        "https://commons.wikimedia.org/w/api.php?action=query&generator=search&gsrnamespace=6&gsrsearch={}&gsrlimit={}&prop=imageinfo&iiprop=url|size|mime&iiurlwidth=760&format=json",
        encoded,
        limit.min(12)
    );

    let resp = client.get(&url).send().await.map_err(|e| e.to_string())?;
    let val: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    if let Some(pages) = val
        .get("query")
        .and_then(|q| q.get("pages"))
        .and_then(|p| p.as_object())
    {
        for (_id, page) in pages {
            let raw_title = page
                .get("title")
                .and_then(|t| t.as_str())
                .unwrap_or("Commons Visual");
            let clean_title = raw_title
                .strip_prefix("File:")
                .unwrap_or(raw_title)
                .rsplit_once('.')
                .map(|(base, _)| base)
                .unwrap_or(raw_title)
                .replace('_', " ");

            if let Some(info) = page
                .get("imageinfo")
                .and_then(|ii| ii.as_array())
                .and_then(|arr| arr.first())
            {
                let mime = info.get("mime").and_then(|m| m.as_str()).unwrap_or("");
                if !mime.starts_with("image/") || mime.contains("svg") || mime.contains("tiff") {
                    continue;
                }
                let full_url = info.get("url").and_then(|u| u.as_str()).unwrap_or("");
                let thumb_url = info
                    .get("thumburl")
                    .and_then(|u| u.as_str())
                    .unwrap_or(full_url);
                let desc_url = info
                    .get("descriptionurl")
                    .and_then(|u| u.as_str())
                    .unwrap_or(full_url);

                if !full_url.is_empty() {
                    out.push(ImageResult {
                        title: clean_title,
                        image_url: full_url.to_string(),
                        thumbnail_url: thumb_url.to_string(),
                        source_url: desc_url.to_string(),
                        provider: "Wikimedia Commons".to_string(),
                        width: info.get("width").and_then(|v| v.as_u64()).map(|n| n as u32),
                        height: info
                            .get("height")
                            .and_then(|v| v.as_u64())
                            .map(|n| n as u32),
                    });
                }
            }
        }
    }
    Ok(out)
}

async fn search_wikipedia_pageimages(
    client: &reqwest::Client,
    query: &str,
    limit: usize,
) -> Result<Vec<ImageResult>, String> {
    let encoded = urlencoding::encode(query);
    let url = format!(
        "https://en.wikipedia.org/w/api.php?action=query&generator=search&gsrsearch={}&gsrlimit={}&prop=pageimages|info&piprop=original|thumbnail&pithumbsize=760&inprop=url&format=json",
        encoded,
        limit.min(6)
    );

    let resp = client.get(&url).send().await.map_err(|e| e.to_string())?;
    let val: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    if let Some(pages) = val
        .get("query")
        .and_then(|q| q.get("pages"))
        .and_then(|p| p.as_object())
    {
        for (_id, page) in pages {
            let title = page
                .get("title")
                .and_then(|t| t.as_str())
                .unwrap_or(query);
            let page_url = page
                .get("fullurl")
                .and_then(|u| u.as_str())
                .unwrap_or("https://en.wikipedia.org");
            let orig = page
                .get("original")
                .and_then(|o| o.get("source"))
                .and_then(|s| s.as_str());
            let thumb = page
                .get("thumbnail")
                .and_then(|o| o.get("source"))
                .and_then(|s| s.as_str());

            if let Some(img) = orig.or(thumb) {
                out.push(ImageResult {
                    title: title.to_string(),
                    image_url: img.to_string(),
                    thumbnail_url: thumb.unwrap_or(img).to_string(),
                    source_url: page_url.to_string(),
                    provider: "Wikipedia Visuals".to_string(),
                    width: page
                        .get("original")
                        .and_then(|o| o.get("width"))
                        .and_then(|v| v.as_u64())
                        .map(|n| n as u32),
                    height: page
                        .get("original")
                        .and_then(|o| o.get("height"))
                        .and_then(|v| v.as_u64())
                        .map(|n| n as u32),
                });
            }
        }
    }
    Ok(out)
}

pub async fn download_image_to_downloads(
    client: &reqwest::Client,
    image_url: &str,
    title: &str,
) -> Result<String, String> {
    let downloads = dirs::download_dir().unwrap_or_else(|| PathBuf::from("/tmp"));
    let safe_stem: String = title
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .take(48)
        .collect();
    let ext = if image_url.to_lowercase().contains(".png") {
        "png"
    } else if image_url.to_lowercase().contains(".webp") {
        "webp"
    } else {
        "jpg"
    };
    let filename = format!(
        "JARVIS_{}_{}.{}",
        if safe_stem.is_empty() { "recon" } else { &safe_stem },
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() % 100000)
            .unwrap_or(1),
        ext
    );
    let dest = downloads.join(filename);
    let bytes = client
        .get(image_url)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .bytes()
        .await
        .map_err(|e| e.to_string())?;
    tokio::fs::write(&dest, &bytes)
        .await
        .map_err(|e| e.to_string())?;
    Ok(dest.to_string_lossy().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_various_image_search_prompts() {
        assert_eq!(
            detect_image_search_intent("Search for an image of Carina Nebula"),
            Some("carina nebula".to_string())
        );
        assert_eq!(
            detect_image_search_intent("Hey Jarvis, find me pictures of F-22 Raptor?"),
            Some("f-22 raptor".to_string())
        );
        assert_eq!(
            detect_image_search_intent("pull up schematics of a jet turbine"),
            Some("a jet turbine".to_string())
        );
        // Should NOT confuse local screen capture with web image search
        assert_eq!(
            detect_image_search_intent("Take a screenshot of my screen"),
            None
        );
        assert_eq!(detect_image_search_intent("Set volume to 50%"), None);
    }

    #[test]
    fn extracts_markdown_image_replies() {
        let reply = "Here is the visual, sir: ![Tokamak Reactor](https://upload.wikimedia.org/example.jpg)";
        let extracted = extract_markdown_images(reply);
        assert_eq!(extracted.len(), 1);
        assert_eq!(extracted[0].title, "Tokamak Reactor");
        assert_eq!(extracted[0].image_url, "https://upload.wikimedia.org/example.jpg");
    }

    #[tokio::test]
    async fn live_multi_source_image_search_returns_high_res_results() {
        let client = reqwest::Client::builder()
            .user_agent("JARVIS-StarkHUD/7.0 (macOS Test)")
            .timeout(std::time::Duration::from_secs(15))
            .build()
            .unwrap();
        let results = search_images(&client, "Carina Nebula", 4)
            .await
            .expect("image search should succeed");
        assert!(
            !results.is_empty(),
            "Expected live image search results for Carina Nebula"
        );
        assert!(results[0].image_url.starts_with("https://"));
    }
}

