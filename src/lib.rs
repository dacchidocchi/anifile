//! Resolves anime episode files from indexed collections.

mod error;
mod file;
mod search;

use std::collections::HashSet;

use file::{EpisodeFile, EpisodeTitle};

pub use error::Error;
pub use file::IndexedFile;
pub use search::{SearchPage, Searcher, Series};

// TODO: implement multi-file selection with quality filtering options
// find_episode currently returns a single file index per episode, but multiple indices could be
// returned for the same episode (e.g. different qualities); configuration options would be needed
// to control selection, such as best quality, a specific quality tier, lowest quality, or other criteria

/// Policy used when normal resolution finds no file matching the requested `series_id`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fallback {
    #[default]
    None,
    /// Match solely by `episode_number` across all parsed episode files.
    AllFiles,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ResolveOptions {
    pub fallback: Fallback,
}

/// Returns the collection index of the file matching `series` and `episode_number`,
/// or `Ok(None)` if no file can be resolved.
///
/// Search errors from `searcher` are always propagated and never trigger [`Fallback`].
pub async fn find_episode<F: IndexedFile, S: Searcher>(
    files: &[F],
    searcher: &S,
    series: &impl Series,
    episode_number: u32,
    options: ResolveOptions,
) -> Result<Option<usize>, Error<S::Error>> {
    // Stage 1: parse filenames, drop non-episode types (OP/ED/PV), and keep only the target episode.
    let candidates: Vec<_> = files
        .iter()
        .filter_map(EpisodeFile::from_file)
        .filter(|file| file.episode == episode_number)
        .collect();

    // Fast path: if the target series provides titles, check for an exact case-insensitive
    // match against candidate title variants (file title first, then parent directory title)
    // to avoid unnecessary searcher calls.
    let target_titles: Vec<_> = series
        .titles()
        .filter(|title| !title.is_empty())
        .map(str::to_lowercase)
        .collect();
    if !target_titles.is_empty() {
        if let Some(index) =
            match_exact_title(&candidates, |file| file.title.as_ref(), &target_titles)
        {
            return Ok(Some(index));
        }
        if let Some(index) = match_exact_title(
            &candidates,
            |file| file.parent_title.as_ref(),
            &target_titles,
        ) {
            return Ok(Some(index));
        }
    }

    // Stage 2 (Pass 1): resolve using the primary title (from the filename, or inherited from a
    // parent directory when the filename has no title).
    if let Some(index) = resolve_candidates(
        &candidates,
        |file| file.title.as_ref(),
        searcher,
        series.id(),
    )
    .await?
    {
        return Ok(Some(index));
    }

    // Stage 3 (Pass 2): if Pass 1 failed, retry using the parent directory title for files whose
    // own filename title did not match `series.id()` (e.g. episode titles parsed as series titles).
    if let Some(index) = resolve_candidates(
        &candidates,
        |file| file.parent_title.as_ref(),
        searcher,
        series.id(),
    )
    .await?
    {
        return Ok(Some(index));
    }

    // Stage 4: apply the configured fallback policy when normal resolution found no match.
    if options.fallback == Fallback::AllFiles {
        match candidates.as_slice() {
            [file] => return Ok(Some(file.index)),
            [] => {}
            _ => {
                return Err(Error::AmbiguousFallback {
                    episode: episode_number,
                });
            }
        }
    }

    Ok(None)
}

fn match_exact_title(
    candidates: &[EpisodeFile],
    get_title: impl Fn(&EpisodeFile) -> Option<&EpisodeTitle>,
    target_titles: &[String],
) -> Option<usize> {
    for file in candidates {
        let Some(title) = get_title(file) else {
            continue;
        };
        if title.variants().iter().any(|variant| {
            let lower = variant.to_lowercase();
            target_titles.iter().any(|target| target == &lower)
        }) {
            return Some(file.index);
        }
    }
    None
}

/// Queries each unique title extracted from `candidates` (in order of appearance) and returns the
/// index of the first file whose resolved series matches `series_id`.
///
/// For each title, [`EpisodeTitle::variants`] are tried until one returns search results. If the
/// best match for that variant belongs to a different series, remaining variants for the same
/// title are skipped rather than trying alternate queries to force a match.
async fn resolve_candidates<S: Searcher>(
    candidates: &[EpisodeFile],
    get_title: impl Fn(&EpisodeFile) -> Option<&EpisodeTitle>,
    searcher: &S,
    series_id: &str,
) -> Result<Option<usize>, Error<S::Error>> {
    let mut seen = HashSet::new();

    for file in candidates {
        let Some(title) = get_title(file) else {
            continue;
        };
        // Avoid querying the same normalized title twice while preserving file order.
        if !seen.insert(title) {
            continue;
        }
        for variant in title.variants() {
            // Try the next variant only when this one returns no results at all.
            let Some(series) = searcher.resolve_title(&variant).await? else {
                continue;
            };
            // If this variant resolved to a different series, stop testing further variants
            // for the same title instead of trying to force a match on `series_id`.
            if series.id() != series_id {
                break;
            }
            return Ok(Some(file.index));
        }
    }

    Ok(None)
}
