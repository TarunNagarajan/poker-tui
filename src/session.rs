use crate::{
    bot::{Profile, View, choose},
    cards::{Card, face, value},
    game::*,
};
use fastrand::Rng;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub fn directory() -> PathBuf {
    if let Some(dir) = std::env::var_os("RANGE_HOME") {
        return dir.into();
    }
    if let Some(root) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(root).join("Range");
    }
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|d| PathBuf::from(d).join(".local/share")))
        .unwrap_or_else(std::env::temp_dir)
        .join("range")
}
pub fn cards(c: &[Card]) -> String {
    c.iter().map(|x| face(*x)).collect::<Vec<_>>().join(" ")
}
pub fn who(seat: usize) -> &'static str {
    ["you", "ai"][seat]
}
fn money(n: Chips) -> f64 {
    n as f64 / 2.
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[derive(Serialize, Deserialize)]
struct Save {
    number: u64,
    started: u64,
    start: [Chips; 2],
    cards: [Card; 9],
    actions: Vec<Action>,
    profile: Profile,
    marked: bool,
    net: i64,
}
impl Save {
    fn deal(number: u64, start: [Chips; 2], profile: Profile, net: i64) -> Self {
        let mut deck: [u8; 52] = std::array::from_fn(|i| i as u8);
        Rng::new().shuffle(&mut deck);
        Self {
            number,
            started: now(),
            start,
            cards: deck[..9].try_into().unwrap(),
            actions: vec![],
            profile,
            net,
            marked: false,
        }
    }
    fn restore(&self) -> io::Result<Hand> {
        if self.number == 0
            || self.start.contains(&0)
            || self.start[0] as u32 + self.start[1] as u32 != 400
            || self
                .cards
                .iter()
                .enumerate()
                .any(|(i, c)| *c >= 52 || self.cards[..i].contains(c))
        {
            return Err(io::Error::other("Invalid deal in session file"));
        }
        let mut hand = Hand::new(self.start, ((self.number - 1) % 2) as usize, self.cards);
        for &a in &self.actions {
            hand.act(a).map_err(io::Error::other)?
        }
        Ok(hand)
    }
}

pub struct Session {
    root: PathBuf,
    _guard: File,
    save: Save,
    pub hand: Hand,
}
impl Session {
    pub fn open(root: PathBuf) -> io::Result<Self> {
        fs::create_dir_all(root.join("hands"))?;
        let guard = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(root.join("play.lock"))?;
        guard
            .try_lock()
            .map_err(|_| io::Error::other("This session is already open. Quit it with Q first."))?;
        let save = match fs::read(root.join("session.json")) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                if fs::read_dir(root.join("hands"))?.next().is_some() {
                    return Err(io::Error::other(
                        "Missing session file. Existing history kept.",
                    ));
                }
                Save::deal(1, START, Profile::default(), 0)
            }
            Err(e) => return Err(e),
        };
        let hand = save.restore()?;
        let session = Self {
            root,
            _guard: guard,
            save,
            hand,
        };
        session.persist()?;
        Ok(session)
    }
    pub fn number(&self) -> u64 {
        self.save.number
    }
    pub fn marked(&self) -> bool {
        self.save.marked
    }
    pub fn mark(&mut self) -> io::Result<()> {
        self.save.marked = !self.save.marked;
        self.persist()
    }
    pub fn net(&self) -> f64 {
        let current = if self.hand.result.is_some() {
            self.hand.payout()[YOU] as i64 - self.hand.start[YOU] as i64
        } else {
            0
        };
        (self.save.net + current) as f64 / 2.
    }
    pub fn next_hand(&mut self) -> io::Result<()> {
        let mut end = self.hand.payout();
        let mut profile = self.save.profile;
        profile.observe(&self.hand.log);
        if end.contains(&0) {
            end = START
        }
        self.save = Save::deal(self.number() + 1, end, profile, (self.net() * 2.) as i64);
        self.hand = self.save.restore()?;
        self.persist()
    }
    pub fn ai(&self, rng: &mut Rng) -> Action {
        let h = &self.hand;
        assert!(h.result.is_none() && h.actor == AI);
        choose(
            View {
                hole: h.holes[AI],
                board: h.board(),
                log: &h.log,
                options: h.options(),
                profile: self.save.profile,
            },
            rng,
        )
    }
    pub fn play(&mut self, a: Action) -> io::Result<()> {
        self.hand.act(a).map_err(io::Error::other)?;
        self.save.actions.push(a);
        self.persist()
    }
    fn persist(&self) -> io::Result<()> {
        write_json(&self.root.join("session.json"), &self.save)?;
        if self.hand.result.is_some() {
            write_json(
                &self.root.join(format!("hands/{:08}.json", self.number())),
                &self.record(),
            )?;
        }
        Ok(())
    }

    // Replay each decision with only the information available at its time.
    fn record(&self) -> Value {
        let h = &self.hand;
        let mut replay = Hand::new(h.start, h.dealer, self.save.cards);
        let mut events = vec![];
        for e in &h.log {
            let o = replay.options();
            let current = replay.committed[e.seat];
            let invested = e.total - current;
            let pure_bluff = matches!(e.action, Action::To(_))
                .then(|| 100. * invested as f64 / (o.pot + invested) as f64);
            events.push(json!({
                "street":STREETS[e.street],"actor":who(e.seat),"board":cards(replay.board()),
                "pot_before_bb":money(o.pot),"to_call_bb":money(o.cost),
                "you_behind_bb":money(replay.stack[YOU]),"ai_behind_bb":money(replay.stack[AI]),
                "min_to_bb":o.can_raise().then(||money(o.low)),"max_to_bb":o.can_raise().then(||money(o.high)),
                "call_break_even_pct_no_future_betting":(o.cost>0).then(||(o.price()*1000.).round()/10.),
                "action":e.description,"added_bb":money(invested),
                "pure_bluff_folds_needed_pct":pure_bluff.map(|f|(f*10.).round()/10.)
            }));
            replay.act(e.action).expect("validated replay");
        }
        let show = matches!(h.result, Some(Outcome::Showdown(_)));
        let delta = money(h.payout()[YOU]) - money(h.start[YOU]);
        json!({
            "schema":1,"hand":self.number(),"marked":self.marked(),"started_unix":self.save.started,
            "game":"heads-up no-limit Texas Hold'em","button":who(h.dealer),
            "blinds_bb":[0.5,1],"your_cards":cards(&h.holes[YOU]),
            "starting_bb":{"you":money(h.start[YOU]),"ai":money(h.start[AI])},
            "decisions":events,
            "outcome":{"board":cards(h.board()),"showdown":show,
                "ai_cards":show.then(||cards(&h.holes[AI])),
                "your_best":show.then(||value(h.holes[YOU],h.board()).name()),
                "ai_best":show.then(||value(h.holes[AI],h.board()).name()),
                "pot_bb":money(h.pot()),"your_net_bb":delta,"cumulative_bb":self.net()}
        })
    }
}
fn write_json(path: &Path, object: &impl Serialize) -> io::Result<()> {
    let tmp = path.with_extension("tmp");
    let mut file = File::create(&tmp)?;
    file.write_all(&serde_json::to_vec_pretty(object)?)?;
    file.flush()?;
    drop(file);
    fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resume_and_hide_mucked_cards() {
        let root = std::env::temp_dir().join(format!("range-test-{}", fastrand::u64(..)));
        let mut s = Session::open(root.clone()).unwrap();
        assert!(Session::open(root.clone()).is_err());
        let hole = s.hand.holes[YOU];
        s.play(Action::To(6)).unwrap();
        drop(s);
        let mut s = Session::open(root.clone()).unwrap();
        assert_eq!(s.hand.holes[YOU], hole);
        s.play(Action::Fold).unwrap();
        s.mark().unwrap();
        let row = s.record();
        assert_eq!(row["marked"], true);
        assert_eq!(row["outcome"]["ai_cards"], Value::Null);
        assert_eq!(row["outcome"]["your_net_bb"], 1.);
        assert_eq!(row["decisions"][0]["board"], "");
        s.next_hand().unwrap();
        assert_eq!(s.net(), 1.);
        assert_eq!(s.hand.dealer, AI);
        drop(s);
        fs::remove_dir_all(root).unwrap();
    }
}
