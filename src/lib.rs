//! Resolves anime episode files from indexed collections.

mod error;
mod file;
mod search;

use std::collections::{BTreeMap, HashMap};

use file::{EpisodeFile, EpisodeTitle};

pub use error::Error;
pub use file::IndexedFile;
pub use search::{SearchPage, Searcher, Series};

/// Policy used when normal resolution finds no file matching the requested `series_id`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fallback {
    #[default]
    None,
    /// Match solely by episode number across all parsed episode files.
    AllFiles,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ResolveOptions {
    pub fallback: Fallback,
    /// When `Some`, restrict resolution to a single episode number.
    pub episode: Option<u32>,
}

/// An episode resolved from an indexed file collection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MatchedEpisode {
    pub episode: u32,
    pub file_index: usize,
}

/// Resolves all episode files matching `series`, deduplicated (one file per episode number)
/// and ordered by episode number ascending.
///
/// Search errors from `searcher` are always propagated and never trigger [`Fallback`].
pub async fn resolve<F: IndexedFile, S: Searcher>(
    files: &[F],
    searcher: &S,
    series: &impl Series,
    options: ResolveOptions,
) -> Result<Vec<MatchedEpisode>, Error<S::Error>> {
    // Stage 1: parse filenames and drop non-episode types (OP/ED/PV).
    let candidates: Vec<_> = files
        .iter()
        .filter_map(EpisodeFile::from_file)
        .filter(|file| options.episode.is_none_or(|ep| file.episode == ep))
        .collect();
    let mut matched: BTreeMap<u32, usize> = BTreeMap::new();

    // Fast path: check for exact case-insensitive matches against target series titles
    // (file title first, then parent directory title) to avoid unnecessary searcher calls.
    let target_titles: Vec<_> = series
        .titles()
        .filter(|title| !title.is_empty())
        .map(str::to_lowercase)
        .collect();
    if !target_titles.is_empty() {
        collect_exact_title_matches(
            &candidates,
            |file| file.title.as_ref(),
            &target_titles,
            &mut matched,
        );
        collect_exact_title_matches(
            &candidates,
            |file| file.parent_title.as_ref(),
            &target_titles,
            &mut matched,
        );
        if !matched.is_empty() {
            return Ok(into_matched_episodes(matched));
        }
    }

    // Stage 2 (Pass 1): resolve using the primary title (from the filename, or inherited from a
    // parent directory when the filename has no title).
    collect_resolved_candidates(
        &candidates,
        |file| file.title.as_ref(),
        searcher,
        series.id(),
        &mut matched,
    )
    .await?;

    // Stage 3 (Pass 2): retry using the parent directory title for files whose own filename title
    // did not match `series.id()` (e.g. episode titles parsed as series titles).
    collect_resolved_candidates(
        &candidates,
        |file| file.parent_title.as_ref(),
        searcher,
        series.id(),
        &mut matched,
    )
    .await?;

    if !matched.is_empty() {
        return Ok(into_matched_episodes(matched));
    }

    // Stage 4: apply the configured fallback policy when normal resolution found no match.
    if options.fallback == Fallback::AllFiles {
        for file in &candidates {
            if matched.insert(file.episode, file.index).is_some() {
                return Err(Error::AmbiguousFallback {
                    episode: file.episode,
                });
            }
        }
    }

    Ok(into_matched_episodes(matched))
}

fn into_matched_episodes(matched: BTreeMap<u32, usize>) -> Vec<MatchedEpisode> {
    matched
        .into_iter()
        .map(|(episode, file_index)| MatchedEpisode {
            episode,
            file_index,
        })
        .collect()
}

fn collect_exact_title_matches(
    candidates: &[EpisodeFile],
    get_title: impl Fn(&EpisodeFile) -> Option<&EpisodeTitle>,
    target_titles: &[String],
    matched: &mut BTreeMap<u32, usize>,
) {
    for file in candidates {
        if matched.contains_key(&file.episode) {
            continue;
        }
        let Some(title) = get_title(file) else {
            continue;
        };
        if title.variants().iter().any(|variant| {
            let lower = variant.to_lowercase();
            target_titles.iter().any(|target| target == &lower)
        }) {
            matched.insert(file.episode, file.index);
        }
    }
}

/// Queries each unique title extracted from `candidates` (in order of appearance) and records
/// files whose resolved series matches `series_id`.
async fn collect_resolved_candidates<S: Searcher>(
    candidates: &[EpisodeFile],
    get_title: impl Fn(&EpisodeFile) -> Option<&EpisodeTitle>,
    searcher: &S,
    series_id: &str,
    matched: &mut BTreeMap<u32, usize>,
) -> Result<(), Error<S::Error>> {
    let mut cache: HashMap<&EpisodeTitle, bool> = HashMap::new();

    for file in candidates {
        if matched.contains_key(&file.episode) {
            continue;
        }
        let Some(title) = get_title(file) else {
            continue;
        };

        let is_match = if let Some(&cached) = cache.get(title) {
            cached
        } else {
            let mut resolved = false;
            for variant in title.variants() {
                let Some(series) = searcher.resolve_title(&variant).await? else {
                    continue;
                };
                if series.id() == series_id {
                    resolved = true;
                }
                break;
            }
            cache.insert(title, resolved);
            resolved
        };

        if is_match {
            matched.insert(file.episode, file.index);
        }
    }

    Ok(())
}
