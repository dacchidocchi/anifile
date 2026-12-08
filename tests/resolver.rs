use anifile::{Error, IndexedFile, MatchedEpisode, ResolveOptions, SearchPage, Searcher, Series};
use futures_executor::block_on;

#[derive(Clone, Debug)]
struct TestSeries {
    id: &'static str,
    title: &'static str,
}

impl Series for TestSeries {
    fn id(&self) -> &str {
        self.id
    }

    fn titles(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.title)
    }
}

#[derive(Clone)]
struct TestFile {
    index: usize,
    name: Option<&'static str>,
}

impl IndexedFile for TestFile {
    fn index(&self) -> usize {
        self.index
    }

    fn file_name(&self) -> Option<&str> {
        self.name
    }
}

struct TestSearcher<F>(F);

impl<F> Searcher for TestSearcher<F>
where
    F: Fn(&str, Option<u16>) -> Result<SearchPage<TestSeries>, &'static str>,
{
    type Series = TestSeries;
    type Error = &'static str;

    async fn search(
        &self,
        query: &str,
        page: Option<u16>,
    ) -> Result<SearchPage<Self::Series>, Self::Error> {
        (self.0)(query, page)
    }
}

fn season_candidates() -> Vec<TestSeries> {
    vec![
        TestSeries {
            id: "season-1",
            title: "Is It Wrong to Try to Pick Up Girls in a Dungeon?",
        },
        TestSeries {
            id: "season-2",
            title: "Is It Wrong to Try to Pick Up Girls in a Dungeon? II",
        },
    ]
}

fn season_files() -> Vec<TestFile> {
    vec![
        TestFile {
            index: 42,
            name: Some(
                "Is It Wrong To Try To Pick Up Girls In A Dungeon - S01E01 - Adventurer Bell Cranel.mkv",
            ),
        },
        TestFile {
            index: 7,
            name: Some(
                "Is It Wrong To Try To Pick Up Girls In A Dungeon - S02E01 - Party Banquet Of The Gods.mkv",
            ),
        },
    ]
}

#[test]
fn selects_the_requested_season_regardless_of_file_or_candidate_order() {
    for reverse_files in [false, true] {
        for reverse_candidates in [false, true] {
            let mut files = season_files();
            if reverse_files {
                files.reverse();
            }
            let searcher = TestSearcher(|_: &str, _: Option<u16>| {
                let mut candidates = season_candidates();
                if reverse_candidates {
                    candidates.reverse();
                }
                Ok(SearchPage {
                    items: candidates,
                    has_next_page: false,
                })
            });

            assert_eq!(
                block_on(anifile::resolve(
                    &files,
                    &searcher,
                    &TestSeries {
                        id: "season-1",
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
            assert_eq!(
                block_on(anifile::resolve(
                    &files,
                    &searcher,
                    &TestSeries {
                        id: "season-2",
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
                    file_index: 7
                }]
            );
        }
    }
}

#[test]
fn rejects_a_different_season_even_when_the_requested_id_is_in_search_results() {
    let files = season_files();
    let searcher = TestSearcher(|_: &str, _: Option<u16>| {
        Ok(SearchPage {
            items: season_candidates(),
            has_next_page: false,
        })
    });

    assert_eq!(
        block_on(anifile::resolve(
            &files[1..],
            &searcher,
            &TestSeries {
                id: "season-1",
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
    assert_eq!(
        block_on(anifile::resolve(
            &files[..1],
            &searcher,
            &TestSeries {
                id: "season-2",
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
fn selects_the_requested_episode_and_preserves_the_original_file_index() {
    let files = [
        TestFile {
            index: 13,
            name: Some("Example - 01.mkv"),
        },
        TestFile {
            index: 81,
            name: Some("Example - 02.mkv"),
        },
        TestFile {
            index: 5,
            name: Some("Example - 03.mkv"),
        },
    ];
    let searcher = TestSearcher(|query: &str, _: Option<u16>| {
        assert_eq!(query, "Example");
        Ok(SearchPage {
            items: vec![TestSeries {
                id: "example",
                title: "Example",
            }],
            has_next_page: false,
        })
    });

    assert_eq!(
        block_on(anifile::resolve(
            &files,
            &searcher,
            &TestSeries {
                id: "example",
                title: ""
            },
            ResolveOptions {
                episode: Some(2),
                ..ResolveOptions::default()
            }
        ))
        .unwrap(),
        vec![MatchedEpisode {
            episode: 2,
            file_index: 81
        }]
    );
    assert_eq!(
        block_on(anifile::resolve(
            &files,
            &searcher,
            &TestSeries {
                id: "example",
                title: ""
            },
            ResolveOptions {
                episode: Some(4),
                ..ResolveOptions::default()
            }
        ))
        .unwrap(),
        vec![]
    );
}

#[test]
fn does_not_fall_back_to_the_base_title_for_later_seasons() {
    let searcher = TestSearcher(|query: &str, _: Option<u16>| {
        assert!(matches!(query, "Example 2nd Season" | "Example Season 2"));
        Ok(SearchPage {
            items: vec![],
            has_next_page: false,
        })
    });

    assert_eq!(
        block_on(anifile::resolve(
            &[TestFile {
                index: 3,
                name: Some("Example - S02E01.mkv")
            }],
            &searcher,
            &TestSeries {
                id: "example",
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
fn tries_the_next_season_variant_when_the_first_has_no_results() {
    let searcher = TestSearcher(|query: &str, _: Option<u16>| {
        let items = match query {
            "Example 2nd Season" => vec![],
            "Example Season 2" => vec![TestSeries {
                id: "season-2",
                title: "Example Season 2",
            }],
            _ => panic!("unexpected query: {query}"),
        };
        Ok(SearchPage {
            items,
            has_next_page: false,
        })
    });

    assert_eq!(
        block_on(anifile::resolve(
            &[TestFile {
                index: 3,
                name: Some("Example - S02E01.mkv")
            }],
            &searcher,
            &TestSeries {
                id: "season-2",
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
            file_index: 3
        }]
    );
}

#[test]
fn does_not_try_other_variants_just_to_find_the_requested_id() {
    let searcher = TestSearcher(|query: &str, _: Option<u16>| {
        assert_eq!(query, "Example 2nd Season");
        Ok(SearchPage {
            items: vec![TestSeries {
                id: "season-2",
                title: "Example 2nd Season",
            }],
            has_next_page: false,
        })
    });

    assert_eq!(
        block_on(anifile::resolve(
            &[TestFile {
                index: 3,
                name: Some("Example - S02E01.mkv")
            }],
            &searcher,
            &TestSeries {
                id: "season-1",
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
fn chooses_the_closest_title_across_pages() {
    let searcher = TestSearcher(|query: &str, number: Option<u16>| {
        assert_eq!(query, "Example");
        Ok(match number {
            Some(1) => SearchPage {
                items: vec![TestSeries {
                    id: "farther",
                    title: "Example Extended",
                }],
                has_next_page: true,
            },
            Some(2) => SearchPage {
                items: vec![TestSeries {
                    id: "closer",
                    title: "Example!",
                }],
                has_next_page: false,
            },
            _ => panic!("unexpected page: {number:?}"),
        })
    });

    assert_eq!(
        block_on(searcher.resolve_title("Example"))
            .unwrap()
            .unwrap()
            .id(),
        "closer"
    );
}

#[test]
fn matches_titles_case_insensitively_and_stops_at_an_exact_match() {
    let searcher = TestSearcher(|query: &str, number: Option<u16>| {
        assert_eq!(query, "Example");
        assert_eq!(number, Some(1));
        Ok(SearchPage {
            items: vec![
                TestSeries {
                    id: "other",
                    title: "Example II",
                },
                TestSeries {
                    id: "exact",
                    title: "EXAMPLE",
                },
            ],
            has_next_page: true,
        })
    });

    assert_eq!(
        block_on(searcher.resolve_title("Example"))
            .unwrap()
            .unwrap()
            .id(),
        "exact"
    );
}

#[test]
fn keeps_the_first_candidate_when_title_distances_tie() {
    let searcher = TestSearcher(|_: &str, _: Option<u16>| {
        Ok(SearchPage {
            items: vec![
                TestSeries {
                    id: "first",
                    title: "Example!",
                },
                TestSeries {
                    id: "second",
                    title: "Example?",
                },
            ],
            has_next_page: false,
        })
    });

    assert_eq!(
        block_on(searcher.resolve_title("Example"))
            .unwrap()
            .unwrap()
            .id(),
        "first"
    );
}

#[test]
fn returns_none_when_no_candidate_has_a_title() {
    for candidates in [
        vec![],
        vec![TestSeries {
            id: "untitled",
            title: "",
        }],
    ] {
        let searcher = TestSearcher(|_: &str, _: Option<u16>| {
            Ok(SearchPage {
                items: candidates.clone(),
                has_next_page: false,
            })
        });
        assert!(
            block_on(searcher.resolve_title("Example"))
                .unwrap()
                .is_none()
        );
    }
}

#[test]
fn propagates_search_errors_instead_of_accepting_an_incomplete_search() {
    let searcher = TestSearcher(|_: &str, number: Option<u16>| match number {
        Some(1) => Ok(SearchPage {
            items: vec![TestSeries {
                id: "approximate",
                title: "Example Extended",
            }],
            has_next_page: true,
        }),
        Some(2) => Err("search unavailable"),
        _ => panic!("unexpected page: {number:?}"),
    });

    let error = block_on(anifile::resolve(
        &[TestFile {
            index: 3,
            name: Some("Example - 01.mkv"),
        }],
        &searcher,
        &TestSeries {
            id: "approximate",
            title: "",
        },
        ResolveOptions {
            episode: Some(1),
            ..ResolveOptions::default()
        },
    ))
    .unwrap_err();
    assert_eq!(error, Error::Search("search unavailable"));
}

#[test]
fn ignores_missing_names_and_files_without_episode_metadata() {
    let searcher = TestSearcher(|_: &str, _: Option<u16>| {
        panic!("unparseable files must not trigger a search")
    });
    let files = [
        TestFile {
            index: 1,
            name: None,
        },
        TestFile {
            index: 2,
            name: Some(""),
        },
        TestFile {
            index: 3,
            name: Some("README.txt"),
        },
    ];

    assert_eq!(
        block_on(anifile::resolve(
            &files,
            &searcher,
            &TestSeries {
                id: "example",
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
    assert_eq!(
        block_on(anifile::resolve::<TestFile, _>(
            &[],
            &searcher,
            &TestSeries {
                id: "example",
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

fn dxd_candidates() -> Vec<TestSeries> {
    vec![
        TestSeries {
            id: "6550",
            title: "High School DxD",
        },
        TestSeries {
            id: "7258",
            title: "High School DxD New",
        },
        TestSeries {
            id: "8514",
            title: "High School DxD BorN",
        },
        TestSeries {
            id: "12677",
            title: "High School DxD Hero",
        },
        TestSeries {
            id: "6801",
            title: "High School DxD OVA",
        },
        TestSeries {
            id: "6944",
            title: "High School DxD Specials",
        },
    ]
}

fn dxd_files() -> Vec<TestFile> {
    vec![
        TestFile {
            index: 0,
            name: Some("[Judas] High School DxD S1 - SP01.mkv"),
        },
        TestFile {
            index: 1,
            name: Some("[Judas] High School DxD S1 - SP02.mkv"),
        },
        TestFile {
            index: 6,
            name: Some("[Judas] High School DxD S1 - 01.mkv"),
        },
        TestFile {
            index: 7,
            name: Some("[Judas] High School DxD S1 - 02.mkv"),
        },
        TestFile {
            index: 18,
            name: Some("[Judas] High School DxD S1 - NCED.mkv"),
        },
        TestFile {
            index: 19,
            name: Some("[Judas] High School DxD S1 - NCOP.mkv"),
        },
        TestFile {
            index: 20,
            name: Some("[Judas] High School DxD S1 - OVA 1.mkv"),
        },
        TestFile {
            index: 21,
            name: Some("[Judas] High School DxD S1 - OVA 2.mkv"),
        },
    ]
}

#[test]
fn separates_regular_episodes_specials_and_ovas_in_the_same_season() {
    for reverse_files in [false, true] {
        for reverse_candidates in [false, true] {
            let mut files = dxd_files();
            if reverse_files {
                files.reverse();
            }
            let searcher = TestSearcher(|_: &str, _: Option<u16>| {
                let mut candidates = dxd_candidates();
                if reverse_candidates {
                    candidates.reverse();
                }
                Ok(SearchPage {
                    items: candidates,
                    has_next_page: false,
                })
            });

            for (id, episode, index) in [
                ("6550", 1, 6),
                ("6550", 2, 7),
                ("6944", 1, 0),
                ("6944", 2, 1),
                ("6801", 1, 20),
                ("6801", 2, 21),
            ] {
                assert_eq!(
                    block_on(anifile::resolve(
                        &files,
                        &searcher,
                        &TestSeries { id, title: "" },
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
        }
    }
}

#[test]
fn does_not_use_specials_or_ovas_when_regular_episodes_are_missing() {
    let searcher = TestSearcher(|_: &str, _: Option<u16>| {
        Ok(SearchPage {
            items: dxd_candidates(),
            has_next_page: false,
        })
    });
    let files = dxd_files()
        .into_iter()
        .filter(|file| ![6, 7].contains(&file.index))
        .collect::<Vec<_>>();
    assert_eq!(
        block_on(anifile::resolve(
            &files,
            &searcher,
            &TestSeries {
                id: "6550",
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
fn special_searches_preserve_both_season_and_type() {
    let searcher = TestSearcher(|query: &str, _: Option<u16>| {
        let items = match query {
            "Example 2nd Season Specials" => vec![],
            "Example Season 2 Specials" => vec![TestSeries {
                id: "specials",
                title: "Example Season 2 Specials",
            }],
            _ => panic!("unexpected query: {query}"),
        };
        Ok(SearchPage {
            items,
            has_next_page: false,
        })
    });
    assert_eq!(
        block_on(anifile::resolve(
            &[TestFile {
                index: 3,
                name: Some("Example S2 - SP01.mkv")
            }],
            &searcher,
            &TestSeries {
                id: "specials",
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
            file_index: 3
        }]
    );
}

#[test]
fn special_label_variants_resolve_to_the_specials_title() {
    for name in [
        "Example S1 - SP01.mkv",
        "Example S1 - Special 01.mkv",
        "Example S1 - Specials 01.mkv",
    ] {
        let searcher = TestSearcher(|query: &str, _: Option<u16>| {
            assert_eq!(query, "Example Specials");
            Ok(SearchPage {
                items: vec![TestSeries {
                    id: "specials",
                    title: "Example Specials",
                }],
                has_next_page: false,
            })
        });
        assert_eq!(
            block_on(anifile::resolve(
                &[TestFile {
                    index: 8,
                    name: Some(name)
                }],
                &searcher,
                &TestSeries {
                    id: "specials",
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
                file_index: 8
            }]
        );
    }
}

#[test]
fn numbered_openings_and_endings_are_not_selected_as_episodes() {
    let searcher =
        TestSearcher(|_: &str, _: Option<u16>| panic!("opening or ending triggered a search"));
    let files = [
        TestFile {
            index: 34,
            name: Some("[Judas] High School DxD S2 - NCED 1.mkv"),
        },
        TestFile {
            index: 36,
            name: Some("[Judas] High School DxD S2 - NCOP 1.mkv"),
        },
    ];
    assert_eq!(
        block_on(anifile::resolve(
            &files,
            &searcher,
            &TestSeries {
                id: "7258",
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
fn fallback_resolves_bokutachi_when_the_recap_has_the_closest_title() {
    let files = [
        TestFile {
            index: 7,
            name: Some("[EMBER] Bokutachi no Remake - 02.mkv"),
        },
        TestFile {
            index: 3,
            name: Some("[EMBER] Bokutachi no Remake - 01.mkv"),
        },
        TestFile {
            index: 5,
            name: Some("[EMBER] Bokutachi no Remake - 06.5.mkv"),
        },
    ];
    let searcher = TestSearcher(|query: &str, _: Option<u16>| {
        assert_eq!(query, "Bokutachi no Remake");
        Ok(SearchPage {
            items: vec![
                TestSeries {
                    id: "42924",
                    title: "Remake our Life!",
                },
                TestSeries {
                    id: "44990",
                    title: "Bokutachi no Remake Recap",
                },
            ],
            has_next_page: false,
        })
    });
    assert_eq!(
        block_on(anifile::resolve(
            &files,
            &searcher,
            &TestSeries {
                id: "42924",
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
    for (episode, index) in [(1, 3), (2, 7)] {
        assert_eq!(
            block_on(anifile::resolve(
                &files,
                &searcher,
                &TestSeries {
                    id: "42924",
                    title: ""
                },
                ResolveOptions {
                    fallback: anifile::Fallback::AllFiles,
                    episode: Some(episode)
                }
            ))
            .unwrap(),
            vec![MatchedEpisode {
                episode,
                file_index: index
            }]
        );
    }
}

#[test]
fn fallback_handles_empty_search_results_and_keeps_the_requested_episode() {
    let searcher = TestSearcher(|_: &str, _: Option<u16>| {
        Ok(SearchPage {
            items: vec![],
            has_next_page: false,
        })
    });
    let files = [
        TestFile {
            index: 20,
            name: Some("Example - 02.mkv"),
        },
        TestFile {
            index: 10,
            name: Some("Example - 01.mkv"),
        },
    ];
    for (episode, expected) in [
        (
            1,
            vec![MatchedEpisode {
                episode: 1,
                file_index: 10,
            }],
        ),
        (
            2,
            vec![MatchedEpisode {
                episode: 2,
                file_index: 20,
            }],
        ),
        (3, vec![]),
    ] {
        assert_eq!(
            block_on(anifile::resolve(
                &files,
                &searcher,
                &TestSeries {
                    id: "expected",
                    title: ""
                },
                ResolveOptions {
                    fallback: anifile::Fallback::AllFiles,
                    episode: Some(episode)
                }
            ))
            .unwrap(),
            expected
        );
    }
}

#[test]
fn fallback_keeps_untitled_videos_without_a_parent_path() {
    let searcher =
        TestSearcher(|_: &str, _: Option<u16>| panic!("untitled file should not trigger a search"));
    let files = [
        TestFile {
            index: 10,
            name: Some("E01.mkv"),
        },
        TestFile {
            index: 20,
            name: Some("E02.mkv"),
        },
    ];
    assert_eq!(
        block_on(anifile::resolve(
            &files,
            &searcher,
            &TestSeries {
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
    assert_eq!(
        block_on(anifile::resolve(
            &files,
            &searcher,
            &TestSeries {
                id: "expected",
                title: ""
            },
            ResolveOptions {
                fallback: anifile::Fallback::AllFiles,
                episode: Some(1)
            }
        ))
        .unwrap(),
        vec![MatchedEpisode {
            episode: 1,
            file_index: 10
        }]
    );
}

#[test]
fn fallback_resolves_plunderer_without_searching_other_episodes() {
    let searcher = TestSearcher(|query: &str, _: Option<u16>| {
        assert_ne!(
            query, "Plunderer",
            "episode 9 must not trigger a search for episode 7"
        );
        Ok(SearchPage {
            items: match query {
                "Plunderer" => vec![TestSeries {
                    id: "40600",
                    title: "Plunderer",
                }],
                _ => vec![TestSeries {
                    id: "other",
                    title: "Another Series",
                }],
            },
            has_next_page: false,
        })
    });
    let mut files = vec![
        TestFile {
            index: 8,
            name: Some("S01E09-Plunderer V2.mkv"),
        },
        TestFile {
            index: 6,
            name: Some("S01E07-It was Delicious.mkv"),
        },
    ];
    for (fallback, expected) in [
        (anifile::Fallback::None, vec![]),
        (
            anifile::Fallback::AllFiles,
            vec![MatchedEpisode {
                episode: 7,
                file_index: 6,
            }],
        ),
    ] {
        assert_eq!(
            block_on(anifile::resolve(
                &files,
                &searcher,
                &TestSeries {
                    id: "40600",
                    title: ""
                },
                ResolveOptions {
                    fallback,
                    episode: Some(7)
                }
            ))
            .unwrap(),
            expected
        );
    }

    files.push(TestFile {
        index: 24,
        name: Some("Other S02E07.mkv"),
    });
    let error = block_on(anifile::resolve(
        &files,
        &searcher,
        &TestSeries {
            id: "40600",
            title: "",
        },
        ResolveOptions {
            fallback: anifile::Fallback::AllFiles,
            episode: Some(7),
        },
    ))
    .unwrap_err();
    assert_eq!(error, Error::AmbiguousFallback { episode: 7 });
}

#[test]
fn a_verified_episode_takes_priority_over_fallback_candidates() {
    let searcher = TestSearcher(|query: &str, _: Option<u16>| {
        Ok(SearchPage {
            items: if query == "Example" {
                vec![TestSeries {
                    id: "expected",
                    title: "Example",
                }]
            } else {
                vec![]
            },
            has_next_page: false,
        })
    });
    let files = [
        TestFile {
            index: 10,
            name: Some("Other - 01.mkv"),
        },
        TestFile {
            index: 20,
            name: Some("Example - 01.mkv"),
        },
    ];
    assert_eq!(
        block_on(anifile::resolve(
            &files,
            &searcher,
            &TestSeries {
                id: "expected",
                title: ""
            },
            ResolveOptions {
                fallback: anifile::Fallback::AllFiles,
                episode: Some(1)
            }
        ))
        .unwrap(),
        vec![MatchedEpisode {
            episode: 1,
            file_index: 20
        }]
    );
}

#[test]
fn fallback_rejects_duplicate_episode_numbers_across_seasons_or_types() {
    let searcher = TestSearcher(|_: &str, _: Option<u16>| {
        Ok(SearchPage {
            items: vec![],
            has_next_page: false,
        })
    });
    for names in [
        ["Example S01E01.mkv", "Example S02E01.mkv"],
        ["Example S1 - 01.mkv", "Example S1 - SP01.mkv"],
    ] {
        for reverse in [false, true] {
            let mut files = [
                TestFile {
                    index: 10,
                    name: Some(names[0]),
                },
                TestFile {
                    index: 20,
                    name: Some(names[1]),
                },
            ];
            if reverse {
                files.reverse();
            }
            let error = block_on(anifile::resolve(
                &files,
                &searcher,
                &TestSeries {
                    id: "expected",
                    title: "",
                },
                ResolveOptions {
                    fallback: anifile::Fallback::AllFiles,
                    episode: Some(1),
                },
            ))
            .unwrap_err();
            assert_eq!(error, Error::AmbiguousFallback { episode: 1 });
        }
    }
}

#[test]
fn fallback_ignores_openings_and_endings_but_keeps_ovas() {
    let searcher = TestSearcher(|_: &str, _: Option<u16>| {
        Ok(SearchPage {
            items: vec![],
            has_next_page: false,
        })
    });
    let files = [
        TestFile {
            index: 2,
            name: Some("Example S1 - NCOP 1.mkv"),
        },
        TestFile {
            index: 3,
            name: Some("Example S1 - NCED 1.mkv"),
        },
        TestFile {
            index: 4,
            name: Some("Example S1 - OVA 1.mkv"),
        },
    ];
    assert_eq!(
        block_on(anifile::resolve(
            &files,
            &searcher,
            &TestSeries {
                id: "expected",
                title: ""
            },
            ResolveOptions {
                fallback: anifile::Fallback::AllFiles,
                episode: Some(1)
            }
        ))
        .unwrap(),
        vec![MatchedEpisode {
            episode: 1,
            file_index: 4
        }]
    );
}

#[test]
fn fallback_does_not_hide_search_errors() {
    let searcher = TestSearcher(|_: &str, _: Option<u16>| Err("search unavailable"));
    let error = block_on(anifile::resolve(
        &[TestFile {
            index: 10,
            name: Some("Example - 01.mkv"),
        }],
        &searcher,
        &TestSeries {
            id: "expected",
            title: "",
        },
        ResolveOptions {
            fallback: anifile::Fallback::AllFiles,
            episode: Some(1),
        },
    ))
    .unwrap_err();
    assert_eq!(error, Error::Search("search unavailable"));
}

#[test]
fn does_not_search_when_no_group_contains_the_requested_episode() {
    let searcher = TestSearcher(|_: &str, _: Option<u16>| {
        panic!("groups without the requested episode must not trigger a search")
    });
    let files = [TestFile {
        index: 8,
        name: Some("S01E09-Plunderer V2.mkv"),
    }];
    for fallback in [anifile::Fallback::None, anifile::Fallback::AllFiles] {
        assert_eq!(
            block_on(anifile::resolve(
                &files,
                &searcher,
                &TestSeries {
                    id: "40600",
                    title: ""
                },
                ResolveOptions {
                    fallback,
                    episode: Some(7)
                }
            ))
            .unwrap(),
            vec![]
        );
    }
}
