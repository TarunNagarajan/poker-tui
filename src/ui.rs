use crossterm::{
    cursor::{Hide, MoveTo, Show},
    event::{self, Event, KeyCode as Key, KeyEventKind, KeyModifiers},
    execute, queue,
    style::Print,
    terminal::{self, Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen},
};
use range::{
    cards::{Card, face, value},
    game::*,
    session::{Session, who},
};
use std::{
    io::{self, Write},
    thread::sleep,
    time::{Duration, Instant},
};

const L: &str = "\x1b[38;2;169;182;255m";
const V: &str = "\x1b[38;2;208;157;255m";
const W: &str = "\x1b[38;2;240;239;233m";
const D: &str = "\x1b[38;2;143;151;170m";
const RED: &str = "\x1b[38;2;255;134;126m";
const GREEN: &str = "\x1b[38;2;121;222;187m";
const BG: &str = "\x1b[48;2;13;15;22m";
const RESET: &str = "\x1b[0m";
const WIDTH: usize = 44;
const HEIGHT: usize = 11;
type Screen = [String; HEIGHT];

struct Terminal {
    size: (u16, u16),
    prev: Option<Screen>,
}
impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = execute!(io::stdout(), Print(RESET), Show, LeaveAlternateScreen);
        let _ = terminal::disable_raw_mode();
    }
}
impl Terminal {
    fn open() -> io::Result<Self> {
        terminal::enable_raw_mode()?;
        let term = Self {
            size: (0, 0),
            prev: None,
        };
        execute!(io::stdout(), EnterAlternateScreen, Hide)?;
        Ok(term)
    }
    fn draw(&mut self, screen: Screen) -> io::Result<()> {
        let mut out = io::stdout().lock();
        let (w, h) = terminal::size()?;
        if (w, h) != self.size || self.prev.is_none() {
            self.size = (w, h);
            self.prev = None;
            queue!(out, Print(BG), Clear(ClearType::All))?;
        }
        if w < WIDTH as u16 + 1 || h < HEIGHT as u16 {
            let msg = "Resize to 45 x 11   ·   Q quit"
                .chars()
                .take(w.saturating_sub(1) as usize)
                .collect::<String>();
            queue!(out, MoveTo(0, 0), Print(W), Print(msg))?;
        } else {
            let x = (w - WIDTH as u16) / 2;
            let y = (h - HEIGHT as u16) / 2;
            for (i, line) in screen.iter().enumerate() {
                if self.prev.as_ref().is_some_and(|p| p[i] == *line) {
                    continue;
                }
                queue!(
                    out,
                    MoveTo(x, y + i as u16),
                    Print(W),
                    Print(line),
                    Clear(ClearType::UntilNewLine)
                )?;
            }
        }
        self.prev = Some(screen);
        out.flush()
    }
}
fn cards(c: &[Card]) -> String {
    c.iter()
        .map(|&x| {
            format!(
                "{}{}{}",
                if (x / 13) % 2 == 1 { RED } else { W },
                face(x),
                W
            )
        })
        .collect::<Vec<_>>()
        .join("  ")
}
fn visible(text: &str) -> usize {
    let mut esc = false;
    text.chars()
        .filter(|&c| {
            if c == '\x1b' {
                esc = true
            }
            if esc {
                if c == 'm' {
                    esc = false
                }
                false
            } else {
                true
            }
        })
        .count()
}
fn row(label: &str, text: &str, right: &str) -> String {
    let gap = WIDTH.saturating_sub(8 + visible(text) + visible(right));
    format!("{L}{label:<8}{W}{text}{}{W}{right}", " ".repeat(gap))
}
fn key(s: &str) -> String {
    format!("{V}[{s}]{W}")
}
fn signed(delta: i32) -> String {
    let sign = if delta < 0 { "−" } else { "+" };
    format!("{sign}{} bb", bb(delta.unsigned_abs() as u16))
}

#[derive(Default)]
enum Mode {
    #[default]
    Table,
    Help,
    Ranks,
    History(usize),
    Raise(Chips, String),
    Review(usize),
}
#[derive(Default)]
struct App {
    mode: Mode,
    msg: String,
    fast: bool,
}
fn seat_label(s: usize, button: usize) -> String {
    format!("{}{}", who(s), if s == button { " ·" } else { "" })
}

impl App {
    fn render(&self, s: &Session, reveal: Option<usize>) -> Screen {
        let h = &s.hand;
        let mut lines = Screen::default();
        let l = &mut lines;
        l[0] = format!(
            "{D}$ range{}",
            if s.marked() {
                format!("   {V}* marked")
            } else {
                String::new()
            }
        );
        match self.mode {
            Mode::Help => {
                l[2] = format!("{L}How to play                   {V}[?] ranks");
                l[3] = "Make your best five from seven cards.".into();
                l[4] = "The dot marks the dealer. 1 bb = big blind.".into();
                l[5] = "Check for free, call to match, fold to quit".into();
                l[6] = "the hand. A raise sets your street total.".into();
                l[7] = "Flop, turn, river reveal 3, 1, 1 cards.".into();
                l[8] = format!("{D}M mark   H actions   T toggle speed");
                l[10] = format!("{V}[esc]{W} back   {V}[q]{W} save & quit");
                return lines;
            }
            Mode::Ranks => {
                l[2] = format!("{L}Best to worst               {D}T = ten");
                for (i, text) in [
                    "Straight flush   five in order, same suit",
                    "Four of a kind   four equal ranks",
                    "Full house       three plus a pair",
                    "Flush            five of one suit",
                    "Straight         five in order",
                    "Three of a kind  three equal ranks",
                    "Two pair   >   One pair   >   High card",
                ]
                .iter()
                .enumerate()
                {
                    l[3 + i] = text.to_string()
                }
                l[10] = format!("{V}[esc]{W} back");
                return lines;
            }
            Mode::History(skip) => {
                l[1] = row("actions", &format!("#{:03}", s.number()), "bb");
                let end = h.log.len().saturating_sub(skip);
                if end == 0 {
                    l[3] = format!("{D}Blinds posted. No actions yet.")
                }
                for (i, e) in h.log[end.saturating_sub(7)..end].iter().enumerate() {
                    l[i + 2] = row(
                        STREETS[e.street],
                        &format!("{:<4} {}", who(e.seat), e.description),
                        &format!("{D}pot {}", bb(e.pot)),
                    );
                }
                l[10] = format!("{D}Pot before action   ↑ ↓ scroll  esc back");
                return lines;
            }
            Mode::Review(index) => {
                l[1] = row(
                    "review",
                    &format!("#{:03}", s.number()),
                    &format!("net {:+} bb", s.net()),
                );
                let spots: Vec<_> = h.log.iter().filter(|e| e.seat == YOU).collect();
                if let Some(e) = spots.get(index) {
                    let board = &h.board()[..[0, 3, 4, 5][e.street]];
                    l[2] = row(
                        STREETS[e.street],
                        &cards(board),
                        &format!("{}/{}", index + 1, spots.len()),
                    );
                    let made = if board.is_empty() {
                        String::new()
                    } else {
                        value(h.holes[YOU], board).name()
                    };
                    l[3] = row("you", &cards(&h.holes[YOU]), &made);
                    l[4] = format!("Pot {} bb   /   call {} bb", bb(e.pot), bb(e.cost));
                    l[5] = format!("{L}You {}", e.description);
                    if let Action::To(_) = e.action {
                        let risk = e.cost + e.raise_by;
                        l[7] = format!(
                            "{V}Pure bluff needs {:.1}% folds",
                            100. * risk as f64 / (e.pot + risk) as f64
                        );
                        l[8] = format!("{D}Which better hands might fold here?");
                    } else if e.cost > 0 {
                        l[7] = format!(
                            "{V}Call needs {:.1}% equity",
                            100. * e.cost as f64 / (e.cost + e.pot) as f64
                        );
                        l[8] = format!("{D}Assuming no more betting after the call.");
                    } else {
                        l[7] = "What would call a half-pot bet?".into();
                        l[8] = format!("{D}Name one weaker and one stronger hand.");
                    }
                } else {
                    l[3] = "No decisions for you this hand.".into();
                }
                l[10] = format!("{D}← → spots   range review {}   esc back", s.number());
                return lines;
            }
            _ => (),
        }
        let anim = reveal.is_some();
        let n = reveal.unwrap_or(h.board().len());
        let street = if anim {
            n.saturating_sub(2).max(1)
        } else {
            h.street
        };
        let finished = h.result.is_some() && !anim;
        l[2] = row(
            &format!("#{:03}", s.number()),
            STREETS[street],
            &format!("{D}pot {W}{} bb", bb(h.pot())),
        );
        let mut board = cards(&h.board()[..n]);
        for i in n..5 {
            if i != 0 {
                board.push_str("  ")
            }
            board.push_str(&format!("{D}··"))
        }
        l[3] = row("board", &board, "");
        let stacks = if finished { h.payout() } else { h.stack };
        l[4] = row(
            &seat_label(YOU, h.dealer),
            &cards(&h.holes[YOU]),
            &format!("{} bb", bb(stacks[YOU])),
        );
        let show = finished && matches!(h.result, Some(Outcome::Showdown(_)));
        let ai = if show {
            cards(&h.holes[AI])
        } else if let Some(e) = h
            .log
            .iter()
            .rev()
            .find(|e| e.seat == AI && e.street == h.street)
        {
            e.description.clone()
        } else if h.street == 0 {
            format!("{D}posts {}", if h.dealer == AI { "0.5" } else { "1" })
        } else {
            format!("{D}—")
        };
        l[5] = row(
            &seat_label(AI, h.dealer),
            &ai,
            &format!("{} bb", bb(stacks[AI])),
        );
        if anim {
            l[7] = format!("{V}› {D}dealing");
        } else if finished {
            let delta = stacks[YOU] as i32 - h.start[YOU] as i32;
            let (color, result) = if delta > 0 {
                (GREEN, "you win")
            } else if delta < 0 {
                (RED, "ai wins")
            } else {
                (W, "split pot")
            };
            let detail = if show {
                let seat = if delta < 0 { AI } else { YOU };
                let winner = value(h.holes[seat], h.board());
                let loser = value(h.holes[1 - seat], h.board());
                let index = match winner.0[0] {
                    1 | 3 | 7 => 2,
                    2 => 3,
                    _ => 6,
                };
                if winner != loser && winner.0[..index] == loser.0[..index] {
                    let rank = winner
                        .0
                        .iter()
                        .zip(loser.0)
                        .find(|(a, b)| **a != *b)
                        .unwrap()
                        .0;
                    format!(
                        "{} kicker wins",
                        range::cards::RANKS[*rank as usize] as char
                    )
                } else {
                    winner.name()
                }
            } else if delta < 0 {
                "you folded".into()
            } else {
                "ai folded".into()
            };
            l[7] = format!("{color}{result}  {}  {D}{detail}", signed(delta));
            l[8] = format!(
                "{V}› {} next    {} review    {} mark",
                key("enter"),
                key("v"),
                key("m")
            );
            if stacks.contains(&0) {
                l[9] = format!("{D}Next hand starts a fresh 100 bb match.")
            }
        } else if h.actor == AI {
            l[7] = format!("{V}› {D}ai thinking…");
        } else if let Mode::Raise(amount, ref input) = self.mode {
            let o = h.options();
            let text = if input.is_empty() {
                bb(amount)
            } else {
                input.clone()
            };
            l[7] = format!(
                "{V}› {W}{} {V}{text}▏ {D}{}–{} bb",
                if o.target == 0 { "bet" } else { "raise to" },
                bb(o.low),
                bb(o.high)
            );
            l[8] = format!("{D}← → 0.5   H half   P pot   A max");
            l[10] = format!("{V}[enter]{W} confirm   {V}[esc]{W} cancel");
        } else {
            let o = h.options();
            let mut menu = if o.cost == 0 {
                format!("{}heck", key("c"))
            } else {
                format!("{}old   {}all {}", key("f"), key("c"), bb(o.cost))
            };
            if o.can_raise() {
                menu += "   ";
                menu += &if o.target == 0 {
                    format!("{}et", key("b"))
                } else {
                    format!("{}aise", key("r"))
                }
            }
            l[7] = format!("{V}› {W}{menu}  {V}▌");
        }
        if !self.msg.is_empty() {
            l[9] = format!("{V}{}", self.msg)
        }
        if l[10].is_empty() {
            l[10] = format!("{D}? help    h history    m mark    q quit")
        }
        lines
    }
}

fn parse_amount(s: &str) -> Option<Chips> {
    let (whole, half) = s.split_once('.').unwrap_or((s, ""));
    let frac = match half {
        "" | "0" => 0,
        "5" => 1,
        _ => return None,
    };
    let whole = if whole.is_empty() {
        0
    } else {
        whole.parse::<Chips>().ok()?
    };
    whole.checked_mul(2)?.checked_add(frac)
}
impl App {
    fn input(&mut self, k: Key, s: &mut Session) -> io::Result<Option<Action>> {
        self.msg.clear();
        if k == Key::Esc {
            self.mode = Mode::Table;
            return Ok(None);
        }
        let h = &s.hand;
        match &mut self.mode {
            Mode::Raise(amount, input) => {
                let o = h.options();
                let set = match k {
                    Key::Left | Key::Down | Key::Char('-') => Some(amount.saturating_sub(1)),
                    Key::Right | Key::Up | Key::Char('+') => Some(*amount + 1),
                    Key::Char('a') => Some(o.high),
                    Key::Char('p') => Some(o.sizing(1, 1)),
                    Key::Char('h') => Some(o.sizing(1, 2)),
                    Key::Char(c) if c.is_ascii_digit() || c == '.' => {
                        if input.len() < 5 && (c != '.' || !input.contains('.')) {
                            input.push(c)
                        }
                        None
                    }
                    Key::Backspace => {
                        input.pop();
                        None
                    }
                    Key::Enter => {
                        let n = if input.is_empty() {
                            Some(*amount)
                        } else {
                            parse_amount(input)
                        };
                        if let Some(t) = n.filter(|x| (o.low..=o.high).contains(x)) {
                            self.mode = Mode::Table;
                            return Ok(Some(Action::To(t)));
                        }
                        self.msg = "Enter a total in steps of 0.5 bb".into();
                        None
                    }
                    _ => None,
                };
                if let Some(t) = set {
                    *amount = t.clamp(o.low, o.high);
                    input.clear()
                }
            }
            Mode::History(scroll) => match k {
                Key::Up => *scroll = (*scroll + 1).min(h.log.len().saturating_sub(7)),
                Key::Down => *scroll = scroll.saturating_sub(1),
                Key::Enter | Key::Char('h') => self.mode = Mode::Table,
                _ => (),
            },
            Mode::Help => {
                if matches!(k, Key::Char('?') | Key::Enter) {
                    self.mode = Mode::Ranks
                }
            }
            Mode::Review(index) => match k {
                Key::Left => *index = index.saturating_sub(1),
                Key::Right => {
                    *index = (*index + 1).min(
                        h.log
                            .iter()
                            .filter(|e| e.seat == YOU)
                            .count()
                            .saturating_sub(1),
                    )
                }
                Key::Char('v') | Key::Enter => self.mode = Mode::Table,
                _ => (),
            },
            Mode::Ranks => {
                if matches!(k, Key::Char('?' | 'v') | Key::Enter) {
                    self.mode = Mode::Table
                }
            }
            Mode::Table => match k {
                Key::Char('m') => s.mark()?,
                Key::Char('?') => self.mode = Mode::Help,
                Key::Char('h') => self.mode = Mode::History(0),
                Key::Char('t') => {
                    self.fast = !self.fast;
                    self.msg = if self.fast {
                        "Instant transitions"
                    } else {
                        "Smooth transitions"
                    }
                    .into()
                }
                Key::Char('v') if h.result.is_some() => self.mode = Mode::Review(0),
                Key::Enter | Key::Char('n' | ' ') if h.result.is_some() => s.next_hand()?,
                _ if h.result.is_some() => (),
                Key::Char('c') => return Ok(Some(Action::Match)),
                Key::Char('x') if h.options().cost == 0 => return Ok(Some(Action::Match)),
                Key::Char('f') if h.options().cost > 0 => return Ok(Some(Action::Fold)),
                Key::Char('r' | 'b') if h.options().can_raise() => {
                    let o = h.options();
                    let default = if h.street == 0 && o.target == 2 {
                        5.clamp(o.low, o.high)
                    } else {
                        o.sizing(1, 2)
                    };
                    self.mode = Mode::Raise(default, String::new())
                }
                _ => (),
            },
        }
        Ok(None)
    }
    fn apply(&mut self, s: &mut Session, term: &mut Terminal, a: Action) -> io::Result<()> {
        let old = s.hand.board().len();
        let before = self.render(s, None);
        s.play(a)?;
        let h = &s.hand;
        if !self.fast && h.board().len() > old {
            let mut frame = before;
            let e = h.log.last().unwrap();
            frame[7] = format!("{V}› {W}{} {}", who(e.seat), e.description);
            term.draw(frame)?;
            sleep(Duration::from_millis(95));
            for n in old + 1..=h.board().len() {
                term.draw(self.render(s, Some(n)))?;
                sleep(Duration::from_millis(if n < 3 { 38 } else { 80 }));
            }
        }
        Ok(())
    }
}
pub fn play(mut s: Session, fast: bool) -> io::Result<()> {
    let mut term = Terminal::open()?;
    let mut app = App {
        fast,
        ..App::default()
    };
    let mut rng = fastrand::Rng::new();
    loop {
        term.draw(app.render(&s, None))?;
        let fits = term.size.0 > WIDTH as u16 && term.size.1 >= HEIGHT as u16;
        if fits && s.hand.result.is_none() && s.hand.actor == AI {
            let start = Instant::now();
            let a = s.ai(&mut rng);
            if !app.fast {
                sleep(Duration::from_millis(135).saturating_sub(start.elapsed()))
            }
            app.apply(&mut s, &mut term, a)?;
            continue;
        }
        match event::read()? {
            Event::Key(e) if e.kind == KeyEventKind::Press => {
                let k = match e.code {
                    Key::Char(c) => Key::Char(c.to_ascii_lowercase()),
                    k => k,
                };
                if k == Key::Char('q')
                    || (e.modifiers.contains(KeyModifiers::CONTROL) && k == Key::Char('c'))
                {
                    break;
                }
                if fits && let Some(a) = app.input(k, &mut s)? {
                    app.apply(&mut s, &mut term, a)?
                }
            }
            Event::Resize(_, _) => term.prev = None,
            _ => (),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_bets() {
        assert_eq!(parse_amount("2.5"), Some(5));
        assert_eq!(parse_amount("3"), Some(6));
        assert_eq!(parse_amount("2.3"), None);
        assert_eq!(parse_amount("99999"), None);
    }
    #[test]
    fn screen_fits() {
        let root = std::env::temp_dir().join(format!("range-ui-{}", fastrand::u64(..)));
        let mut s = Session::open(root.clone()).unwrap();
        let mut app = App::default();
        for _ in 0..10 {
            for mode in [
                Mode::Help,
                Mode::Ranks,
                Mode::History(0),
                Mode::Review(0),
                Mode::Table,
            ] {
                app.mode = mode;
                for line in app.render(&s, None) {
                    assert!(visible(&line) <= WIDTH, "line too long: {line}")
                }
            }
            if s.hand.result.is_some() {
                s.next_hand().unwrap()
            } else {
                s.play(Action::Match).unwrap()
            }
        }
        drop(s);
        std::fs::remove_dir_all(root).unwrap();
    }
}
