use std::fmt;

/// Errors that can occur while resolving an episode file.
#[derive(Debug, PartialEq, Eq)]
pub enum Error<E> {
    /// The metadata provider returned an error while searching.
    Search(E),
    /// Search pagination exceeded the maximum number of pages (`u16::MAX`).
    PaginationLimitExceeded,
    /// `Fallback::AllFiles` matched more than one file for the requested episode.
    AmbiguousFallback { episode: u32 },
}

impl<E: fmt::Display> fmt::Display for Error<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Search(err) => write!(f, "search failed: {err}"),
            Self::PaginationLimitExceeded => f.write_str("search pagination limit exceeded"),
            Self::AmbiguousFallback { episode } => {
                write!(
                    f,
                    "ambiguous fallback: multiple files match episode {episode}"
                )
            }
        }
    }
}

impl<E: fmt::Debug + fmt::Display> std::error::Error for Error<E> {}
