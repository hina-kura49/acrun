//! The full-screen problem picker of `acrun problems`.

use anyhow::Result;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Cell, Clear, Paragraph, Row, Table, TableState};
use ratatui::{DefaultTerminal, Frame};

use crate::platform;
use crate::problems::{
    ContestType, DiffColor, DiffRange, Filter, Problem, Rng, Sort, Status, select,
};

pub enum Outcome {
    Quit,
    /// Set up this problem with the `acrun new` logic.
    Setup(Problem),
}

#[derive(PartialEq)]
enum Mode {
    Normal,
    Search,
    Help,
}

const TYPES: [Option<ContestType>; 5] = [
    None,
    Some(ContestType::Abc),
    Some(ContestType::Arc),
    Some(ContestType::Agc),
    Some(ContestType::Other),
];

struct App {
    problems: Vec<Problem>,
    filter: Filter,
    sort: Sort,
    view: Vec<usize>,
    selected: usize,
    offset: usize,
    mode: Mode,
    message: Option<String>,
    has_user: bool,
    user: String,
    rng: Rng,
}

pub fn diff_color(difficulty: i32) -> Color {
    let (r, g, b) = DiffColor::of(difficulty).rgb();
    Color::Rgb(r, g, b)
}

impl App {
    fn refilter(&mut self) {
        let current = self.view.get(self.selected).copied();
        self.view = select(&self.problems, &self.filter, self.sort);
        self.selected = current
            .and_then(|c| self.view.iter().position(|&i| i == c))
            .unwrap_or(0);
    }

    fn current(&self) -> Option<&Problem> {
        self.view.get(self.selected).map(|&i| &self.problems[i])
    }

    fn move_by(&mut self, delta: isize) {
        if self.view.is_empty() {
            return;
        }
        let last = self.view.len() as isize - 1;
        self.selected = (self.selected as isize + delta).clamp(0, last) as usize;
    }

    fn cycle_type(&mut self) {
        let at = TYPES
            .iter()
            .position(|t| *t == self.filter.kind)
            .unwrap_or(0);
        self.filter.kind = TYPES[(at + 1) % TYPES.len()];
        self.refilter();
    }

    /// Steps through: any, gray, brown, ..., red (a custom `--diff` range counts as "any").
    fn cycle_diff(&mut self, forward: bool) {
        let mut presets = vec![DiffRange::default()];
        presets.extend(DiffColor::ALL.iter().map(|c| c.range()));
        let at = presets
            .iter()
            .position(|r| *r == self.filter.diff)
            .unwrap_or(0);
        let n = presets.len();
        let next = if forward {
            (at + 1) % n
        } else {
            (at + n - 1) % n
        };
        self.filter.diff = presets[next];
        self.refilter();
    }

    /// Returns `Some` to leave the picker.
    fn on_key(&mut self, key: KeyEvent) -> Option<Outcome> {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if ctrl && key.code == KeyCode::Char('c') {
            return Some(Outcome::Quit);
        }
        match self.mode {
            Mode::Help => {
                self.mode = Mode::Normal;
                return None;
            }
            Mode::Search => {
                match key.code {
                    KeyCode::Enter => self.mode = Mode::Normal,
                    KeyCode::Esc => {
                        self.filter.query.clear();
                        self.mode = Mode::Normal;
                        self.refilter();
                    }
                    KeyCode::Backspace => {
                        self.filter.query.pop();
                        self.refilter();
                    }
                    KeyCode::Up => self.move_by(-1),
                    KeyCode::Down => self.move_by(1),
                    KeyCode::Char(c) if !ctrl => {
                        self.filter.query.push(c);
                        self.refilter();
                    }
                    _ => {}
                }
                return None;
            }
            Mode::Normal => {}
        }
        self.message = None;
        let page = 10;
        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => return Some(Outcome::Quit),
            KeyCode::Up | KeyCode::Char('k') => self.move_by(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_by(1),
            KeyCode::PageUp => self.move_by(-page),
            KeyCode::PageDown => self.move_by(page),
            KeyCode::Char('u') if ctrl => self.move_by(-page),
            KeyCode::Char('d') if ctrl => self.move_by(page),
            KeyCode::Home | KeyCode::Char('g') => self.selected = 0,
            KeyCode::End | KeyCode::Char('G') => self.selected = self.view.len().saturating_sub(1),
            KeyCode::Char('/') => self.mode = Mode::Search,
            KeyCode::Char('t') => self.cycle_type(),
            KeyCode::Char('d') => self.cycle_diff(true),
            KeyCode::Char('D') => self.cycle_diff(false),
            KeyCode::Char('u') => {
                if self.has_user {
                    self.filter.unsolved = !self.filter.unsolved;
                    self.refilter();
                } else {
                    self.message = Some(
                        "set atcoder_user in the config (or pass --user) to see what you solved"
                            .into(),
                    );
                }
            }
            KeyCode::Char('s') => {
                self.sort = self.sort.next();
                self.refilter();
            }
            KeyCode::Char('r') => {
                if self.view.is_empty() {
                    self.message = Some("nothing to pick from: no problem matches".into());
                } else {
                    self.selected = self.rng.below(self.view.len());
                    let p = self.current().expect("selected");
                    self.message = Some(format!(
                        "random pick: {} {}  (Enter to set it up, r for another)",
                        p.id, p.title
                    ));
                }
            }
            KeyCode::Char('o') => {
                if let Some(url) = self.current().map(|p| p.url.clone()) {
                    self.message = Some(match platform::open_in_browser(&url) {
                        Ok(()) => format!("opened {url}"),
                        Err(err) => format!("{err:#}"),
                    });
                }
            }
            KeyCode::Enter => {
                if let Some(p) = self.current() {
                    return Some(Outcome::Setup(p.clone()));
                }
            }
            KeyCode::Char('?') => self.mode = Mode::Help,
            _ => {}
        }
        None
    }

    fn draw(&mut self, frame: &mut Frame) {
        let searching = self.mode == Mode::Search || !self.filter.query.is_empty();
        let [header, search, body, message, footer] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(u16::from(searching)),
            Constraint::Min(3),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .areas(frame.area());

        frame.render_widget(Paragraph::new(self.header_line()), header);
        if searching {
            let cursor = if self.mode == Mode::Search { "█" } else { "" };
            frame.render_widget(
                Paragraph::new(Line::from(vec![
                    Span::styled(" / ", Style::new().fg(Color::Yellow).bold()),
                    Span::raw(format!("{}{cursor}", self.filter.query)),
                ])),
                search,
            );
        }
        self.draw_table(frame, body);
        if let Some(text) = &self.message {
            frame.render_widget(
                Paragraph::new(Span::styled(
                    format!(" {text}"),
                    Style::new().fg(Color::Yellow),
                )),
                message,
            );
        }
        frame.render_widget(Paragraph::new(self.footer_line()), footer);
        if self.mode == Mode::Help {
            draw_help(frame);
        }
    }

    fn header_line(&self) -> Line<'static> {
        let dim = Style::new().fg(Color::DarkGray);
        let on = Style::new().fg(Color::Cyan).bold();
        let mut spans = vec![
            Span::styled(
                " acrun problems ",
                Style::new().fg(Color::Black).bg(Color::Green).bold(),
            ),
            Span::raw(" "),
        ];
        if self.has_user {
            spans.push(Span::styled(self.user.clone(), Style::new().bold()));
            spans.push(Span::styled("  ·  ", dim));
        }
        spans.push(Span::raw(format!(
            "{} / {} problems",
            self.view.len(),
            self.problems.len()
        )));
        let tag = |label: String, active: bool| {
            vec![
                Span::styled("  ·  ", dim),
                Span::styled(label, if active { on } else { dim }),
            ]
        };
        spans.extend(tag(
            self.filter
                .kind
                .map_or("all contests".into(), |k| k.label().into()),
            self.filter.kind.is_some(),
        ));
        let diff = self.filter.diff;
        let mut diff_span = tag(format!("diff {}", diff.label()), !diff.is_any());
        if let Some(min) = diff.min.or(diff.max).filter(|_| !diff.is_any()) {
            diff_span[1].style = Style::new().fg(diff_color(min)).bold();
        }
        spans.extend(diff_span);
        if self.filter.unsolved {
            spans.extend(tag("unsolved only".into(), true));
        }
        spans.extend(tag(self.sort.label().into(), false));
        Line::from(spans)
    }

    fn footer_line(&self) -> Line<'static> {
        let key = Style::new().fg(Color::Black).bg(Color::Gray);
        let hint = Style::new().fg(Color::Gray);
        let keys: &[(&str, &str)] = if self.mode == Mode::Search {
            &[("type", "search"), ("⏎", "done"), ("Esc", "clear")]
        } else {
            &[
                ("↑↓", "move"),
                ("/", "search"),
                ("t", "type"),
                ("d", "diff"),
                ("u", "unsolved"),
                ("s", "sort"),
                ("r", "random"),
                ("⏎", "set up"),
                ("o", "open"),
                ("?", "help"),
                ("q", "quit"),
            ]
        };
        let mut spans = vec![Span::raw(" ")];
        for (k, what) in keys {
            spans.push(Span::styled(format!(" {k} "), key));
            spans.push(Span::styled(format!(" {what} "), hint));
        }
        Line::from(spans)
    }

    fn draw_table(&mut self, frame: &mut Frame, area: Rect) {
        // Only the visible rows are built, so 10,000 problems stay fast.
        let height = area.height.saturating_sub(3) as usize;
        if self.selected < self.offset {
            self.offset = self.selected;
        } else if height > 0 && self.selected >= self.offset + height {
            self.offset = self.selected + 1 - height;
        }
        let rows = self
            .view
            .iter()
            .skip(self.offset)
            .take(height.max(1))
            .map(|&i| problem_row(&self.problems[i]));
        let header = Row::new(["Contest", "#", "Title", "Diff", "", "Date"]).style(
            Style::new()
                .fg(Color::Gray)
                .add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
        );
        let widths = [
            Constraint::Length(14),
            Constraint::Length(3),
            Constraint::Fill(1),
            Constraint::Length(7),
            Constraint::Length(2),
            Constraint::Length(10),
        ];
        let title = if self.view.is_empty() {
            " no problem matches: change the filters ".to_string()
        } else {
            format!(" {}/{} ", self.selected + 1, self.view.len())
        };
        let table = Table::new(rows, widths)
            .header(header)
            .column_spacing(2)
            .block(
                Block::new()
                    .borders(Borders::ALL)
                    .border_style(Style::new().fg(Color::DarkGray))
                    .title_bottom(Line::from(title).right_aligned()),
            )
            .row_highlight_style(Style::new().bg(Color::Rgb(0x30, 0x36, 0x3d)).bold())
            .highlight_symbol("▶ ");
        let mut state = TableState::default()
            .with_selected((!self.view.is_empty()).then(|| self.selected - self.offset));
        frame.render_stateful_widget(table, area, &mut state);
    }
}

fn problem_row(p: &Problem) -> Row<'static> {
    let diff = match p.difficulty {
        Some(d) => Cell::from(Line::from(vec![
            Span::styled("● ", Style::new().fg(diff_color(d))),
            Span::styled(
                format!("{d}{}", if p.experimental { "?" } else { "" }),
                Style::new().fg(diff_color(d)),
            ),
        ])),
        None => Cell::from(Span::styled("  -", Style::new().fg(Color::DarkGray))),
    };
    let status = match p.status {
        Status::Ac => Span::styled("✓", Style::new().fg(Color::Green).bold()),
        Status::Tried => Span::styled("✗", Style::new().fg(Color::Yellow).bold()),
        Status::Untried => Span::styled("·", Style::new().fg(Color::DarkGray)),
    };
    Row::new(vec![
        Cell::from(p.contest.clone()),
        Cell::from(Span::styled(p.index.clone(), Style::new().bold())),
        Cell::from(p.title.clone()),
        diff,
        Cell::from(status),
        Cell::from(Span::styled(
            p.date.clone(),
            Style::new().fg(Color::DarkGray),
        )),
    ])
}

fn draw_help(frame: &mut Frame) {
    let lines = [
        ("↑ ↓  j k", "move (PgUp / PgDn, g / G for top and bottom)"),
        ("/", "search the title or id; Enter to finish, Esc to clear"),
        ("t", "contest type: all → ABC → ARC → AGC → others"),
        (
            "d  D",
            "difficulty color: any → gray → … → red (D goes back)",
        ),
        ("u", "only problems you have not solved yet"),
        ("s", "sort: newest → oldest → easiest → hardest"),
        ("r", "jump to a random problem from the current list"),
        ("Enter", "set up the problem like `acrun new` and quit"),
        ("o", "open the problem page in your browser"),
        ("q  Esc", "quit"),
        ("", ""),
        ("✓ ✗ ·", "AC / submitted but not AC / not tried"),
        ("1234?", "difficulty is an estimate from few contestants"),
    ];
    let text: Vec<Line> = lines
        .iter()
        .map(|(k, v)| {
            Line::from(vec![
                Span::styled(format!(" {k:<10}"), Style::new().fg(Color::Cyan).bold()),
                Span::raw(*v),
            ])
        })
        .chain([
            Line::raw(""),
            Line::styled(
                " Data: AtCoder Problems (kenkoooo.com), cached for a day.",
                Style::new().fg(Color::DarkGray),
            ),
        ])
        .collect();
    let area = frame.area();
    let width = 72.min(area.width);
    let height = (text.len() as u16 + 2).min(area.height);
    let popup = Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    );
    frame.render_widget(Clear, popup);
    frame.render_widget(
        Paragraph::new(text).block(
            Block::bordered()
                .title(" keys ")
                .title_bottom(Line::from(" any key to close ").right_aligned())
                .border_style(Style::new().fg(Color::Green)),
        ),
        popup,
    );
}

pub fn run(
    problems: Vec<Problem>,
    filter: Filter,
    sort: Sort,
    user: Option<String>,
    notes: Vec<String>,
) -> Result<Outcome> {
    let mut app = App {
        problems,
        filter,
        sort,
        view: Vec::new(),
        selected: 0,
        offset: 0,
        mode: Mode::Normal,
        message: (!notes.is_empty()).then(|| notes.join("  ·  ")),
        has_user: user.is_some(),
        user: user.unwrap_or_default(),
        rng: Rng::from_time(),
    };
    app.refilter();
    let mut terminal = ratatui::init();
    let result = event_loop(&mut terminal, &mut app);
    ratatui::restore();
    let outcome = result?;
    // Start with the same order next time (a failure to save is not worth an error).
    let _ = crate::problems::save_sort(app.sort);
    Ok(outcome)
}

fn event_loop(terminal: &mut DefaultTerminal, app: &mut App) -> Result<Outcome> {
    loop {
        terminal.draw(|frame| app.draw(frame))?;
        if let Event::Key(key) = event::read()?
            && key.kind == KeyEventKind::Press
            && let Some(outcome) = app.on_key(key)
        {
            return Ok(outcome);
        }
    }
}
