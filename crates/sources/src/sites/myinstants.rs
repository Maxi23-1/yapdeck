use reqwest::Url;

use super::{host_is, path_parts, with_query, Context, Counter, LinkReader, Site, Task};
use crate::net::parse_public;
use crate::text::{between, decode_entities};
use crate::{LinkImport, SearchPage, SoundHit, SourceError, SourceId, SourceInfo};

const NAME: &str = "MyInstants";
const SITE: &str = "https://www.myinstants.com";
/// Pages do not say whether there is another one, but only the last is shorter.
const PAGE_SIZE: usize = 36;

pub(super) struct MyInstants;

impl Site for MyInstants {
    fn info(&self) -> SourceInfo {
        SourceInfo {
            id: SourceId::MyInstants,
            name: NAME,
            needs_tools: false,
            has_trending: true,
        }
    }

    fn search<'a>(&'a self, ctx: &'a Context, query: &'a str, page: u32) -> Task<'a, SearchPage> {
        let number = page.to_string();
        let url = with_query(
            &format!("{SITE}/en/search/"),
            &[("name", query), ("page", &number)],
        );
        Box::pin(load(ctx, url, page))
    }

    fn trending<'a>(&'a self, ctx: &'a Context, page: u32) -> Task<'a, SearchPage> {
        let number = page.to_string();
        let url = with_query(&format!("{SITE}/en/trending/us/"), &[("page", &number)]);
        Box::pin(load(ctx, url, page))
    }
}

async fn load(ctx: &Context, url: Url, page: u32) -> Result<SearchPage, SourceError> {
    let html = match ctx.http.text(&url).await {
        // Going past the last page is a 404, and so is a search without results.
        Err(SourceError::NotFound) => return Ok(SearchPage::default()),
        result => result?,
    };
    let hits = parse_buttons(&html);
    if hits.is_empty() && !html.contains("myinstants") {
        return Err(SourceError::Changed(NAME.into()));
    }
    Ok(SearchPage {
        next: (hits.len() >= PAGE_SIZE).then_some(page + 1),
        hits,
    })
}

fn parse_buttons(html: &str) -> Vec<SoundHit> {
    let blocks = html.split("<div class=\"instant\">").skip(1);
    blocks.filter_map(parse_button).collect()
}

fn parse_button(block: &str) -> Option<SoundHit> {
    let audio = between(block, "play('", "'")?;
    let link = &block[block.find("<a href=\"")?..];
    let page = between(link, "<a href=\"", "\"")?;
    let title = between(link, ">", "<")?;
    hit(page, audio, title)
}

fn hit(page: &str, audio: &str, title: &str) -> Option<SoundHit> {
    let site = Url::parse(SITE).ok()?;
    let page = site.join(&decode_entities(page)).ok()?;
    let title = decode_entities(title);
    Some(SoundHit {
        source: SourceId::MyInstants,
        id: path_parts(&page).last()?.to_string(),
        title: title.trim().to_owned(),
        author: None,
        duration: None,
        page_url: page.into(),
        audio_url: Some(site.join(&decode_entities(audio)).ok()?.into()),
        thumbnail: None,
        license: None,
    })
}

impl LinkReader for MyInstants {
    fn accepts(&self, url: &Url) -> bool {
        host_is(url, "myinstants.com") && path_parts(url).contains(&"instant")
    }

    fn read<'a>(&'a self, ctx: &'a Context, url: &'a Url, _: Counter<'a>) -> Task<'a, LinkImport> {
        Box::pin(async move {
            let html = ctx.http.text(&parse_public(url.as_str())?).await?;
            let audio = between(&html, "property=\"og:audio\" content=\"", "\"")
                .or_else(|| between(&html, "play('", "'"));
            let title = between(&html, "id=\"instant-page-title\">", "<");
            let hit = audio
                .zip(title)
                .and_then(|(audio, title)| hit(url.path(), audio, title));
            let hit = hit.ok_or_else(|| SourceError::Changed(NAME.into()))?;
            Ok(LinkImport::single(NAME, hit))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_buttons() {
        let html = r#"<a href="/x">menu</a>
            <div class="instant">
              <button onclick="play('/media/sounds/horn.mp3', 'loader-1', 'horn-1')"></button>
              <a href="/en/instant/horn-1/" class="instant-link">Horn &amp; bell&#39;s</a>
            </div>
            <div class="instant"><a href="/en/instant/broken/">No sound</a></div>"#;
        let hits = parse_buttons(html);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, "horn-1");
        assert_eq!(hits[0].title, "Horn & bell's");
        assert_eq!(
            hits[0].audio_url.as_deref(),
            Some("https://www.myinstants.com/media/sounds/horn.mp3")
        );
        assert_eq!(
            hits[0].page_url,
            "https://www.myinstants.com/en/instant/horn-1/"
        );
    }
}
