//! Seeded opponent probes. Never reads or writes player sessions.
use fastrand::Rng;
use range::{bot::*, game::*};
use std::time::Instant;
fn main() {
    let n = std::env::args()
        .nth(1)
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(100);
    for style in ["shove", "pressure", "tight", "station", "mixed"] {
        let mut deal = Rng::with_seed(131);
        let mut rng = Rng::with_seed(252);
        let mut player = Rng::with_seed(324);
        let mut profile = Profile::default();
        let mut net = 0i64;
        let mut wins = 0;
        let mut stats = [[0; 4]; 4];
        let mut times = vec![];
        let mut opens = [0; 3];
        for i in 0..n {
            let mut deck: [u8; 52] = std::array::from_fn(|i| i as u8);
            deal.shuffle(&mut deck);
            let mut h = Hand::new(START, i % 2, deck[..9].try_into().unwrap());
            while h.result.is_none() {
                let o = h.options();
                let a = if h.actor == AI {
                    let now = Instant::now();
                    let act = choose(
                        View {
                            hole: h.holes[AI],
                            board: h.board(),
                            log: &h.log,
                            profile,
                            options: o,
                        },
                        &mut rng,
                    );
                    times.push(now.elapsed().as_micros());
                    let col = match act {
                        Action::Fold => 0,
                        Action::Match if o.cost == 0 => 1,
                        Action::Match => 2,
                        Action::To(_) => 3,
                    };
                    stats[h.street][col] += 1;
                    if h.log.is_empty() {
                        opens[col.saturating_sub(1)] += 1
                    }
                    act
                } else {
                    match style {
                        "shove" if o.can_raise() => Action::To(o.high),
                        "pressure" if o.can_raise() && player.f32() < 0.75 => {
                            Action::To(o.sizing(3, 4))
                        }
                        "tight" if o.cost > 1 && player.f32() < 0.8 => Action::Fold,
                        "mixed" if o.can_raise() && player.f32() < 0.32 => {
                            Action::To(o.sizing(2, 3))
                        }
                        "mixed" if o.cost > 0 && player.f32() < 0.28 => Action::Fold,
                        _ => Action::Match,
                    }
                };
                h.act(a).unwrap();
            }
            profile.observe(&h.log);
            let profit = h.payout()[AI] as i64 - 200;
            net += profit;
            wins += (profit > 0) as usize;
        }
        times.sort();
        println!(
            "{style} {n} hands, net {} bb, {wins} wins, decision p50/p95/max µs {}/{}/{}, first F/C/R {opens:?}, by street F/X/C/R {stats:?}",
            net as f64 / 2.,
            times[times.len() / 2],
            times[times.len() * 95 / 100],
            times.last().unwrap()
        );
    }
}
