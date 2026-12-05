//! Multi-source search browsing state and cancellable requests; rendering and keyboard input stay separate.

use mcpm_rich::Role;
use std::{future::Future, pin::Pin, time::Duration};

use super::super::config;
use anyhow::{Context, Result};
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use mcpm_backend::{
    config::MirrorOverrides,
    operations::mods::source::{Configuration, Description, server::Context as ServerContext},
};
use mcpm_exec::service::Executor;
use mcpm_lib::source::{FileQuery, SearchPage, SearchQuery, SourceId};
use tokio::runtime::Runtime;

use super::super::request;
use super::expression::{Expression, ParseError};
use crate::widgets::browser::{self, Screen};
use completion::Completion;
use input::Action;
use ratatui::{layout::Rect, widgets::TableState};

mod completion;
mod input;
mod view;

#[cfg(test)]
mod tests;

pub(super) struct InitialSource {
    pub configuration: Configuration,
    pub description: Description,
    pub result: Result<SearchPage>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Focus {
    Search,
    Results,
    Details,
}

/// Per-source browsing state so switching tabs never discards pagination, selection, or version catalogs.
#[derive(Debug)]
struct SourceSession {
    configuration: Configuration,
    id: SourceId,
    display_name: String,
    query: SearchQuery,
    query_server: Option<ServerContext>,
    page: SearchPage,
    table: TableState,
    field: usize,
    detail_offset: usize,
    detail_row: usize,
    detail_fields: Vec<usize>,
    status: Option<crate::widgets::Status>,
    draft_status: Option<crate::widgets::Status>,
    completion: Completion,
}

impl SourceSession {
    fn new(
        configuration: Configuration,
        id: SourceId,
        display_name: String,
        query: SearchQuery,
        query_server: Option<ServerContext>,
        result: Result<SearchPage>,
    ) -> Self {
        let (page, status) = match result {
            Ok(page) => (page, None),
            Err(error) => (
                SearchPage {
                    projects: Vec::new(),
                    offset: query.offset,
                    total: None,
                },
                Some(crate::widgets::Status::error(error)),
            ),
        };
        let mut session = Self {
            configuration,
            id,
            display_name,
            query,
            query_server,
            page,
            table: TableState::default(),
            field: 0,
            detail_offset: 0,
            detail_row: 0,
            detail_fields: (0..view::FIELD_COUNT).collect(),
            status,
            draft_status: None,
            completion: Completion::default(),
        };
        session.select(0);
        session
    }

    fn effective_status(&self) -> Option<&crate::widgets::Status> {
        self.draft_status.as_ref().or(self.status.as_ref())
    }

    fn select(&mut self, index: usize) {
        let count = self.page.projects.len();
        self.table
            .select((count > 0).then_some(index.min(count.saturating_sub(1))));
        self.detail_offset = 0;
    }

    fn project(&self) -> Option<&mcpm_lib::source::ProjectInfo> {
        self.page.projects.get(self.table.selected()?)
    }

    fn select_detail_row(&mut self, row: usize) {
        self.detail_row = row.min(self.detail_fields.len().saturating_sub(1));
        self.field = self
            .detail_fields
            .get(self.detail_row)
            .copied()
            .unwrap_or(0);
    }

    fn apply_search_result(
        &mut self,
        query: SearchQuery,
        query_server: Option<ServerContext>,
        result: Result<SearchPage>,
    ) -> bool {
        self.draft_status = None;
        match result {
            Ok(page) => {
                self.query = query;
                self.query_server = query_server;
                self.page = page;
                self.table = TableState::default();
                self.select(0);
                self.status = None;
                true
            }
            Err(error) => {
                self.status = Some(crate::widgets::Status::error(error));
                false
            }
        }
    }
}

/// Multi-source search browser state.
///
/// # Implementations
/// - [`Self::new`], [`Self::complete`]: browser state, source tab switching, and completion.
/// - [`Self::handle`]: keyboard handling in `input`.
/// - [`std::fmt::Debug::fmt`]: concise state debugging.
struct Browser {
    draft: String,
    committed: String,
    parse_error: Option<ParseError>,
    cursor: usize,
    focus: Focus,
    sessions: Vec<SourceSession>,
    active: usize,
    full_details: bool,
    search_area: Rect,
    tab_areas: Vec<Rect>,
    table_area: Rect,
    detail_area: Rect,
    row_height: u16,
    clipboard: Option<arboard::Clipboard>,
    status: Option<crate::widgets::Status>,
}

impl std::fmt::Debug for Browser {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Browser")
            .field("draft", &self.draft)
            .field("committed", &self.committed)
            .field("parse_error", &self.parse_error)
            .field("cursor", &self.cursor)
            .field("focus", &self.focus)
            .field("sessions", &self.sessions)
            .field("active", &self.active)
            .field("full_details", &self.full_details)
            .field("search_area", &self.search_area)
            .field("tab_areas", &self.tab_areas)
            .field("table_area", &self.table_area)
            .field("detail_area", &self.detail_area)
            .field("row_height", &self.row_height)
            .field("status", &self.status)
            .field("clipboard_available", &self.clipboard.is_some())
            .finish()
    }
}

impl Browser {
    fn new(query: &str, sessions: Vec<SourceSession>, active: usize) -> Self {
        let active = active.min(sessions.len().saturating_sub(1));
        Self {
            draft: query.to_owned(),
            committed: query.to_owned(),
            parse_error: None,
            cursor: query.len(),
            focus: Focus::Results,
            sessions,
            active,
            full_details: false,
            search_area: Rect::default(),
            tab_areas: Vec::new(),
            table_area: Rect::default(),
            detail_area: Rect::default(),
            row_height: 2,
            clipboard: None,
            status: None,
        }
    }

    fn session(&self) -> &SourceSession {
        &self.sessions[self.active]
    }

    fn session_mut(&mut self) -> &mut SourceSession {
        &mut self.sessions[self.active]
    }

    fn active_status(&self) -> Option<&crate::widgets::Status> {
        self.status
            .as_ref()
            .or_else(|| self.session().effective_status())
    }

    fn apply_search_results(
        &mut self,
        query: &SearchQuery,
        query_server: Option<&ServerContext>,
        results: Vec<Result<SearchPage>>,
    ) {
        if results.len() != self.sessions.len() {
            self.status = Some(crate::widgets::Status::error(anyhow::anyhow!(
                "unexpected source search result count"
            )));
            return;
        }
        if results.iter().any(Result::is_ok) {
            for (session, result) in self.sessions.iter_mut().zip(results) {
                session.apply_search_result(query.clone(), query_server.cloned(), result);
            }
            self.committed = self.draft.clone();
            self.focus = Focus::Results;
        } else {
            for (session, result) in self.sessions.iter_mut().zip(results) {
                if let Err(error) = result {
                    session.draft_status = Some(crate::widgets::Status::error(error));
                }
            }
        }
        self.status = None;
    }

    fn switch_source(&mut self, index: usize) -> bool {
        if index < self.sessions.len() && index != self.active {
            self.active = index;
            self.status = None;
            self.full_details = false;
            self.refresh_completion();
            true
        } else {
            false
        }
    }

    fn step_source(&mut self, backwards: bool) -> bool {
        if self.sessions.len() <= 1 {
            return false;
        }
        let next = if backwards {
            (self.active + self.sessions.len() - 1) % self.sessions.len()
        } else {
            (self.active + 1) % self.sessions.len()
        };
        self.switch_source(next)
    }

    fn select(&mut self, index: usize) {
        self.session_mut().select(index);
    }

    fn refresh_completion(&mut self) {
        let focused = self.focus == Focus::Search;
        let draft = self.draft.clone();
        let cursor = self.cursor;
        self.session_mut()
            .completion
            .refresh(&draft, cursor, focused);
    }

    fn complete(&mut self) -> bool {
        let mut draft = std::mem::take(&mut self.draft);
        let mut cursor = self.cursor;
        let accepted = self
            .session_mut()
            .completion
            .accept(&mut draft, &mut cursor);
        self.draft = draft;
        self.cursor = cursor;
        if accepted {
            self.parse_error = None;
            self.status = None;
        }
        accepted
    }

    fn copy_field(&mut self) {
        let field = self.session().field;
        if let Some(project) = self.session().project() {
            let (label, value) = view::field_value(project, field);
            self.status = Some(browser::copy_field(&mut self.clipboard, value, label));
        }
    }

    fn select_detail_row(&mut self, row: usize) {
        self.session_mut().select_detail_row(row);
    }

    fn prepare(
        &mut self,
        defaults: &SearchQuery,
        server: Option<&ServerContext>,
    ) -> Result<(SearchQuery, Option<ServerContext>), ParseError> {
        match Expression::parse(&self.draft) {
            Ok(expression) => {
                self.parse_error = None;
                let context = expression.server_context(server);
                Ok((expression.apply(defaults), context))
            }
            Err(error) => {
                self.cursor = self
                    .draft
                    .char_indices()
                    .nth(error.column.saturating_sub(1))
                    .map_or(self.draft.len(), |(index, _)| index);
                self.parse_error = Some(error.clone());
                Err(error)
            }
        }
    }
}

pub(super) struct RunConfig<'a> {
    pub(super) defaults: SearchQuery,
    pub(super) expression: String,
    pub(super) query: SearchQuery,
    pub(super) server: Option<&'a ServerContext>,
    pub(super) query_server: Option<ServerContext>,
    pub(super) mirror_overrides: MirrorOverrides,
}

type VersionsFuture<'a> = Pin<Box<dyn Future<Output = Result<Vec<String>>> + 'a>>;

pub(super) fn run(
    executor: &Executor,
    runtime: &Runtime,
    config: RunConfig<'_>,
    initial: Vec<InitialSource>,
) -> Result<()> {
    let RunConfig {
        defaults,
        expression,
        query,
        server,
        query_server,
        mirror_overrides,
    } = config;
    let mut screen = Screen::new().context("failed to open search results")?;
    let initial_active = initial
        .iter()
        .position(|source| source.result.is_ok())
        .unwrap_or(0);
    let sessions: Vec<_> = initial
        .into_iter()
        .map(|source| {
            let display_name = source.description.display_name().to_owned();
            SourceSession::new(
                source.configuration,
                source.description.id,
                display_name,
                query.clone(),
                query_server.clone(),
                source.result,
            )
        })
        .collect();
    let mut browser = Browser::new(&expression, sessions, initial_active);
    let mut held_page_key = None;
    let mut versions_request: Option<(usize, VersionsFuture<'_>)> = None;

    loop {
        browser.refresh_completion();
        if versions_request.is_none() && browser.session().completion.needs_versions() {
            let index = browser.active;
            browser.sessions[index].completion.loading();
            let source = browser.sessions[index].configuration.clone();
            let overrides = mirror_overrides.clone();
            versions_request = Some((
                index,
                Box::pin(async move { config::versions(executor, &source, &overrides).await }),
            ));
        }
        if let Some((index, pending)) = versions_request.as_mut() {
            let index = *index;
            // Drive the borrowed request without spawning a task or blocking typing.
            let result = runtime.block_on(async {
                tokio::select! {
                    result = pending => Some(result),
                    _ = tokio::time::sleep(Duration::from_millis(30)) => None,
                }
            });
            if let Some(result) = result {
                versions_request = None;
                browser.sessions[index].completion.finish_versions(result);
                browser.refresh_completion();
            }
        }
        view::render(&mut screen, &mut browser, "")?;
        if (versions_request.is_some() || browser.session().completion.needs_versions())
            && !event::poll(Duration::ZERO)?
        {
            continue;
        }
        // Legacy terminals report auto-repeat as fresh presses and provide no
        // release event. A quiet interval marks the end of that repeat stream.
        if held_page_key.is_some() && !event::poll(Duration::from_millis(180))? {
            held_page_key = None;
        }
        let next = event::read().context("failed to read search input")?;
        if let Event::Key(key) = &next {
            if held_page_key == Some(key.code) {
                if key.kind == KeyEventKind::Release {
                    held_page_key = None;
                }
                continue;
            }
            if !matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat) {
                continue;
            }
            held_page_key = None;
        }
        let action = input::handle(&mut browser, next.clone());
        let next_offset = match action {
            Action::Quit => return Ok(()),
            Action::Complete => {
                held_page_key = if let Event::Key(key) = next {
                    Some(key.code)
                } else {
                    None
                };
                None
            }
            Action::Search => {
                held_page_key = Some(KeyCode::Enter);
                let (pending, pending_server) = match browser.prepare(&defaults, server) {
                    Ok(prepared) => prepared,
                    Err(error) => {
                        browser.status = Some(crate::widgets::Status::error(error.into()));
                        continue;
                    }
                };
                let all_sources: Vec<Configuration> = browser
                    .sessions
                    .iter()
                    .map(|session| session.configuration.clone())
                    .collect();
                match request::wait(
                    runtime,
                    config::search(
                        executor,
                        &all_sources,
                        &pending,
                        pending_server.as_ref(),
                        &mirror_overrides,
                    ),
                    "Searching projects...",
                    |loading| view::render(&mut screen, &mut browser, loading),
                ) {
                    Ok(Some(results)) => {
                        let outcomes = results
                            .into_iter()
                            .map(|entry| entry.result.map_err(|error| error.into_inner()))
                            .collect();
                        browser.apply_search_results(&pending, pending_server.as_ref(), outcomes);
                    }
                    Ok(None) => browser.status = Some(("Cancelled.".into(), Role::Muted).into()),
                    Err(error) if request::is_interrupted(&error) => return Err(error),
                    Err(error) => browser.status = Some(crate::widgets::Status::error(error)),
                }
                None
            }
            Action::OpenFiles => {
                let opened = browser.session().project().map(|project| {
                    (
                        browser.session().configuration.clone(),
                        project.name.clone(),
                        project.reference.clone(),
                        FileQuery {
                            game_versions: browser.session().query.game_versions.clone(),
                            loaders: browser.session().query.loaders.clone(),
                            ..Default::default()
                        },
                        browser.session().query_server.clone(),
                    )
                });
                if let Some((source, name, reference, files_query, session_server)) = opened {
                    view::render(&mut screen, &mut browser, "Loading files...")?;
                    match request::wait(
                        runtime,
                        config::file_page(
                            executor,
                            &source,
                            &reference,
                            &files_query,
                            session_server.as_ref(),
                            &mirror_overrides,
                        ),
                        "Fetching files...",
                        |loading| view::render(&mut screen, &mut browser, loading),
                    ) {
                        Ok(Some(files)) => {
                            // Only one screen owns raw mode and the alternate buffer.
                            // Reopen search after the file browser has restored them.
                            drop(screen);
                            let result = super::super::files::tui::run(
                                executor,
                                &source,
                                runtime,
                                files_query,
                                vec![(name, reference, files)],
                                None,
                                session_server.as_ref(),
                                &mirror_overrides,
                            );
                            screen = Screen::new().context("failed to restore search results")?;
                            if result.as_ref().err().is_some_and(request::is_interrupted) {
                                return result;
                            }
                            browser.status = result.err().map(crate::widgets::Status::error);
                            held_page_key = Some(KeyCode::Enter);
                        }
                        Ok(None) => {
                            browser.status = Some(("Cancelled.".into(), Role::Muted).into())
                        }
                        Err(error) if request::is_interrupted(&error) => return Err(error),
                        Err(error) => browser.status = Some(crate::widgets::Status::error(error)),
                    }
                }
                None
            }
            Action::Page(offset) => Some(offset),
            Action::Redraw => None,
        };
        if let Some(offset) = next_offset {
            held_page_key = if let Event::Key(key) = next {
                Some(key.code)
            } else {
                None
            };
            view::render(&mut screen, &mut browser, "Loading...")?;
            let active = browser.active;
            let source = browser.sessions[active].configuration.clone();
            let backwards = offset < browser.sessions[active].page.offset;
            let mut pending = browser.sessions[active].query.clone();
            pending.offset = offset;
            let session_server = browser.sessions[active].query_server.clone();
            match request::wait(
                runtime,
                config::search_one(
                    executor,
                    &source,
                    &pending,
                    session_server.as_ref(),
                    &mirror_overrides,
                ),
                "Searching projects...",
                |loading| view::render(&mut screen, &mut browser, loading),
            ) {
                Ok(Some(next)) => {
                    let session = &mut browser.sessions[active];
                    if next.projects.is_empty() {
                        browser.status = Some(("No more results.".into(), Role::Muted).into());
                        continue;
                    }
                    session.query = pending;
                    session.page = next;
                    session.table = TableState::default();
                    let target = if backwards {
                        session.page.projects.len() - 1
                    } else {
                        0
                    };
                    session.select(target);
                    session.status = None;
                    session.draft_status = None;
                    browser.status = None;
                }
                Ok(None) => {
                    browser.status = Some(("Cancelled.".into(), Role::Muted).into());
                }
                Err(error) if request::is_interrupted(&error) => return Err(error),
                Err(error) => {
                    browser.status = Some(crate::widgets::Status::error(error));
                }
            }
        }
    }
}
