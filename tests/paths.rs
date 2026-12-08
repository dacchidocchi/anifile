use std::{cell::Cell, path::Path};

use anifile::{IndexedFile, MatchedEpisode, ResolveOptions, SearchPage, Searcher, Series};
use futures_executor::block_on;

struct File {
    index: usize,
    path: &'static str,
}

impl IndexedFile for File {
    fn index(&self) -> usize {
        self.index
    }

    fn file_name(&self) -> Option<&str> {
        Path::new(self.path).file_name()?.to_str()
    }

    fn path(&self) -> Option<&Path> {
        Some(Path::new(self.path))
    }
}

#[derive(Clone)]
struct Anime {
    id: &'static str,
    title: &'static str,
}

impl Series for Anime {
    fn id(&self) -> &str {
        self.id
    }

    fn titles(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.title)
    }
}

struct Catalog {
    query: &'static str,
    anime: Anime,
    calls: Cell<usize>,
}

impl Catalog {
    fn new(query: &'static str) -> Self {
        Self {
            query,
            anime: Anime {
                id: "expected",
                title: query,
            },
            calls: Cell::new(0),
        }
    }
}

impl Searcher for Catalog {
    type Series = Anime;
    type Error = std::convert::Infallible;

    async fn search(&self, query: &str, _: Option<u16>) -> Result<SearchPage<Anime>, Self::Error> {
        assert_eq!(query, self.query);
        self.calls.set(self.calls.get() + 1);
        Ok(SearchPage {
            items: vec![self.anime.clone()],
            has_next_page: false,
        })
    }
}

fn check(path: &'static str, query: &'static str) {
    let catalog = Catalog::new(query);
    let files = [File { index: 42, path }];
    assert_eq!(
        block_on(anifile::resolve(
            &files,
            &catalog,
            &Anime {
                id: "expected",
                title: ""
            },
            ResolveOptions {
                episode: Some(1),
                ..ResolveOptions::default()
            }
        ))
        .unwrap(),
        vec![MatchedEpisode {
            episode: 1,
            file_index: 42
        }]
    );
    assert_eq!(catalog.calls.get(), 1);
}

#[test]
fn uses_parent_for_untitled_files_and_preserves_episode_and_file_index() {
    let files = [
        File {
            index: 19,
            path: "Example S01/S01E20.mkv",
        },
        File {
            index: 0,
            path: "Example S01/S01E01.mkv",
        },
        File {
            index: 1,
            path: "Example S01/S01E02.mkv",
        },
    ];
    let catalog = Catalog::new("Example");
    for (episode, index) in [(1, 0), (2, 1), (20, 19)] {
        assert_eq!(
            block_on(anifile::resolve(
                &files,
                &catalog,
                &Anime {
                    id: "expected",
                    title: ""
                },
                ResolveOptions {
                    episode: Some(episode),
                    ..ResolveOptions::default()
                }
            ))
            .unwrap(),
            vec![MatchedEpisode {
                episode,
                file_index: index
            }]
        );
    }
    assert_eq!(
        block_on(anifile::resolve(
            &files,
            &catalog,
            &Anime {
                id: "expected",
                title: ""
            },
            ResolveOptions {
                episode: Some(10),
                ..ResolveOptions::default()
            }
        ))
        .unwrap(),
        vec![]
    );
    assert_eq!(catalog.calls.get(), 3);
}

#[test]
fn inherits_season_from_parent() {
    check("Example S02/E01.mkv", "Example 2nd Season");
}

#[test]
fn preserves_explicit_file_season_over_parent_season() {
    check("Example S01/S02E01.mkv", "Example 2nd Season");
}

#[test]
fn walks_past_season_only_directories_and_uses_the_nearest_season() {
    check("Example S01/Season 2/E01.mkv", "Example 2nd Season");
}

#[test]
fn does_not_replace_a_series_title_present_in_the_filename() {
    check("Unrelated Collection S02/Example S01 - 01.mkv", "Example");
}

#[test]
fn uses_the_nearest_parent_title() {
    check("Unrelated Collection/Example/S01E01.mkv", "Example");
}

#[test]
fn preserves_special_and_ova_types_in_subdirectories() {
    check("Example/Specials/S01E01.mkv", "Example Specials");
    check("Example/OVA/E01.mkv", "Example OVA");
}

#[test]
fn mixed_batch_type_does_not_turn_regular_episodes_into_specials() {
    check("Example S01+SP 1080p/S01E01.mkv", "Example");
}

#[test]
fn skips_openings_and_endings_in_subdirectories() {
    let catalog = Catalog::new("must not search");
    let files = [
        File {
            index: 0,
            path: "Example/NCOP/E01.mkv",
        },
        File {
            index: 1,
            path: "Example/NCED/E01.mkv",
        },
    ];
    assert_eq!(
        block_on(anifile::resolve(
            &files,
            &catalog,
            &Anime {
                id: "expected",
                title: ""
            },
            ResolveOptions {
                episode: Some(1),
                ..ResolveOptions::default()
            }
        ))
        .unwrap(),
        vec![]
    );
    assert_eq!(catalog.calls.get(), 0);
}

#[test]
fn preserves_titles_before_or_after_episode_numbers() {
    check("Example S01E01.mkv", "Example");
    check("S01E01 - Example.mkv", "Example");
    check("Unrelated Collection/S01E01 - Example.mkv", "Example");
}

#[test]
fn parent_context_still_requires_the_requested_series_id() {
    let catalog = Catalog::new("Example 2nd Season");
    let files = [File {
        index: 0,
        path: "Example S02/S02E01.mkv",
    }];
    assert_eq!(
        block_on(anifile::resolve(
            &files,
            &catalog,
            &Anime {
                id: "different-series",
                title: ""
            },
            ResolveOptions {
                episode: Some(1),
                ..ResolveOptions::default()
            }
        ))
        .unwrap(),
        vec![]
    );
}

#[test]
fn resolves_eminence_with_its_original_episode_filename() {
    struct EminenceCatalog;

    impl Searcher for EminenceCatalog {
        type Series = Anime;
        type Error = std::convert::Infallible;

        async fn search(
            &self,
            query: &str,
            _: Option<u16>,
        ) -> Result<SearchPage<Anime>, Self::Error> {
            let items = match query {
                "The Eminence in Shadow" => vec![Anime {
                    id: "eminence",
                    title: "The Eminence in Shadow",
                }],
                "The Hated Classmate" => vec![Anime {
                    id: "unrelated",
                    title: "Saint Seiya: The Heated War of the Gods",
                }],
                _ => vec![],
            };
            Ok(SearchPage {
                items,
                has_next_page: false,
            })
        }
    }

    let files = [File {
        index: 0,
        path: "The Eminence in Shadow S01 1080p Dual Audio  BDRip 10 bits DD + x265-EMBER/S01E01-The Hated Classmate [0D453E55].mkv",
    }];
    assert_eq!(
        block_on(anifile::resolve(
            &files,
            &EminenceCatalog,
            &Anime {
                id: "eminence",
                title: ""
            },
            ResolveOptions {
                episode: Some(1),
                ..ResolveOptions::default()
            },
        ))
        .unwrap(),
        vec![MatchedEpisode {
            episode: 1,
            file_index: 0
        }],
    );
}
