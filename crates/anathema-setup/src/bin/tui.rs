//! Terminal UI (`ratatui` + `crossterm`) for `anathema-setup`.
//!
//! Reuses `anathema_setup::{disk, install, kernel_files}` on Windows to prepare
//! removable/external USB drives. On non-Windows hosts, runs in preview/demo mode.

use crossterm::{
    event::{self, Event, KeyCode, KeyEventKind},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{
    layout::{Constraint, Direction, Layout},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Gauge, List, ListItem, ListState, Paragraph, Wrap},
    Frame, Terminal,
};
use std::{
    io,
    sync::mpsc::{self, Receiver},
    thread,
    time::Duration,
};

#[derive(Clone)]
struct DiskEntry {
    id: String,
    label: String,
    size_gb: f64,
    #[cfg(windows)]
    raw: anathema_setup::disk::Disk,
}

enum Screen {
    SelectDisk,
    Confirm { typed: String },
    Installing { progress: f32, stage: String, logs: Vec<String> },
    Done { err: Option<String> },
}

enum InstallMsg {
    Progress(f32, String),
    Log(String),
    Finished(Result<(), String>),
}

struct App {
    disks: Vec<DiskEntry>,
    list_state: ListState,
    screen: Screen,
    rx: Option<Receiver<InstallMsg>>,
}

impl App {
    fn new() -> Self {
        let disks = load_removable_disks();
        let mut list_state = ListState::default();
        if !disks.is_empty() {
            list_state.select(Some(0));
        }
        Self {
            disks,
            list_state,
            screen: Screen::SelectDisk,
            rx: None,
        }
    }

    fn selected_disk(&self) -> Option<&DiskEntry> {
        self.list_state.selected().and_then(|i| self.disks.get(i))
    }

    fn refresh_disks(&mut self) {
        self.disks = load_removable_disks();
        if self.disks.is_empty() {
            self.list_state.select(None);
        } else {
            let idx = self.list_state.selected().unwrap_or(0).min(self.disks.len() - 1);
            self.list_state.select(Some(idx));
        }
    }

    fn start_install(&mut self) {
        let Some(disk) = self.selected_disk().cloned() else {
            return;
        };
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.screen = Screen::Installing {
            progress: 0.0,
            stage: "Starting...".to_string(),
            logs: vec![format!("Target: {} ({})", disk.id, disk.label)],
        };

        thread::spawn(move || {
            let res = run_install(&disk, &tx);
            let _ = tx.send(InstallMsg::Finished(res));
        });
    }
}

#[cfg(windows)]
fn load_removable_disks() -> Vec<DiskEntry> {
    anathema_setup::disk::list()
        .unwrap_or_default()
        .into_iter()
        .filter(|d| d.selectable)
        .map(|d| DiskEntry {
            id: format!("disk{}", d.number),
            label: d.model.clone(),
            size_gb: d.bytes as f64 / 1e9,
            raw: d,
        })
        .collect()
}

#[cfg(not(windows))]
fn load_removable_disks() -> Vec<DiskEntry> {
    vec![
        DiskEntry {
            id: "disk2".to_string(),
            label: "Samsung PSSD T7 (preview)".to_string(),
            size_gb: 1000.2,
        },
        DiskEntry {
            id: "disk3".to_string(),
            label: "SanDisk Ultra Fit (preview)".to_string(),
            size_gb: 62.9,
        },
    ]
}

#[cfg(windows)]
fn run_install(disk: &DiskEntry, tx: &mpsc::Sender<InstallMsg>) -> Result<(), String> {
    const EFI: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/anathema.efi"));
    let cache = anathema_setup::kernel_files::default_cache()?;
    let mut log = |line: String| {
        let _ = tx.send(InstallMsg::Log(line));
    };
    let mut prep_prog = |p: f32, stage: &str| {
        let _ = tx.send(InstallMsg::Progress(p * 0.7, stage.to_string()));
    };
    let files = anathema_setup::kernel_files::prepare(&cache, u64::MAX, &mut prep_prog, &mut log)?;

    let mut inst_prog = |p: f32, stage: &str| {
        let _ = tx.send(InstallMsg::Progress(0.7 + p * 0.3, stage.to_string()));
    };
    let mut ctx = anathema_setup::install::Context {
        dry_run: false,
        log: &mut log,
        progress: &mut inst_prog,
    };
    let esp = anathema_setup::kernel_files::esp_files(EFI, &files);
    anathema_setup::install::fresh_install(&disk.raw, &esp, &mut ctx)
}

#[cfg(not(windows))]
fn run_install(disk: &DiskEntry, tx: &mpsc::Sender<InstallMsg>) -> Result<(), String> {
    let stages = [
        (0.15, "Preview mode (non-Windows host): no disk writes"),
        (0.40, "Downloading Kernel Debug Kits..."),
        (0.70, "Linking xkc.bin with anathema-kc..."),
        (1.00, "Writing 200 MiB FAT32 ESP + exFAT..."),
    ];
    for (p, s) in stages {
        let _ = tx.send(InstallMsg::Log(format!("[{}] {s}", disk.id)));
        let _ = tx.send(InstallMsg::Progress(p, s.to_string()));
        thread::sleep(Duration::from_millis(350));
    }
    Ok(())
}

fn main() -> io::Result<()> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = ratatui::backend::CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let res = run_tui(&mut terminal);

    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;
    res
}

fn run_tui(terminal: &mut Terminal<ratatui::backend::CrosstermBackend<io::Stdout>>) -> io::Result<()> {
    let mut app = App::new();

    loop {
        if let Some(rx) = &app.rx {
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    InstallMsg::Progress(p, s) => {
                        if let Screen::Installing { progress, stage, .. } = &mut app.screen {
                            *progress = p.clamp(0.0, 1.0);
                            *stage = s;
                        }
                    }
                    InstallMsg::Log(line) => {
                        if let Screen::Installing { logs, .. } = &mut app.screen {
                            logs.push(line);
                        }
                    }
                    InstallMsg::Finished(res) => {
                        app.screen = Screen::Done { err: res.err() };
                        app.rx = None;
                        break;
                    }
                }
            }
        }

        terminal.draw(|f| draw_ui(f, &mut app))?;

        if event::poll(Duration::from_millis(50))? {
            if let Event::Key(key) = event::read()? {
                if key.kind != KeyEventKind::Press {
                    continue;
                }
                let selected_id = app.selected_disk().map(|d| d.id.clone()).unwrap_or_default();
                match &mut app.screen {
                    Screen::SelectDisk => match key.code {
                        KeyCode::Char('q') => return Ok(()),
                        KeyCode::Char('r') => app.refresh_disks(),
                        KeyCode::Up => {
                            if !app.disks.is_empty() {
                                let i = app.list_state.selected().unwrap_or(0);
                                let next = if i == 0 { app.disks.len() - 1 } else { i - 1 };
                                app.list_state.select(Some(next));
                            }
                        }
                        KeyCode::Down => {
                            if !app.disks.is_empty() {
                                let i = app.list_state.selected().unwrap_or(0);
                                app.list_state.select(Some((i + 1) % app.disks.len()));
                            }
                        }
                        KeyCode::Enter => {
                            if app.selected_disk().is_some() {
                                app.screen = Screen::Confirm { typed: String::new() };
                            }
                        }
                        _ => {}
                    },
                    Screen::Confirm { typed } => match key.code {
                        KeyCode::Esc => app.screen = Screen::SelectDisk,
                        KeyCode::Backspace => {
                            typed.pop();
                        }
                        KeyCode::Char(c) if typed.len() < 16 => typed.push(c),
                        KeyCode::Enter => {
                            if typed == &selected_id && !selected_id.is_empty() {
                                app.start_install();
                            }
                        }
                        _ => {}
                    },
                    Screen::Installing { .. } => {
                        if key.code == KeyCode::Char('q') {
                            return Ok(());
                        }
                    }
                    Screen::Done { .. } => {
                        if matches!(key.code, KeyCode::Enter | KeyCode::Char('q') | KeyCode::Esc) {
                            return Ok(());
                        }
                    }
                }
            }
        }
    }
}

fn draw_ui(f: &mut Frame, app: &mut App) {
    let area = f.area();
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .margin(1)
        .constraints([Constraint::Length(3), Constraint::Min(8), Constraint::Length(2)])
        .split(area);

    let title = Paragraph::new(Line::from(vec![
        Span::styled("Anathema Setup ", Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
        Span::raw("v0.1.0  |  macOS 27 USB Installer"),
    ]))
    .block(Block::default().borders(Borders::ALL));
    f.render_widget(title, chunks[0]);

    let selected_disk = app.selected_disk().cloned();
    match &app.screen {
        Screen::SelectDisk => {
            let items: Vec<ListItem> = app
                .disks
                .iter()
                .map(|d| ListItem::new(format!("[{}] {:<28} {:>7.1} GB", d.id, d.label, d.size_gb)))
                .collect();
            let list = List::new(items)
                .block(Block::default().title(" [1/4] Select Removable / External Disk ").borders(Borders::ALL))
                .highlight_style(Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD))
                .highlight_symbol("> ");
            f.render_stateful_widget(list, chunks[1], &mut app.list_state);
            f.render_widget(Paragraph::new(" [↑/↓] Select   [Enter] Continue   [r] Refresh   [q] Quit"), chunks[2]);
        }
        Screen::Confirm { typed } => {
            let (id, label, size) = selected_disk
                .as_ref()
                .map(|d| (d.id.as_str(), d.label.as_str(), d.size_gb))
                .unwrap_or(("", "", 0.0));
            let text = vec![
                Line::from(Span::styled("WARNING: ALL DATA ON THIS DRIVE WILL BE ERASED", Style::default().fg(Color::Red).add_modifier(Modifier::BOLD))),
                Line::from(""),
                Line::from(format!("Target: [{id}] {label} ({size:.1} GB)")),
                Line::from("This will wipe the partition table and write a 200 MiB FAT32 ESP + exFAT."),
                Line::from(""),
                Line::from(Span::styled(format!("Type {id} to confirm: {typed}_"), Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD))),
            ];
            let p = Paragraph::new(text)
                .block(Block::default().title(" [2/4] Confirm Erase ").borders(Borders::ALL))
                .wrap(Wrap { trim: false });
            f.render_widget(p, chunks[1]);
            f.render_widget(Paragraph::new(" [Esc] Back   [Enter] Wipe & Install"), chunks[2]);
        }
        Screen::Installing { progress, stage, logs } => {
            let inner = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Length(3), Constraint::Min(4)])
                .split(chunks[1]);
            let gauge = Gauge::default()
                .block(Block::default().title(format!(" [3/4] Installing: {stage} ")).borders(Borders::ALL))
                .gauge_style(Style::default().fg(Color::Cyan))
                .percent((*progress * 100.0).round() as u16);
            f.render_widget(gauge, inner[0]);
            let tail: Vec<Line> = logs.iter().rev().take(12).rev().map(|l| Line::from(l.as_str())).collect();
            let log_box = Paragraph::new(tail)
                .block(Block::default().title(" Log ").borders(Borders::ALL))
                .wrap(Wrap { trim: false });
            f.render_widget(log_box, inner[1]);
            f.render_widget(Paragraph::new(" [q] Abort"), chunks[2]);
        }
        Screen::Done { err } => {
            let msg = match err {
                None => Line::from(Span::styled("Anathema USB stick is ready!", Style::default().fg(Color::Green).add_modifier(Modifier::BOLD))),
                Some(e) => Line::from(Span::styled(format!("Install failed: {e}"), Style::default().fg(Color::Red).add_modifier(Modifier::BOLD))),
            };
            let p = Paragraph::new(vec![msg, Line::from(""), Line::from("Press Enter or q to exit.")])
                .block(Block::default().title(" [4/4] Done ").borders(Borders::ALL))
                .wrap(Wrap { trim: false });
            f.render_widget(p, chunks[1]);
            f.render_widget(Paragraph::new(" [Enter / q] Exit"), chunks[2]);
        }
    }
}
