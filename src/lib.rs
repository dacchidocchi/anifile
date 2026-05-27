//! Resolves anime episode files from indexed collections.
//!
//! Filenames are parsed with [`anitomy`](https://github.com/Rapptz/anitomy-rs) to extract title, season, and episode metadata,
//! which is then matched against a [`Searcher`] to confirm the correct series before
//! returning the file's index within the collection.

use std::collections::HashMap;
use std::future::Future;

use anitomy::ElementKind;

// TODO: implement multi-file selection with quality filtering options
// find_episode currently returns a single file index per episode, but multiple indices could be
// returned for the same episode (e.g. different qualities); configuration options would be needed
// to control selection, such as best quality, a specific quality tier, lowest quality, or other criteria

// TODO: try to extract season information from parent directories when not present in filename
// (e.g., "Season 1/Episode 01.mkv" should extract season from directory path)
// currently only parses the filename, which may cause ambiguous series matching across seasons

const NOT_EPISODE_TYPES: [&str; 10] = [
    "op", "opening", "ncop", "ed", "ending", "nced", "pv", "preview", "trailer", "cm",
];

/// A single page of search results, along with a flag indicating whether more pages exist.
pub struct SearchPage<T> {
    pub items: Vec<T>,
    pub has_next_page: bool,
}

/// An anime series entry returned by a [`Searcher`].
pub trait Series {
    /// Returns the unique identifier for this series as defined by the metadata provider.
    fn id(&self) -> &str;
}

/// A metadata provider capable of searching for anime series by title.
pub trait Searcher {
    type Series: Series;

    /// Searches for series matching `query` on the given `page`.
    /// Passing `None` for page typically defaults to the first page.
    fn search(
        &self,
        query: &str,
        page: Option<u16>,
    ) -> impl Future<Output = anyhow::Result<SearchPage<Self::Series>>>;

    /// Iterates over all pages of results for `query` until a series matching `series_id` is
    /// found, or all pages are exhausted.
    fn search_until_found(
        &self,
        query: &str,
        series_id: &str,
    ) -> impl Future<Output = anyhow::Result<Option<Self::Series>>> {
        async move {
            for page in 1u16.. {
                let result = self.search(query, Some(page)).await?;
                let found = result.items.into_iter().find(|s| s.id() == series_id);

                if found.is_some() {
                    return Ok(found);
                }

                if !result.has_next_page {
                    break;
                }
            }

            Ok(None)
        }
    }
}

/// A file within an indexed collection, such as a torrent file list.
pub trait IndexedFile {
    /// Returns the position of this file within its source collection.
    fn index(&self) -> usize;
    fn file_name(&self) -> Option<&str>;
}

struct EpisodeFile {
    index: usize,
    title: String,
    episode: u32,
    year: Option<u16>,
    season: Option<u32>,
}

impl EpisodeFile {
    /// Parses all files in `files`, discarding non-episodes and those without a title.
    fn from_files<F: IndexedFile>(files: &[F]) -> Vec<Self> {
        files
            .iter()
            .filter_map(|file| {
                let filename = file.file_name().filter(|f| !f.is_empty())?;
                let elements = anitomy::parse(filename);
                let find = |kind| {
                    elements
                        .iter()
                        .find(|e| e.kind() == kind)
                        .map(|e| e.value())
                };

                let bad_type = find(ElementKind::Type)
                    .is_some_and(|k| NOT_EPISODE_TYPES.iter().any(|t| k.eq_ignore_ascii_case(t)));

                if bad_type {
                    return None;
                }

                Some(Self {
                    index: file.index(),
                    title: find(ElementKind::Title)?.to_owned(),
                    episode: find(ElementKind::Episode)?.parse().ok()?,
                    year: find(ElementKind::Year).and_then(|s| s.parse().ok()),
                    season: find(ElementKind::Season).and_then(|s| s.parse().ok()),
                })
            })
            .collect()
    }

    fn title_key(&self) -> String {
        let mut key = self.title.clone();

        if let Some(year) = &self.year {
            key.push_str(&year.to_string());
        }
        if let Some(season) = self.season {
            key.push_str(&format!("S{season}"));
        }

        key
    }

    fn alternative_titles(&self) -> Vec<String> {
        let mut titles = vec![self.title.clone()];

        if let Some(season) = self.season {
            let suffix = match season {
                1 => "st",
                2 => "nd",
                3 => "rd",
                _ => "th",
            };

            titles.push(format!("{} {season}", self.title));
            titles.push(format!("{} {season}{suffix} Season", self.title));
            titles.push(format!("{} Season {season}", self.title));
        }

        titles
    }
}

/// Returns the index of the episode identified by `series_id` and `episode_number`
/// within `files`, or `None` if no match is found.
pub async fn find_episode<F: IndexedFile, S: Searcher>(
    files: &[F],
    searcher: &S,
    series_id: &str,
    episode_number: u32,
) -> anyhow::Result<Option<usize>> {
    let parsed = EpisodeFile::from_files(files);

    let mut grouped = HashMap::<String, Vec<EpisodeFile>>::new();
    for file in parsed {
        grouped.entry(file.title_key()).or_default().push(file);
    }

    for files in grouped.into_values() {
        if let Some(index) = resolve_episode(searcher, &files, series_id, episode_number).await? {
            return Ok(Some(index));
        }
    }

    Ok(None)
}

async fn resolve_episode<S: Searcher>(
    searcher: &S,
    files: &[EpisodeFile],
    series_id: &str,
    episode_number: u32,
) -> anyhow::Result<Option<usize>> {
    let Some(representative) = files.first() else {
        return Ok(None);
    };

    if title_resolves_to_series(searcher, representative, series_id)
        .await?
        .is_none()
    {
        return Ok(None);
    }

    Ok(files
        .iter()
        .find_map(|file| (file.episode == episode_number).then_some(file.index)))
}

/// Determines whether the title of a parsed file refers to the series identified by `series_id`.
/// All title variants are searched in parallel to reduce total latency,
/// especially in the negative case where no variant matches.
async fn title_resolves_to_series<S: Searcher>(
    searcher: &S,
    file: &EpisodeFile,
    series_id: &str,
) -> anyhow::Result<Option<S::Series>> {
    let titles = file.alternative_titles();
    let results = futures::future::select_ok(titles.into_iter().map(|title| {
        Box::pin(async move {
            searcher
                .search_until_found(&title, series_id)
                .await?
                .ok_or(anyhow::anyhow!("not found"))
        })
    }))
    .await;

    match results {
        Ok((series, _)) => Ok(Some(series)),
        Err(_) => Ok(None),
    }
}
