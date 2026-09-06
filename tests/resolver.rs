use anifile::{IndexedFile, SearchPage, Searcher, Series, find_episode};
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
    F: Fn(&str, Option<u16>) -> anyhow::Result<SearchPage<TestSeries>>,
{
    type Series = TestSeries;

    async fn search(
        &self,
        query: &str,
        page: Option<u16>,
    ) -> anyhow::Result<SearchPage<Self::Series>> {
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
                block_on(find_episode(&files, &searcher, "season-1", 1)).unwrap(),
                Some(42)
            );
            assert_eq!(
                block_on(find_episode(&files, &searcher, "season-2", 1)).unwrap(),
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
        block_on(find_episode(&files[1..], &searcher, "season-1", 1)).unwrap(),
        None
    );
    assert_eq!(
        block_on(find_episode(&files[..1], &searcher, "season-2", 1)).unwrap(),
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
        block_on(find_episode(&files, &searcher, "example", 2)).unwrap(),
        Some(81)
    );
    assert_eq!(
        block_on(find_episode(&files, &searcher, "example", 4)).unwrap(),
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
        Some(2) => anyhow::bail!("search unavailable"),
        _ => panic!("unexpected page: {number:?}"),
    });

    let error = block_on(find_episode(
        &[file(3, "Example - 01.mkv")],
        &searcher,
        "approximate",
        1,
    ))
    .unwrap_err();
    assert_eq!(error.to_string(), "search unavailable");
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
        block_on(find_episode(&files, &searcher, "example", 1)).unwrap(),
        None
    );
    assert_eq!(
        block_on(find_episode::<TestFile, _>(&[], &searcher, "example", 1)).unwrap(),
        None
    );
}
