//! Optional interactive terminal UI (`tui` feature) for docking, inspecting, and repairing
//! MCP servers across all 46 supported clients without writing your own TUI.
//!
//! ```no_run
//! # fn run() -> Result<(), mcp_dock_lib_rs::InstallError> {
//! let target = mcp_dock_lib_rs::ServerTarget::local_binary("/path/to/my-mcp", ["mcp"]);
//! let _outcome = mcp_dock_lib_rs::tui::run_installer_tui("my-mcp", target)?;
//! # Ok(())
//! # }
//! ```
//!
//! Controls: `j`/`k` or arrows move, `Space` toggles selection, `a` selects all detected
//! clients, `n` clears selection, `m` cycles install method (`auto` / `cli` / `file` / `snippet`),
//! `s` toggles scope (`user` / `project`), `d` runs doctor diagnostics + repair preview, `Enter`
//! installs into selected clients, and `q` / `Esc` exits.

use std::io::{self, IsTerminal};

use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, List, ListItem, Paragraph, Wrap};

use crate::core::apply::Scope;
use crate::core::client::Client;
use crate::core::entry::Entry;
use crate::core::env::Env;
use crate::core::error::InstallError;
use crate::core::protocol::{
    InstallMethod, InstallOptions, Protocol, ServerTarget, install_target,
};
use crate::core::report::ClientReport;
use crate::health::doctor::{DoctorReport, RepairMode, diagnose, doctor_fix};

/// Action executed when running doctor checks from the interactive TUI.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DoctorAction {
    /// Inspect registrations without modifying disk.
    #[default]
    Diagnose,
    /// Inspect registrations and apply automatic repairs.
    Fix,
}

/// Result returned when the user exits [`run_installer_tui`].
#[derive(Clone, Debug)]
pub struct TuiOutcome {
    /// Install reports produced when the user pressed `Enter`, empty if cancelled.
    pub reports: Vec<ClientReport>,
    /// Last doctor report run during the session, if any.
    pub last_doctor: Option<DoctorReport>,
    /// Selected scope at exit.
    pub scope: Scope,
    /// Selected install method at exit.
    pub method: InstallMethod,
    /// `true` when the user exited without running an install.
    pub cancelled: bool,
}

impl TuiOutcome {
    /// Returns `true` when the user exited the installer without applying changes.
    #[must_use]
    pub const fn was_cancelled(&self) -> bool {
        self.cancelled
    }
}

/// Pure, headless state machine powering the installer TUI (unit-testable without a TTY).
#[derive(Clone, Debug)]
pub struct TuiState {
    /// Entry name being installed or inspected.
    pub name: String,
    /// Server target (stdio binary, `npx`/`uvx`, Streamable HTTP, SSE, or Docker).
    pub target: ServerTarget,
    /// Ordered list of clients paired with `(detected, selected)`.
    pub items: Vec<(Client, bool, bool)>,
    /// Highlighted row index.
    pub cursor: usize,
    /// Target scope (`User` or `Project`).
    pub scope: Scope,
    /// Selected install method (`Auto`, `Cli`, `File`, or `Snippet`).
    pub method: InstallMethod,
    /// Optional status line displayed in the footer.
    pub status_line: String,
    /// Latest doctor output, if triggered.
    pub last_doctor: Option<DoctorReport>,
}

impl TuiState {
    /// Builds initial state pre-selecting every client detected on `env`.
    #[must_use]
    pub fn new(env: &Env, name: impl Into<String>, target: ServerTarget) -> Self {
        let items: Vec<(Client, bool, bool)> = Client::ALL
            .into_iter()
            .map(|c| {
                let detected = c.detected(env);
                (c, detected, detected)
            })
            .collect();
        let selected_count = items.iter().filter(|(_, _, sel)| *sel).count();
        Self {
            name: name.into(),
            target,
            items,
            cursor: 0,
            scope: Scope::User,
            method: InstallMethod::Auto,
            status_line: format!(
                "{selected_count} detected client(s) pre-selected. Space toggle, Enter install, d doctor, q quit."
            ),
            last_doctor: None,
        }
    }

    /// Moves selection cursor down one row.
    pub fn move_next(&mut self) {
        if !self.items.is_empty() {
            self.cursor = (self.cursor + 1) % self.items.len();
        }
    }

    /// Moves selection cursor up one row.
    pub fn move_prev(&mut self) {
        if !self.items.is_empty() {
            self.cursor = (self.cursor + self.items.len() - 1) % self.items.len();
        }
    }

    /// Toggles the checkbox on the highlighted client.
    pub fn toggle_current(&mut self) {
        if let Some((_, _, selected)) = self.items.get_mut(self.cursor) {
            *selected = !*selected;
        }
    }

    /// Selects every detected client (or clears selection when none are detected).
    pub fn select_detected(&mut self) {
        let mut count = 0usize;
        for (_, detected, selected) in &mut self.items {
            *selected = *detected;
            if *detected {
                count += 1;
            }
        }
        self.status_line = format!("Selected {count} detected client(s).");
    }

    /// Clears all client checkboxes.
    pub fn select_none(&mut self) {
        for (_, _, selected) in &mut self.items {
            *selected = false;
        }
        self.status_line = "Cleared selection.".to_owned();
    }

    /// Cycles [`InstallMethod`] (`Auto -> Cli -> File -> Snippet -> Auto`).
    pub fn cycle_method(&mut self) {
        self.method = match self.method {
            InstallMethod::Auto => InstallMethod::Cli,
            InstallMethod::Cli => InstallMethod::File,
            InstallMethod::File => InstallMethod::Snippet,
            InstallMethod::Snippet => InstallMethod::Upgrade,
            InstallMethod::Upgrade => InstallMethod::Auto,
        };
        self.status_line = format!("Install method: {}", method_label(self.method));
    }

    /// Toggles [`Scope`] between `User` and `Project`.
    pub fn toggle_scope(&mut self) {
        self.scope = match self.scope {
            Scope::User => Scope::Project,
            Scope::Project => Scope::User,
        };
        self.status_line = format!("Scope: {}", scope_label(self.scope));
    }

    /// Returns currently checked clients.
    #[must_use]
    pub fn selected_clients(&self) -> Vec<Client> {
        self.items
            .iter()
            .filter_map(|(client, _, selected)| selected.then_some(*client))
            .collect()
    }

    /// Runs [`diagnose`] or [`doctor_fix`] according to `action` for stdio targets.
    pub fn run_doctor(&mut self, env: &Env, action: DoctorAction) {
        let ServerTarget::Stdio { spec, .. } = &self.target else {
            self.status_line = "Doctor repair currently inspects stdio binary targets.".to_owned();
            return;
        };
        let desired = [Entry {
            name: self.name.clone(),
            spec: spec.clone(),
        }];
        let clients: Vec<Client> = self.selected_clients();
        let report = match action {
            DoctorAction::Fix => doctor_fix(env, &clients, self.scope, &desired, RepairMode::Apply),
            DoctorAction::Diagnose => diagnose(env, &clients, self.scope, &desired),
        };
        self.status_line = format!(
            "Doctor: {} ok, {} warnings, {} errors, {} fixed.",
            report.healthy_count, report.warning_count, report.error_count, report.fixed_count
        );
        self.last_doctor = Some(report);
    }

    /// Installs [`Self::target`] into all selected clients.
    ///
    /// # Errors
    /// Returns [`InstallError`] if Docker YAML persistence or file writing fails.
    pub fn apply(&self, env: &Env) -> Result<Vec<ClientReport>, InstallError> {
        let mut reports = Vec::new();
        for client in self.selected_clients() {
            let rep = install_target(
                env,
                client,
                &self.name,
                &self.target,
                InstallOptions {
                    scope: self.scope,
                    method: self.method,
                    force: true,
                    dry_run: false,
                },
            )?;
            reports.push(rep);
        }
        Ok(reports)
    }
}

/// Launches the interactive full-screen installer TUI on the current terminal.
///
/// # Errors
/// Returns [`InstallError::ConfigRead`] if stdout is not an interactive terminal or terminal
/// rendering fails, or propagates errors from [`Env::detect`] / [`TuiState::apply`].
pub fn run_installer_tui(
    name: impl Into<String>,
    target: ServerTarget,
) -> Result<TuiOutcome, InstallError> {
    if !io::stdout().is_terminal() {
        return Err(InstallError::ConfigRead(
            "interactive TUI requires a terminal (stdout is not a TTY)".to_owned(),
        ));
    }
    let env = Env::detect()?;
    let mut state = TuiState::new(&env, name, target);

    enable_raw_mode().map_err(|source| InstallError::Io {
        path: None,
        context: "failed enabling raw mode".to_owned(),
        source,
    })?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen).map_err(|source| InstallError::Io {
        path: None,
        context: "failed entering alt screen".to_owned(),
        source,
    })?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend).map_err(|source| InstallError::Io {
        path: None,
        context: "failed creating terminal".to_owned(),
        source,
    })?;

    let result = event_loop(&mut terminal, &env, &mut state);

    let _ = disable_raw_mode();
    let _ = execute!(terminal.backend_mut(), LeaveAlternateScreen);
    let _ = terminal.show_cursor();

    result
}

fn event_loop(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    env: &Env,
    state: &mut TuiState,
) -> Result<TuiOutcome, InstallError> {
    loop {
        terminal
            .draw(|frame| draw_ui(frame, state))
            .map_err(|source| InstallError::Io {
                path: None,
                context: "failed drawing TUI".to_owned(),
                source,
            })?;

        let Event::Key(key) = event::read().map_err(|source| InstallError::Io {
            path: None,
            context: "failed reading terminal input".to_owned(),
            source,
        })?
        else {
            continue;
        };
        if key.kind != KeyEventKind::Press {
            continue;
        }
        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => {
                return Ok(TuiOutcome {
                    reports: Vec::new(),
                    last_doctor: state.last_doctor.clone(),
                    scope: state.scope,
                    method: state.method,
                    cancelled: true,
                });
            }
            KeyCode::Down | KeyCode::Char('j') => state.move_next(),
            KeyCode::Up | KeyCode::Char('k') => state.move_prev(),
            KeyCode::Char(' ') => state.toggle_current(),
            KeyCode::Char('a') => state.select_detected(),
            KeyCode::Char('n') => state.select_none(),
            KeyCode::Char('m') => state.cycle_method(),
            KeyCode::Char('s') => state.toggle_scope(),
            KeyCode::Char('d') => state.run_doctor(env, DoctorAction::Diagnose),
            KeyCode::Char('f') => state.run_doctor(env, DoctorAction::Fix),
            KeyCode::Enter => {
                let reports = state.apply(env)?;
                return Ok(TuiOutcome {
                    reports,
                    last_doctor: state.last_doctor.clone(),
                    scope: state.scope,
                    method: state.method,
                    cancelled: false,
                });
            }
            _ => {}
        }
    }
}

fn draw_ui(frame: &mut ratatui::Frame<'_>, state: &TuiState) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(8),
            Constraint::Length(4),
        ])
        .split(frame.area());

    let header = Paragraph::new(format!(
        "Server: {}  |  Protocol: {}  |  Method: {}  |  Scope: {}",
        state.name,
        protocol_label(state.target.protocol()),
        method_label(state.method),
        scope_label(state.scope),
    ))
    .block(Block::default().borders(Borders::ALL).title("mcp-dock"));
    frame.render_widget(header, chunks[0]);

    let items: Vec<ListItem<'_>> = state
        .items
        .iter()
        .enumerate()
        .map(|(idx, (client, detected, selected))| {
            let check = if *selected { "[x]" } else { "[ ]" };
            let det = if *detected { "detected" } else { "        " };
            let line = Line::from(vec![
                Span::raw(format!(
                    "{check} {:<10} ",
                    format!("[{}]", client.category().as_str())
                )),
                Span::styled(
                    format!("{:<32}", client.title()),
                    if idx == state.cursor {
                        Style::default()
                            .fg(Color::Cyan)
                            .add_modifier(Modifier::BOLD)
                    } else {
                        Style::default()
                    },
                ),
                Span::styled(
                    format!(" {det}"),
                    if *detected {
                        Style::default().fg(Color::Green)
                    } else {
                        Style::default().fg(Color::DarkGray)
                    },
                ),
            ]);
            ListItem::new(line)
        })
        .collect();

    let list = List::new(items).block(Block::default().borders(Borders::ALL).title(format!(
        "Clients ({} selected)",
        state.selected_clients().len()
    )));
    frame.render_widget(list, chunks[1]);

    let footer = Paragraph::new(vec![
        Line::from(state.status_line.clone()),
        Line::from("Keys: j/k move  Space toggle  a detected  n none  m method  s scope  d doctor  f fix  Enter install  q quit"),
    ])
    .wrap(Wrap { trim: true })
    .block(Block::default().borders(Borders::ALL).title("Controls"));
    frame.render_widget(footer, chunks[2]);
}

const fn method_label(method: InstallMethod) -> &'static str {
    match method {
        InstallMethod::Auto => "auto",
        InstallMethod::Cli => "cli",
        InstallMethod::File => "file",
        InstallMethod::Snippet => "snippet",
        InstallMethod::Upgrade => "upgrade",
    }
}

const fn scope_label(scope: Scope) -> &'static str {
    match scope {
        Scope::User => "user",
        Scope::Project => "project",
    }
}

const fn protocol_label(protocol: Protocol) -> &'static str {
    match protocol {
        Protocol::Stdio => "stdio",
        Protocol::StreamableHttp => "streamable-http",
        Protocol::Sse => "sse",
        Protocol::WebSocket => "websocket",
        Protocol::Docker => "docker",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::env::Os;

    #[test]
    fn tui_state_toggles_cycles_and_applies_hermetically() {
        let dir = tempfile::tempdir().unwrap();
        let env = Env::rooted(dir.path(), Os::Mac);
        let cursor_dir = dir.path().join("home").join(".cursor");
        std::fs::create_dir_all(&cursor_dir).unwrap();

        let target = ServerTarget::local_binary("/opt/bin/demo", ["mcp"]);
        let mut state = TuiState::new(&env, "demo", target);
        assert!(state.selected_clients().contains(&Client::Cursor));

        state.cycle_method();
        assert_eq!(state.method, InstallMethod::Cli);
        state.toggle_scope();
        assert_eq!(state.scope, Scope::Project);
        state.toggle_scope();
        state.method = InstallMethod::File;

        let reports = state.apply(&env).unwrap();
        assert!(!reports.is_empty());
        state.run_doctor(&env, DoctorAction::Diagnose);
        assert!(state.last_doctor.is_some());
    }
}
