//! Regression coverage for multi-source tabs, deferred searches, Unicode editing, and bounded layouts.

use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use mcpm_backend::operations::mods::source::Configuration;
use mcpm_lib::source::{ProjectId, ProjectInfo, ProjectRef, SearchPage, SearchQuery, SourceId};
use ratatui::{
    Terminal,
    backend::{Backend, TestBackend},
};
use unicode_width::UnicodeWidthStr;

use super::{
    Browser, Focus, SourceSession,
    input::{self, Action},
    view,
};

fn session(source: &str, query: SearchQuery, page: SearchPage) -> SourceSession {
    let config = Configuration::from(source);
    let desc = config.describe().unwrap();
    SourceSession::new(
        config,
        desc.id.clone(),
        desc.display_name().to_owned(),
        query,
        None,
        Ok(page),
    )
}

fn single_browser(source: &str, draft: &str, query: SearchQuery, page: SearchPage) -> Browser {
    Browser::new(draft, vec![session(source, query, page)], 0)
}

#[test]
fn unicode_editing_keeps_cursor_on_character_boundaries() {
    let page = SearchPage {
        projects: vec![],
        offset: 0,
        total: Some(0),
    };
    let mut browser = single_browser("modrinth", "机械动力🦀", SearchQuery::default(), page);
    browser.focus = Focus::Search;
    for code in [
        KeyCode::Left,
        KeyCode::Backspace,
        KeyCode::Char('猫'),
        KeyCode::Delete,
    ] {
        assert_eq!(
            browser.handle(KeyEvent::new(code, KeyModifiers::NONE)),
            Action::Redraw
        );
        assert!(browser.draft.is_char_boundary(browser.cursor));
    }
    assert_eq!(browser.draft, "机械动猫");
    assert_eq!(browser.cursor, browser.draft.len());
}

#[test]
fn search_scrolls_with_unicode_cursor_inside_viewport() {
    let source = format!("{} @loader fabric", "机械动力🦀".repeat(20));
    let page = SearchPage {
        projects: vec![],
        offset: 0,
        total: None,
    };
    let mut browser = single_browser("modrinth", &source, SearchQuery::default(), page);
    browser.focus = Focus::Search;
    let mut terminal = Terminal::new(TestBackend::new(28, 16)).unwrap();
    terminal
        .draw(|frame| view::draw(frame, &mut browser, ""))
        .unwrap();
    assert!(rows(&terminal)[1].contains("@loader fabric"));
    let cursor = terminal.backend_mut().get_cursor_position().unwrap();
    assert!(cursor.x < 26 && cursor.y == 1);
    assert_eq!(browser.draft, source);
}

#[test]
fn selection_stays_visible_across_resizing_and_detail_expansion() {
    let query = SearchQuery {
        query: "机械动力".repeat(30),
        ..Default::default()
    };
    let project = ProjectInfo {
        reference: ProjectRef {
            source: SourceId("curseforge".into()),
            id: ProjectId("328085".into()),
        },
        name: "机械动力 Create".into(),
        summary: "A detailed description of the selected mod. ".repeat(15),
        slug: Some("create".into()),
        categories: vec!["technology".into()],
        loaders: [
            "quilt",
            "fabric",
            "forge",
            "liteloader",
            "neoforge",
            "forge",
        ]
        .map(str::to_owned)
        .into(),
        game_versions: vec!["1.20.1".into(), "1.21.1".into()],
        icon_url: None,
        website_url: Some(
            "https://www.curseforge.com/minecraft/mc-mods/create"
                .parse()
                .unwrap(),
        ),
    };
    let page = SearchPage {
        projects: (0..20)
            .map(|index| ProjectInfo {
                name: format!("机械{index}"),
                slug: Some(format!("mod{index}")),
                ..project.clone()
            })
            .collect(),
        offset: 0,
        total: Some(20),
    };
    for (width, height) in [(28, 16), (80, 24), (140, 45)] {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        let mut browser = single_browser("curseforge", &query.query, query.clone(), page.clone());
        browser.select(19);
        terminal
            .draw(|frame| view::draw(frame, &mut browser, ""))
            .unwrap();
        let rendered = rows(&terminal);
        let result_rows =
            &rendered[usize::from(browser.table_area.y)..usize::from(browser.table_area.bottom())];
        assert!(result_rows.iter().any(|row| row.contains("机械19")));
        assert!(browser.session().table.offset() > 0);

        browser.focus = Focus::Details;
        browser.handle(KeyEvent::new(KeyCode::End, KeyModifiers::NONE));
        terminal
            .draw(|frame| view::draw(frame, &mut browser, ""))
            .unwrap();
        assert_eq!(browser.session().field, view::FIELD_COUNT - 1);
        assert!(browser.session().detail_offset > 0);
        assert_eq!(
            browser.handle(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
            Action::Redraw
        );
        terminal
            .draw(|frame| view::draw(frame, &mut browser, ""))
            .unwrap();
        assert!(browser.full_details);
        assert_eq!(browser.table_area.height, 0);
        assert_eq!(
            browser.handle(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
            Action::Redraw
        );
        assert!(!browser.full_details);
        assert!(browser.focus == Focus::Results);
        assert_eq!(browser.session().table.selected(), Some(19));

        browser.focus = Focus::Search;
        terminal
            .draw(|frame| view::draw(frame, &mut browser, ""))
            .unwrap();
        let cursor = terminal.backend_mut().get_cursor_position().unwrap();
        assert!(cursor.x < width - 1 && cursor.y == 1);
    }
}

#[test]
fn mouse_navigation_uses_rendered_table_offset_and_never_fetches_pages() {
    let page = SearchPage {
        projects: (0..20)
            .map(|index| ProjectInfo {
                reference: ProjectRef {
                    source: SourceId("modrinth".into()),
                    id: ProjectId(format!("test-{index}")),
                },
                name: format!("Project {index:02}"),
                summary: String::new(),
                slug: Some(format!("project-{index:02}")),
                categories: Vec::new(),
                loaders: Vec::new(),
                game_versions: Vec::new(),
                icon_url: None,
                website_url: None,
            })
            .collect(),
        offset: 20,
        total: Some(100),
    };
    let mut browser = single_browser("modrinth", "create", SearchQuery::default(), page);
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    browser.select(19);
    terminal
        .draw(|frame| view::draw(frame, &mut browser, ""))
        .unwrap();
    let mouse = |kind, column, row| {
        Event::Mouse(MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        })
    };
    let area = browser.table_area;
    let offset = browser.session().table.offset();
    let buffer = terminal.backend().buffer();
    let expected_name = format!("Project {offset:02}");
    let y = (area.y..area.bottom())
        .find(|&row| {
            (area.x..area.right())
                .map(|x| buffer[(x, row)].symbol())
                .collect::<String>()
                .contains(&expected_name)
        })
        .expect("first visible offset project rendered in table");
    let x = area.x + 1;
    assert_eq!(
        input::handle(
            &mut browser,
            mouse(MouseEventKind::Down(MouseButton::Left), x, y),
        ),
        Action::Redraw
    );
    assert_eq!(browser.session().table.selected(), Some(offset));
    assert_eq!(
        input::handle(
            &mut browser,
            mouse(MouseEventKind::Down(MouseButton::Left), x, y + 1),
        ),
        Action::Redraw
    );
    assert_eq!(browser.session().table.selected(), Some(offset));
    browser.select(19);
    assert_eq!(
        input::handle(&mut browser, mouse(MouseEventKind::ScrollDown, x, y)),
        Action::Redraw
    );
    assert_eq!(browser.session().table.selected(), Some(19));
    assert_eq!(
        browser.handle(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)),
        Action::Page(40)
    );
    let search = browser.search_area;
    assert_eq!(
        input::handle(
            &mut browser,
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                search.x + 2,
                search.y + 1
            ),
        ),
        Action::Redraw
    );
    assert!(browser.focus == Focus::Search);
}

#[test]
fn wrapped_version_rows_preserve_full_values_and_field_navigation() {
    let mut versions: Vec<_> = (1..=20)
        .rev()
        .map(|patch| format!("1.20.{patch}"))
        .collect();
    versions.extend(["1.20", "22.1", "22.2.1", "1.19.4", "24w14a", "1.19.4"].map(str::to_owned));
    let page = SearchPage {
        projects: vec![ProjectInfo {
            reference: ProjectRef {
                source: SourceId("modrinth".into()),
                id: ProjectId("test".into()),
            },
            name: "Create".into(),
            summary: String::new(),
            slug: Some("create".into()),
            categories: vec!["technology".into()],
            loaders: vec!["forge".into()],
            game_versions: versions.clone(),
            icon_url: None,
            website_url: None,
        }],
        offset: 0,
        total: Some(1),
    };
    let mut browser = single_browser("modrinth", "create", SearchQuery::default(), page);
    browser
        .session_mut()
        .completion
        .finish_versions(Ok(versions));
    let mut terminal = Terminal::new(TestBackend::new(60, 24)).unwrap();
    terminal
        .draw(|frame| view::draw(frame, &mut browser, ""))
        .unwrap();
    browser.focus = Focus::Details;
    browser.full_details = true;
    browser.session_mut().field = 5;
    terminal
        .draw(|frame| view::draw(frame, &mut browser, ""))
        .unwrap();
    let version_rows: Vec<_> = browser
        .session()
        .detail_fields
        .iter()
        .enumerate()
        .filter_map(|(row, &field)| (field == 5).then_some(row))
        .collect();
    assert!(version_rows.len() > 2);
    for &row in &version_rows {
        browser.select_detail_row(row);
        assert_eq!(browser.session().field, 5);
    }
    browser.handle(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    assert_eq!(browser.session().field, 6);
    browser.handle(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE));
    assert_eq!(browser.session().field, 5);
    assert_eq!(browser.session().detail_row, *version_rows.last().unwrap());
    terminal
        .resize(ratatui::layout::Rect::new(28, 16, 28, 16))
        .unwrap();
    terminal
        .draw(|frame| view::draw(frame, &mut browser, ""))
        .unwrap();
    browser.handle(KeyEvent::new(KeyCode::End, KeyModifiers::NONE));
    assert_eq!(browser.session().field, view::FIELD_COUNT - 1);
}

#[test]
fn source_tabs_keep_independent_pages_selections_and_version_catalogs() {
    let make_project = |source: &str, id: &str, name: &str| ProjectInfo {
        reference: ProjectRef {
            source: SourceId(source.into()),
            id: ProjectId(id.into()),
        },
        name: name.into(),
        summary: String::new(),
        slug: Some(id.into()),
        categories: Vec::new(),
        loaders: vec!["fabric".into()],
        game_versions: vec!["1.21.1".into()],
        icon_url: None,
        website_url: None,
    };
    let mut first = session(
        "modrinth",
        SearchQuery {
            offset: 20,
            ..Default::default()
        },
        SearchPage {
            projects: vec![
                make_project("modrinth", "sodium", "Sodium"),
                make_project("modrinth", "lithium", "Lithium"),
            ],
            offset: 20,
            total: Some(100),
        },
    );
    first.completion.finish_versions(Ok(vec!["1.21.1".into()]));
    let mut second = session(
        "curseforge",
        SearchQuery {
            offset: 40,
            ..Default::default()
        },
        SearchPage {
            projects: vec![make_project("curseforge", "394468", "Sodium CF")],
            offset: 40,
            total: Some(60),
        },
    );
    second.completion.finish_versions(Ok(vec!["1.20.1".into()]));

    let mut browser = Browser::new("sodium", vec![first, second], 0);
    browser.select(1);
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    terminal
        .draw(|frame| view::draw(frame, &mut browser, ""))
        .unwrap();
    assert_eq!(browser.tab_areas.len(), 2);
    assert!(rows(&terminal)[3].contains("1: Modrinth"));
    assert!(rows(&terminal)[3].contains("2: CurseForge"));

    assert_eq!(
        browser.handle(KeyEvent::new(KeyCode::Char(']'), KeyModifiers::NONE)),
        Action::Redraw
    );
    assert_eq!(browser.active, 1);
    assert_eq!(browser.session().page.offset, 40);
    assert_eq!(browser.session().table.selected(), Some(0));
    assert_eq!(
        browser.session().completion.version_catalog(),
        Some(&["1.20.1".to_owned()][..])
    );

    assert_eq!(
        browser.handle(KeyEvent::new(KeyCode::Char('1'), KeyModifiers::NONE)),
        Action::Redraw
    );
    assert_eq!(browser.active, 0);
    assert_eq!(browser.session().page.offset, 20);
    assert_eq!(browser.session().table.selected(), Some(1));
    assert_eq!(
        browser.session().completion.version_catalog(),
        Some(&["1.21.1".to_owned()][..])
    );

    // Mouse-clicking a rendered source tab switches to that source without losing state.
    let tab2 = browser.tab_areas[1];
    assert_eq!(
        input::handle(
            &mut browser,
            Event::Mouse(MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: tab2.x + 1,
                row: tab2.y,
                modifiers: KeyModifiers::NONE,
            }),
        ),
        Action::Redraw
    );
    assert_eq!(browser.active, 1);
    assert_eq!(browser.session().page.offset, 40);
}

#[test]
fn failed_re_search_preserves_tab_query_server_and_page() {
    use mcpm_backend::operations::mods::source::server::Context as ServerContext;

    let initial_query = SearchQuery {
        query: "sodium".into(),
        game_versions: vec!["1.21.1".into()],
        loaders: vec!["fabric".into()],
        offset: 20,
        ..Default::default()
    };
    let initial_server = Some(ServerContext {
        path: "/srv/minecraft".into(),
        default_version: true,
        default_loader: true,
    });
    let mut tab = SourceSession::new(
        Configuration::from("modrinth"),
        SourceId("modrinth".into()),
        "Modrinth".into(),
        initial_query.clone(),
        initial_server.clone(),
        Ok(SearchPage {
            projects: vec![ProjectInfo {
                reference: ProjectRef {
                    source: SourceId("modrinth".into()),
                    id: ProjectId("sodium".into()),
                },
                name: "Sodium".into(),
                summary: String::new(),
                slug: Some("sodium".into()),
                categories: Vec::new(),
                loaders: vec!["fabric".into()],
                game_versions: vec!["1.21.1".into()],
                icon_url: None,
                website_url: None,
            }],
            offset: 20,
            total: Some(50),
        }),
    );

    let failed_query = SearchQuery {
        query: "broken".into(),
        game_versions: vec!["1.19.4".into()],
        loaders: vec!["forge".into()],
        offset: 0,
        ..Default::default()
    };
    assert!(!tab.apply_search_result(failed_query, None, Err(anyhow::anyhow!("upstream 503"))));
    assert_eq!(tab.query.query, initial_query.query);
    assert_eq!(tab.query.game_versions, initial_query.game_versions);
    assert_eq!(tab.query.loaders, initial_query.loaders);
    assert_eq!(tab.query.offset, 20);
    assert_eq!(
        tab.query_server.as_ref().map(|s| &s.path),
        initial_server.as_ref().map(|s| &s.path)
    );
    assert_eq!(tab.page.offset, 20);
    assert_eq!(tab.page.projects.len(), 1);
    assert!(tab.status.is_some());

    // Discarding an all-failed draft clears draft errors on every tab while preserving committed partial failures.
    let empty_ok = SearchPage {
        projects: Vec::new(),
        offset: 0,
        total: Some(0),
    };
    let mut browser = Browser::new(
        "sodium",
        vec![
            session("modrinth", SearchQuery::default(), empty_ok.clone()),
            session("curseforge", SearchQuery::default(), empty_ok.clone()),
        ],
        0,
    );
    browser.draft = "create".into();
    browser.apply_search_results(
        &SearchQuery {
            query: "create".into(),
            ..Default::default()
        },
        None,
        vec![Ok(empty_ok.clone()), Err(anyhow::anyhow!("cf 503"))],
    );
    assert_eq!(browser.committed, "create");
    assert!(browser.sessions[0].effective_status().is_none());
    assert!(browser.sessions[1].effective_status().is_some());

    browser.focus = Focus::Search;
    browser.draft = "broken".into();
    browser.cursor = browser.draft.len();
    browser.apply_search_results(
        &SearchQuery {
            query: "broken".into(),
            ..Default::default()
        },
        None,
        vec![
            Err(anyhow::anyhow!("mr 503")),
            Err(anyhow::anyhow!("cf 503")),
        ],
    );
    assert_eq!(browser.committed, "create");
    assert!(browser.sessions[0].effective_status().is_some());
    assert!(browser.sessions[1].effective_status().is_some());

    assert_eq!(
        browser.handle(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
        Action::Redraw
    );
    assert_eq!(browser.draft, "create");
    assert!(browser.sessions[0].effective_status().is_none());
    assert!(browser.sessions[1].effective_status().is_some());
}

fn rows(terminal: &Terminal<TestBackend>) -> Vec<String> {
    terminal
        .backend()
        .buffer()
        .content
        .chunks(usize::from(terminal.size().unwrap().width))
        .map(|row| {
            let mut value = String::new();
            let mut cells = row.iter();
            while let Some(cell) = cells.next() {
                value.push_str(cell.symbol());
                for _ in 1..cell.symbol().width() {
                    cells.next();
                }
            }
            value
        })
        .collect()
}
