use anifile::{Error, IndexedFile, SearchPage, Searcher, Series, find_episode};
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

    fn title(&self) -> &str {
        self.title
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

fn page(items: Vec<TestSeries>, has_next_page: bool) -> SearchPage<TestSeries> {
    SearchPage {
        items,
        has_next_page,
    }
}

fn series(id: &'static str, title: &'static str) -> TestSeries {
    TestSeries { id, title }
}

fn file(index: usize, name: &'static str) -> TestFile {
    TestFile {
        index,
        name: Some(name),
    }
}

fn season_candidates() -> Vec<TestSeries> {
    vec![
        series(
            "season-1",
            "Is It Wrong to Try to Pick Up Girls in a Dungeon?",
        ),
        series(
            "season-2",
            "Is It Wrong to Try to Pick Up Girls in a Dungeon? II",
        ),
    ]
}

fn season_files() -> Vec<TestFile> {
    vec![
        file(
            42,
            "Is It Wrong To Try To Pick Up Girls In A Dungeon - S01E01 - Adventurer Bell Cranel.mkv",
        ),
        file(
            7,
            "Is It Wrong To Try To Pick Up Girls In A Dungeon - S02E01 - Party Banquet Of The Gods.mkv",
        ),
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
                Ok(page(candidates, false))
            });

            assert_eq!(
                block_on(find_episode(
                    &files,
                    &searcher,
                    "season-1",
                    1,
                    anifile::ResolveOptions::default()
                ))
                .unwrap(),
                Some(42)
            );
            assert_eq!(
                block_on(find_episode(
                    &files,
                    &searcher,
                    "season-2",
                    1,
                    anifile::ResolveOptions::default()
                ))
                .unwrap(),
                Some(7)
            );
        }
    }
}

#[test]
fn rejects_a_different_season_even_when_the_requested_id_is_in_search_results() {
    let files = season_files();
    let searcher = TestSearcher(|_: &str, _: Option<u16>| Ok(page(season_candidates(), false)));

    assert_eq!(
        block_on(find_episode(
            &files[1..],
            &searcher,
            "season-1",
            1,
            anifile::ResolveOptions::default()
        ))
        .unwrap(),
        None
    );
    assert_eq!(
        block_on(find_episode(
            &files[..1],
            &searcher,
            "season-2",
            1,
            anifile::ResolveOptions::default()
        ))
        .unwrap(),
        None
    );
}

#[test]
fn selects_the_requested_episode_and_preserves_the_original_file_index() {
    let files = [
        file(13, "Example - 01.mkv"),
        file(81, "Example - 02.mkv"),
        file(5, "Example - 03.mkv"),
    ];
    let searcher = TestSearcher(|query: &str, _: Option<u16>| {
        assert_eq!(query, "Example");
        Ok(page(vec![series("example", "Example")], false))
    });

    assert_eq!(
        block_on(find_episode(
            &files,
            &searcher,
            "example",
            2,
            anifile::ResolveOptions::default()
        ))
        .unwrap(),
        Some(81)
    );
    assert_eq!(
        block_on(find_episode(
            &files,
            &searcher,
            "example",
            4,
            anifile::ResolveOptions::default()
        ))
        .unwrap(),
        None
    );
}

#[test]
fn does_not_fall_back_to_the_base_title_for_later_seasons() {
    let searcher = TestSearcher(|query: &str, _: Option<u16>| {
        assert!(matches!(query, "Example 2nd Season" | "Example Season 2"));
        Ok(page(vec![], false))
    });

    assert_eq!(
        block_on(find_episode(
            &[file(3, "Example - S02E01.mkv")],
            &searcher,
            "example",
            1,
            anifile::ResolveOptions::default()
        ))
        .unwrap(),
        None
    );
}

#[test]
fn tries_the_next_season_variant_when_the_first_has_no_results() {
    let searcher = TestSearcher(|query: &str, _: Option<u16>| {
        let items = match query {
            "Example 2nd Season" => vec![],
            "Example Season 2" => vec![series("season-2", "Example Season 2")],
            _ => panic!("unexpected query: {query}"),
        };
        Ok(page(items, false))
    });

    assert_eq!(
        block_on(find_episode(
            &[file(3, "Example - S02E01.mkv")],
            &searcher,
            "season-2",
            1,
            anifile::ResolveOptions::default()
        ))
        .unwrap(),
        Some(3)
    );
}

#[test]
fn does_not_try_other_variants_just_to_find_the_requested_id() {
    let searcher = TestSearcher(|query: &str, _: Option<u16>| {
        assert_eq!(query, "Example 2nd Season");
        Ok(page(vec![series("season-2", "Example 2nd Season")], false))
    });

    assert_eq!(
        block_on(find_episode(
            &[file(3, "Example - S02E01.mkv")],
            &searcher,
            "season-1",
            1,
            anifile::ResolveOptions::default()
        ))
        .unwrap(),
        None
    );
}

#[test]
fn chooses_the_closest_title_across_pages() {
    let searcher = TestSearcher(|query: &str, number: Option<u16>| {
        assert_eq!(query, "Example");
        Ok(match number {
            Some(1) => page(vec![series("farther", "Example Extended")], true),
            Some(2) => page(vec![series("closer", "Example!")], false),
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
        Ok(page(
            vec![series("other", "Example II"), series("exact", "EXAMPLE")],
            true,
        ))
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
        Ok(page(
            vec![series("first", "Example!"), series("second", "Example?")],
            false,
        ))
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
    for candidates in [vec![], vec![series("untitled", "")]] {
        let searcher = TestSearcher(|_: &str, _: Option<u16>| Ok(page(candidates.clone(), false)));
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
        Some(1) => Ok(page(vec![series("approximate", "Example Extended")], true)),
        Some(2) => Err("search unavailable"),
        _ => panic!("unexpected page: {number:?}"),
    });

    let error = block_on(find_episode(
        &[file(3, "Example - 01.mkv")],
        &searcher,
        "approximate",
        1,
        anifile::ResolveOptions::default(),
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
        file(2, ""),
        file(3, "README.txt"),
    ];

    assert_eq!(
        block_on(find_episode(
            &files,
            &searcher,
            "example",
            1,
            anifile::ResolveOptions::default()
        ))
        .unwrap(),
        None
    );
    assert_eq!(
        block_on(find_episode::<TestFile, _>(
            &[],
            &searcher,
            "example",
            1,
            anifile::ResolveOptions::default()
        ))
        .unwrap(),
        None
    );
}

fn dxd_candidates() -> Vec<TestSeries> {
    vec![
        series("6550", "High School DxD"),
        series("7258", "High School DxD New"),
        series("8514", "High School DxD BorN"),
        series("12677", "High School DxD Hero"),
        series("6801", "High School DxD OVA"),
        series("6944", "High School DxD Specials"),
    ]
}

fn dxd_files() -> Vec<TestFile> {
    vec![
        file(0, "[Judas] High School DxD S1 - SP01.mkv"),
        file(1, "[Judas] High School DxD S1 - SP02.mkv"),
        file(6, "[Judas] High School DxD S1 - 01.mkv"),
        file(7, "[Judas] High School DxD S1 - 02.mkv"),
        file(18, "[Judas] High School DxD S1 - NCED.mkv"),
        file(19, "[Judas] High School DxD S1 - NCOP.mkv"),
        file(20, "[Judas] High School DxD S1 - OVA 1.mkv"),
        file(21, "[Judas] High School DxD S1 - OVA 2.mkv"),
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
                Ok(page(candidates, false))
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
                    block_on(find_episode(
                        &files,
                        &searcher,
                        id,
                        episode,
                        anifile::ResolveOptions::default()
                    ))
                    .unwrap(),
                    Some(index)
                );
            }
        }
    }
}

#[test]
fn does_not_use_specials_or_ovas_when_regular_episodes_are_missing() {
    let searcher = TestSearcher(|_: &str, _: Option<u16>| Ok(page(dxd_candidates(), false)));
    let files = dxd_files()
        .into_iter()
        .filter(|file| ![6, 7].contains(&file.index))
        .collect::<Vec<_>>();
    assert_eq!(
        block_on(find_episode(
            &files,
            &searcher,
            "6550",
            1,
            anifile::ResolveOptions::default()
        ))
        .unwrap(),
        None
    );
}

#[test]
fn special_searches_preserve_both_season_and_type() {
    let searcher = TestSearcher(|query: &str, _: Option<u16>| {
        let items = match query {
            "Example 2nd Season Specials" => vec![],
            "Example Season 2 Specials" => vec![series("specials", "Example Season 2 Specials")],
            _ => panic!("unexpected query: {query}"),
        };
        Ok(page(items, false))
    });
    assert_eq!(
        block_on(find_episode(
            &[file(3, "Example S2 - SP01.mkv")],
            &searcher,
            "specials",
            1,
            anifile::ResolveOptions::default()
        ))
        .unwrap(),
        Some(3)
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
            Ok(page(vec![series("specials", "Example Specials")], false))
        });
        assert_eq!(
            block_on(find_episode(
                &[file(8, name)],
                &searcher,
                "specials",
                1,
                anifile::ResolveOptions::default()
            ))
            .unwrap(),
            Some(8)
        );
    }
}

#[test]
fn numbered_openings_and_endings_are_not_selected_as_episodes() {
    let searcher =
        TestSearcher(|_: &str, _: Option<u16>| panic!("opening or ending triggered a search"));
    let files = [
        file(34, "[Judas] High School DxD S2 - NCED 1.mkv"),
        file(36, "[Judas] High School DxD S2 - NCOP 1.mkv"),
    ];
    assert_eq!(
        block_on(find_episode(
            &files,
            &searcher,
            "7258",
            1,
            anifile::ResolveOptions::default()
        ))
        .unwrap(),
        None
    );
}

#[test]
fn fallback_resolves_bokutachi_when_the_recap_has_the_closest_title() {
    let files = [
        file(7, "[EMBER] Bokutachi no Remake - 02.mkv"),
        file(3, "[EMBER] Bokutachi no Remake - 01.mkv"),
        file(5, "[EMBER] Bokutachi no Remake - 06.5.mkv"),
    ];
    let searcher = TestSearcher(|query: &str, _: Option<u16>| {
        assert_eq!(query, "Bokutachi no Remake");
        Ok(page(
            vec![
                series("42924", "Remake our Life!"),
                series("44990", "Bokutachi no Remake Recap"),
            ],
            false,
        ))
    });
    assert_eq!(
        block_on(find_episode(
            &files,
            &searcher,
            "42924",
            1,
            anifile::ResolveOptions::default()
        ))
        .unwrap(),
        None
    );
    for (episode, index) in [(1, 3), (2, 7)] {
        assert_eq!(
            block_on(find_episode(
                &files,
                &searcher,
                "42924",
                episode,
                anifile::ResolveOptions {
                    fallback: anifile::Fallback::AllFiles
                }
            ))
            .unwrap(),
            Some(index)
        );
    }
}

#[test]
fn fallback_handles_empty_search_results_and_keeps_the_requested_episode() {
    let searcher = TestSearcher(|_: &str, _: Option<u16>| Ok(page(vec![], false)));
    let files = [file(20, "Example - 02.mkv"), file(10, "Example - 01.mkv")];
    for (episode, expected) in [(1, Some(10)), (2, Some(20)), (3, None)] {
        assert_eq!(
            block_on(find_episode(
                &files,
                &searcher,
                "expected",
                episode,
                anifile::ResolveOptions {
                    fallback: anifile::Fallback::AllFiles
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
    let files = [file(10, "E01.mkv"), file(20, "E02.mkv")];
    assert_eq!(
        block_on(find_episode(
            &files,
            &searcher,
            "expected",
            1,
            anifile::ResolveOptions::default()
        ))
        .unwrap(),
        None
    );
    assert_eq!(
        block_on(find_episode(
            &files,
            &searcher,
            "expected",
            1,
            anifile::ResolveOptions {
                fallback: anifile::Fallback::AllFiles
            }
        ))
        .unwrap(),
        Some(10)
    );
}

#[test]
fn fallback_resolves_plunderer_without_searching_other_episodes() {
    let searcher = TestSearcher(|query: &str, _: Option<u16>| {
        assert_ne!(
            query, "Plunderer",
            "episode 9 must not trigger a search for episode 7"
        );
        Ok(page(
            match query {
                "Plunderer" => vec![series("40600", "Plunderer")],
                _ => vec![series("other", "Another Series")],
            },
            false,
        ))
    });
    let mut files = vec![
        file(8, "S01E09-Plunderer V2.mkv"),
        file(6, "S01E07-It was Delicious.mkv"),
    ];
    for (fallback, expected) in [
        (anifile::Fallback::None, None),
        (anifile::Fallback::AllFiles, Some(6)),
    ] {
        assert_eq!(
            block_on(find_episode(
                &files,
                &searcher,
                "40600",
                7,
                anifile::ResolveOptions { fallback }
            ))
            .unwrap(),
            expected
        );
    }

    files.push(file(24, "Other S02E07.mkv"));
    let error = block_on(find_episode(
        &files,
        &searcher,
        "40600",
        7,
        anifile::ResolveOptions {
            fallback: anifile::Fallback::AllFiles,
        },
    ))
    .unwrap_err();
    assert_eq!(error, Error::AmbiguousFallback { episode: 7 });
}

#[test]
fn a_verified_episode_takes_priority_over_fallback_candidates() {
    let searcher = TestSearcher(|query: &str, _: Option<u16>| {
        Ok(page(
            if query == "Example" {
                vec![series("expected", "Example")]
            } else {
                vec![]
            },
            false,
        ))
    });
    let files = [file(10, "Other - 01.mkv"), file(20, "Example - 01.mkv")];
    assert_eq!(
        block_on(find_episode(
            &files,
            &searcher,
            "expected",
            1,
            anifile::ResolveOptions {
                fallback: anifile::Fallback::AllFiles
            }
        ))
        .unwrap(),
        Some(20)
    );
}

#[test]
fn fallback_rejects_duplicate_episode_numbers_across_seasons_or_types() {
    let searcher = TestSearcher(|_: &str, _: Option<u16>| Ok(page(vec![], false)));
    for names in [
        ["Example S01E01.mkv", "Example S02E01.mkv"],
        ["Example S1 - 01.mkv", "Example S1 - SP01.mkv"],
    ] {
        for reverse in [false, true] {
            let mut files = [file(10, names[0]), file(20, names[1])];
            if reverse {
                files.reverse();
            }
            let error = block_on(find_episode(
                &files,
                &searcher,
                "expected",
                1,
                anifile::ResolveOptions {
                    fallback: anifile::Fallback::AllFiles,
                },
            ))
            .unwrap_err();
            assert_eq!(error, Error::AmbiguousFallback { episode: 1 });
        }
    }
}

#[test]
fn fallback_ignores_openings_and_endings_but_keeps_ovas() {
    let searcher = TestSearcher(|_: &str, _: Option<u16>| Ok(page(vec![], false)));
    let files = [
        file(2, "Example S1 - NCOP 1.mkv"),
        file(3, "Example S1 - NCED 1.mkv"),
        file(4, "Example S1 - OVA 1.mkv"),
    ];
    assert_eq!(
        block_on(find_episode(
            &files,
            &searcher,
            "expected",
            1,
            anifile::ResolveOptions {
                fallback: anifile::Fallback::AllFiles
            }
        ))
        .unwrap(),
        Some(4)
    );
}

#[test]
fn fallback_does_not_hide_search_errors() {
    let searcher = TestSearcher(|_: &str, _: Option<u16>| Err("search unavailable"));
    let error = block_on(find_episode(
        &[file(10, "Example - 01.mkv")],
        &searcher,
        "expected",
        1,
        anifile::ResolveOptions {
            fallback: anifile::Fallback::AllFiles,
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
    let files = [file(8, "S01E09-Plunderer V2.mkv")];
    for fallback in [anifile::Fallback::None, anifile::Fallback::AllFiles] {
        assert_eq!(
            block_on(find_episode(
                &files,
                &searcher,
                "40600",
                7,
                anifile::ResolveOptions { fallback }
            ))
            .unwrap(),
            None
        );
    }
}
