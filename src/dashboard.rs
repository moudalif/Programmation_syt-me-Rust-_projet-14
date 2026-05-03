use ratatui::{
    backend::CrosstermBackend,
    layout::{Constraint, Direction, Layout},
    style::{Color, Style},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, Paragraph, ListState},
    Frame, Terminal,
};
use crossterm::{
    event::{self, Event, KeyCode},
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
    ExecutableCommand,
};
use std::io::stdout;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[derive(Debug, Clone)]
struct ProcessView {
    name: String,
    status: String,
    restarts: u32,
    uptime_secs: u64,
    cpu: f32,
    mem_bytes: u64,
}

pub struct Dashboard {
    endpoint: String,
    selected: usize,
    show_help: bool,
}

impl Dashboard {
    pub fn new(endpoint: String) -> Self {
        Self {
            endpoint,
            selected: 0,
            show_help: false,
        }
    }

    pub async fn run(&mut self) -> Result<(), anyhow::Error> {
        enable_raw_mode()?;
        stdout().execute(EnterAlternateScreen)?;

        let backend = CrosstermBackend::new(stdout());
        let mut terminal = Terminal::new(backend)?;

        loop {
            let processes = self.fetch_snapshot().await.unwrap_or_default();

            // Draw
            terminal.draw(|f| {
                self.draw(f, &processes);
            })?;

            // Handle events (non-blocking)
            if event::poll(std::time::Duration::from_millis(100))? {
                match event::read()? {
                    Event::Key(key) => {
                        match key.code {
                            KeyCode::Char('q') | KeyCode::Char('Q') => break,
                            KeyCode::Up => {
                                self.selected = self.selected.saturating_sub(1);
                            }
                            KeyCode::Down => {
                                self.selected += 1;
                            }
                            KeyCode::Char('h') | KeyCode::Char('H') => {
                                self.show_help = !self.show_help;
                            }
                            _ => {}
                        }
                        // Clamp selection
                        let max = processes.len().saturating_sub(1);
                        if self.selected > max {
                            self.selected = max;
                        }
                    }
                    _ => {}
                }
            }
        }

        disable_raw_mode()?;
        stdout().execute(LeaveAlternateScreen)?;
        Ok(())
    }

    async fn fetch_snapshot(&self) -> Result<Vec<ProcessView>, anyhow::Error> {
        let raw = send_command(&self.endpoint, "snapshot").await?;
        let mut out = Vec::new();
        for line in raw.lines() {
            let parts: Vec<&str> = line.split('\t').collect();
            if parts.len() != 6 {
                continue;
            }
            out.push(ProcessView {
                name: parts[0].to_string(),
                status: parts[1].to_string(),
                restarts: parts[2].parse().unwrap_or(0),
                uptime_secs: parts[3].parse().unwrap_or(0),
                cpu: parts[4].parse().unwrap_or(0.0),
                mem_bytes: parts[5].parse().unwrap_or(0),
            });
        }
        Ok(out)
    }

    fn draw(&self, f: &mut Frame, processes: &[ProcessView]) {
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(3),
                Constraint::Min(1),
                Constraint::Length(3),
            ])
            .split(f.area());

        // Header
        let header = Paragraph::new(Line::from(vec![
            Span::styled("ProcGuard", Style::default().fg(Color::Green).add_modifier(ratatui::style::Modifier::BOLD)),
            Span::raw(" - Superviseur de Processus"),
        ]))
        .block(Block::default().borders(Borders::BOTTOM));
        f.render_widget(header, chunks[0]);

        // Process list
        let items: Vec<ListItem> = processes.iter()
            .map(|proc| {
                let status_color = match proc.status.as_str() {
                    "Running" => Color::Green,
                    "Crashed" => Color::Red,
                    "Stopped" => Color::Yellow,
                    "Starting" => Color::Blue,
                    _ => Color::White,
                };
                let uptime = format!("{}s", proc.uptime_secs);
                let mem_mib = proc.mem_bytes as f64 / (1024.0 * 1024.0);

                let line = Line::from(vec![
                    Span::raw(format!("{:<16}", proc.name)),
                    Span::styled(format!("{:>10}", proc.status), Style::default().fg(status_color)),
                    Span::raw(format!("{:>12}", uptime)),
                    Span::raw(format!("{:>8}", proc.restarts)),
                    Span::raw(format!("{:>8.1}%", proc.cpu)),
                    Span::raw(format!("{:>10.1}M", mem_mib)),
                ]);

                ListItem::new(line)
            })
            .collect();

        let list = List::new(items)
            .block(Block::default().borders(Borders::ALL).title("Processus"))
            .highlight_style(Style::default().bg(Color::Blue));

        let mut list_state = ListState::default();
        list_state.select(Some(self.selected));
        f.render_stateful_widget(list, chunks[1], &mut list_state);

        // Footer/Help
        let footer = if self.show_help {
            Paragraph::new(Line::from(vec![
                Span::raw("Touches: "),
                Span::styled("Q", Style::default().fg(Color::Yellow)),
                Span::raw("-quitter "),
                Span::styled("H", Style::default().fg(Color::Yellow)),
                Span::raw("-aide "),
                Span::styled("↑↓", Style::default().fg(Color::Yellow)),
                Span::raw("-sélection"),
            ]))
        } else {
            Paragraph::new(Line::from(vec![
                Span::raw("Press "),
                Span::styled("H", Style::default().fg(Color::Yellow)),
                Span::raw(" for help | "),
                Span::raw(format!("Sélection: {} ({} processus)", self.selected, processes.len())),
            ]))
        };
        f.render_widget(footer.block(Block::default().borders(Borders::TOP)), chunks[2]);
    }
}

#[cfg(unix)]
async fn send_command(endpoint: &str, command: &str) -> Result<String, anyhow::Error> {
    use tokio::net::UnixStream;
    let mut stream = UnixStream::connect(endpoint).await?;
    stream.write_all(command.as_bytes()).await?;
    let mut buf = [0u8; 16384];
    let n = stream.read(&mut buf).await?;
    Ok(String::from_utf8_lossy(&buf[..n]).to_string())
}

#[cfg(windows)]
async fn send_command(endpoint: &str, command: &str) -> Result<String, anyhow::Error> {
    use tokio::net::TcpStream;
    let mut stream = TcpStream::connect(endpoint).await?;
    stream.write_all(command.as_bytes()).await?;
    let mut buf = [0u8; 16384];
    let n = stream.read(&mut buf).await?;
    Ok(String::from_utf8_lossy(&buf[..n]).to_string())
}
