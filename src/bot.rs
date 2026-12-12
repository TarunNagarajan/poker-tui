//! Opponent inputs are deliberately separate from Hand. Only public action,
//! the exposed board, and the bot's own two cards cross this boundary.
use crate::cards::{Card, Value, rank, value};
use crate::game::{Action, Entry, Options, YOU};
use fastrand::Rng;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Default, Debug, Serialize, Deserialize)]
pub struct Profile {
    decisions: u64,
    aggressive: u64,
    faced: u64,
    folded: u64,
    reraises: f32,
    steals_faced: f32,
    street: [[f32; 4]; 4],
}
impl Profile {
    pub fn observe(&mut self, log: &[Entry]) {
        // Fade old reads so a player can change gears.
        for count in self.street.iter_mut().flatten() {
            *count *= 0.985
        }
        self.steals_faced *= 0.985;
        self.reraises *= 0.985;
        if log.len() >= 2 && log[0].seat != YOU && matches!(log[0].action, Action::To(_)) {
            self.steals_faced += 1.;
            self.reraises += matches!(log[1].action, Action::To(_)) as u8 as f32;
        }
        for e in log.iter().filter(|e| e.seat == YOU) {
            let s = &mut self.street[e.street];
            s[0] += 1.;
            s[1] += matches!(e.action, Action::To(_)) as u8 as f32;
            self.decisions += 1;
            self.aggressive += matches!(e.action, Action::To(_)) as u64;
            if e.cost > 0 && (e.street > 0 || e.cost > 1) {
                self.faced += 1;
                self.folded += (e.action == Action::Fold) as u64;
                s[2] += 1.;
                s[3] += (e.action == Action::Fold) as u8 as f32;
            }
        }
    }
    fn aggression(&self, street: usize) -> f32 {
        let [seen, bets, ..] = self.street[street];
        let prior = (self.aggressive as f32 + 6.) / (self.decisions as f32 + 20.);
        (bets + prior * 12.) / (seen + 12.)
    }
    fn folds(&self, street: usize) -> f32 {
        let [_, _, faced, folded] = self.street[street];
        let prior = (self.folded as f32 + 8.) / (self.faced as f32 + 20.);
        (folded + prior * 10.) / (faced + 10.)
    }
}
pub struct View<'a> {
    pub hole: [Card; 2],
    pub board: &'a [Card],
    pub log: &'a [Entry],
    pub options: Options,
    pub profile: Profile,
}
pub(crate) struct Combo {
    pub cards: [Card; 2],
    pub w: [f32; 2],
    pub score: Value,
}
fn pre([a, b]: [Card; 2]) -> f32 {
    let hi = rank(a).max(rank(b)) as f32;
    let lo = rank(a).min(rank(b)) as f32;
    if hi == lo {
        return 15. + hi * 1.25;
    }
    hi * 1.27
        + lo * 0.66
        + if a / 13 == b / 13 { 2.3 } else { 0. }
        + if hi - lo <= 2. { 1.4 } else { 0. }
}
fn draw(cards: [Card; 2], board: &[Card]) -> f32 {
    if board.is_empty() || board.len() == 5 {
        return 0.;
    }
    let mut suits = [0; 4];
    let mut mask = 0u16;
    for c in cards.into_iter().chain(board.iter().copied()) {
        suits[(c / 13) as usize] += 1;
        mask |= 1 << rank(c);
    }
    mask |= (mask >> 13) & 2;
    let mut outs = 0;
    for low in 1..=10 {
        let missing = (31 << low) & !mask;
        if missing.count_ones() == 1 {
            outs |= missing
        }
    }
    let flush = if suits.contains(&4) { 0.19 } else { 0. };
    flush + outs.count_ones().min(2) as f32 * 0.075
}
fn range(v: &View) -> Vec<Combo> {
    let mut h = Vec::with_capacity(1326);
    for a in 0..51 {
        if v.board.contains(&a) {
            continue;
        }
        for b in a + 1..52 {
            if !v.board.contains(&b) {
                h.push(Combo {
                    cards: [a, b],
                    w: [1.; 2],
                    score: Value([0; 6]),
                })
            }
        }
    }
    // Rebuild both ranges from the actions taken on each board. Percentiles
    // share ties. Leave nonzero mass for traps, thin value and bluffs.
    for (street, n) in [0, 3, 4, 5].into_iter().enumerate() {
        if n > v.board.len() {
            break;
        }
        let board = &v.board[..n];
        for c in &mut h {
            c.score = if n == 0 {
                Value([(pre(c.cards) * 6.) as u8, 0, 0, 0, 0, 0])
            } else {
                value(c.cards, board)
            };
        }
        h.sort_unstable_by_key(|c| c.score);
        let mut i = 0;
        while i < h.len() {
            let mut end = i + 1;
            while end < h.len() && h[end].score == h[i].score {
                end += 1
            }
            let pct = (i + end) as f32 / (2 * h.len()) as f32;
            for c in &mut h[i..end] {
                let strength = (pct + draw(c.cards, board)).min(1.);
                for e in v.log.iter().filter(|e| e.street == street) {
                    let loose = if e.seat == YOU {
                        v.profile.aggression(street) - 0.3
                    } else {
                        0.
                    };
                    let pressure = (e.cost as f32 / e.pot as f32).min(2.);
                    let likelihood = match e.action {
                        Action::To(t) => {
                            // The size signal is the increment over a call, divided
                            // by the pot after that call, not the street total.
                            let size = (e.raise_by as f32 / (e.pot + e.cost) as f32).min(4.);
                            let cutoff = if street == 0 && t <= 6 {
                                0.38
                            } else {
                                0.68 + 0.06 * size
                            };
                            let value = 1. / (1. + ((cutoff - strength - loose * 0.5) * 13.).exp());
                            let bluff = (0.085 + loose * 0.3).clamp(0.02, 0.28) * (1. - pct);
                            0.015 + 0.85 * value + bluff
                        }
                        Action::Match if e.cost == 0 => 0.95 - 0.65 * strength.powi(4),
                        Action::Match => {
                            let cutoff = 0.18 + pressure * 0.26;
                            0.025
                                + (1. - strength.powi(6) * 0.75)
                                    / (1. + ((cutoff - strength) * 12.).exp())
                        }
                        Action::Fold => unreachable!(),
                    };
                    c.w[e.seat] *= likelihood;
                }
            }
            i = end;
        }
        for seat in 0..2 {
            let peak = h.iter().map(|c| c.w[seat]).fold(0., f32::max);
            for c in &mut h {
                c.w[seat] = (c.w[seat] / peak.max(1e-30)).max(1e-12)
            }
        }
    }
    h
}

/// Estimate equity and fold equity against the inferred range. Each
/// candidate gets multiple random runouts, shared across all sizing choices.
fn early(v: &View, h: &[Combo], rng: &mut Rng) -> Action {
    let o = v.options;
    let pot = o.pot as f32;
    let cost = o.cost as f32;
    let mut deck: Vec<Card> = (0..52)
        .filter(|c| !v.hole.contains(c) && !v.board.contains(c))
        .collect();
    let mut board = [0; 5];
    let n = v.board.len();
    board[..n].copy_from_slice(v.board);
    let mut sizes = if n == 0 && o.target == 2 {
        vec![5, 6]
    } else {
        vec![o.sizing(1, 3), o.sizing(2, 3), o.sizing(1, 1)]
    };
    for t in &mut sizes {
        *t = (*t).clamp(o.low, o.high)
    }
    sizes.dedup();
    let mut ev = vec![0.; sizes.len()];
    let mut response = vec![(0., 0.); sizes.len()];
    let (mut mass, mut wins) = (0., 0.);
    let street = n.saturating_sub(2);
    let tendency = v.profile.folds(street) - 0.4;
    let is_button = v.log.is_empty();
    let pressure = (v.profile.reraises + 2.) / (v.profile.steals_faced + 12.);
    if is_button && o.high > 4 {
        let threshold = 11.4 + 4.5 * pressure - 4. * tendency;
        let weak = ((threshold - pre(v.hole)) / 4. + 0.36).clamp(0., 0.94);
        if rng.f32() < weak {
            return Action::Fold;
        }
        if o.high <= 20 && pre(v.hole) > 16. && rng.f32() < 0.6 {
            return Action::To(o.high);
        }
    }
    // On the turn integrate every legal river for every plausible holding.
    // Cache our 46 showdown scores once, before removing the opponent's pair.
    let mut river_values = [Value([0; 6]); 52];
    if n == 4 {
        for &r in &deck {
            board[4] = r;
            river_values[r as usize] = value(v.hole, &board)
        }
    }
    let samples = if n == 4 {
        0
    } else if n == 0 {
        14
    } else {
        24
    };
    for (idx, c) in h.iter().enumerate() {
        if c.cards.iter().any(|k| v.hole.contains(k)) {
            continue;
        }
        let w = c.w[YOU];
        mass += w;
        let mut eq = 0.;
        for _ in 0..samples {
            for i in n..5 {
                loop {
                    let pick = rng.usize(i - n..deck.len());
                    if c.cards.contains(&deck[pick]) {
                        continue;
                    }
                    deck.swap(i - n, pick);
                    board[i] = deck[i - n];
                    break;
                }
            }
            let cmp = value(v.hole, &board).cmp(&value(c.cards, &board));
            eq += 0.5 + 0.5 * (cmp as i8 as f32);
        }
        if n == 4 {
            for &r in &deck {
                if c.cards.contains(&r) {
                    continue;
                }
                board[4] = r;
                let cmp = river_values[r as usize].cmp(&value(c.cards, &board));
                eq += 0.5 + 0.5 * (cmp as i8 as f32);
            }
            eq /= (deck.len() - 2) as f32;
        } else {
            eq /= samples as f32;
        }
        wins += w * eq;
        let strength = (idx as f32 / h.len() as f32 + draw(c.cards, v.board)).min(1.);
        for ((&t, total), (fold_ev, defend_ev)) in sizes.iter().zip(&mut ev).zip(&mut response) {
            let more = (t - o.target) as f32;
            let threshold = 0.20 + 0.78 * more / (pot + cost + more) + tendency * 0.85;
            let call = 0.04 + 0.94 / (1. + ((threshold - strength) * 11.).exp());
            let called = eq * (pot + cost + 2. * more) - cost - more;
            // One response beyond a flat call. Estimate how often this part
            // of the range reraises, then defend or release by continuation EV.
            let raise_size = (o.high - t) as f32;
            let extra = raise_size.min((pot + cost + 2. * more) * 0.75);
            let raise_freq = if extra == 0. {
                0.
            } else {
                (0.04 + v.profile.aggression(street) * 0.55)
                    * (0.20 + strength.powi(4) + 0.30 * (1. - strength))
            };
            *fold_ev += w * call * raise_freq * (-cost - more);
            *defend_ev += w * call * raise_freq * (called + extra * (2. * eq - 1.));
            *total += w * ((1. - call) * pot + call * (1. - raise_freq) * called);
        }
    }
    // Make one choice for the entire inferred raising range.
    for (total, (fold, defend)) in ev.iter_mut().zip(response) {
        *total += fold.max(defend)
    }
    let equity = wins / mass;
    let in_position = v.log.first().is_none_or(|e| e.seat != YOU);
    let real = if o.high == o.target {
        1.
    } else if n == 0 {
        if in_position { 0.91 } else { 0.81 }
    } else if in_position {
        0.97
    } else {
        0.90
    };
    let call = equity * real * (pot + cost) - cost;
    let mut best = if call >= 0. || cost == 0. {
        Action::Match
    } else {
        Action::Fold
    };
    let mut top = call.max(0.);
    if o.can_raise() {
        let bluff = equity < 0.48
            && rng.f32()
                < (0.13 + tendency * 0.55 + draw(v.hole, v.board) * 0.6).clamp(0.015, 0.58);
        let trap = if cost == 0. {
            0.08 + 0.25 * v.profile.aggression(street)
        } else {
            0.065
        };
        let value = equity > 0.56 + tendency * 0.06 && rng.f32() > trap;
        let open =
            is_button && rng.f32() < (0.77 + 0.25 * tendency - 0.36 * pressure).clamp(0.3, 0.95);
        for (t, score) in sizes.into_iter().zip(ev) {
            let score = score / mass + pot * (rng.f32() - 0.5) * 0.09;
            if (value || bluff || open) && score > top {
                top = score;
                best = Action::To(t)
            }
        }
    }
    best
}
pub fn choose(v: View, rng: &mut Rng) -> Action {
    let hands = range(&v);
    if v.board.len() < 5 {
        return early(&v, &hands, rng);
    }
    let index = hands
        .iter()
        .position(|h| h.cards == v.hole || h.cards == [v.hole[1], v.hole[0]])
        .unwrap();
    let checked = v
        .log
        .last()
        .is_some_and(|e| e.street == 3 && e.action == Action::Match);
    let mix = crate::river::solve(&hands, v.options, checked, index);
    let mut pick = rng.f32() * mix.iter().map(|x| x.1).sum::<f32>();
    for (action, w) in mix {
        pick -= w;
        if pick < 0. {
            return action;
        }
    }
    Action::Match
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{AI, Hand, START};
    #[test]
    fn river_nuts_never_fold_to_a_shove() {
        let mut game = Hand::new(START, AI, [19, 12, 25, 11, 10, 9, 8, 15, 28]);
        for _ in 0..6 {
            game.act(Action::Match).unwrap()
        }
        game.act(Action::To(198)).unwrap();
        let v = View {
            hole: game.holes[AI],
            board: game.board(),
            log: &game.log,
            options: game.options(),
            profile: Profile::default(),
        };
        assert_eq!(choose(v, &mut Rng::with_seed(1)), Action::Match);
    }
}
