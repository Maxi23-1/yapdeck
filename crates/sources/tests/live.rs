//! Talks to the real sites, so it is skipped by default and may fail when one of them is down:
//!
//! ```text
//! cargo test -p yapdeck-sources --test live -- --ignored
//! ```
//!
//! Tools and downloads go to `yapdeck-live` in the system's temporary folder.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use yapdeck_sources::{
    ImportTrack, LinkImport, LinkKind, SoundHit, SourceError, SourceId, Sources,
};

/// Sources whose audio comes from YouTube.
const ONLY_NAMES: [SourceId; 3] = [SourceId::Spotify, SourceId::Tidal, SourceId::Deezer];

fn folder() -> PathBuf {
    std::env::temp_dir().join("yapdeck-live")
}

fn app() -> Sources {
    Sources::new(folder())
}

/// Searches, downloads the shortest result and checks that it is a real file.
async fn search_and_fetch(app: &Sources, source: SourceId, query: &str) {
    let started = Instant::now();
    let page = app.search(source, query, 1).await.unwrap();
    let searched = started.elapsed();
    let length = |duration: Option<f32>| duration.unwrap_or(f32::MAX);
    let hit = page
        .hits
        .iter()
        // Of songs, the first: the shortest are imitations that nobody else has.
        .take(if ONLY_NAMES.contains(&source) { 1 } else { 100 })
        .min_by(|a, b| length(a.duration).total_cmp(&length(b.duration)))
        .expect("no results");

    let progress = AtomicU32::new(0);
    let dir = folder().join(format!("{source:?}"));
    let report = |fraction: f32| progress.store(fraction.to_bits(), Ordering::Relaxed);
    let fetched = app.fetch(hit, &dir, report).await.unwrap();
    let size = std::fs::metadata(&fetched.path).unwrap().len();
    let total = started.elapsed();
    println!("{source:?}: search {searched:.1?}, total {total:.1?}, {size} bytes");
    assert!(size > 1000);
    assert_eq!(f32::from_bits(progress.into_inner()), 1.0);
    assert!(fetched.path.starts_with(&dir));
    std::fs::remove_file(fetched.path).unwrap();
}

async fn resolve(link: &str, service: &str, kind: LinkKind, at_least: usize) -> LinkImport {
    let import = app().resolve(link, |_| ()).await.unwrap();
    assert_eq!(import.service, service);
    assert_eq!(import.kind, kind);
    assert!(import.tracks.len() >= at_least, "{}", import.tracks.len());
    assert!(import.tracks.iter().all(|track| !track.title.is_empty()));
    import
}

#[tokio::test]
#[ignore = "needs the network"]
async fn sites_without_tools() {
    let app = app();
    search_and_fetch(&app, SourceId::MyInstants, "air horn").await;
    search_and_fetch(&app, SourceId::Voicemod, "air horn").await;
    search_and_fetch(&app, SourceId::TikTok, "vine boom").await;
    search_and_fetch(&app, SourceId::SoundCloud, "air horn sound").await;
    search_and_fetch(&app, SourceId::YouTube, "air horn sound effect").await;
    search_and_fetch(&app, SourceId::YouTubeMusic, "bad bunny dtmf").await;
    for source in ONLY_NAMES {
        search_and_fetch(&app, source, "daft punk one more time").await;
    }
}

/// Searching again and importing several at once used to get YouTube to refuse.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the network"]
async fn youtube_keeps_working() {
    let dir = folder().join("many");
    // Without the tools, so that they cannot hide a refusal.
    let app = Sources::new(folder().join("without-tools"));
    let mut hits = Vec::new();
    for query in ["vine boom", "bad bunny", "bruh sound", "daft punk"] {
        // Whole songs, because short sounds arrive even when the rest is refused.
        let source = [SourceId::YouTube, SourceId::YouTubeMusic][hits.len() / 3 % 2];
        let page = app.search(source, query, 1).await.unwrap();
        let fits = |hit: &SoundHit| hit.duration.is_some_and(|seconds| seconds < 300.0);
        hits.extend(page.hits.into_iter().filter(fits).take(3));
    }
    let downloads = hits.into_iter().map(|hit| {
        let (app, dir) = (app.clone(), dir.clone());
        tokio::spawn(async move { app.fetch(&hit, &dir, |_| ()).await.map(drop) })
    });
    for download in downloads.collect::<Vec<_>>() {
        assert_eq!(download.await.unwrap(), Ok(()));
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
#[ignore = "needs the network"]
async fn installs_the_tools() {
    let status = app().install_tools(|_| ()).await.unwrap();
    assert!(status.ready, "{status:?}");
}

#[tokio::test]
#[ignore = "needs the network"]
async fn pages_and_trending() {
    let app = app();
    for source in [
        SourceId::YouTube,
        SourceId::MyInstants,
        SourceId::TikTok,
        SourceId::Voicemod,
        SourceId::SoundCloud,
        SourceId::YouTubeMusic,
        SourceId::Spotify,
        SourceId::Tidal,
        SourceId::Deezer,
    ] {
        let first = app.search(source, "horn", 1).await.unwrap();
        let next = first.next.expect("no second page");
        let second = app.search(source, "horn", next).await.unwrap();
        assert!(!second.hits.is_empty(), "{source:?}");
        assert!(
            // Now and then a site repeats one.
            second
                .hits
                .iter()
                .filter(|hit| first.hits.iter().all(|known| known.id != hit.id))
                .count()
                > second.hits.len() / 2,
            "{source:?}"
        );
    }
    for source in [
        SourceId::MyInstants,
        SourceId::TikTok,
        SourceId::Voicemod,
        SourceId::Spotify,
        SourceId::Tidal,
        SourceId::Deezer,
    ] {
        let hits = app.trending(source, 1).await.unwrap().hits;
        assert!(!hits.is_empty(), "{source:?}");
        assert!(hits.iter().any(|hit| hit.thumbnail.is_some()), "{source:?}");
    }
}

#[tokio::test]
#[ignore = "needs the network"]
async fn track_lists() {
    use LinkKind::{Playlist, Single};
    let list = "https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M";
    resolve(list, "Spotify", Playlist, 20).await;
    let track = "https://open.spotify.com/track/11dFghVXANMlKmJXsNCbNl";
    resolve(track, "Spotify", Single, 1).await;
    let album = "https://www.deezer.com/en/album/302127";
    assert!(!resolve(album, "Deezer", Playlist, 14).await.truncated);
    let album = "https://music.apple.com/us/album/merry-christmas/585972750";
    resolve(album, "Apple Music", Playlist, 10).await;
    let album = "https://tidal.com/browse/album/58990510";
    resolve(album, "TIDAL", Playlist, 12).await;
}

#[tokio::test]
#[ignore = "needs the network"]
async fn matches_a_song() {
    let track = ImportTrack {
        title: "Never Gonna Give You Up".into(),
        artist: Some("Rick Astley".into()),
        duration: Some(213.0),
        thumbnail: None,
        hit: None,
    };
    let matches = app().match_track(&track).await.unwrap();
    assert!(matches[0].confidence > 0.9, "{matches:?}");
    assert!(matches[0].hit.title.contains("Never Gonna"));
}

#[tokio::test]
#[ignore = "needs the network"]
async fn refuses_redirects_to_private_addresses() {
    // Public names that resolve to 127.0.0.1.
    for link in [
        "https://localtest.me/a.mp3",
        "https://127.0.0.1.nip.io/a.mp3",
    ] {
        let result = app().resolve(link, |_| ()).await;
        let expected = SourceError::Unsupported("not a public https link".into());
        assert_eq!(result, Err(expected), "{link}");
    }
}

#[tokio::test]
#[ignore = "needs the network"]
async fn cancelling_leaves_nothing_behind() {
    let app = app();
    for source in [SourceId::SoundCloud, SourceId::YouTubeMusic] {
        let page = app.search(source, "rain", 1).await.unwrap();
        let length = |hit: &&SoundHit| hit.duration.unwrap_or(0.0) as u32;
        let songs = page
            .hits
            .iter()
            .filter(|hit| (60..1800).contains(&length(hit)));
        let longest = songs.max_by_key(length).unwrap();
        let dir = folder().join("cancelled");
        let begun = tokio::sync::Notify::new();
        tokio::select! {
            result = app.fetch(longest, &dir, |_| begun.notify_one()) => {
                panic!("{source:?} finished: {result:?}")
            }
            () = begun.notified() => {}
        }
        std::thread::sleep(Duration::from_millis(1500));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "{source:?}");
    }
}
