use std::path::Path;

use anitomy::{Element, ElementKind};

const NOT_EPISODE_TYPES: [&str; 10] = [
    "op", "opening", "ncop", "ed", "ending", "nced", "pv", "preview", "trailer", "cm",
];

const EPISODE_TYPE_ALIASES: [(&str, &str); 4] = [
    ("SP", "Specials"),
    ("SPECIAL", "Specials"),
    ("SPECIALS", "Specials"),
    ("OAV", "OVA"),
];

/// A file within an indexed collection, such as a torrent file list.
pub trait IndexedFile {
    /// Returns the position of this file within its source collection.
    fn index(&self) -> usize;

    /// Returns the file's basename (without directory components).
    fn file_name(&self) -> Option<&str>;

    /// Returns the collection-relative path, including its root directory when available.
    ///
    /// Used to inherit missing metadata (title, season, year, or type) from ancestor directories
    /// and as a secondary title candidate when the filename's own title does not match.
    fn path(&self) -> Option<&Path> {
        None
    }
}

/// Normalized title metadata extracted from a filename or parent directory.
#[derive(PartialEq, Eq, Hash)]
pub(crate) struct EpisodeTitle {
    pub(crate) name: String,
    pub(crate) year: Option<u16>,
    pub(crate) season: Option<u32>,
    pub(crate) kind: Option<String>,
}

impl EpisodeTitle {
    /// Generates search title variants for this episode group.
    ///
    /// For seasons greater than 1, includes explicit season forms (e.g. `2nd Season`, `Season 2`)
    /// and intentionally omits the bare base title to avoid matching Season 1. When a media type
    /// (such as `OVA` or `Specials`) is present, it is appended to every variant.
    pub(crate) fn variants(&self) -> Vec<String> {
        let mut titles = if let Some(season) = self.season.filter(|&season| season > 1) {
            let suffix = match season % 100 {
                11..=13 => "th",
                _ => match season % 10 {
                    1 => "st",
                    2 => "nd",
                    3 => "rd",
                    _ => "th",
                },
            };
            vec![
                format!("{} {season}{suffix} Season", self.name),
                format!("{} Season {season}", self.name),
            ]
        } else {
            vec![self.name.clone()]
        };

        if let Some(kind) = &self.kind {
            for title in &mut titles {
                title.push(' ');
                title.push_str(kind);
            }
        }
        titles
    }
}

pub(crate) struct EpisodeFile {
    pub(crate) index: usize,
    pub(crate) title: Option<EpisodeTitle>,
    pub(crate) parent_title: Option<EpisodeTitle>,
    pub(crate) episode: u32,
}

impl EpisodeFile {
    pub(crate) fn from_file<F: IndexedFile>(file: &F) -> Option<Self> {
        let filename = file.file_name().filter(|name| !name.is_empty())?;
        let elements = anitomy::parse(filename);

        // Skip non-episode extras (openings, endings, previews, trailers, CMs).
        if elements.iter().any(|element| {
            element.kind() == ElementKind::Type && Self::is_excluded_type(element.value())
        }) {
            return None;
        }

        let episode = elements.value(ElementKind::Episode)?.parse::<u32>().ok()?;
        let file_title = elements.value(ElementKind::Title).map(str::to_owned);
        let year = elements
            .value(ElementKind::Year)
            .and_then(|value| value.parse().ok());
        let season = elements
            .value(ElementKind::Season)
            .and_then(|value| value.parse().ok());
        let kind = elements.value(ElementKind::Type).map(Self::normalize_kind);

        let (title, parent_title) = match file_title {
            Some(name) => {
                let primary = EpisodeTitle {
                    name,
                    year,
                    season,
                    kind: kind.clone(),
                };
                // Keep a distinct parent directory title as a secondary candidate in case
                // anitomy parsed an episode title as the series title.
                let parent = Self::resolve_parent_title(file.path(), year, season, kind)
                    .ok()
                    .flatten()
                    .filter(|parent| parent != &primary);
                (Some(primary), parent)
            }
            None => {
                // No title in the filename: inherit from ancestor directories.
                // If an ancestor is an excluded type (e.g. `OP/`), drop the file entirely.
                let parent = Self::resolve_parent_title(file.path(), year, season, kind).ok()?;
                (parent, None)
            }
        };

        Some(Self {
            index: file.index(),
            title,
            parent_title,
            episode,
        })
    }

    /// Walks ancestor directories from nearest to farthest looking for a series title.
    /// Returns `Err(())` if an ancestor directory is an excluded non-episode type (e.g. OP/ED).
    fn resolve_parent_title(
        path: Option<&Path>,
        mut year: Option<u16>,
        mut season: Option<u32>,
        mut kind: Option<String>,
    ) -> Result<Option<EpisodeTitle>, ()> {
        for parent in path
            .and_then(Path::parent)
            .into_iter()
            .flat_map(Path::ancestors)
        {
            let Some(name) = parent.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            let elements = anitomy::parse(name);
            // Preserve explicit metadata from the file or nearer directories; only fill gaps.
            season = season.or_else(|| elements.value(ElementKind::Season)?.parse().ok());
            year = year.or_else(|| elements.value(ElementKind::Year)?.parse().ok());
            let parent_kind = elements.value(ElementKind::Type);
            // Ignore directory names whose parsed title is just a media type label (e.g. "OVA").
            let title = elements
                .value(ElementKind::Title)
                .filter(|title| !parent_kind.is_some_and(|kind| title.eq_ignore_ascii_case(kind)))
                .map(str::to_owned);
            if let Some(name) = title {
                return Ok(Some(EpisodeTitle {
                    name,
                    year,
                    season,
                    kind,
                }));
            }
            if parent_kind.is_some_and(Self::is_excluded_type) {
                return Err(());
            }
            kind = kind.or_else(|| parent_kind.map(Self::normalize_kind));
        }

        Ok(None)
    }

    fn is_excluded_type(kind: &str) -> bool {
        NOT_EPISODE_TYPES
            .iter()
            .any(|excluded| kind.eq_ignore_ascii_case(excluded))
    }

    fn normalize_kind(kind: &str) -> String {
        EPISODE_TYPE_ALIASES
            .iter()
            .find(|(alias, _)| kind.eq_ignore_ascii_case(alias))
            .map(|(_, name)| (*name).to_owned())
            .unwrap_or_else(|| kind.to_ascii_uppercase())
    }
}

trait ElementsExt {
    fn value(&self, kind: ElementKind) -> Option<&str>;
}

impl ElementsExt for [Element<'_>] {
    fn value(&self, kind: ElementKind) -> Option<&str> {
        self.iter()
            .find(|element| element.kind() == kind)
            .map(Element::value)
    }
}
