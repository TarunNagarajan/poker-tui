//! Cards 0..52 run from deuce to ace within each suit.
pub type Card = u8;
pub const RANKS: &[u8] = b"--23456789TJQKA";
pub const SUITS: [char; 4] = ['♠', '♥', '♣', '♦'];
pub fn rank(c: Card) -> u8 {
    c % 13 + 2
}
pub fn face(c: Card) -> String {
    format!(
        "{}{}",
        RANKS[rank(c) as usize] as char,
        SUITS[(c / 13) as usize]
    )
}

/// Category followed by significant ranks, in tie-breaking order.
#[derive(Clone, Copy, Debug, PartialOrd, Ord, Eq, PartialEq)]
pub struct Value(pub [u8; 6]);

impl Value {
    pub fn name(self) -> String {
        let [kind, a, b, ..] = self.0;
        let r = |n: u8| RANKS[n as usize] as char;
        match kind {
            8 if a == 14 => "royal flush".into(),
            8 => format!("{}-high straight flush", r(a)),
            7 => format!("four {}s", r(a)),
            6 => format!("{}s full of {}s", r(a), r(b)),
            5 => format!("{}-high flush", r(a)),
            4 => format!("{}-high straight", r(a)),
            3 => format!("three {}s", r(a)),
            2 => format!("two pair · {}s and {}s", r(a), r(b)),
            1 => format!("pair of {}s", r(a)),
            _ => format!("{} high", r(a)),
        }
    }
}
fn straight(mut bits: u16) -> u8 {
    bits |= (bits & (1 << 14)) >> 13; // Ace also plays low.
    let pairs = bits & (bits << 1);
    let ends = pairs & (pairs << 2) & (bits << 4);
    if ends == 0 {
        0
    } else {
        15 - ends.leading_zeros() as u8
    }
}
fn high(mut bits: u16, mut out: [u8; 6], pos: usize) -> Value {
    for slot in &mut out[pos..] {
        if bits == 0 {
            break;
        }
        *slot = 15 - bits.leading_zeros() as u8;
        bits ^= 1 << *slot;
    }
    Value(out)
}
/// Evaluate up to seven cards without allocating or enumerating subsets.
pub fn value(hand: [Card; 2], board: &[Card]) -> Value {
    let mut suits = [0u16; 4];
    let mut counts = [0; 15];
    let mut bits = 0u16;
    for c in hand.into_iter().chain(board.iter().copied()) {
        let r = rank(c);
        counts[r as usize] += 1;
        suits[(c / 13) as usize] |= 1 << r;
        bits |= 1 << r;
    }
    for mask in suits {
        if mask.count_ones() >= 5 {
            let end = straight(mask);
            if end > 0 {
                return Value([8, end, 0, 0, 0, 0]);
            }
            // With at most seven cards a flush rules out quads and full houses.
            return high(mask, [5, 0, 0, 0, 0, 0], 1);
        }
    }
    let (mut three, mut first, mut second) = (0, 0, 0);
    for r in (2u8..=14).rev() {
        match counts[r as usize] {
            4 => return high(bits ^ (1 << r), [7, r, 0, 0, 0, 0], 2).trim(3),
            3 if three == 0 => three = r,
            2 | 3 if first == 0 => first = r,
            2 | 3 if second == 0 => second = r,
            _ => (),
        }
    }
    if three != 0 && first != 0 {
        return Value([6, three, first, 0, 0, 0]);
    }
    let end = straight(bits);
    if end != 0 {
        return Value([4, end, 0, 0, 0, 0]);
    }
    if three != 0 {
        return high(bits ^ (1 << three), [3, three, 0, 0, 0, 0], 2).trim(4);
    }
    if second != 0 {
        return high(
            bits ^ (1 << first) ^ (1 << second),
            [2, first, second, 0, 0, 0],
            3,
        )
        .trim(4);
    }
    if first != 0 {
        return high(bits ^ (1 << first), [1, first, 0, 0, 0, 0], 2).trim(5);
    }
    high(bits, [0; 6], 1)
}
impl Value {
    fn trim(mut self, n: usize) -> Self {
        self.0[n..].fill(0);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn seven_card_edges() {
        let v = |s: &str| {
            let c: Vec<_> = s
                .split_whitespace()
                .map(|x| (0..52).find(|&c| face(c) == x).unwrap())
                .collect();
            value([c[0], c[1]], &c[2..]).0
        };
        assert_eq!(v("A♠ 2♠ 3♠ 4♠ 5♠ 6♥ 7♥"), [8, 5, 0, 0, 0, 0]);
        assert_eq!(v("K♣ Q♠ K♠ 9♥ 6♥ 2♣ 3♦"), [1, 13, 12, 9, 6, 0]);
        assert_eq!(v("K♣ K♥ K♠ 9♥ 9♦ 9♣ 3♦"), [6, 13, 9, 0, 0, 0]);
        assert_eq!(v("K♣ K♥ 8♠ 9♥ 9♦ 8♣ A♦"), [2, 13, 9, 14, 0, 0]);
        assert_eq!(v("K♣ Q♠ A♣ K♥ K♦ K♠ 3♦"), [7, 13, 14, 0, 0, 0]);
        assert_eq!(v("A♥ 2♥ 3♥ 4♥ 5♣ 8♥ T♥"), [5, 14, 10, 8, 4, 3]);
        assert_eq!(v("2♣ 7♦ A♠ K♠ Q♠ J♠ T♠"), v("3♣ 6♦ A♠ K♠ Q♠ J♠ T♠"));
    }
    #[test]
    fn all_five_card_frequencies() {
        let mut counts = [0; 9];
        for a in 0..48 {
            for b in a + 1..49 {
                for c in b + 1..50 {
                    for d in c + 1..51 {
                        for e in d + 1..52 {
                            counts[value([a, b], &[c, d, e]).0[0] as usize] += 1;
                        }
                    }
                }
            }
        }
        assert_eq!(
            counts,
            [1302540, 1098240, 123552, 54912, 10200, 5108, 3744, 624, 40]
        );
    }
}
