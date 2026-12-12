use crate::cards::{Card, value};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

/// One chip is half a big blind. The dealer posts one, the other seat two.
pub type Chips = u16;
pub const START: [Chips; 2] = [200, 200];
pub const YOU: usize = 0;
pub const AI: usize = 1;
pub const STREETS: [&str; 4] = ["preflop", "flop", "turn", "river"];
pub fn bb(n: Chips) -> String {
    if n.is_multiple_of(2) {
        (n / 2).to_string()
    } else {
        format!("{}.5", n / 2)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Action {
    Fold,
    Match,
    To(Chips),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Fold(usize),
    Showdown(Ordering),
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub street: usize,
    pub seat: usize,
    pub action: Action,
    pub cost: Chips,
    pub pot: Chips,
    pub total: Chips,
    pub raise_by: Chips,
    pub description: String,
}
#[derive(Debug, Clone, Copy)]
pub struct Options {
    pub cost: Chips,
    pub low: Chips,
    pub high: Chips,
    pub target: Chips,
    pub pot: Chips,
}
impl Options {
    pub fn can_raise(self) -> bool {
        self.high > self.target
    }
    pub fn price(self) -> f64 {
        self.cost as f64 / (self.pot + self.cost) as f64
    }
    pub fn sizing(self, num: Chips, den: Chips) -> Chips {
        (self.target + ((self.pot + self.cost) * num + den / 2) / den).clamp(self.low, self.high)
    }
}

#[derive(Debug, Clone)]
pub struct Hand {
    pub start: [Chips; 2],
    pub stack: [Chips; 2],
    pub dealer: usize,
    pub actor: usize,
    pub street: usize,
    pub committed: [Chips; 2],
    pub result: Option<Outcome>,
    pub log: Vec<Entry>,
    pub holes: [[Card; 2]; 2],
    runout: [Card; 5],
    last_raise: Chips,
    acted: bool,
}
impl Hand {
    pub fn new(start: [Chips; 2], dealer: usize, cards: [Card; 9]) -> Self {
        let [a, b, c, d, e, f, g, h, i] = cards;
        let mut hand = Self {
            start,
            stack: start,
            dealer,
            actor: dealer,
            street: 0,
            committed: [0, 0],
            result: None,
            log: Vec::new(),
            holes: [[a, c], [b, d]],
            runout: [e, f, g, h, i],
            last_raise: 2,
            acted: false,
        };
        let cap = start[0].min(start[1]);
        hand.pay(dealer, 1);
        hand.pay(1 - dealer, cap.min(2));
        if cap == 1 {
            hand.showdown()
        }
        hand
    }
    pub fn board(&self) -> &[Card] {
        &self.runout[..[0, 3, 4, 5][self.street]]
    }
    pub fn pot(&self) -> Chips {
        self.start.iter().sum::<Chips>() - self.stack.iter().sum::<Chips>()
    }
    fn pay(&mut self, who: usize, n: Chips) {
        self.stack[who] -= n;
        self.committed[who] += n;
    }
    pub fn options(&self) -> Options {
        let me = self.actor;
        let other = 1 - me;
        let target = self.committed[other];
        // In heads-up play any excess would come straight back.
        let high = (self.stack[me] + self.committed[me]).min(self.stack[other] + target);
        Options {
            cost: target - self.committed[me],
            target,
            high,
            low: high.min(target + self.last_raise),
            pot: self.pot(),
        }
    }
    fn showdown(&mut self) {
        self.street = 3;
        let [a, b] = self.holes.map(|cards| value(cards, self.board()));
        self.result = Some(Outcome::Showdown(a.cmp(&b)));
    }
    pub fn act(&mut self, a: Action) -> Result<(), &'static str> {
        if self.result.is_some() {
            return Err("Hand is over");
        }
        let o = self.options();
        let who = self.actor;
        let mut close = false;
        let desc = match a {
            Action::Fold => {
                if o.cost == 0 {
                    return Err("Check for free");
                }
                self.result = Some(Outcome::Fold(who));
                "folds".into()
            }
            Action::Match => {
                self.pay(who, o.cost);
                close = self.acted || self.stack.contains(&0);
                self.acted = true;
                if o.cost == 0 {
                    "checks".into()
                } else {
                    format!("calls {}", bb(o.cost))
                }
            }
            Action::To(n) => {
                if !o.can_raise() || !(o.low..=o.high).contains(&n) {
                    return Err("Outside raise limits");
                }
                self.pay(who, n - self.committed[who]);
                self.last_raise = n - o.target;
                self.acted = true;
                if o.target == 0 {
                    format!("bets {}", bb(n))
                } else {
                    format!("raises to {}", bb(n))
                }
            }
        };
        self.log.push(Entry {
            street: self.street,
            seat: who,
            action: a,
            cost: o.cost,
            pot: o.pot,
            total: self.committed[who],
            raise_by: self.committed[who].saturating_sub(o.target),
            description: if who == YOU {
                desc.replace("raises", "raise")
                    .replace("calls", "call")
                    .replace("folds", "fold")
                    .replace("bets", "bet")
                    .replace("checks", "check")
            } else {
                desc
            },
        });
        if close {
            if self.street == 3 || self.stack.contains(&0) {
                self.showdown()
            } else {
                self.street += 1;
                self.committed = [0, 0];
                self.acted = false;
                self.last_raise = 2;
                self.actor = 1 - self.dealer;
            }
        } else if self.result.is_none() {
            self.actor = 1 - who
        }
        Ok(())
    }
    pub fn payout(&self) -> [Chips; 2] {
        let mut end = self.stack;
        let winner = match self.result.expect("settle finished hand") {
            Outcome::Fold(who) => 1 - who,
            Outcome::Showdown(Ordering::Greater) => YOU,
            Outcome::Showdown(Ordering::Less) => AI,
            Outcome::Showdown(Ordering::Equal) => return self.start,
        };
        end[winner] += self.pot();
        end
    }
}

#[cfg(test)]
mod tests {
    use super::{Action::*, *};
    const CARDS: [u8; 9] = [10, 23, 30, 12, 3, 4, 5, 6, 7];
    #[test]
    fn random_betting_sequences_preserve_chips() {
        let mut rng = fastrand::Rng::with_seed(173);
        for _ in 0..10000 {
            let n = rng.u16(1..400);
            let mut cards: [u8; 52] = std::array::from_fn(|i| i as u8);
            rng.shuffle(&mut cards);
            let mut h = Hand::new(
                [n, 400 - n],
                rng.usize(0..2),
                cards[..9].try_into().unwrap(),
            );
            while h.result.is_none() {
                let o = h.options();
                assert!(o.cost <= h.stack[h.actor]);
                let action = match rng.u8(0..10) {
                    0 if o.cost > 0 => Fold,
                    1..=3 if o.can_raise() => To(rng.u16(o.low..=o.high)),
                    _ => Match,
                };
                h.act(action).unwrap();
                assert!(h.log.len() < 410);
            }
            assert_eq!(h.payout().iter().sum::<Chips>(), 400);
            if matches!(h.result, Some(Outcome::Showdown(_))) {
                assert_eq!(h.start[0] - h.stack[0], h.start[1] - h.stack[1]);
            }
        }
    }
    #[test]
    fn limp_keeps_big_blind_option_and_action_reverses() {
        let mut h = Hand::new(START, YOU, CARDS);
        assert!(h.act(To(3)).is_err());
        h.act(Match).unwrap();
        assert_eq!(h.actor, AI);
        assert_eq!(h.options().cost, 0);
        assert!(h.act(Fold).is_err());
        h.act(Match).unwrap();
        assert_eq!((h.actor, h.street, h.pot()), (AI, 1, 4));
        h.act(To(5)).unwrap();
        assert_eq!(h.options().low, 10);
        h.act(To(11)).unwrap();
        assert_eq!(h.options().low, 17);
        h.act(Fold).unwrap();
        assert_eq!(h.payout(), [207, 193]);
    }
    #[test]
    fn short_stacks_and_chopped_board() {
        for amount in 1..=5 {
            for pos in 0..2 {
                let s = [amount, 400 - amount];
                let mut h = Hand::new(s, pos, CARDS);
                if h.result.is_none() {
                    if h.options().can_raise() {
                        h.act(To(amount)).unwrap()
                    }
                    assert!(!h.options().can_raise());
                    h.act(Match).unwrap();
                }
                assert_eq!(h.pot(), amount * 2);
                assert_eq!(h.payout(), s);
            }
        }
    }
    #[test]
    fn example_from_prompt() {
        let mut h = Hand::new(START, AI, CARDS);
        for a in [
            To(6),
            Match,
            Match,
            To(4),
            Match,
            Match,
            To(10),
            Match,
            Match,
            To(20),
        ] {
            h.act(a).unwrap()
        }
        assert_eq!((h.stack, h.pot(), h.actor), ([180, 160], 60, YOU));
        assert_eq!(h.options().price(), 0.25);
        h.act(Fold).unwrap();
        assert_eq!(h.payout(), [180, 220]);
    }
}
