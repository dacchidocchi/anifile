use std::future::Future;

use crate::Error;

/// A single page of search results, along with a flag indicating whether more pages exist.
pub struct SearchPage<T> {
    pub items: Vec<T>,
    pub has_next_page: bool,
}

/// An anime series entry, representing either the target series to resolve or a candidate
/// returned by a [`Searcher`].
pub trait Series {
    /// Returns the unique identifier for this series as defined by the metadata provider.
    fn id(&self) -> &str;

    /// Returns all known titles for this series (e.g., canonical, localized, and alternatives)
    /// used for matching against parsed filenames and directories.
    fn titles(&self) -> impl Iterator<Item = &str>;
}

/// A metadata provider capable of searching for anime series by title.
pub trait Searcher {
    type Series: Series;
    type Error;

    /// Searches for series matching `query` on the given `page`.
    /// Passing `None` for page typically defaults to the first page.
    fn search(
        &self,
        query: &str,
        page: Option<u16>,
    ) -> impl Future<Output = Result<SearchPage<Self::Series>, Self::Error>>;

    /// Resolves a query to the series with the closest title across all search pages.
    ///
    /// Titles are compared case-insensitively using Levenshtein distance. Pagination stops early
    /// on an exact match (distance `0`); ties keep the first candidate encountered.
    fn resolve_title(
        &self,
        query: &str,
    ) -> impl Future<Output = Result<Option<Self::Series>, Error<Self::Error>>> {
        async move {
            let query_title = query.to_lowercase();
            let mut best: Option<(usize, Self::Series)> = None;
            let mut page = 1u16;

            loop {
                let result = self
                    .search(query, Some(page))
                    .await
                    .map_err(Error::Search)?;

                for series in result.items {
                    // TODO: Avoid matching an episode title to an unrelated series solely because
                    // it is the closest search result.
                    let Some(distance) = series
                        .titles()
                        .filter(|title| !title.is_empty())
                        .map(|title| strsim::levenshtein(&query_title, &title.to_lowercase()))
                        .min()
                    else {
                        continue;
                    };
                    // Stop paginating immediately on an exact case-insensitive match.
                    if distance == 0 {
                        return Ok(Some(series));
                    }
                    // Strict `<` keeps the first candidate encountered when distances tie.
                    if best.as_ref().is_none_or(|(score, _)| distance < *score) {
                        best = Some((distance, series));
                    }
                }

                if !result.has_next_page {
                    break;
                }
                page = page.checked_add(1).ok_or(Error::PaginationLimitExceeded)?;
            }

            Ok(best.map(|(_, series)| series))
        }
    }
}
