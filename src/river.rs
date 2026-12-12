//! Local river search. All 1,081 possible private hands for BOTH players
//! share a small betting tree. No private cards are passed into the solver.
use super::bot::Combo;
use crate::game::{Action, Options};

enum Node {
    End { payoff: f32, fold: Option<usize> },
    Play { seat: usize, edges: Vec<Edge> },
}
struct Edge {
    action: Action,
    child: Node,
    regret: Vec<f32>,
    avg: Vec<f32>,
}
impl Node {
    fn tree(seat: usize, o: Options, checked: bool, depth: u8, n: usize) -> Self {
        let mut edges = Vec::new();
        let mut add = |action, child| {
            edges.push(Edge {
                action,
                child,
                regret: vec![0.; n],
                avg: vec![0.; n],
            })
        };
        if o.cost > 0 {
            add(
                Action::Fold,
                Node::End {
                    payoff: (o.pot - o.cost) as f32 / 2.,
                    fold: Some(seat),
                },
            );
        }
        let next = if checked || o.cost > 0 {
            Node::End {
                payoff: (o.pot + o.cost) as f32 / 2.,
                fold: None,
            }
        } else {
            Self::tree(1 - seat, o, true, depth, n)
        };
        add(Action::Match, next);
        if o.can_raise() && depth < 2 {
            let mut sizes = if depth == 0 {
                vec![o.sizing(1, 2), o.sizing(1, 1), o.high]
            } else {
                vec![o.sizing(3, 4), o.high]
            };
            sizes.dedup();
            for to in sizes {
                let cost = to - o.target;
                let new = Options {
                    target: to,
                    high: o.high,
                    cost,
                    pot: o.pot + o.cost + cost,
                    low: o.high.min(to + cost),
                };
                add(
                    Action::To(to),
                    Self::tree(1 - seat, new, false, depth + 1, n),
                );
            }
        }
        Node::Play { seat, edges }
    }

    // Alternating regret matching+. At a traverser's node propagate unweighted
    // counterfactual returns. At the other nodes split the opponent's reach.
    fn walk(&mut self, hands: &[Combo], hero: usize, reach: &[f32], iter: f32) -> Vec<f32> {
        let n = hands.len();
        let Node::Play { seat, edges } = self else {
            let Node::End { payoff, fold } = *self else {
                unreachable!()
            };
            return terminal(hands, reach, payoff, fold.map(|s| s == hero));
        };
        let mut sum = vec![0.; n];
        for edge in &*edges {
            for (s, r) in sum.iter_mut().zip(&edge.regret) {
                *s += r
            }
        }
        let uniform = 1. / edges.len() as f32;
        let mut result = vec![0.; n];
        let mut returns = Vec::new();
        for edge in &mut *edges {
            let prob = |i: usize| {
                if sum[i] > 0. {
                    edge.regret[i] / sum[i]
                } else {
                    uniform
                }
            };
            if *seat == hero {
                let v = edge.child.walk(hands, hero, reach, iter);
                for i in 0..n {
                    let p = prob(i);
                    result[i] += p * v[i];
                    edge.avg[i] += p * iter;
                }
                returns.push(v);
            } else {
                let next: Vec<_> = (0..n).map(|i| reach[i] * prob(i)).collect();
                let v = edge.child.walk(hands, hero, &next, iter);
                for (a, b) in result.iter_mut().zip(v) {
                    *a += b
                }
            }
        }
        for (edge, v) in edges.iter_mut().zip(returns) {
            for i in 0..n {
                edge.regret[i] = (edge.regret[i] + v[i] - result[i]).max(0.)
            }
        }
        result
    }
}

// Sort once by showdown value. Running totals and two card-specific
// subtractions replace a quadratic scan over incompatible hole-card pairs.
fn terminal(hands: &[Combo], reach: &[f32], payoff: f32, fold: Option<bool>) -> Vec<f32> {
    let mut totals = [0.; 52];
    let mut sum = 0.;
    for (h, &w) in hands.iter().zip(reach) {
        sum += w;
        for c in h.cards {
            totals[c as usize] += w
        }
    }
    let mut out = vec![0.; hands.len()];
    let (mut weaker, mut removed) = (0., [0.; 52]);
    let mut start = 0;
    while start < hands.len() {
        let mut end = start + 1;
        while end < hands.len() && hands[start].score == hands[end].score {
            end += 1
        }
        for i in start..end {
            let [a, b] = hands[i].cards.map(usize::from);
            out[i] = match fold {
                Some(lost) => {
                    (sum - totals[a] - totals[b] + reach[i]) * if lost { -payoff } else { payoff }
                }
                None => weaker - removed[a] - removed[b],
            };
        }
        if fold.is_none() {
            for i in start..end {
                weaker += reach[i];
                for c in hands[i].cards {
                    removed[c as usize] += reach[i]
                }
            }
            for i in start..end {
                let [a, b] = hands[i].cards.map(usize::from);
                let stronger = (sum - weaker) - (totals[a] - removed[a]) - (totals[b] - removed[b]);
                out[i] = (out[i] - stronger) * payoff;
            }
        }
        start = end;
    }
    out
}
pub(crate) fn solve(
    hands: &[Combo],
    o: Options,
    checked: bool,
    index: usize,
) -> Vec<(Action, f32)> {
    let mut root = Node::tree(1, o, checked, 0, hands.len());
    let priors = [0, 1].map(|p| hands.iter().map(|h| h.w[p]).collect::<Vec<_>>());
    for i in 1..=48 {
        for player in [0, 1] {
            root.walk(hands, player, &priors[1 - player], (i as f32 - 6.).max(0.));
        }
    }
    let Node::Play { edges, .. } = root else {
        unreachable!()
    };
    edges
        .into_iter()
        .map(|e| (e.action, e.avg[index]))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prefix_matches_brute_force_with_ties_and_blockers() {
        use crate::cards::Value;
        let mut h = Vec::new();
        for a in 0..9 {
            for b in a + 1..10 {
                h.push(Combo {
                    cards: [a, b],
                    w: [1., 1.],
                    score: Value([a % 3, 0, 0, 0, 0, 0]),
                })
            }
        }
        h.sort_by_key(|c| c.score);
        let reach: Vec<_> = (1..=h.len()).map(|i| i as f32).collect();
        for fold in [None, Some(true), Some(false)] {
            let out = terminal(&h, &reach, 2., fold);
            for (i, c) in h.iter().enumerate() {
                let mut v = 0.;
                for (j, d) in h.iter().enumerate() {
                    if d.cards.iter().any(|x| c.cards.contains(x)) {
                        continue;
                    }
                    let sign = match fold {
                        Some(true) => -1,
                        Some(false) => 1,
                        None => c.score.cmp(&d.score) as i8,
                    };
                    v += 2. * reach[j] * sign as f32;
                }
                assert_eq!(out[i], v)
            }
        }
    }
}
