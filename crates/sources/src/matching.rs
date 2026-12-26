//! Finds the audio of a track known only by name: searches YouTube and scores the results.

use crate::text::words;
use crate::{ImportTrack, Match, SoundHit};

const MAX_MATCHES: usize = 5;
const MIN_CONFIDENCE: f32 = 0.25;

/// Words that mark a different recording. One that only the result has counts against it, and so
/// does one the track asks for but the result lacks.
const VERSIONS: &[&[&str]] = &[
    &["live", "concert", "tour"],
    &["cover", "covers", "tribute"],
    &["remix", "bootleg", "mashup", "rework"],
    &["sped", "nightcore", "speed", "fast"],
    &["slowed", "reverb", "slow"],
    &["karaoke", "instrumental", "backing"],
    &["acoustic", "unplugged", "piano"],
    &["8d", "bass", "boosted"],
    &["loop", "hour", "hours"],
    &["reaction", "tutorial", "lesson", "parody"],
    &["demo", "rehearsal"],
    &["ai"],
];

/// Words that say nothing about which song it is.
const NOISE: &[&str] = &[
    "official",
    "video",
    "audio",
    "music",
    "lyric",
    "lyrics",
    "visualizer",
    "visualiser",
    "hd",
    "hq",
    "4k",
    "mv",
    "remaster",
    "remastered",
    "version",
    "edit",
    "radio",
    "single",
    "album",
    "explicit",
    "clean",
    "mono",
    "stereo",
    "feat",
    "ft",
    "featuring",
    "with",
    "the",
    "a",
    "and",
    "letra",
    "oficial",
    "from",
    "original",
    "soundtrack",
];

pub(crate) fn search_query(track: &ImportTrack) -> String {
    let title = track.title.trim();
    match track.artist.as_deref().map(str::trim) {
        Some(artist) if !artist.is_empty() => format!("{artist} - {title}"),
        _ => title.to_owned(),
    }
}

/// Best first, without the ones that are clearly something else.
pub(crate) fn rank(track: &ImportTrack, hits: Vec<SoundHit>) -> Vec<Match> {
    let mut matches: Vec<Match> = hits
        .into_iter()
        .map(|hit| Match {
            confidence: score(track, &hit),
            hit,
        })
        .filter(|found| found.confidence >= MIN_CONFIDENCE)
        .collect();
    // Stable, so equal scores keep the order of the search.
    matches.sort_by(|a, b| b.confidence.total_cmp(&a.confidence));
    matches.truncate(MAX_MATCHES);
    matches
}

fn score(track: &ImportTrack, hit: &SoundHit) -> f32 {
    let title = words(&track.title);
    let artist = words(track.artist.as_deref().unwrap_or(""));
    let hit_title = words(&hit.title);
    let hit_author = words(hit.author.as_deref().unwrap_or(""));

    let title_words = meaningful(&title);
    let found = share(&title_words, |word| contains(&hit_title, word));
    // Extra words in the result hint at another song, unless they name the artist.
    let result_words = meaningful(&hit_title);
    let explained = share(&result_words, |word| {
        contains(&title, word) || contains(&artist, word) || contains(&hit_author, word)
    });
    let title_score = found * (0.7 + 0.3 * explained);

    let artist_score = if artist.is_empty() {
        0.5
    } else {
        // One artist out of several is enough: uploads rarely name every guest.
        let names = track.artist.as_deref().unwrap_or("").split([',', '&', ';']);
        let names = names.map(words).filter(|name| !name.is_empty());
        // The artist's own channel beats an upload that only mentions the name.
        let score = |name: Vec<String>| {
            let own = share(&name, |word| is_author(&hit_author, word));
            let mentioned = share(&name, |word| contains(&hit_title, word));
            own.max(mentioned * 0.85)
        };
        names.map(score).fold(0.0, f32::max)
    };

    let duration_score = match (track.duration, hit.duration) {
        (Some(wanted), Some(actual)) => {
            let difference = (wanted - actual).abs();
            (1.0 - (difference - 3.0).max(0.0) / 27.0).max(0.0)
        }
        _ => 0.5,
    };

    let penalty: f32 = VERSIONS
        .iter()
        .map(|kind| {
            let says = |text: &[String]| text.iter().any(|word| kind.contains(&word.as_str()));
            match (says(&title) || says(&artist), says(&hit_title)) {
                (false, true) => 0.55,
                (true, false) => 0.75,
                _ => 1.0,
            }
        })
        .product();

    // A result that lacks the title is not the song, however well the rest fits.
    let base = found * (0.45 * title_score + 0.25 * artist_score + 0.3 * duration_score);
    (base * penalty).clamp(0.0, 1.0)
}

/// Words without the noise, or all of them for songs called "Video" or "The A".
fn meaningful(words: &[String]) -> Vec<String> {
    let kept: Vec<_> = words
        .iter()
        .filter(|word| !NOISE.contains(&word.as_str()))
        .cloned()
        .collect();
    if kept.is_empty() {
        words.to_vec()
    } else {
        kept
    }
}

fn share(words: &[String], test: impl Fn(&str) -> bool) -> f32 {
    if words.is_empty() {
        return 1.0;
    }
    words.iter().filter(|word| test(word)).count() as f32 / words.len() as f32
}

/// Chinese, Japanese and Thai have no spaces, so for them part of a word counts too.
fn contains(words: &[String], wanted: &str) -> bool {
    let whole = words.iter().any(|word| word == wanted);
    whole || !wanted.is_ascii() && words.iter().any(|word| word.contains(wanted))
}

/// Channels often join the words of a name: "TateMcRaeVEVO".
fn is_author(author: &[String], wanted: &str) -> bool {
    contains(author, wanted) || wanted.len() > 2 && author.concat().contains(wanted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SourceId;

    fn track(title: &str, artist: &str, duration: f32) -> ImportTrack {
        ImportTrack {
            title: title.into(),
            artist: (!artist.is_empty()).then(|| artist.into()),
            duration: Some(duration),
            thumbnail: None,
            hit: None,
        }
    }

    fn hit(title: &str, author: &str, duration: f32) -> SoundHit {
        SoundHit {
            source: SourceId::YouTube,
            id: title.into(),
            title: title.into(),
            author: Some(author.into()),
            duration: Some(duration),
            page_url: String::new(),
            audio_url: None,
            thumbnail: None,
            license: None,
        }
    }

    fn best(track: &ImportTrack, hits: Vec<SoundHit>) -> Match {
        rank(track, hits).remove(0)
    }

    #[test]
    fn prefers_the_original_recording() {
        let song = track("Blue Door", "The Lamps", 200.0);
        let found = best(
            &song,
            vec![
                hit(
                    "The Lamps - Blue Door (Live at the Park)",
                    "The Lamps",
                    204.0,
                ),
                hit("Blue Door (sped up)", "The Lamps", 170.0),
                hit("Blue Door - The Lamps cover by Someone", "Someone", 199.0),
                hit(
                    "The Lamps - Blue Door (Official Video)",
                    "TheLampsVEVO",
                    202.0,
                ),
                hit("Blue Door 1 hour loop", "Loops", 3600.0),
            ],
        );
        assert_eq!(found.hit.title, "The Lamps - Blue Door (Official Video)");
        assert!(found.confidence > 0.9, "{}", found.confidence);
    }

    #[test]
    fn keeps_the_version_that_was_asked_for() {
        let song = track("Blue Door - Live", "The Lamps", 204.0);
        let found = best(
            &song,
            vec![
                hit("The Lamps - Blue Door", "The Lamps", 200.0),
                hit("The Lamps - Blue Door (Live)", "The Lamps", 204.0),
            ],
        );
        assert_eq!(found.hit.title, "The Lamps - Blue Door (Live)");
    }

    #[test]
    fn drops_other_songs() {
        let song = track("Blue Door", "The Lamps", 200.0);
        assert!(rank(&song, vec![hit("Red Window", "The Lamps", 200.0)]).is_empty());
    }

    #[test]
    fn ignores_accents_guests_and_missing_details() {
        let song = track("Canción (feat. Otro)", "José, Otro", 180.0);
        let found = best(&song, vec![hit("Jose - Cancion ft. Otro", "Jose", 181.0)]);
        assert!(found.confidence > 0.85, "{}", found.confidence);

        let mut song = track("夜の歌", "", 0.0);
        song.duration = None;
        let found = best(
            &song,
            vec![hit("誰か「夜の歌」Official Music Video", "誰か", 90.0)],
        );
        assert!(found.confidence > 0.5, "{}", found.confidence);
    }

    #[test]
    fn builds_queries() {
        assert_eq!(search_query(&track(" Song ", "A", 1.0)), "A - Song");
        assert_eq!(search_query(&track("Song", "", 1.0)), "Song");
    }
}
